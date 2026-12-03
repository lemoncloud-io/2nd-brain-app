//! 볼트 계약(필수 항목)과 열기 판정(Electron 판 `vault-service.ts` `openVault`·`vaultKindOf`·`purpose.ts`).
//! ui-hangul-ignore: 개발자 주석 · 새 보관함에 쓰는 씨앗 본문(볼트 데이터)

use std::fs;
use std::io;
use std::path::Path;

use serde::Serialize;
use specta::Type;

/// vault_verify.py EXPECTED_DIRS 와 같다
pub const REQUIRED_ENTRIES: &[&str] = &[
    "VAULT_RULES.md",
    "wiki",
    "wiki/INDEX.md",
    "raw",
    "Clippings",
    "templates",
];

/// full = 뼈대 보관함, generic = Obsidian 같은 아무 폴더(읽기 중심 — 앱이 사용자 파일을 쓰지 않는다)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum VaultKind {
    Full,
    Generic,
}

pub const PURPOSE_REL: &str = "purpose.md";

pub const DEFAULT_PURPOSE: &str = "# 이 자료 보관함의 방향

## 목표

- (이 보관함으로 무엇을 이루고 싶은지 한 줄로 적어 주세요)

## 핵심 질문

- (위키가 답해야 할 질문을 적어 주세요)

## 범위

- (무엇을 모으고, 무엇을 모으지 않는지 적어 주세요)
";

/// 없으면 기본값으로 만든다. 만들었으면 true
pub fn ensure_purpose(vault: &Path) -> io::Result<bool> {
    let file = vault.join(PURPOSE_REL);
    if file.exists() {
        return Ok(false);
    }
    fs::write(file, DEFAULT_PURPOSE)?;
    Ok(true)
}

fn missing_entries(dir: &Path) -> Vec<String> {
    REQUIRED_ENTRIES
        .iter()
        .filter(|entry| !dir.join(entry).exists())
        .map(|entry| (*entry).to_string())
        .collect()
}

/// 순수 판정 — 파일을 쓰지 않는다. 폴더가 아니면 None
pub fn vault_kind_of(dir: &Path) -> Option<VaultKind> {
    if !dir.is_dir() {
        return None;
    }
    let missing = missing_entries(dir);
    Some(if missing.is_empty() || missing == ["Clippings"] {
        VaultKind::Full
    } else {
        VaultKind::Generic
    })
}

/// 열기 — 존재하는 폴더면 연다(뼈대가 빠졌으면 generic). 폴더가 아니면 누락 목록으로 거절.
/// Clippings 만 빠진 full 보관함은 만들어 연다(git 은 빈 폴더를 저장하지 않는다). full 에서만 purpose.md 를 채운다
pub fn open_vault(dir: &Path) -> Result<VaultKind, Vec<String>> {
    if !dir.is_dir() {
        return Err(REQUIRED_ENTRIES.iter().map(|e| (*e).to_string()).collect());
    }
    let missing = missing_entries(dir);
    if missing == ["Clippings"] {
        if let Err(err) = fs::create_dir(dir.join("Clippings")) {
            eprintln!(
                "[doki-vault] could not create Clippings in {}: {err}",
                dir.display()
            );
        }
        return Ok(VaultKind::Full);
    }
    if !missing.is_empty() {
        return Ok(VaultKind::Generic);
    }
    // 구 full 볼트에는 purpose.md 가 없다 — 못 만들어도 연다(위키화는 빈 방향으로 돈다)
    if let Err(err) = ensure_purpose(dir) {
        eprintln!(
            "[doki-vault] could not create purpose.md in {}: {err}",
            dir.display()
        );
    }
    Ok(VaultKind::Full)
}
