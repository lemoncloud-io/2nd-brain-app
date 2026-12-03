//! manifest.json 읽기 — 틀린 곳 하나를 까닭으로 돌려준다. ui-hangul-ignore: 개발자 주석

use std::fs;
use std::path::Path;

use serde::Serialize;
use serde_json::Value;

/// 보관함 안 미니앱 자리 — 점 폴더라 문서 목록·위키 검사에 섞이지 않고, git 에는 실려 팀이 같이 쓴다
pub const APPS_DIR: &str = ".doki/apps";
pub const MANIFEST: &str = "manifest.json";
pub const DIST: &str = "dist";
pub const MANIFEST_MAX: u64 = 64 * 1024;
pub const TITLE_MAX: usize = 100;
/// v1 이 아는 권한 — 아직 없다. 모르는 권한을 적은 앱은 열지 않는다(나중 판이 줄 권한을 지금 판이 몰래 빼고 열지 않게)
pub const PERMISSIONS: &[&str] = &[];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub id: String,
    pub title: String,
    /// dist 안 상대경로 — 기본 index.html
    pub entry: String,
    pub permissions: Vec<String>,
}

/// manifest 가 틀린 까닭 — 문장은 렌더러 사전(miniApp.problem.*)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ManifestProblem {
    /// 폴더나 manifest.json 이 없다
    Missing,
    TooLarge,
    NotJson {
        detail: String,
    },
    /// manifestVersion 이 1 이 아니다
    Version,
    /// 폴더 이름이 id 규칙(소문자·숫자·-, 40자)에 맞지 않는다
    BadId,
    /// manifest 의 id 가 폴더 이름과 다르다
    IdMismatch {
        id: String,
    },
    BadTitle,
    /// entry 가 dist 밖·절대경로·html 이 아님
    BadEntry,
    EntryMissing,
    NoDist,
    UnsupportedPermission {
        name: String,
    },
    /// 앱 폴더나 dist 가 심링크로 보관함 밖을 가리킨다
    NotInside,
}

/// 소문자·숫자·- 로 1~40자, 앞뒤는 -가 아니다 — 창 이름·주소 호스트가 된다
pub fn is_app_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    let (Some(first), Some(last)) = (bytes.first(), bytes.last()) else {
        return false;
    };
    let edge = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    bytes.len() <= 40
        && edge(first)
        && edge(last)
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// dist 안 상대경로인가 — 빈 조각·. ·..·\·:·NUL 이 없다
pub(crate) fn is_inner_path(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && rel.split('/').all(|seg| {
            !seg.is_empty() && seg != "." && seg != ".." && !seg.contains(['\\', ':', '\0'])
        })
}

fn read_json(dir: &Path) -> Result<Value, ManifestProblem> {
    let path = dir.join(MANIFEST);
    let meta = fs::metadata(&path).map_err(|_| ManifestProblem::Missing)?;
    if !meta.is_file() {
        return Err(ManifestProblem::Missing);
    }
    if meta.len() > MANIFEST_MAX {
        return Err(ManifestProblem::TooLarge);
    }
    let bytes = fs::read(&path).map_err(|_| ManifestProblem::Missing)?;
    serde_json::from_slice(&bytes).map_err(|err| ManifestProblem::NotJson {
        detail: err.to_string(),
    })
}

/// 앱 폴더(실제 경로)의 manifest — folder 는 폴더 이름(= 기대하는 id)
pub fn parse_manifest(dir: &Path, folder: &str) -> Result<Manifest, ManifestProblem> {
    if !is_app_id(folder) {
        return Err(ManifestProblem::BadId);
    }
    let json = read_json(dir)?;
    if !json.is_object() {
        return Err(ManifestProblem::NotJson {
            detail: "not an object".into(),
        });
    }
    if json["manifestVersion"] != 1 {
        return Err(ManifestProblem::Version);
    }
    let id = json["id"].as_str().unwrap_or_default();
    if id != folder {
        return Err(ManifestProblem::IdMismatch { id: id.into() });
    }
    let title = json["title"]
        .as_str()
        .map(str::trim)
        .filter(|t| {
            !t.is_empty() && t.chars().count() <= TITLE_MAX && !t.contains(char::is_control)
        })
        .ok_or(ManifestProblem::BadTitle)?
        .to_string();
    let entry = match &json["entry"] {
        Value::Null => "index.html".to_string(),
        Value::String(entry) => entry.clone(),
        _ => return Err(ManifestProblem::BadEntry),
    };
    let lower = entry.to_ascii_lowercase();
    if !is_inner_path(&entry) || !(lower.ends_with(".html") || lower.ends_with(".htm")) {
        return Err(ManifestProblem::BadEntry);
    }
    let permissions = match &json["permissions"] {
        Value::Null => Vec::new(),
        Value::Array(items) => items
            .iter()
            .map(|p| {
                p.as_str()
                    .map(String::from)
                    .ok_or(ManifestProblem::BadEntry)
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| ManifestProblem::UnsupportedPermission {
                name: "(not a string)".into(),
            })?,
        _ => {
            return Err(ManifestProblem::UnsupportedPermission {
                name: "(not a list)".into(),
            });
        }
    };
    if let Some(name) = permissions
        .iter()
        .find(|p| !PERMISSIONS.contains(&p.as_str()))
    {
        return Err(ManifestProblem::UnsupportedPermission { name: name.clone() });
    }
    let dist = dir.join(super::DIST);
    if !dist.is_dir() {
        return Err(ManifestProblem::NoDist);
    }
    if !dist.join(&entry).is_file() {
        return Err(ManifestProblem::EntryMissing);
    }
    Ok(Manifest {
        id: id.into(),
        title,
        entry,
        permissions,
    })
}
