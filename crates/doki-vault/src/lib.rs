//! 보관함(볼트) — 만들기·보관함으로 쓰기·열기·파일 트리·문서 읽기/저장(`edit:` 커밋)·기록·감시·`vault://` 서빙(Electron 판 `src/main/vault/*`·`wiki-service`).
//! 경로는 모두 [`resolve_in_vault`] 를 거친다 — 볼트 밖·`.git`·`.locks` 는 거절. ui-hangul-ignore: 개발자 주석

mod create;
mod doc;
mod doc_extras;
mod file_types;
mod history;
mod hub;
mod journey;
mod open;
mod path;
mod protocol;
mod tree;
mod tree_edit;
mod watch;

pub use create::{
    AdoptPreview, Adopted, NEW_VAULT_NAME, SetupFailure, TemplateTopic, VAULT_TEMPLATES,
    VaultTemplate, adopt_preview, adopt_vault, adoptable_notes, apply_vault_template,
    claim_unique_path, create_vault, find_vault_template, new_vault_dir, template_skeleton_problem,
    write_purpose,
};
pub use doc::{
    DocKind, DocText, EditLock, INGEST_LOCK, WriteError, WriteOk, WriteRefusal, commit_blocked,
    commit_tree_change, default_branch_of, is_work_branch, read_doc, sha256_hex, write_doc,
};
pub use doc_extras::{
    ATTACHMENT_MAX_BYTES, ATTACHMENTS_DIR, DocExtraError, TEMPLATES_DIR, TemplateEntry,
    list_templates, save_attachment,
};
pub use file_types::{FileKind, ext_of, file_kind, is_streamed, is_text_file, mime_of};
pub use history::{
    DOC_HISTORY_LIMIT, DocHistory, DocVersion, DocVersionKind, doc_at, doc_history, is_history_file,
};
pub use hub::{OUTPUTS_HUB, link_from_hub};
pub use journey::{Journey, VaultFileChange, parse_porcelain, read_journey, vault_changes};
pub use open::{
    DEFAULT_PURPOSE, PURPOSE_REL, REQUIRED_ENTRIES, VaultKind, ensure_purpose, open_vault,
    vault_kind_of,
};
pub use path::{is_vault_file, openable_in_vault, realpath_or_nearest, resolve_in_vault};
pub use protocol::{HTML_PAGE_CSP, MAX_BYTES, STREAM_CHUNK, SVG_CSP, Served, serve, serve_first};
pub use tree::{TreeEntry, TreeEntryKind, vault_tree};
pub use tree_edit::{
    TreeEditError, create_folder, create_note, movable_entry, move_entry, rename_entry,
};
pub use watch::{VaultChange, VaultChangeKind, VaultWatcher, WatchOpts, watch_vault};
