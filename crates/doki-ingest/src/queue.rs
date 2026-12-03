//! 위키화 큐 기록 — `<userData>/ingest-queue/<보관함 키>.json`, 마지막 실행의 항목별 상태(Electron 판 `ingest-queue-store.ts`).
//! 진행 중 죽으면 pending/processing 이 남고 다음 시작이 덮어쓴다. 쓰기는 임시 파일 → 이름 바꾸기. ui-hangul-ignore: 개발자 주석

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum QueueStatus {
    Pending,
    Processing,
    Done,
    Skipped,
    Empty,
    Failed,
    Canceled,
}

impl QueueStatus {
    /// 끝난 항목 — 예외 경로의 failed/canceled 일괄 표시가 덮지 않는다
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Skipped | Self::Empty)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QueuedIngestItem {
    pub clipping_name: String,
    pub raw_name: String,
    pub sha: String,
    pub status: QueueStatus,
    pub attempts: u32,
    /// epoch ms
    pub updated_at: f64,
}

/// 보관함 키 — 실제 경로의 sha256 앞 16자(사라진 보관함은 원래 경로로)
pub fn vault_key(vault: &Path) -> String {
    let real = fs::canonicalize(vault).unwrap_or_else(|_| vault.to_path_buf());
    let digest = Sha256::digest(real.to_string_lossy().as_bytes());
    digest
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()[..16]
        .to_string()
}

#[derive(Debug, Clone)]
pub struct QueueStore {
    dir: PathBuf,
}

impl QueueStore {
    /// `user_data` = 앱 데이터 폴더(설정 파일이 있는 곳)
    pub fn new(user_data: &Path) -> Self {
        Self {
            dir: user_data.join("ingest-queue"),
        }
    }

    fn file_of(&self, vault: &Path) -> PathBuf {
        self.dir.join(format!("{}.json", vault_key(vault)))
    }

    /// 없거나 깨졌으면 빈 목록 — 모양이 어긋난 항목은 버린다
    pub fn read(&self, vault: &Path) -> Vec<QueuedIngestItem> {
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

    pub fn write(&self, vault: &Path, items: &[QueuedIngestItem]) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let file = self.file_of(vault);
        let tmp = file.with_extension(format!("json.{}.tmp", std::process::id()));
        let text = serde_json::to_string_pretty(items).map_err(io::Error::other)?;
        fs::write(&tmp, text)?;
        fs::rename(&tmp, &file)
    }

    pub fn clear(&self, vault: &Path) -> io::Result<()> {
        match fs::remove_file(self.file_of(vault)) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        }
    }
}
