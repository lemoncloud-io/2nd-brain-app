//! 사용자가 "실행"을 누른 도구의 지문 — 앱 데이터 폴더의 `launch-trust.json` 에 둔다. 보관함 안에 두지 않는 이유:
//! 팀원이 git 으로 승인 기록까지 밀어 넣으면 확인 없이 돈다. 지문이 바뀌면(명령·실행 파일 내용) 다시 묻는다.
//! ui-hangul-ignore: 개발자 주석

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub const TRUST_FILE: &str = "launch-trust.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    vaults: BTreeMap<String, BTreeMap<String, String>>,
}

/// 보관함 경로 → 도구 id → 지문. 읽고 쓰기는 한 프로세스 안에서 잠근다
#[derive(Debug)]
pub struct TrustStore {
    path: PathBuf,
    lock: Mutex<()>,
}

fn vault_key(vault: &Path) -> String {
    dunce::canonicalize(vault)
        .unwrap_or_else(|_| vault.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

impl TrustStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(TRUST_FILE),
            lock: Mutex::new(()),
        }
    }

    // 못 읽으면(없음·깨짐) 빈 기록 — 다시 묻게 될 뿐 실행되지는 않는다
    fn read(&self) -> Saved {
        std::fs::read(&self.path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn is_trusted(&self, vault: &Path, id: &str, fingerprint: &str) -> bool {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.read()
            .vaults
            .get(&vault_key(vault))
            .and_then(|ids| ids.get(id))
            .is_some_and(|saved| saved == fingerprint)
    }

    pub fn trust(&self, vault: &Path, id: &str, fingerprint: &str) -> io::Result<()> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut saved = self.read();
        // 못 읽는 기록 파일은 덮기 전에 옆에 둔다 — 다른 보관함의 확인 기록을 말없이 잃지 않게
        if let Ok(bytes) = std::fs::read(&self.path)
            && serde_json::from_slice::<Saved>(&bytes).is_err()
        {
            std::fs::write(self.path.with_extension("json.bak"), &bytes)?;
        }
        saved
            .vaults
            .entry(vault_key(vault))
            .or_default()
            .insert(id.to_string(), fingerprint.to_string());
        let bytes = serde_json::to_vec_pretty(&saved).map_err(io::Error::other)?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.doki-tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &self.path)
    }
}
