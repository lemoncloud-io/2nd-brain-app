//! 위키 — 문서 파싱(속성·제목·링크)·링크 해석·태그·BM25 검색(한글 부분 일치)·보관함 문서 목록
//! (Electron 판 `src/shared/wiki/{parse,search,tags}.ts`·`wiki-service.ts`). 순수 함수는 TS 와 같은 답을 낸다
//! (`tests/search_parity.rs` 가 TS 가 쓴 결과와 대조한다). ui-hangul-ignore: 개발자 주석

mod base;
mod checkbox;
mod collate;
mod docs;
mod graph;
mod lint;
mod mentions;
mod par;
mod parse;
mod search;
mod tags;

pub use base::{BASE_NOTE_LIMIT, BaseNoteInput, BaseSource, BaseTruncated, base_source};
pub use checkbox::{CHECKBOX_BATCH, CheckboxCount, checkbox_counts, count_checkboxes};
pub use collate::Collator;
pub use docs::{
    DOC_ROOTS, DocTitle, GraphPageInput, LinkedPage, PageCache, VaultDoc, WikiListEntry,
    graph_paths, is_vault_doc, list_doc_titles, list_docs, list_graph_pages, list_wiki,
    mark_vault_file_links, read_page, search_docs, vault_doc_paths, vault_mentions, wiki_pages,
};
pub use graph::{GraphEdge, GraphNode, WikiGraph, build_graph};
pub use lint::{LINT_EXEMPT, LintFinding, lint_structure};
pub use mentions::{Mention, MentionDoc, link_mention, mention_terms, unlinked_mentions};
pub use parse::{
    FrontmatterError, LinkResolver, PageRef, WIKILINK_RE, WikiLink, WikiPage, frontmatter_length,
    load_yaml, parse_wiki_page,
};
pub use search::{
    DEFAULT_LIMIT, SearchHit, SearchablePage, search_pages, search_vault, tokenize_query,
};
pub use tags::{TagEntry, has_tag, inline_tags, page_tags, split_tag_query, tag_index};
