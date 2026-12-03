//! 파일 트리 — Obsidian 파일 탐색기와 같은 전체 목록(폴더·파일 평면). 중첩은 화면이 만든다(Electron 판 `vaultTree`).
//! 숨김·node_modules·심링크는 넣지 않는다. ui-hangul-ignore: 개발자 주석

use std::fs;
use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum TreeEntryKind {
    Dir,
    File,
}

/// `ext` 는 점 포함 소문자(`.md`), 폴더는 빈 문자열. 폴더의 mtime·size 는 0
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TreeEntry {
    pub rel: String,
    pub kind: TreeEntryKind,
    pub ext: String,
    // f64 은 specta 가 `number | null`(NaN 자리)로 낸다 — 여기 값은 늘 유한한 수라 TS 에는 `number` 로 낸다
    #[specta(type = u32)]
    pub mtime_ms: f64,
    #[specta(type = u32)]
    pub size: f64,
}

fn skip(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules"
}

/// 맨 위를 못 읽으면 오류(빈 보관함이 아니다). 안쪽 폴더·파일은 걷는 사이 지워졌거나 못 읽으면 넘긴다
pub fn vault_tree(vault: &Path) -> io::Result<Vec<TreeEntry>> {
    let mut out = Vec::new();
    if !vault.exists() {
        return Ok(out);
    }
    walk(vault, "", &mut out)?;
    Ok(out)
}

fn walk(dir: &Path, prefix: &str, out: &mut Vec<TreeEntry>) -> io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) if prefix.is_empty() => return Err(err),
        Err(err) => {
            eprintln!("[doki-vault] could not read the vault folder {prefix}: {err}");
            return Ok(());
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if skip(&name) {
            continue;
        }
        // DirEntry::file_type 은 링크를 따라가지 않는다 — 심링크는 빠진다
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if kind.is_dir() {
            out.push(TreeEntry {
                rel: rel.clone(),
                kind: TreeEntryKind::Dir,
                ext: String::new(),
                mtime_ms: 0.0,
                size: 0.0,
            });
            walk(&entry.path(), &rel, out)?;
        } else if kind.is_file() {
            match entry.metadata() {
                Ok(meta) => {
                    let mtime_ms = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map_or(0.0, |d| d.as_secs_f64() * 1000.0);
                    out.push(TreeEntry {
                        ext: crate::ext_of(&name),
                        rel,
                        kind: TreeEntryKind::File,
                        mtime_ms,
                        // 파일 크기는 2^53 을 넘지 않는다 — JS number 로 그대로 간다
                        size: meta.len() as f64,
                    });
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => eprintln!("[doki-vault] could not read the vault file {rel}: {err}"),
            }
        }
    }
    Ok(())
}
