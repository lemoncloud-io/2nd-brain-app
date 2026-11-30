//! 위키화 대조표 — Electron 판(TS)의 raw 파일명 정규화·초안 프롬프트·초안 파싱 답(`tests/fixtures/ingest-parity.json`,
//! `src/main/ingest/ingest-parity.test.ts` 가 `DOKI_PARITY_WRITE=1` 로 쓴다)을 Rust 판이 그대로 내는지 본다.
//! ui-hangul-ignore: 테스트 주석

use std::collections::HashSet;

use doki_ingest::draft::{
    BatchSource, DraftInput, build_batch_draft_prompt, build_draft_prompt, parse_batch_draft,
    parse_draft,
};
use doki_ingest::raw_name::normalize_raw_name;
use serde_json::{Value, json};

fn fixture() -> Value {
    let text = include_str!("fixtures/ingest-parity.json");
    serde_json::from_str(text).expect("parity fixture")
}

fn strings(v: &Value) -> Vec<String> {
    serde_json::from_value(v.clone()).unwrap()
}

/// TS `{ ok: true, ... } | { ok: false, reason }` 모양으로
fn as_ts<T: serde::Serialize>(result: Result<T, String>, key: &str) -> Value {
    match result {
        Ok(value) => json!({ "ok": true, key: value }),
        Err(reason) => json!({ "ok": false, "reason": reason }),
    }
}

#[test]
fn raw_names_match_the_electron_build() {
    let fx = fixture();
    let cases = fx["rawNames"].as_array().unwrap();
    assert!(cases.len() >= 10);
    for case in cases {
        let original = case["original"].as_str().unwrap();
        let taken: HashSet<String> = strings(&case["taken"]).into_iter().collect();
        assert_eq!(
            normalize_raw_name(original, &taken),
            case["name"].as_str().unwrap(),
            "{original:?}"
        );
    }
}

#[test]
fn draft_prompts_match_the_electron_build() {
    let fx = fixture();
    for case in fx["draftPrompts"].as_array().unwrap() {
        let input: DraftInput = serde_json::from_value(case["input"].clone()).unwrap();
        assert_eq!(
            build_draft_prompt(&input),
            case["prompt"].as_str().unwrap(),
            "{}",
            input.title
        );
    }
    for case in fx["batchPrompts"].as_array().unwrap() {
        let sources: Vec<BatchSource> = serde_json::from_value(case["sources"].clone()).unwrap();
        let prompt = build_batch_draft_prompt(
            &sources,
            &strings(&case["topics"]),
            case["template"].as_str().unwrap(),
            case["purpose"].as_str().unwrap(),
        );
        assert_eq!(prompt, case["prompt"].as_str().unwrap());
    }
}

#[test]
fn draft_parsing_matches_the_electron_build() {
    let fx = fixture();
    for case in fx["drafts"].as_array().unwrap() {
        let output = case["output"].as_str().unwrap();
        assert_eq!(
            as_ts(parse_draft(output), "pages"),
            case["result"],
            "{output:?}"
        );
    }
    for case in fx["batchDrafts"].as_array().unwrap() {
        let output = case["output"].as_str().unwrap();
        let expected = case["expected"].as_u64().unwrap() as usize;
        assert_eq!(
            as_ts(parse_batch_draft(output, expected), "pagesPerSource"),
            case["result"],
            "{output:?}"
        );
    }
}
