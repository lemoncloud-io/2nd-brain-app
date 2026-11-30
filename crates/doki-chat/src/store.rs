//! 보관함별 대화 저장 — `<앱 데이터>/chats/<보관함 키>/index.json` + `<대화 id>.json` (Electron 판 `chat-store.ts`).
//! 메시지는 대화당 최근 100개, 쓰기는 임시 파일 → rename. 깨진 JSON 은 `*.corrupt-<ms>` 로 옮기고 빈 값으로 — 조용히 덮어써
//! 기록을 잃지 않게. 읽고-고치고-쓰기는 저장소 잠금 한 줄에 선다(옛 판은 단일 스레드).
//! ui-hangul-ignore: 개발자 주석

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use doki_ingest::queue::vault_key;
use serde::{Deserialize, Serialize};

use crate::turn::last_turn;
use crate::types::{ChangeSet, ChatMessage, ChatSummary};

const MAX_MESSAGES: usize = 100;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConversationFile {
    #[serde(default)]
    messages: Vec<ChatMessage>,
    #[serde(default)]
    session_id: Option<String>,
}

/// 불러온 대화
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub messages: Vec<ChatMessage>,
    pub session_id: Option<String>,
}

#[derive(Debug)]
pub struct ChatStore {
    root: PathBuf,
    lock: Mutex<()>,
}

fn write_atomic(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// 깨진 JSON 은 기록 보존을 위해 옮긴다
fn quarantine(path: &Path) {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".corrupt-{}", crate::now_ms() as u64));
    let _ = std::fs::rename(path, PathBuf::from(name));
}

/// 없으면 None, 깨졌으면 옮기고 None
fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str(&text) {
        Ok(value) => Some(value),
        Err(_) => {
            quarantine(path);
            None
        }
    }
}

impl ChatStore {
    /// `data` = 앱 데이터 폴더(설정 파일이 있는 곳)
    pub fn new(data: &Path) -> Self {
        Self {
            root: data.join("chats"),
            lock: Mutex::new(()),
        }
    }

    fn guard(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn dir(&self, vault: &Path) -> io::Result<PathBuf> {
        let dir = self.root.join(vault_key(vault));
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn index_path(&self, vault: &Path) -> io::Result<PathBuf> {
        Ok(self.dir(vault)?.join("index.json"))
    }

    fn conv_path(&self, vault: &Path, id: &str) -> io::Result<PathBuf> {
        Ok(self.dir(vault)?.join(format!("{id}.json")))
    }

    fn read_index(&self, vault: &Path) -> io::Result<Vec<ChatSummary>> {
        Ok(read_json(&self.index_path(vault)?).unwrap_or_default())
    }

    fn touch(&self, vault: &Path, id: &str) -> io::Result<()> {
        let mut index = self.read_index(vault)?;
        if let Some(entry) = index.iter_mut().find(|e| e.id == id) {
            entry.updated_at = crate::now_ms();
            write_atomic(&self.index_path(vault)?, &index)?;
        }
        Ok(())
    }

    /// 최근순
    pub fn list(&self, vault: &Path) -> io::Result<Vec<ChatSummary>> {
        let _g = self.guard();
        let mut index = self.read_index(vault)?;
        index.sort_by(|a, b| b.updated_at.total_cmp(&a.updated_at));
        Ok(index)
    }

    pub fn create(&self, vault: &Path, title: &str) -> io::Result<ChatSummary> {
        let _g = self.guard();
        let entry = ChatSummary {
            id: uuid::Uuid::new_v4().to_string(),
            title: title.to_string(),
            updated_at: crate::now_ms(),
        };
        let mut index = vec![entry.clone()];
        index.extend(self.read_index(vault)?);
        write_atomic(&self.index_path(vault)?, &index)?;
        write_atomic(
            &self.conv_path(vault, &entry.id)?,
            &ConversationFile::default(),
        )?;
        Ok(entry)
    }

    pub fn rename(&self, vault: &Path, id: &str, title: &str) -> io::Result<bool> {
        let _g = self.guard();
        let mut index = self.read_index(vault)?;
        let Some(found) = index.iter_mut().find(|e| e.id == id) else {
            return Ok(false);
        };
        found.title = title.to_string();
        write_atomic(&self.index_path(vault)?, &index)?;
        Ok(true)
    }

    pub fn remove(&self, vault: &Path, id: &str) -> io::Result<bool> {
        let _g = self.guard();
        let index = self.read_index(vault)?;
        if !index.iter().any(|e| e.id == id) {
            return Ok(false);
        }
        let kept: Vec<ChatSummary> = index.into_iter().filter(|e| e.id != id).collect();
        write_atomic(&self.index_path(vault)?, &kept)?;
        match std::fs::remove_file(self.conv_path(vault, id)?) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(true),
        }
    }

    pub fn load(&self, vault: &Path, id: &str) -> io::Result<Option<Loaded>> {
        let _g = self.guard();
        Ok(
            read_json::<ConversationFile>(&self.conv_path(vault, id)?).map(|f| Loaded {
                messages: f.messages,
                session_id: f.session_id,
            }),
        )
    }

    /// 목록에 있는 대화의 제목 — 없으면 None
    pub fn title(&self, vault: &Path, id: &str) -> io::Result<Option<String>> {
        let _g = self.guard();
        Ok(self
            .read_index(vault)?
            .into_iter()
            .find(|e| e.id == id)
            .map(|e| e.title))
    }

    fn append_locked(&self, vault: &Path, id: &str, message: ChatMessage) -> io::Result<()> {
        let path = self.conv_path(vault, id)?;
        let mut raw: ConversationFile = read_json(&path).unwrap_or_default();
        raw.messages.push(message);
        let over = raw.messages.len().saturating_sub(MAX_MESSAGES);
        raw.messages.drain(..over);
        write_atomic(&path, &raw)?;
        self.touch(vault, id)
    }

    pub fn append(&self, vault: &Path, id: &str, message: ChatMessage) -> io::Result<()> {
        let _g = self.guard();
        self.append_locked(vault, id, message)
    }

    pub fn save_session(&self, vault: &Path, id: &str, session_id: Option<&str>) -> io::Result<()> {
        let _g = self.guard();
        let path = self.conv_path(vault, id)?;
        let Some(mut raw) = read_json::<ConversationFile>(&path) else {
            return Ok(());
        };
        raw.session_id = session_id.map(str::to_string);
        write_atomic(&path, &raw)
    }

    /// 다시 답하기 — 질문 뒤의 마지막 답을 새 답으로 한 번에 바꾼다. 끝이 질문·답 한 쌍이 아니면 false
    pub fn replace_last_answer(
        &self,
        vault: &Path,
        id: &str,
        answer: ChatMessage,
    ) -> io::Result<bool> {
        let _g = self.guard();
        let path = self.conv_path(vault, id)?;
        let Some(mut raw) = read_json::<ConversationFile>(&path) else {
            return Ok(false);
        };
        if last_turn(&raw.messages).and_then(|t| t.answer).is_none() {
            return Ok(false);
        }
        raw.messages.pop();
        raw.messages.push(answer);
        write_atomic(&path, &raw)?;
        self.touch(vault, id)?;
        Ok(true)
    }

    /// 변경 카드를 바꾼다 — 같은 id 의 카드 자리, 없으면 새 답으로 붙인다. 대화가 없으면 false
    pub fn apply_changes(&self, vault: &Path, id: &str, changes: ChangeSet) -> io::Result<bool> {
        let _g = self.guard();
        let path = self.conv_path(vault, id)?;
        let Some(mut raw) = read_json::<ConversationFile>(&path) else {
            return Ok(false);
        };
        if let Some(message) = raw
            .messages
            .iter_mut()
            .find(|m| m.changes.as_ref().is_some_and(|c| c.id == changes.id))
        {
            message.changes = Some(changes);
            write_atomic(&path, &raw)?;
            return Ok(true);
        }
        let mut card = ChatMessage::assistant();
        card.changes = Some(changes);
        self.append_locked(vault, id, card)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Role;

    #[test]
    fn conversations_persist_per_vault_and_keep_the_last_hundred() {
        let data = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let store = ChatStore::new(data.path());
        let a = store.create(vault.path(), "첫 질문").unwrap();
        assert!(store.list(other.path()).unwrap().is_empty());
        for i in 0..105 {
            store
                .append(vault.path(), &a.id, ChatMessage::user(&format!("q{i}"), 0))
                .unwrap();
        }
        let loaded = store.load(vault.path(), &a.id).unwrap().unwrap();
        assert_eq!(loaded.messages.len(), 100);
        assert_eq!(loaded.messages[0].text, "q5");
        store
            .save_session(vault.path(), &a.id, Some("sess-1"))
            .unwrap();
        assert_eq!(
            store
                .load(vault.path(), &a.id)
                .unwrap()
                .unwrap()
                .session_id
                .as_deref(),
            Some("sess-1")
        );
        assert!(store.rename(vault.path(), &a.id, "새 이름").unwrap());
        assert_eq!(store.list(vault.path()).unwrap()[0].title, "새 이름");
        assert!(store.remove(vault.path(), &a.id).unwrap());
        assert!(store.load(vault.path(), &a.id).unwrap().is_none());
        assert!(!store.remove(vault.path(), &a.id).unwrap());
    }

    #[test]
    fn a_broken_conversation_file_is_set_aside_not_overwritten() {
        let data = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        let store = ChatStore::new(data.path());
        let a = store.create(vault.path(), "t").unwrap();
        let path = store.conv_path(vault.path(), &a.id).unwrap();
        std::fs::write(&path, "{not json").unwrap();
        assert!(store.load(vault.path(), &a.id).unwrap().is_none());
        let kept: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(
            std::fs::read_to_string(kept[0].path()).unwrap(),
            "{not json"
        );
    }

    #[test]
    fn replacing_the_last_answer_needs_a_question_answer_pair() {
        let data = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        let store = ChatStore::new(data.path());
        let a = store.create(vault.path(), "t").unwrap();
        store
            .append(vault.path(), &a.id, ChatMessage::user("q", 0))
            .unwrap();
        let mut answer = ChatMessage::assistant();
        answer.text = "new".into();
        assert!(
            !store
                .replace_last_answer(vault.path(), &a.id, answer.clone())
                .unwrap()
        );
        let mut old = ChatMessage::assistant();
        old.text = "old".into();
        store.append(vault.path(), &a.id, old).unwrap();
        assert!(
            store
                .replace_last_answer(vault.path(), &a.id, answer)
                .unwrap()
        );
        let messages = store.load(vault.path(), &a.id).unwrap().unwrap().messages;
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].role, Role::Assistant);
        assert_eq!(messages[1].text, "new");
    }
}
