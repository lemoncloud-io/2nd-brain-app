//! 위키 — 문서 파싱(속성·제목·링크)·링크 해석·태그·BM25 검색(한글 부분 일치)·보관함 문서 목록
//! (Electron 판 `src/shared/wiki/{parse,search,tags}.ts`·`wiki-service.ts`). 순수 함수는 TS 와 같은 답을 낸다
//! (`tests/search_parity.rs` 가 TS 가 쓴 결과와 대조한다). ui-hangul-ignore: 개발자 주석

mod collate;
mod docs;
mod parse;
mod search;
mod tags;

pub use collate::Collator;
pub use docs::{
    DOC_ROOTS, PageCache, VaultDoc, WikiListEntry, is_vault_doc, list_docs, list_wiki,
    vault_doc_paths,
};
pub use parse::{
    FrontmatterError, LinkResolver, PageRef, WikiLink, WikiPage, frontmatter_length,
    parse_wiki_page,
};
pub use search::{
    DEFAULT_LIMIT, SearchHit, SearchablePage, search_pages, search_vault, tokenize_query,
};
pub use tags::{TagEntry, has_tag, inline_tags, page_tags, split_tag_query, tag_index};
