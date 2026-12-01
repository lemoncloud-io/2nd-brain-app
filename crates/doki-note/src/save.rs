//! 채팅 글 저장 — 첫 실행 샘플 같은 바깥 글을 위키화 입력함(`Clippings/`)에 담고(`add_text`), 채팅 답을 질의 답 노트
//! (`outputs/`)로 남긴다(`add_answer`). Electron 판 `clip-service.ts` 의 addText·addAnswer 다. 입력함 글은 파일만 쓰고(위키화가
//! 커밋한다), 남긴 답은 `note:` 커밋으로 남긴다. 거절은 문장 대신 종류 — 화면 사전(`clipMain.*`·`mainErrors.*`)이 옛 판과 같은 문장으로 바꾼다.
//! ui-hangul-ignore: 개발자 주석·보관함에 남는 노트 본문

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use doki_clip::service::{claim_unique_path, slug_of, yaml_scalar};
use doki_git::Git;
use doki_vault::{INGEST_LOCK, OUTPUTS_HUB, default_branch_of, is_work_branch, resolve_in_vault};
use serde::Serialize;
use specta::Type;

use crate::run::commit_paths;

/// 저장이 안 된 이유
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum SaveFailure {
    /// 열린 보관함이 없다
    NoVault,
    /// 앱에 실린 git 을 못 찾았다
    GitMissing,
    /// 다른 보관함에서 나온 글
    OtherVault,
    /// 위키 초안 만들기가 진행 중이다
    IngestRunning,
    NoDefaultBranch,
    /// 기본 브랜치 밖 — 앱 작업 브랜치면 승인 대기, 아니면 팀이 확인 중인 작업 위다
    NotOnDefault {
        work_branch: bool,
    },
    /// 입력함 파일 이름을 쓸 수 없다
    BadTitle,
    /// `outputs/` 파일 이름을 쓸 수 없다
    BadQuestion,
    /// 파일 시스템·git 오류 — 원문은 "자세히" 에 접는다
    Failed {
        detail: String,
    },
}

fn failed(err: impl std::fmt::Display) -> SaveFailure {
    SaveFailure::Failed {
        detail: err.to_string(),
    }
}

/// 저장해도 되는 때인가 — 다른 보관함에서 나온 답·위키화 진행 중·작업 브랜치 위면 거절 사유
fn blocked(git: &Git, vault: &Path, origin: Option<&Path>) -> Result<(), SaveFailure> {
    // 출처가 없으면 보관함에서 나온 글이 아니다 — 불일치 검사를 건너뛴다
    if let Some(origin) = origin
        && fs::canonicalize(origin).ok() != fs::canonicalize(vault).ok()
    {
        return Err(SaveFailure::OtherVault);
    }
    if vault.join(INGEST_LOCK).exists() {
        return Err(SaveFailure::IngestRunning);
    }
    let default = default_branch_of(git, vault)
        .map_err(failed)?
        .ok_or(SaveFailure::NoDefaultBranch)?;
    let current = git
        .run(vault, &["branch", "--show-current"])
        .map_err(failed)?;
    let current = current.trim();
    if current != default {
        return Err(SaveFailure::NotOnDefault {
            work_branch: is_work_branch(current),
        });
    }
    Ok(())
}

/// JS `.slice(0, n)` 처럼 UTF-16 단위로 앞에서 자른다(대리쌍은 쪼개지 않는다)
fn utf16_prefix(text: &str, units: usize) -> &str {
    let mut used = 0;
    for (at, ch) in text.char_indices() {
        used += ch.len_utf16();
        if used > units {
            return &text[..at];
        }
    }
    text
}

fn day(at: jiff::Timestamp) -> String {
    at.strftime("%Y-%m-%d").to_string()
}

fn write_new(dir: &Path, name: &str, text: &str) -> Result<PathBuf, SaveFailure> {
    fs::create_dir_all(dir).map_err(failed)?;
    let dest = claim_unique_path(dir, name).map_err(failed)?;
    let mut file = fs::File::create(&dest).map_err(failed)?;
    file.write_all(text.as_bytes()).map_err(failed)?;
    Ok(dest)
}

/// 바깥에서 온 글 저장 — 위키화 입력함(`Clippings/`)으로 간다. 제목은 질문 앞 40자
pub fn add_text(
    git: &Git,
    vault: &Path,
    origin: Option<&Path>,
    question: &str,
    answer: &str,
    source: &str,
    at: jiff::Timestamp,
) -> Result<PathBuf, SaveFailure> {
    blocked(git, vault, origin)?;
    let title = utf16_prefix(question, 40);
    let name = format!("{}-{}.md", day(at), slug_of(title, "note"));
    if resolve_in_vault(vault, &format!("Clippings/{name}")).is_none() {
        return Err(SaveFailure::BadTitle);
    }
    // 제목·출처는 외부 입력이다 — 줄바꿈이나 `---` 로 frontmatter 를 끝내거나 키를 더하지 못하게 YAML 스칼라로 쓴다
    let text = format!(
        "---\ntitle: {}\nsource: {}\nclipped: {}\n---\n\n## 질문\n\n{question}\n\n## 답\n\n{answer}\n",
        yaml_scalar(title),
        yaml_scalar(source),
        at.strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
    );
    write_new(&vault.join("Clippings"), &name, &text)
}

/// 근거 표기 — 위키 문서는 따옴표 친 wikilink, 그 밖은 경로 문자열(VAULT_RULES § Note Contracts)
fn source_of(rel: &str) -> String {
    if rel.starts_with("wiki/") && rel.ends_with(".md") {
        let base = rel.rsplit('/').next().unwrap_or(rel);
        format!("[[{}]]", base.strip_suffix(".md").unwrap_or(base))
    } else {
        rel.to_string()
    }
}

/// 채팅 답 남기기 — 보관함 규칙(VAULT_RULES § Directory Contract): 질의 답은 `outputs/` 에 남긴다.
/// `Clippings/` 는 바깥 자료의 입력함이다 — 위키에서 나온 답을 거기 넣으면 위키가 자기 답을 출처로 다시 먹는다.
/// 모양은 `templates/query-output.md` 를 따른다
pub fn add_answer(
    git: &Git,
    vault: &Path,
    origin: Option<&Path>,
    question: &str,
    answer: &str,
    refs: &[String],
    at: jiff::Timestamp,
) -> Result<PathBuf, SaveFailure> {
    blocked(git, vault, origin)?;
    let question = question.trim();
    let first = utf16_prefix(question.lines().next().unwrap_or(""), 80);
    let title = if first.is_empty() {
        "채팅 답"
    } else {
        first
    };
    let day = day(at);
    let name = format!("{day}-{}.md", slug_of(utf16_prefix(title, 40), "answer"));
    if resolve_in_vault(vault, &format!("outputs/{name}")).is_none() {
        return Err(SaveFailure::BadQuestion);
    }
    let sources: Vec<String> = refs.iter().map(|rel| source_of(rel)).collect();
    let listed: Vec<String> = sources.iter().map(|s| yaml_scalar(s)).collect();
    let evidence = if sources.is_empty() {
        String::new()
    } else {
        let lines: Vec<String> = sources
            .iter()
            .map(|s| {
                if s.starts_with("[[") {
                    format!("- {s}")
                } else {
                    format!("- `{s}`")
                }
            })
            .collect();
        format!("## Evidence\n\n{}\n\n", lines.join("\n"))
    };
    let text = format!(
        "---\ntype: query-output\ncreated: \"{day}\"\nquestion: {}\nsources: [{}]\n---\n\n# {title}\n\n## Answer\n\n{}\n\n{evidence}",
        yaml_scalar(question),
        listed.join(", "),
        answer.trim()
    );
    let saved = write_new(&vault.join("outputs"), &name, &text)?;
    let Some(file) = saved.file_name().and_then(|n| n.to_str()) else {
        return Ok(saved);
    };
    let mut paths = vec![format!("outputs/{file}")];
    // 템플릿 보관함은 INDEX 에서 닿지 않는 문서를 고아로 본다 — outputs 허브에 한 줄. 못 달아도 답은 남았다
    if doki_vault::link_from_hub(vault, OUTPUTS_HUB, title, file).unwrap_or(false) {
        paths.push(OUTPUTS_HUB.to_string());
    }
    // 허브와 한 커밋 — 커밋 안 된 outputs 는 다음 위키화 커밋에 쓸려 들어가 거절 때 함께 빠진다. 커밋을 못 해도 답 파일은 남았다
    if let Err(err) = commit_paths(
        git,
        vault,
        &paths,
        &format!("note: {}", crate::pure::slug_of(&paths)),
    ) {
        eprintln!("[doki] answer commit failed: {err}");
    }
    Ok(saved)
}
