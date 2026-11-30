//! 채팅에 붙이는 문서 — `@` 로 고른 문서의 본문을 읽어 프롬프트에 싣는다(Electron 판 `chat/attach.ts`).
//! 경로는 렌더러에서 오므로 보관함 안 파일인지 다시 확인하고 글 파일만 읽는다. 예산은 UTF-16 글자 수(옛 판 `.length`).
//! ui-hangul-ignore: 개발자 주석

use std::path::Path;

use doki_vault::resolve_in_vault;

use crate::prompts::Attached;
use crate::{utf16_len, utf16_prefix};

const TEXT_EXT: [&str; 9] = [
    "md", "markdown", "txt", "base", "canvas", "json", "csv", "yaml", "yml",
];
/// 한 질문에 붙일 수 있는 `@` 문서 수
pub const MAX_MENTIONS: usize = 8;
pub const PER_DOC: usize = 24_000;
pub const TOTAL: usize = 60_000;
/// 이보다 큰 파일은 열지 않는다
const MAX_BYTES: u64 = 2_000_000;

fn text_file(rel: &str) -> bool {
    Path::new(rel)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| TEXT_EXT.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn read_attached(
    vault: &Path,
    mentions: &[String],
    per_doc: usize,
    total: usize,
) -> Vec<Attached> {
    let mut wanted: Vec<&str> = Vec::new();
    for rel in mentions.iter().take(MAX_MENTIONS) {
        if wanted.contains(&rel.as_str()) || !text_file(rel) {
            continue;
        }
        wanted.push(rel);
    }
    let mut out = Vec::new();
    let mut left = total;
    for rel in wanted {
        if left == 0 {
            break;
        }
        let Some(full) = resolve_in_vault(vault, rel) else {
            continue;
        };
        let Ok(meta) = std::fs::metadata(&full) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_BYTES {
            continue;
        }
        // 지워졌거나 읽을 수 없는 파일 — 붙이지 않고 질문은 그대로 보낸다
        let Ok(text) = std::fs::read_to_string(&full) else {
            continue;
        };
        let cap = per_doc.min(left);
        let len = utf16_len(&text);
        let truncated = len > cap;
        let kept = if truncated {
            utf16_prefix(&text, cap).to_string()
        } else {
            text
        };
        left -= len.min(cap);
        out.push(Attached {
            rel: rel.to_string(),
            text: kept,
            truncated,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mentions_are_read_inside_the_vault_within_budget() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = tmp.path();
        std::fs::create_dir_all(vault.join("wiki")).unwrap();
        std::fs::write(vault.join("wiki/a.md"), "가".repeat(30)).unwrap();
        std::fs::write(vault.join("wiki/b.md"), "bbbb").unwrap();
        std::fs::write(vault.join("wiki/c.png"), "x").unwrap();
        let picked: Vec<String> = [
            "wiki/a.md",
            "wiki/a.md",
            "../outside.md",
            "wiki/c.png",
            "wiki/b.md",
            "wiki/gone.md",
        ]
        .iter()
        .map(|s| (*s).to_string())
        .collect();
        let read = read_attached(vault, &picked, 20, 22);
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].rel, "wiki/a.md");
        assert!(read[0].truncated);
        assert_eq!(read[0].text.chars().count(), 20);
        // 남은 예산 2자 — 뒤 문서는 앞 두 글자만
        assert_eq!(read[1].text, "bb");
        assert!(read[1].truncated);
    }
}
