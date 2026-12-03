//! 첫 실행 체크리스트의 보관함 쪽 진행(`journey`)과 트리 배지(`vault_changes`) — 저장하지 않고 보관함 기록에서 매번 읽는다
//! (Electron 판 `vault/journey.ts`·`vault/git-status.ts`). 앱을 다시 깔아도 같은 답이 나온다.
//! 밖으로 나가는 것은 `changed`·`new` 두 뜻뿐이다. ui-hangul-ignore: 개발자 주석

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use doki_git::{Git, SpawnOpts};
use serde::Serialize;
use specta::Type;

use crate::doc::default_branch_of;

/// 승인 확정이 남기는 병합 커밋의 제목 머리(`review-service finalize`) — 되돌리면 기본 줄기에서 사라진다
const MERGE_SUBJECT: &str = "^merge: app/ingest-";

/// Clippings 에 쌓인 자료 수 · 위키화한 적 있음 · 승인해 병합한 적 있음
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub struct Journey {
    pub clippings: u32,
    pub ingested: bool,
    pub merged: bool,
}

fn non_empty<E>(out: Result<String, E>) -> bool {
    out.is_ok_and(|text| !text.trim().is_empty())
}

/// 물음에 답을 못 하면(기록이 없다·git 실패) 아니라고 본다 — 체크리스트는 보조 표기다
pub fn read_journey(git: &Git, vault: &Path) -> Journey {
    let clippings = fs::read_dir(vault.join("Clippings")).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
            .count() as u32
    });
    let default_branch = default_branch_of(git, vault).ok().flatten();
    let merged = default_branch.is_some_and(|branch| {
        let grep = format!("--grep={MERGE_SUBJECT}");
        non_empty(git.run(vault, &["log", branch, &grep, "--format=%H", "-n", "1"]))
    });
    let ingested = merged
        || non_empty(git.run(
            vault,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "refs/heads/app/ingest-*",
            ],
        ));
    Journey {
        clippings,
        ingested,
        merged,
    }
}

/// 지운 파일은 없다 — 트리에 행이 없어 배지를 달 자리가 없다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum VaultFileChange {
    Changed,
    New,
}

/// porcelain 두 글자를 뜻 하나로. 앞뒤(색인·작업본)를 합쳐 본다 — 색인에 넣고 또 고친 파일은 사용자에게는 그냥 바뀐 파일이다.
/// 지운 파일(`D`)은 담지 않는다 — 행이 없어 그 폴더에만 이유를 알 수 없는 점이 영영 남는다
fn meaning_of(code: &str) -> Option<VaultFileChange> {
    if code == "??" {
        return Some(VaultFileChange::New);
    }
    let marks: String = code.chars().filter(|c| *c != ' ').collect();
    // 충돌 표시(`U`)가 먼저다 — `DU`(우리가 지웠고 상대 것이 작업본에 있다)는 행이 있는 파일이다
    if marks.contains('U') {
        return Some(VaultFileChange::Changed);
    }
    if marks.contains('D') {
        return None;
    }
    if marks.contains('A') {
        return Some(VaultFileChange::New);
    }
    marks
        .contains(['M', 'T'])
        .then_some(VaultFileChange::Changed)
}

/// `-z` 로 읽는다 — 공백·한글·따옴표가 든 경로를 따옴표로 감싸지 않는다.
/// 기록은 `XY <경로>\0` 하나씩이다(`--no-renames` 라 옛 경로가 뒤따르는 기록이 없다)
pub fn parse_porcelain(out: &str) -> BTreeMap<String, VaultFileChange> {
    let mut map = BTreeMap::new();
    for field in out.split('\0') {
        let (Some(code), Some(rel)) = (field.get(..2), field.get(3..)) else {
            continue;
        };
        if let Some(meaning) = meaning_of(code)
            && !rel.is_empty()
        {
            map.insert(rel.to_string(), meaning);
        }
    }
    map
}

/// `-uall`: 미추적 폴더를 `?? 새 폴더/` 한 줄로 접지 않는다 — 접으면 갓 만든 폴더 안의 파일에 배지가 안 붙는다.
/// `--no-renames`: 이름 바뀜을 지움+새 파일로 풀어 파서가 기록 하나만 보면 된다
const STATUS_ARGS: [&str; 5] = ["status", "--porcelain=v1", "-z", "-uall", "--no-renames"];

/// 시간 제한이 없으면 끝나지 않는 git 이 보관함의 저장·받기를 뒤에 영영 세운다
const STATUS_TIMEOUT: Duration = Duration::from_secs(10);
const STATUS_CAP: usize = 32 * 1024 * 1024;

/// 보관함에서 달라진 파일 목록. 기록이 없는 폴더(USB 로 옮겨 온 보관함)거나 git 이 실패하면 빈 맵이다:
/// 배지는 보조 표기라 조용히 사라지는 쪽이 맞다
pub fn vault_changes(git: &Git, vault: &Path) -> BTreeMap<String, VaultFileChange> {
    let opts = SpawnOpts {
        timeout: STATUS_TIMEOUT,
        cap: STATUS_CAP,
        ..SpawnOpts::default()
    };
    match git.spawn(vault, &STATUS_ARGS, &opts) {
        // 잘린 출력으로 읽으면 반쪽 목록이 된다 — 없는 것으로
        Ok(out) if !out.truncated => parse_porcelain(&out.stdout),
        Ok(_) => BTreeMap::new(),
        Err(failure) => {
            eprintln!(
                "[doki-vault] could not read the changed file list in {}: {failure:?}",
                vault.display()
            );
            BTreeMap::new()
        }
    }
}
