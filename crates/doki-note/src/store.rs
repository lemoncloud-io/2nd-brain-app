//! 노트 실행 기록의 저장 자리 — `<앱 데이터>/snapshots/<보관함 키>/<실행 id>/`(Electron 판 `run-store.ts`).
//! run.json(표식·실행 전 상태·결과)과 files/(실행 전 비추적 노트의 사본), kept/(되돌리기 전 범위 밖 내용).
//! ui-hangul-ignore: 개발자 주석

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use doki_ingest::queue::vault_key;
use serde::{Deserialize, Serialize};

use crate::types::ChangeSet;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sig {
    pub size: u64,
    pub mtime_ms: f64,
}

/// 실행 전 깨끗하지 않던 경로 — porcelain 두 글자(`??` 비추적, `!!` 무시)와 크기·수정 시각.
/// 사본이 없는 비추적 파일은 내용 해시도 둔다 — 수정 시각만 바뀐 것을 변경으로 읽지 않게
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Before {
    pub code: String,
    pub sig: Option<Sig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunState {
    Running,
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRecord {
    pub id: String,
    pub state: RunState,
    pub conversation_id: String,
    /// epoch ms
    pub started_at: i64,
    /// 자동 저장 뒤 HEAD — 추적 파일을 되돌릴 원본이자 "이번 답" 의 기준 커밋
    pub base: String,
    pub ignored_only: bool,
    /// 실행 전 상태를 다 적었다 — 아니면 복구가 판정하지 않는다(모든 비추적 파일이 새것으로 보인다)
    #[serde(default)]
    pub captured: bool,
    pub before: BTreeMap<String, Before>,
    /// files/ 에 사본을 둔 경로 — 마무리 뒤에는 바뀐 비추적 노트의 것만 남는다
    pub snapshots: Vec<String>,
    /// 엔진이 쓰려던 경로 — 실행 중에 쌓아 두어 끊긴 실행의 복구도 같은 근거로 판정한다
    #[serde(default)]
    pub saw: Vec<String>,
    /// 엔진이 셸 같은 도구를 썼다 — 어떤 파일을 썼는지 알릴 길이 없어 범위 밖 새 파일을 전부 엔진 것으로 본다
    #[serde(default)]
    pub shell: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<ChangeSet>,
}

/// 없는 기록과 못 읽은 기록은 다른 일이다 — "지워졌다" 로 뭉치면 못 읽은 것을 없다고 단언하게 된다
#[derive(Debug)]
pub enum RecordRead {
    Record(Box<RunRecord>),
    Gone,
    Failed,
}

/// 실행 id 는 화면에서 온다 — 경로 조각이 섞이면 읽지 않는다
pub fn valid_run_id(id: &str) -> bool {
    id.len() == 36
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-')
}

#[derive(Debug, Clone)]
pub struct RunStore {
    root: PathBuf,
}

impl RunStore {
    /// `root` = 스냅샷 루트(`<앱 데이터>/snapshots`)
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn vault_root(&self, vault: &Path) -> PathBuf {
        self.root.join(vault_key(vault))
    }

    pub fn run_dir(&self, vault: &Path, id: &str) -> PathBuf {
        self.vault_root(vault).join(id)
    }

    /// 실행 전 사본 — 비추적 노트를 되돌리고 "바뀐 곳" 의 기준으로 읽는다
    pub fn snapshot_file(&self, vault: &Path, id: &str, rel: &str) -> PathBuf {
        self.run_dir(vault, id).join("files").join(rel)
    }

    pub fn read_record_or(&self, vault: &Path, id: &str) -> RecordRead {
        if !valid_run_id(id) {
            return RecordRead::Gone;
        }
        let file = self.run_dir(vault, id).join("run.json");
        match fs::read(&file) {
            Ok(bytes) => match serde_json::from_slice::<RunRecord>(&bytes) {
                Ok(record) => RecordRead::Record(Box::new(record)),
                Err(err) => {
                    eprintln!("[doki] could not read note run record {id}: {err}");
                    RecordRead::Failed
                }
            },
            Err(err) if err.kind() == io::ErrorKind::NotFound => RecordRead::Gone,
            Err(err) => {
                eprintln!("[doki] could not read note run record {id}: {err}");
                RecordRead::Failed
            }
        }
    }

    pub fn read_record(&self, vault: &Path, id: &str) -> Option<RunRecord> {
        match self.read_record_or(vault, id) {
            RecordRead::Record(record) => Some(*record),
            _ => None,
        }
    }

    /// 임시 파일에 다 쓴 뒤 옮긴다 — 쓰다 꺼져도 반쪽 기록이 남지 않는다
    pub fn write_record(&self, vault: &Path, record: &RunRecord) -> io::Result<()> {
        let dir = self.run_dir(vault, &record.id);
        fs::create_dir_all(&dir)?;
        let tmp = dir.join(format!("run.json.{}.tmp", uuid::Uuid::new_v4()));
        let body = serde_json::to_vec_pretty(record).map_err(io::Error::other)?;
        let written = (|| {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(&body)?;
            file.sync_all()?;
            fs::rename(&tmp, dir.join("run.json"))
        })();
        if written.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        written
    }

    /// 못 읽은 기록 수까지 — 그 수가 0 이 아니면 "이 목록이 전부다" 라고 말할 수 없다
    pub fn read_all(&self, vault: &Path) -> (Vec<RunRecord>, usize) {
        let Ok(entries) = fs::read_dir(self.vault_root(vault)) else {
            return (Vec::new(), 0);
        };
        let mut list = Vec::new();
        let mut failed = 0;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            match self.read_record_or(vault, &name) {
                RecordRead::Record(record) => list.push(*record),
                RecordRead::Failed => failed += 1,
                RecordRead::Gone => {}
            }
        }
        (list, failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str) -> RunRecord {
        RunRecord {
            id: id.into(),
            state: RunState::Done,
            conversation_id: "c".into(),
            started_at: 1,
            base: "HEAD".into(),
            ignored_only: false,
            captured: true,
            before: BTreeMap::new(),
            snapshots: Vec::new(),
            saw: Vec::new(),
            shell: false,
            changes: None,
        }
    }

    #[test]
    fn unreadable_records_are_counted_not_dropped_and_odd_ids_are_gone() {
        let tmp = tempfile::tempdir().unwrap();
        let store = RunStore::new(tmp.path().join("snapshots"));
        let vault = tmp.path().join("vault");
        fs::create_dir_all(&vault).unwrap();
        let good = "11111111-1111-4111-8111-111111111111";
        let bad = "22222222-2222-4222-8222-222222222222";
        store.write_record(&vault, &record(good)).unwrap();
        fs::create_dir_all(store.run_dir(&vault, bad)).unwrap();
        fs::write(store.run_dir(&vault, bad).join("run.json"), "{broken").unwrap();
        let (list, failed) = store.read_all(&vault);
        assert_eq!(list.len(), 1);
        assert_eq!(failed, 1);
        assert!(matches!(
            store.read_record_or(&vault, bad),
            RecordRead::Failed
        ));
        assert!(matches!(
            store.read_record_or(&vault, "../../etc"),
            RecordRead::Gone
        ));
        assert!(matches!(
            store.read_record_or(&vault, "33333333-3333-4333-8333-333333333333"),
            RecordRead::Gone
        ));
    }
}
