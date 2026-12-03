//! 검토 항목 저장소 — AI 점검 발견·검증 결함을 보관함별로 모으고, 무시한 항목을 기억한다.
//! `<앱 데이터>/review-items/<보관함 키>.json`. 쓰기는 임시 파일 → rename.
//! 읽을 때마다 그사이 생긴 페이지의 '빠진 페이지' 항목을 지운다 — 위키화든 링크 칸의 만들기든 어디서 만들었든.
//! 표시만 숨기지 않고 지우므로 그 페이지를 다시 지워도 저절로 돌아오지 않는다

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use doki_ingest::queue::vault_key;
use doki_wiki::{LinkResolver, PageRef};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;
use unicode_normalization::UnicodeNormalization;

use crate::FinalizeOutcome;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum ReviewItemSource {
    AiLint,
    Verify,
}

impl ReviewItemSource {
    fn name(self) -> &'static str {
        match self {
            Self::AiLint => "ai-lint",
            Self::Verify => "verify",
        }
    }
}

/// 점검 탭 검토 항목 — AI 점검 발견·확정 검증 결함
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReviewItem {
    /// source·kind·rel·title 해시 — 같은 발견은 같은 id 라 무시 상태가 유지된다
    pub id: String,
    pub source: ReviewItemSource,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub rel: Option<String>,
    /// 들어온 시각(ms)
    pub created_at: f64,
    pub dismissed: bool,
}

/// 새로 들어오는 항목 — id·시각·무시 상태는 저장소가 정한다
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewItem {
    pub source: ReviewItemSource,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub rel: Option<String>,
}

/// 정리 판정에 쓰는 페이지 — 링크 해석 + 제목
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SweepPage {
    pub rel: String,
    pub slug: String,
    pub title: String,
}

fn item_id(source: ReviewItemSource, kind: &str, rel: Option<&str>, title: &str) -> String {
    let joined = [source.name(), kind, rel.unwrap_or_default(), title].join("\0");
    Sha256::digest(joined.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()[..16]
        .to_string()
}

/// 제목 비교 — 공백 제거 + 소문자 + NFC
pub fn squash_title(title: &str) -> String {
    title
        .nfc()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

pub fn is_missing_page_item(item: &ReviewItem) -> bool {
    item.source == ReviewItemSource::AiLint && item.kind == "missing-page"
}

/// 더 이상 사실이 아닌 '빠진 페이지' 항목의 id — 같은 제목의 페이지가 있거나 그 이름의 링크가 풀린다.
/// `/` 가 든 이름(TCP/IP)은 링크로 풀면 마지막 조각만 견주게 돼 제목으로만 본다
pub fn swept_review_item_ids(items: &[ReviewItem], pages: &[SweepPage]) -> HashSet<String> {
    let missing: Vec<&ReviewItem> = items.iter().filter(|i| is_missing_page_item(i)).collect();
    if missing.is_empty() {
        return HashSet::new();
    }
    let refs: Vec<PageRef> = pages
        .iter()
        .map(|p| PageRef {
            rel: p.rel.clone(),
            slug: p.slug.clone(),
        })
        .collect();
    let resolver = LinkResolver::new(&refs);
    let titles: HashSet<String> = pages.iter().map(|p| squash_title(&p.title)).collect();
    missing
        .into_iter()
        .filter(|item| {
            titles.contains(&squash_title(&item.title))
                || (!item.title.contains('/') && resolver.resolve(&item.title).is_some())
        })
        .map(|item| item.id.clone())
        .collect()
}

/// 결함 문구 안의 첫 위키 경로 — 앞이 줄 시작·공백·괄호일 때만(raw/wiki/… 는 위키 페이지가 아니다)
static WIKI_REL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:^|[\s(])(wiki/[^\s:,'"]+\.md)(?::(\d+))?"#).expect("valid defect pattern")
});

pub fn defect_rel(defect: &str) -> Option<String> {
    WIKI_REL
        .captures(defect)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or_default()
}

/// 보관함별 검토 항목 — 읽고 고치고 쓰는 일은 한 번에 하나
#[derive(Debug)]
pub struct ReviewItemStore {
    dir: PathBuf,
    lock: Mutex<()>,
}

impl ReviewItemStore {
    /// `user_data` = 앱 데이터 폴더(설정 파일이 있는 곳)
    pub fn new(user_data: &Path) -> Self {
        Self {
            dir: user_data.join("review-items"),
            lock: Mutex::new(()),
        }
    }

    fn file_of(&self, vault: &Path) -> PathBuf {
        self.dir.join(format!("{}.json", vault_key(vault)))
    }

    /// 파일 없음·깨짐 — 빈 목록으로 시작한다. 모양이 어긋난 항목은 버린다
    fn load(&self, vault: &Path) -> Vec<ReviewItem> {
        let Ok(text) = fs::read_to_string(self.file_of(vault)) else {
            return Vec::new();
        };
        let Ok(serde_json::Value::Array(items)) = serde_json::from_str(&text) else {
            return Vec::new();
        };
        items
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect()
    }

    fn save(&self, vault: &Path, items: &[ReviewItem]) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let file = self.file_of(vault);
        let tmp = file.with_extension(format!("json.{}.tmp", std::process::id()));
        let text = serde_json::to_string_pretty(items).map_err(io::Error::other)?;
        fs::write(&tmp, text)?;
        fs::rename(&tmp, &file)
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 정리는 덤이다 — 페이지 목록을 못 읽거나 저장이 실패해도 목록은 저장된 그대로 보인다.
    /// 페이지 목록은 위키 전체를 훑으므로 정리할 항목이 있을 때만 읽는다
    fn load_swept(
        &self,
        vault: &Path,
        pages: impl FnOnce() -> io::Result<Vec<SweepPage>>,
    ) -> Vec<ReviewItem> {
        let items = self.load(vault);
        if !items.iter().any(is_missing_page_item) {
            return items;
        }
        let swept = match pages() {
            Ok(pages) => swept_review_item_ids(&items, &pages),
            Err(err) => {
                eprintln!("[doki] review item cleanup failed (page list): {err}");
                return items;
            }
        };
        if swept.is_empty() {
            return items;
        }
        let kept: Vec<ReviewItem> = items
            .into_iter()
            .filter(|i| !swept.contains(&i.id))
            .collect();
        if let Err(err) = self.save(vault, &kept) {
            eprintln!("[doki] review item cleanup failed (save): {err}");
        }
        kept
    }

    /// 무시하지 않은 항목, 들어온 순. `pages` = 지금 있는 위키 페이지(정리할 때만 부른다)
    pub fn list(
        &self,
        vault: &Path,
        pages: impl FnOnce() -> io::Result<Vec<SweepPage>>,
    ) -> Vec<ReviewItem> {
        let _guard = self.guard();
        self.load_swept(vault, pages)
            .into_iter()
            .filter(|i| !i.dismissed)
            .collect()
    }

    /// 무시한 항목 — 화면에서 되돌릴 수 있게 보여 준다
    pub fn list_dismissed(
        &self,
        vault: &Path,
        pages: impl FnOnce() -> io::Result<Vec<SweepPage>>,
    ) -> Vec<ReviewItem> {
        let _guard = self.guard();
        self.load_swept(vault, pages)
            .into_iter()
            .filter(|i| i.dismissed)
            .collect()
    }

    /// 같은 id 는 다시 넣지 않는다 — 무시한 발견이 다시 들어와도 무시 상태가 남는다
    pub fn add(&self, vault: &Path, incoming: Vec<NewItem>) -> io::Result<()> {
        let _guard = self.guard();
        let mut items = self.load(vault);
        let mut known: HashSet<String> = items.iter().map(|i| i.id.clone()).collect();
        let mut changed = false;
        for entry in incoming {
            let id = item_id(
                entry.source,
                &entry.kind,
                entry.rel.as_deref(),
                &entry.title,
            );
            if !known.insert(id.clone()) {
                continue;
            }
            items.push(ReviewItem {
                id,
                source: entry.source,
                kind: entry.kind,
                title: entry.title,
                detail: entry.detail,
                rel: entry.rel,
                created_at: now_ms(),
                dismissed: false,
            });
            changed = true;
        }
        if changed {
            self.save(vault, &items)?;
        }
        Ok(())
    }

    pub fn add_verify_defects(&self, vault: &Path, defects: &[String]) -> io::Result<()> {
        self.add(
            vault,
            defects
                .iter()
                .map(|defect| NewItem {
                    source: ReviewItemSource::Verify,
                    kind: "defect".into(),
                    title: defect.clone(),
                    detail: String::new(),
                    rel: defect_rel(defect),
                })
                .collect(),
        )
    }

    /// 병합이 검증을 통과했다 — 지난 확정 시도의 검증 결함은 더 이상 사실이 아니다
    pub fn clear_verify_defects(&self, vault: &Path) -> io::Result<()> {
        let _guard = self.guard();
        let items = self.load(vault);
        let before = items.len();
        let kept: Vec<ReviewItem> = items
            .into_iter()
            .filter(|i| i.source != ReviewItemSource::Verify)
            .collect();
        if kept.len() != before {
            self.save(vault, &kept)?;
        }
        Ok(())
    }

    fn set_dismissed(&self, vault: &Path, id: &str, dismissed: bool) -> io::Result<bool> {
        let _guard = self.guard();
        let mut items = self.load(vault);
        let Some(target) = items.iter_mut().find(|i| i.id == id) else {
            return Ok(false);
        };
        if target.dismissed == dismissed {
            return Ok(false);
        }
        target.dismissed = dismissed;
        self.save(vault, &items)?;
        Ok(true)
    }

    /// 무시 — 보관함별로 저장돼 다시 켜도, 같은 발견이 다시 들어와도 유지된다
    pub fn dismiss(&self, vault: &Path, id: &str) -> io::Result<bool> {
        self.set_dismissed(vault, id, true)
    }

    /// 무시를 취소한다 — 다시 목록에 나타난다
    pub fn restore(&self, vault: &Path, id: &str) -> io::Result<bool> {
        self.set_dismissed(vault, id, false)
    }

    /// 확정이 검증에서 막혔으면 결함을 검토 항목으로 남기고, 병합됐으면 지난 결함을 지운다.
    /// 기록은 부수 일이다 — 실패해도 사용자가 기다린 확정 결과는 그대로 돌려준다
    pub fn record_finalize(&self, vault: &Path, outcome: &FinalizeOutcome) {
        let written = match outcome {
            FinalizeOutcome::VerifyFailed { defects } => self.add_verify_defects(vault, defects),
            FinalizeOutcome::Merged { .. } => self.clear_verify_defects(vault),
            FinalizeOutcome::Failed { .. } => Ok(()),
        };
        if let Err(err) = written {
            eprintln!("[doki] review item record failed (verify): {err}");
        }
    }
}
