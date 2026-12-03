//! 웹 탭의 순수 규칙 — 탭 id·webview 이름·자리(사각형) 검사·넘김 간격. Tauri 를 부르지 않아 mock 없이 시험한다.
//! Electron 판 `ipc/web-handlers.ts` `isTabId`, `web/web-rect.ts`, `web/web-views.ts` `handOff` 와 같은 규칙.
//! ui-hangul-ignore: 개발자 주석

use std::time::{Duration, Instant};

/// webview 이름 앞머리 — 이 이름의 webview 는 남의 페이지다(앱 명령을 거절한다)
pub const LABEL_PREFIX: &str = "web-";

/// 한 탭의 페이지가 새 탭·파일 받기를 넘길 수 있는 간격
pub const HAND_OFF_EVERY: Duration = Duration::from_secs(1);

/// 담기가 페이지를 읽는 데 기다리는 시간 — 멈춘 페이지가 담기 단추를 영영 잡지 않게
pub const CLIP_READ_WAIT: Duration = Duration::from_secs(15);

/// 덮개용 모습을 기다리는 시간 — 그동안 팔레트가 view 밑에 깔려 있으니 짧게
pub const CAPTURE_WAIT: Duration = Duration::from_secs(1);

/// 렌더러 탭 id 로 쓸 수 있나 — 1..=64 글자(옛 판은 JS 문자열 길이, UTF-16 단위)
pub fn is_tab_id(id: &str) -> bool {
    (1..=64).contains(&id.encode_utf16().count())
}

/// 탭 id → webview 이름. Tauri 이름은 영숫자·`-`·`_`·`/`·`:` 만 받는다 — 영숫자·`_` 는 그대로 두고
/// 나머지(`-` 포함)는 `-<16진 코드>-` 로 쓴다. 이스케이프가 `-` 로만 열리고 닫혀 서로 다른 탭 id 가 같은 이름이 되지 않는다
pub fn label_of(tab: &str) -> String {
    let mut label = String::from(LABEL_PREFIX);
    for c in tab.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            label.push(c);
        } else {
            label.push_str(&format!("-{:x}-", c as u32));
        }
    }
    label
}

/// 이 webview 이름이 웹 탭인가
pub fn is_tab_label(label: &str) -> bool {
    label.starts_with(LABEL_PREFIX)
}

/// 렌더러 CSS px 기준 사각형
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    /// 화면에 쓸 수 있는 값인가 — 렌더러에서 온 값이다(유한하고 음수가 아니다)
    pub fn is_valid(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|n| n.is_finite() && *n >= 0.0)
    }

    /// 창 좌표로 — 앱 화면 확대 배율이 있으면 그만큼 곱한다. 옛 판처럼 정수로 반올림한다
    pub fn scaled(&self, zoom: f64) -> Rect {
        let at = |n: f64| (n * zoom).round();
        Rect {
            x: at(self.x),
            y: at(self.y),
            width: at(self.width),
            height: at(self.height),
        }
    }
}

/// 마지막으로 새 탭·기본 브라우저로 넘긴 때 — 페이지가 클릭 없이 되풀이해 여는 것을 늦춘다
#[derive(Debug, Default)]
pub struct HandOff {
    last: Option<Instant>,
}

impl HandOff {
    /// 보이는 탭이고 직전 넘김에서 `HAND_OFF_EVERY` 가 지났으면 넘긴다고 적고 true
    pub fn pass(&mut self, visible: bool, now: Instant) -> bool {
        if !visible {
            return false;
        }
        if let Some(last) = self.last
            && now.saturating_duration_since(last) < HAND_OFF_EVERY
        {
            return false;
        }
        self.last = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_ids_are_one_to_sixty_four_characters() {
        assert!(!is_tab_id(""));
        assert!(is_tab_id("a"));
        assert!(is_tab_id(&"a".repeat(64)));
        assert!(!is_tab_id(&"a".repeat(65)));
        // 한글 한 글자는 UTF-16 한 단위 — 옛 판 `string.length` 와 같다
        assert!(is_tab_id(&"탭".repeat(64)));
        assert!(!is_tab_id(&"탭".repeat(65)));
        // 이모지는 두 단위
        assert!(!is_tab_id(&"😀".repeat(33)));
    }

    #[test]
    fn labels_use_only_characters_tauri_accepts_and_never_collide() {
        for id in ["t1", "tab_2", "a/b", "한글", "a b", "a-b", "a-62-b", "😀"] {
            let label = label_of(id);
            assert!(label.starts_with(LABEL_PREFIX), "{label}");
            assert!(
                label
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')),
                "{label}"
            );
        }
        assert_eq!(label_of("t1"), "web-t1");
        let ids = ["a-b", "a-2d-b", "a b", "a-20-b", "a_b", "a/b", "ab"];
        let labels: std::collections::BTreeSet<String> =
            ids.iter().map(|id| label_of(id)).collect();
        assert_eq!(labels.len(), ids.len());
        assert!(is_tab_label(&label_of("x")));
        assert!(!is_tab_label("main"));
        assert!(!is_tab_label("miniapp-web-x"));
    }

    #[test]
    fn rects_must_be_finite_and_not_negative() {
        let ok = |x, y, width, height| {
            Rect {
                x,
                y,
                width,
                height,
            }
            .is_valid()
        };
        assert!(ok(0.0, 0.0, 0.0, 0.0));
        assert!(ok(10.5, 20.0, 300.0, 200.0));
        assert!(!ok(-1.0, 0.0, 10.0, 10.0));
        assert!(!ok(0.0, 0.0, -0.5, 10.0));
        assert!(!ok(f64::NAN, 0.0, 10.0, 10.0));
        assert!(!ok(0.0, f64::INFINITY, 10.0, 10.0));
    }

    #[test]
    fn scaling_multiplies_and_rounds_like_the_old_build() {
        let rect = Rect {
            x: 10.4,
            y: 20.5,
            width: 100.0,
            height: 50.25,
        };
        assert_eq!(
            rect.scaled(1.0),
            Rect {
                x: 10.0,
                y: 21.0,
                width: 100.0,
                height: 50.0
            }
        );
        assert_eq!(
            rect.scaled(2.0),
            Rect {
                x: 21.0,
                y: 41.0,
                width: 200.0,
                height: 101.0
            }
        );
    }

    #[test]
    fn hand_off_needs_a_visible_tab_and_one_second_between_passes() {
        let start = Instant::now();
        let mut gate = HandOff::default();
        // 숨은 탭은 통과하지 못하고 간격도 쓰지 않는다
        assert!(!gate.pass(false, start));
        assert!(gate.pass(true, start));
        assert!(!gate.pass(true, start + Duration::from_millis(999)));
        // 막힌 시도는 간격을 새로 세지 않는다
        assert!(gate.pass(true, start + Duration::from_secs(1)));
        assert!(!gate.pass(true, start + Duration::from_millis(1999)));
        assert!(gate.pass(true, start + Duration::from_secs(2)));
        // 탭마다 따로 센다
        assert!(HandOff::default().pass(true, start));
    }
}
