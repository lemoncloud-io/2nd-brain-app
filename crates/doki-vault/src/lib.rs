//! 보관함(볼트) — 열기·파일 트리·문서 읽기/저장(`edit:` 커밋)·감시·`vault://` 서빙(Electron 판 `src/main/vault/*`·`wiki-service`).
//! 경로는 모두 [`resolve_in_vault`] 를 거친다 — 볼트 밖·`.git`·`.locks` 는 거절. ui-hangul-ignore: 개발자 주석

mod doc;
mod file_types;
mod open;
mod path;
mod protocol;
mod tree;
mod watch;

pub use doc::{
    DocKind, DocText, EditLock, INGEST_LOCK, WriteError, WriteOk, WriteRefusal, is_work_branch,
    read_doc, sha256_hex, write_doc,
};
pub use file_types::{FileKind, ext_of, file_kind, is_streamed, is_text_file, mime_of};
pub use open::{
    DEFAULT_PURPOSE, PURPOSE_REL, REQUIRED_ENTRIES, VaultKind, ensure_purpose, open_vault,
    vault_kind_of,
};
pub use path::{is_vault_file, realpath_or_nearest, resolve_in_vault};
pub use protocol::{HTML_PAGE_CSP, MAX_BYTES, STREAM_CHUNK, SVG_CSP, Served, serve, serve_first};
pub use tree::{TreeEntry, TreeEntryKind, vault_tree};
pub use watch::{VaultWatcher, WatchOpts, watch_vault};
