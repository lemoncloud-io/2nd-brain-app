//! AI 점검과 같은 내용 합치기 — Electron 판 `main/lint/ai-lint.ts`·`shared/wiki/merge-pages.ts`·`main/wiki/merge-service.ts`.
//! 점검은 보관함을 읽기만 한다. 합치기는 제안을 받는 것이 승인이다: 받으면 `edit: merge …` 커밋 하나,
//! 바로 되돌리면 `undo: merge …` 커밋 하나. 엔진을 띄우는 일은 앱(src-tauri)이 한다. ui-hangul-ignore: 개발자 주석

pub mod ai;
pub mod apply;
pub mod merge;

pub use ai::{
    LINT_PAGE_LIMIT, LintAnswer, LintPage, LintUnparsed, SemanticFinding, SemanticKind,
    SemanticLintResult, collect_lint_answer, lint_pages, lint_prompt, parse_semantic_lint,
    record_lint_result,
};
pub use apply::{
    MergeApplied, MergeApplyInput, MergeDraft, MergeEditCount, MergeFailure, MergeProposal,
    MergeSide, apply_merge, read_merge_pair, undo_merge,
};
pub use merge::{
    AliasRefusal, AnswerFailure, MergeAnswer, MergeEdit, MergePage, MergePlan, body_of,
    is_wiki_page_path, merge_prompt, page_name, parse_merged, pick_keep, plan_merge, rewrite_links,
    set_aliases,
};
