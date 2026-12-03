//! 볼트 안 상대경로 해석 — 볼트 밖으로 나가는 모든 경로는 거절(Electron 판 `vault-path.ts`). ui-hangul-ignore: 개발자 주석

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::file_types::{FileKind, file_kind};

const DENIED_SEGMENTS: &[&str] = &[".git", ".locks"];

/// 대상의 realpath. 없으면 존재하는 가장 가까운 조상의 realpath + 남은 꼬리, 조상도 없으면 None
pub fn realpath_or_nearest(target: &Path) -> Option<PathBuf> {
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut current = target.to_path_buf();
    loop {
        if let Ok(real) = fs::canonicalize(&current) {
            let mut out = real;
            for part in tail.iter().rev() {
                out.push(part);
            }
            return Some(out);
        }
        let name = current.file_name()?.to_os_string();
        tail.push(name);
        if !current.pop() {
            return None;
        }
    }
}

/// `a/./b/../c` 를 글자 그대로 접는다 — 파일 시스템을 보지 않는다(Node `path.resolve` 와 같다)
fn lexical_join(root: &Path, rel: &str) -> PathBuf {
    let mut out = root.to_path_buf();
    let mut depth = 0usize;
    for part in rel.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if depth > 0 {
                    depth -= 1;
                    out.pop();
                } else {
                    // 루트 위로 — 결과는 볼트 밖이다
                    out.pop();
                }
            }
            name => {
                depth += 1;
                out.push(name);
            }
        }
    }
    out
}

/// 볼트 안 상대경로(`/` 구분)를 절대경로로. 볼트 밖·`.git`·`.locks`·심링크 탈출은 None.
/// 없는 파일은 존재하는 가장 가까운 조상의 realpath 로 본다(만들기 전 경로 검사). 돌려주는 것은 글자로 접은 경로다
pub fn resolve_in_vault(vault: &Path, rel: &str) -> Option<PathBuf> {
    if rel.is_empty() || rel.starts_with('/') {
        return None;
    }
    // Windows 구분자는 받지 않는다 — POSIX 에선 파일 이름으로 풀려 경로 검사를 우회한다
    if rel.contains('\\') {
        return None;
    }
    let as_path = Path::new(rel);
    if as_path.is_absolute()
        || as_path.has_root()
        || as_path
            .components()
            .any(|c| matches!(c, Component::Prefix(_)))
    {
        return None;
    }
    let candidate = lexical_join(vault, rel);
    let real = realpath_or_nearest(&candidate)?;
    let root_real = fs::canonicalize(vault).ok()?;
    let inside = real.strip_prefix(&root_real).ok()?;
    let denied = inside.components().any(|c| {
        c.as_os_str()
            .to_str()
            .is_some_and(|s| DENIED_SEGMENTS.contains(&s.to_lowercase().as_str()))
    });
    if denied {
        return None;
    }
    Some(candidate)
}

/// 기본 앱으로 열어도 되는 보관함 파일의 절대경로 — 종류는 링크가 아니라 실제 대상의 확장자로 본다.
/// `x.docx` 라는 심볼릭 링크가 보관함 안 실행 파일(`run.command`)을 가리키면 이름만 보고 열었다가 그것이 돈다
pub fn openable_in_vault(vault: &Path, rel: &str, kinds: &[FileKind]) -> Option<PathBuf> {
    if !kinds.contains(&file_kind(rel)) {
        return None;
    }
    let full = resolve_in_vault(vault, rel)?;
    let real = fs::canonicalize(&full).ok()?;
    kinds
        .contains(&file_kind(&real.to_string_lossy()))
        .then_some(full)
}

fn skip(segment: &str) -> bool {
    segment.starts_with('.') || segment == "node_modules"
}

/// 보관함 상대경로가 트리·리더가 다루는 파일인가 — 숨김·node_modules 밖이면 형식을 가리지 않는다
pub fn is_vault_file(rel: &str) -> bool {
    !rel.is_empty() && !rel.split('/').any(|s| s.is_empty() || skip(s))
}

/// 볼트 기준 `/` 상대경로
pub(crate) fn posix_rel(vault: &Path, full: &Path) -> Option<String> {
    let rel = full.strip_prefix(vault).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}
