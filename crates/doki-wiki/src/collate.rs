//! 목록 정렬 — Electron 판은 `String.prototype.localeCompare`(ICU)로 정렬했다. 유니코드 정렬 알고리즘(CLDR 기본)으로 맞춘다.
//! 같은 글자로 보이면 코드 포인트 순으로 끝을 낸다(정렬이 흔들리지 않게). ui-hangul-ignore: 개발자 주석

use std::cell::RefCell;
use std::cmp::Ordering;

pub struct Collator(RefCell<feruca::Collator>);

impl Collator {
    pub fn new() -> Self {
        // ICU(V8 localeCompare) 기본은 기호를 무시하지 않는다(non-ignorable) — `wiki/.hidden` 이 `wiki/broken` 앞
        Self(RefCell::new(feruca::Collator::new(
            feruca::Tailoring::default(),
            false,
            false,
        )))
    }

    pub fn cmp(&self, a: &str, b: &str) -> Ordering {
        self.0.borrow_mut().collate(a, b).then_with(|| a.cmp(b))
    }
}

impl Default for Collator {
    fn default() -> Self {
        Self::new()
    }
}
