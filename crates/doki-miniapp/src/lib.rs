//! 보관함 미니앱 — 보관함 안 .doki/apps/<id>/ 의 manifest.json + dist/ 를 읽어 목록을 내고,
//! 미니앱 창에는 그 앱의 dist 안 파일만 내준다(형식 = docs/mini-app-format.md).
//! 빌드는 하지 않는다 — 이미 빌드된 dist 만 서빙한다(grilling Q14). 한 앱의 manifest 가 틀려도 그 앱만 고장으로 보인다.
//! ui-hangul-ignore: 개발자 주석

mod manifest;
mod serve;

pub use manifest::{
    APPS_DIR, DIST, MANIFEST, MANIFEST_MAX, Manifest, ManifestProblem, PERMISSIONS, TITLE_MAX,
    is_app_id, parse_manifest,
};
pub use serve::{CSP, FILE_MAX, Served, content_type_of, serve};

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// 목록에 싣는 앱 수 상한 — 폴더가 수천 개여도 화면이 멈추지 않게
pub const APPS_MAX: usize = 100;

/// 목록의 한 줄 — 열 수 있는 앱, 또는 고장 난 앱과 그 까닭
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MiniAppEntry {
    Ready {
        id: String,
        title: String,
        entry: String,
    },
    Broken {
        folder: String,
        problem: ManifestProblem,
    },
}

/// 보관함의 미니앱 폴더
pub fn apps_dir(vault: &Path) -> PathBuf {
    vault.join(APPS_DIR)
}

/// 앱 폴더가 보관함 안에 있는가 — 폴더째 심링크로 밖을 가리키면 아니다. 맞으면 실제 경로
fn inside(vault: &Path, dir: &Path) -> Option<PathBuf> {
    let root = fs::canonicalize(vault).ok()?;
    let real = fs::canonicalize(dir).ok()?;
    real.starts_with(&root).then_some(real)
}

/// 앱 하나를 읽는다 — 폴더 이름이 id 다. 맞으면 manifest 와 dist 의 실제 경로
pub fn find(vault: &Path, id: &str) -> Result<(Manifest, PathBuf), ManifestProblem> {
    if !is_app_id(id) {
        return Err(ManifestProblem::BadId);
    }
    let dir = apps_dir(vault).join(id);
    if !dir.is_dir() {
        return Err(ManifestProblem::Missing);
    }
    let real = inside(vault, &dir).ok_or(ManifestProblem::NotInside)?;
    let manifest = parse_manifest(&real, id)?;
    let dist = fs::canonicalize(real.join(DIST)).map_err(|_| ManifestProblem::NoDist)?;
    // dist 가 심링크로 앱 폴더 밖(다른 앱·문서·보관함 밖)을 가리키면 열지 않는다
    if !dist.starts_with(&real) {
        return Err(ManifestProblem::NotInside);
    }
    Ok((manifest, dist))
}

/// 보관함의 미니앱 전부 — id 순. 미니앱 폴더가 없으면 빈 목록
pub fn list(vault: &Path) -> Vec<MiniAppEntry> {
    let Ok(read) = fs::read_dir(apps_dir(vault)) else {
        return Vec::new();
    };
    let mut folders: Vec<String> = read
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| !name.starts_with('.'))
        .collect();
    folders.sort();
    folders.truncate(APPS_MAX);
    folders
        .into_iter()
        .map(|folder| match find(vault, &folder) {
            Ok((m, _)) => MiniAppEntry::Ready {
                id: m.id,
                title: m.title,
                entry: m.entry,
            },
            Err(problem) => MiniAppEntry::Broken { folder, problem },
        })
        .collect()
}
