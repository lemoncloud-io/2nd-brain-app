//! 웹 탭이 읽어 준 그려진 html 을 자료로 넣는다(s29) — 서버에서 다시 받지 않고, 옛 판 `addPage` 와 같이
//! 바이트가 상한(10MB)을 넘으면 거절하고 상한 그대로는 통과한다.
//! ui-hangul-ignore: 테스트 — 기대하는 글
use std::fs;

use doki_clip::service::{ClipOutcome, ClipRefusal, ClipTime, MAX_PAGE_BYTES, add_page};

fn at() -> ClipTime {
    ClipTime("2026-11-30T09:00:00Z".parse().unwrap())
}

/// 정확히 `bytes` 바이트인 html — 본문은 주석으로 채운다(변환기가 읽을 것이 거의 없다)
fn html_of(bytes: usize) -> String {
    let head = "<html><head><title>크기 시험</title></head><body><p>본문</p><!--";
    let tail = "--></body></html>";
    let pad = bytes - head.len() - tail.len();
    format!("{head}{}{tail}", "a".repeat(pad))
}

#[test]
fn a_rendered_page_becomes_a_clipping_with_its_final_address() {
    let vault = tempfile::tempdir().unwrap();
    let html = "<html><head><title>로그인 뒤 페이지</title></head><body><h1>안녕</h1><p>둘째 줄</p></body></html>";
    let outcome = add_page(vault.path(), "https://example.com/a/b?x=1", html, at());
    let ClipOutcome::Added { path } = outcome else {
        panic!("{outcome:?}")
    };
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.starts_with(
            "---\ntitle: 로그인 뒤 페이지\nsource: https://example.com/a/b?x=1\nclipped: 2026-11-30T09:00:00"
        ),
        "{text}"
    );
    assert!(text.contains("안녕") && text.contains("둘째 줄"), "{text}");
}

#[test]
fn a_page_over_the_limit_is_refused_and_one_at_the_limit_passes() {
    let vault = tempfile::tempdir().unwrap();
    let limit = MAX_PAGE_BYTES as usize;
    assert_eq!(
        add_page(
            vault.path(),
            "https://example.com/",
            &html_of(limit + 1),
            at()
        ),
        ClipOutcome::Refused {
            reason: ClipRefusal::PageTooBig { megabytes: 10 }
        }
    );
    let ok = add_page(vault.path(), "https://example.com/", &html_of(limit), at());
    assert!(matches!(ok, ClipOutcome::Added { .. }), "{ok:?}");
}

#[test]
fn only_web_addresses_are_clipped() {
    let vault = tempfile::tempdir().unwrap();
    for raw in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "vault://localhost/a.md",
        "",
    ] {
        assert_eq!(
            add_page(vault.path(), raw, "<p>x</p>", at()),
            ClipOutcome::Refused {
                reason: ClipRefusal::NotWebAddress
            },
            "{raw}"
        );
    }
}
