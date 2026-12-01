//! 채팅이 노트를 쓸 수 있는 곳(Electron 판 `vault-scope.ts` allowedForNote) — 개인 노트·산출물·지속 영역(areas/). 위키·원본·규칙 파일은
//! 사람과 위키화의 몫이다. ui-hangul-ignore: 개발자 주석

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use doki_git::{Git, GitError};
use doki_vault::{is_vault_file, realpath_or_nearest, resolve_in_vault};

static NOTE_PATTERNS: LazyLock<[regex::Regex; 4]> = LazyLock::new(|| {
    [
        r"^private/.+",
        r"^outputs/.+",
        // doki 템플릿의 지속 영역 — 일일 노트(daily/)·주간 보고(weekly/)·아이디어(ideas/)
        r"^areas/.+",
        r"^projects/[^/]+/outputs/.+",
    ]
    .map(|p| regex::Regex::new(p).expect("note pattern"))
});

pub fn in_note_scope(rel: &str) -> bool {
    is_vault_file(rel)
        && rel.to_lowercase().ends_with(".md")
        && NOTE_PATTERNS.iter().any(|p| p.is_match(rel))
}

fn rel_of(base: &Path, full: &Path) -> Option<String> {
    let inside = full.strip_prefix(base).ok()?;
    let parts: Vec<String> = inside
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}

/// 채팅 쓰기 범위 판정 — 입력 경로와 심링크를 푼 실제 경로가 둘 다 범위 안이어야 한다(`private/` 안 링크가
/// `wiki/` 를 가리키면 막는다). `ignored_only` 는 승인 대기 중: git 이 무시하는 경로만 허용해 노트 커밋이 승인 목록에
/// 섞이지 않게 한다. git 이 무시 여부를 답하지 못하면 범위 밖으로 본다(되돌리는 쪽)
pub fn allowed_for_note(git: &Git, vault: &Path, rel: &str, ignored_only: bool) -> bool {
    let Some(full) = resolve_in_vault(vault, rel) else {
        return false;
    };
    let Some(lexical) = rel_of(vault, &full) else {
        return false;
    };
    let Some(real) = realpath_or_nearest(&full) else {
        return false;
    };
    let Ok(root) = fs::canonicalize(vault) else {
        return false;
    };
    let Some(real_rel) = rel_of(&root, &real) else {
        return false;
    };
    if !in_note_scope(&lexical) || !in_note_scope(&real_rel) {
        return false;
    }
    !ignored_only || ignored_by_git(git, vault, &lexical).unwrap_or(false)
}

/// `git check-ignore` — exit 0 = 무시, 1 = 추적 대상
pub fn ignored_by_git(git: &Git, vault: &Path, rel: &str) -> Result<bool, GitError> {
    match git.run(vault, &["check-ignore", "-q", "--", rel]) {
        Ok(_) => Ok(true),
        Err(GitError::Failed { code: Some(1), .. }) => Ok(false),
        Err(err) => Err(err),
    }
}

/// 엔진이 알린 경로를 보관함 상대경로로 — 보관함 밖이면 None. 글자로만 접는다(파일 시스템을 보지 않는다)
pub fn vault_rel_of(vault: &Path, path: &str) -> Option<String> {
    let given = Path::new(path);
    let joined = if given.is_absolute() {
        given.to_path_buf()
    } else {
        vault.join(given)
    };
    let mut abs = PathBuf::new();
    for part in joined.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                abs.pop();
            }
            other => abs.push(other.as_os_str()),
        }
    }
    let real = fs::canonicalize(vault).unwrap_or_else(|_| vault.to_path_buf());
    [vault, real.as_path()]
        .into_iter()
        .find_map(|base| rel_of(base, &abs).filter(|r| !r.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_markdown_under_private_and_outputs_only() {
        assert!(in_note_scope("private/2026-09-17.md"));
        assert!(in_note_scope("outputs/plan.md"));
        assert!(in_note_scope("areas/weekly/2026-W48.md"));
        assert!(in_note_scope("projects/voucher/outputs/memo.MD"));
        assert!(!in_note_scope("private/notes.txt"));
        assert!(!in_note_scope("wiki/page.md"));
        assert!(!in_note_scope("projects/a/b/outputs/x.md"));
        assert!(!in_note_scope("private/"));
    }

    #[test]
    fn engine_paths_become_vault_relative() {
        let vault = Path::new("/nope/v");
        assert_eq!(
            vault_rel_of(vault, "/nope/v/private/a.md").as_deref(),
            Some("private/a.md")
        );
        assert_eq!(
            vault_rel_of(vault, "private/./b/../a.md").as_deref(),
            Some("private/a.md")
        );
        assert_eq!(vault_rel_of(vault, "/etc/passwd"), None);
        assert_eq!(vault_rel_of(vault, "../outside.md"), None);
    }
}
