//! 기록·진단 묶음에 들어가는 글의 비밀 가림(Electron 판 diagnostics/redact.ts) — 파일로 가는 모든 줄이 여기를 지난다.
//! 사용자가 이 파일을 메일·메신저로 보낸다. 토큰 원문이 남으면 그대로 새어 나간다.
//! 두 겹이다: 아는 값(설정의 MCP env 값)은 문자 그대로 지우고, 모르는 값은 모양·이름으로 잡는다. ui-hangul-ignore: 주석

use std::collections::BTreeSet;
use std::sync::{LazyLock, PoisonError, RwLock};

use regex::{Captures, Regex};
use serde_json::Value;

/// 한 줄 상한(글자 수) — 채팅 본문·CLI stderr 를 통째로 찍는 호출이 기록을 채우지 않게
pub const MAX_LINE: usize = 4096;

pub const MASK: &str = "[REDACTED]";
const TRUNCATED: &str = "…[truncated]";
/// 이보다 짧은 값은 아는 비밀로 받지 않는다 — '1'·'true' 같은 값이 기록 곳곳을 지우지 않게
const MIN_KNOWN: usize = 6;

/// 따옴표로 묶인 값은 공백까지, 아니면 구분자 앞까지. 문자열 안에 묻힌 JSON 의 이스케이프된 따옴표 쌍을 먼저 본다
const VALUE: &str = r#"(?:\\"(?:[^"\\]|\\[^"])*\\"|'[^']*'|"[^"]*"|[^\s,;}'"]+)"#;

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("redact pattern")
}

/// 순서가 의미 있다 — 인자·헤더처럼 넓은 것부터 가리고, 남은 토큰 모양을 뒤에서 잡는다.
/// 바꿀 글의 $1 은 앞에 남기는 몫이다
static PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    vec![
        // claude --mcp-config <JSON> — 서버 env 에 API 키가 들어 있다. JSON 이면 줄 끝까지 지운다
        (
            re(r#"(--mcp-config['"]?[,=\s]+)['"]?\{[^\n]*"#),
            "$1[REDACTED]",
        ),
        (re(r"(--mcp-config[=\s]+)\S+"), "$1[REDACTED]"),
        // codex -c mcp_servers.<이름>.env={…}
        (
            re(r"(mcp_servers\.[^=\s]+\.env=)\{[^}]*\}?"),
            "$1[REDACTED]",
        ),
        // codex -c mcp_servers.<이름>.args=[…] · .url="…"
        (
            re(r"(mcp_servers\.[^=\s]+\.(?:args|url)=)(?:\[[^\]]*\]?|\S+)"),
            "$1[REDACTED]",
        ),
        // git 네트워크 인증 헤더 — AUTHORIZATION: basic <base64>
        (
            re(r"(?i)(authorization:\s*basic\s+)[A-Za-z0-9+/=]+"),
            "$1[REDACTED]",
        ),
        (re(r#"(?i)(bearer\s+)[^\s"',}]+"#), "$1[REDACTED]"),
        // URL 의 사용자 정보 — https://x-access-token:…@
        (re(r"(//[^/\s:@]+:)[^@\s/]+@"), "$1[REDACTED]@"),
        (re(r#"(?i)(x-access-token:)[^@\s"']+"#), "$1[REDACTED]"),
        // URL 쿼리의 키 — 이름 앞뒤 글자 수를 묶는다
        (
            re(
                r#"(?i)([?&](?:[A-Za-z0-9_-]{0,40}(?:token|key|secret|password|signature|sig|code|session|sid|jwt|credential|auth)[A-Za-z0-9_-]{0,40})=)[^&\s"'<>]+"#,
            ),
            "$1[REDACTED]",
        ),
    ]
});

/// 이름이 비밀을 말하는 값 — OPENAI_API_KEY: '…' · "token":"…" · PASSWORD=…
/// 경계는 JS 와 같은 ASCII \b — 유니코드 \b 면 한글에 붙은 비밀(비밀번호token=…)이 빠진다
static NAMED: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"(?i)((?-u:\b)[A-Za-z0-9_-]{{0,40}}(?:token|secret|passw(?:or)?d|api[_-]?key|apikey|authorization|credential)[A-Za-z0-9_-]{{0,40}}\\?['"]?\s*[:=]\s*){VALUE}"#
    ))
});
/// 이름 패턴이 건너뛰는 값 — 이미 가렸거나, 헤더 패턴이 값만 가린 basic·bearer
static NAMED_SKIP: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)^(?:\[REDACTED\]|(?:basic|bearer)\s)"));

static SHAPES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"github_pat_[A-Za-z0-9_]+",
        r"(?-u:\b)gh[opusr]_[A-Za-z0-9]{20,}",
        r"(?-u:\b)sk-ant-[A-Za-z0-9_-]+",
        r"(?-u:\b)sk-[A-Za-z0-9_-]{20,}",
        r"(?-u:\b)xox[abprs]-[A-Za-z0-9_-]+",
        r"(?-u:\b)glpat-[A-Za-z0-9_-]+",
    ]
    .into_iter()
    .map(re)
    .collect()
});

#[derive(Default)]
struct Known {
    values: BTreeSet<String>,
    longest: usize,
}

static KNOWN: LazyLock<RwLock<Known>> = LazyLock::new(RwLock::default);

/// 설정에 있는 비밀 값 — 이 값은 어떤 모양으로 찍혀도 문자 그대로 지운다
pub fn remember_secrets<I, S>(values: I)
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut known = KNOWN.write().unwrap_or_else(PoisonError::into_inner);
    for value in values {
        let value = value.into();
        let len = value.chars().count();
        if len < MIN_KNOWN {
            continue;
        }
        known.longest = known.longest.max(len);
        known.values.insert(value);
    }
}

/// 가리기 전에 남기는 길이 — 가림이 길이를 바꾸는 몫과, 상한에 걸친 아는 비밀이 통째로 들어갈 몫
pub fn redact_window() -> usize {
    MAX_LINE + 256 + KNOWN.read().unwrap_or_else(PoisonError::into_inner).longest
}

/// 앞에서 n 글자
pub fn take_chars(text: &str, n: usize) -> &str {
    match text.char_indices().nth(n) {
        Some((at, _)) => &text[..at],
        None => text,
    }
}

static SECRET_FLAG: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)^-[^=]*(?:key|token|secret|passw|auth|credential)[^=]*$"));

/// 설정의 MCP 서버에서 비밀로 볼 값 — env 값, 비밀 플래그 바로 뒤 인자, 주소.
/// 서버 이름·--stdio 같은 인자까지 지우면 어느 서버 이야기인지 사라진다. settings.json 원문이 올 수 있어 모양을 믿지 않는다
pub fn mcp_secret_values(servers: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(servers)) = servers else {
        return Vec::new();
    };
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
    let mut out = Vec::new();
    for server in servers.iter().filter_map(Value::as_object) {
        if let Some(env) = server.get("env").and_then(Value::as_object) {
            out.extend(env.values().filter_map(text));
        }
        if let Some(args) = server.get("args").and_then(Value::as_array) {
            for pair in args.windows(2) {
                let flag = match &pair[0] {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                if SECRET_FLAG.is_match(&flag) {
                    out.extend(text(&pair[1]));
                }
            }
        }
        out.extend(server.get("url").and_then(text));
    }
    out
}

/// Windows 경로(C:\…)인가
pub fn is_windows_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

/// 경로 하나를 찾는 패턴 — Windows 경로는 구분자 모양(\ · \\ · /)과 대소문자를 가리지 않고,
/// 다른 경로는 원래 모양과 \ 를 \\ 로 찍은 모양 둘 다. 뒤 글자 검사는 replace_path 가 한다
pub fn path_pattern(path: &str, windows: bool) -> Regex {
    if windows {
        let parts: Vec<String> = path
            .split(['\\', '/'])
            .filter(|p| !p.is_empty())
            .map(regex::escape)
            .collect();
        return re(&format!("(?i){}", parts.join(r"(?:\\{1,2}|/)")));
    }
    let doubled = path.replace('\\', r"\\");
    let mut forms = vec![regex::escape(path)];
    if doubled != path {
        forms.insert(0, regex::escape(&doubled));
    }
    re(&format!("(?:{})", forms.join("|")))
}

/// 경로 뒤가 구분자·따옴표·공백·콜론이거나 끝일 때만 바꾼다 — /Users/kim 이 /Users/kimberly 를 바꾸지 않게
pub fn replace_path(text: &str, pattern: &Regex, with: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for found in pattern.find_iter(text) {
        let ends = text[found.end()..]
            .chars()
            .next()
            .is_none_or(|c| matches!(c, '\\' | '/' | '\'' | '"' | ':') || c.is_whitespace());
        if ends {
            out.push_str(&text[last..found.start()]);
            out.push_str(with);
            last = found.end();
        }
    }
    out.push_str(&text[last..]);
    out
}

/// 비밀을 가리고 홈 경로를 ~ 로 줄인 뒤 상한에서 자른다
pub fn redact(text: &str, home: Option<&str>) -> String {
    // 정규식을 돌리기 전에 먼저 줄인다 — 수 MB 짜리 출력에 정규식을 다 돌리지 않게
    let long = text.chars().nth(MAX_LINE).is_some();
    let mut out = if long {
        take_chars(text, redact_window()).to_string()
    } else {
        text.to_string()
    };
    {
        let known = KNOWN.read().unwrap_or_else(PoisonError::into_inner);
        // 긴 값부터 — 다른 아는 값을 앞에 품은 값이 짧은 쪽에 먼저 잘려 꼬리를 남기지 않게
        let mut values: Vec<&String> = known.values.iter().collect();
        values.sort_by_key(|v| std::cmp::Reverse(v.len()));
        for value in values {
            if out.contains(value.as_str()) {
                out = out.replace(value.as_str(), MASK);
            }
        }
    }
    for (pattern, with) in PATTERNS.iter() {
        out = pattern.replace_all(&out, *with).into_owned();
    }
    let snapshot = out.clone();
    out = NAMED
        .replace_all(&snapshot, |caps: &Captures<'_>| {
            let lead = caps.get(1).expect("named lead");
            if NAMED_SKIP.is_match(&snapshot[lead.end()..]) {
                caps[0].to_string()
            } else {
                format!("{}{MASK}", lead.as_str())
            }
        })
        .into_owned();
    for shape in SHAPES.iter() {
        out = shape.replace_all(&out, MASK).into_owned();
    }
    if let Some(home) = home.filter(|h| h.chars().count() > 1) {
        out = replace_path(&out, &path_pattern(home, is_windows_path(home)), "~");
    }
    if long || out.chars().nth(MAX_LINE).is_some() {
        format!("{}{TRUNCATED}", take_chars(&out, MAX_LINE))
    } else {
        out
    }
}
