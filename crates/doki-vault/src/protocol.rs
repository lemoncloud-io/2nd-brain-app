//! `vault://<무시되는 호스트>/<볼트 상대경로>` 서빙 — 같은 `resolve_in_vault` 검사·확장자 표를 거친다(Electron 판 `vault-protocol.ts`).
//! 거절 403, 없음 404, 범위 밖 416. 소리·영상은 통째로 읽지 않고 구간(206)으로 — 한 응답은 `STREAM_CHUNK` 까지.
//! html 은 글자로 내주고 `?page` 일 때만 `HTML_PAGE_CSP` 에 갇힌 페이지로. 워드·파워포인트 `?preview` 는 doki-clip `preview`.
//! CORS 헤더는 여기서 달지 않는다 — 누가 물었는지(웹뷰·Origin)는 앱 셸만 안다(src-tauri `vault_response`).
//! ui-hangul-ignore: 개발자 주석

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::{FileKind, file_kind, is_streamed, mime_of, resolve_in_vault};

pub const MAX_BYTES: u64 = 20 * 1024 * 1024;
/// 구간 응답 하나의 상한 — 수백 MB 영상을 메모리에 올리지 않는다. 미디어 요소는 다음 구간을 다시 묻는다
pub const STREAM_CHUNK: u64 = 8 * 1024 * 1024;

/// svg 를 주소로 바로 열어도 스크립트가 돌지 않게 — `<img>` 로 그릴 때는 원래 스크립트가 꺼져 있다
pub const SVG_CSP: &str = "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:";

/// `?page` 로 부른 html 의 울타리 — 스크립트는 돌되 고유 출처가 없다(same-origin 없는 sandbox)
pub const HTML_PAGE_CSP: &str = "sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' https:; style-src 'unsafe-inline' https:; img-src data: blob: https:; font-src data: https:; media-src data: blob: https:; connect-src 'none'";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Served {
    /// 거절·없음
    fn plain(status: u16, text: &str) -> Self {
        Self {
            status,
            headers: vec![("Content-Type", "text/plain; charset=utf-8".into())],
            body: text.as_bytes().to_vec(),
        }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

enum Wanted {
    Range(u64, u64),
    Ignore,
    Unsatisfiable,
}

/// `bytes=0-99`·`bytes=100-`·`bytes=-500` 만. 해석 못 한 Range 는 무시(RFC 7233), 파일 밖이면 416
fn parse_range(header: &str, size: u64) -> Wanted {
    let Some(spec) = header.trim().strip_prefix("bytes=") else {
        return Wanted::Ignore;
    };
    let Some((raw_start, raw_end)) = spec.split_once('-') else {
        return Wanted::Ignore;
    };
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    if !digits(raw_start) || !digits(raw_end) || (raw_start.is_empty() && raw_end.is_empty()) {
        return Wanted::Ignore;
    }
    if raw_start.is_empty() {
        let Ok(length) = raw_end.parse::<u64>() else {
            return Wanted::Ignore;
        };
        // 빈 파일에는 뒤꼬리가 없다
        if length == 0 || size == 0 {
            return Wanted::Unsatisfiable;
        }
        return Wanted::Range(size.saturating_sub(length), size - 1);
    }
    let Ok(start) = raw_start.parse::<u64>() else {
        return Wanted::Ignore;
    };
    let end = if raw_end.is_empty() {
        size.saturating_sub(1)
    } else {
        match raw_end.parse::<u64>() {
            Ok(end) => end.min(size.saturating_sub(1)),
            Err(_) => return Wanted::Ignore,
        }
    };
    if size == 0 || start > end || start >= size {
        return Wanted::Unsatisfiable;
    }
    Wanted::Range(start, end)
}

fn read_span(file: &Path, start: u64, len: u64) -> std::io::Result<Vec<u8>> {
    let mut f = File::open(file)?;
    f.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    f.take(len).read_to_end(&mut buf)?;
    Ok(buf)
}

fn has_query_key(query: &str, key: &str) -> bool {
    query
        .split('&')
        .any(|pair| pair.split('=').next() == Some(key))
}

/// 한 보관함에서 — `path` 는 URL 경로(퍼센트 인코딩 그대로), `query` 는 `?` 뒤
pub fn serve(vault: &Path, path: &str, query: &str, range: Option<&str>) -> Served {
    let decoded = percent_encoding::percent_decode_str(path).decode_utf8_lossy();
    let rel = decoded.strip_prefix('/').unwrap_or(&decoded);
    let Some(full) = resolve_in_vault(vault, rel) else {
        return Served::plain(403, "forbidden");
    };
    let full_str = full.to_string_lossy();
    if has_query_key(query, "preview") {
        // 워드·파워포인트 미리보기 HTML 은 변환기(doki-clip `preview`)가 내준다 — 앱 셸이 여기 오기 전에 가로챈다.
        // 여기까지 온 `?preview` 는 원본도 변환도 내주지 않는다
        return Served::plain(403, "forbidden");
    }
    let Some(content_type) = mime_of(&full_str) else {
        return Served::plain(403, "forbidden");
    };
    // 폴더·FIFO·장치 파일은 없는 것으로 — FIFO 를 읽으면 응답 스레드가 영영 선다
    let Some(meta) = fs::metadata(&full).ok().filter(fs::Metadata::is_file) else {
        return Served::plain(404, "not found");
    };
    let size = meta.len();

    if !is_streamed(&full_str) {
        if size > MAX_BYTES {
            return Served::plain(403, "forbidden");
        }
        let Ok(bytes) = fs::read(&full) else {
            return Served::plain(404, "not found");
        };
        if has_query_key(query, "page") && file_kind(&full_str) == FileKind::Html {
            return Served {
                status: 200,
                headers: vec![
                    ("Content-Type", "text/html; charset=utf-8".into()),
                    ("Content-Security-Policy", HTML_PAGE_CSP.into()),
                ],
                body: bytes,
            };
        }
        let mut headers = vec![
            ("Content-Type", content_type.to_string()),
            ("X-Content-Type-Options", "nosniff".into()),
        ];
        if content_type.starts_with("image/svg") {
            headers.push(("Content-Security-Policy", SVG_CSP.into()));
        }
        return Served {
            status: 200,
            headers,
            body: bytes,
        };
    }

    let mut headers = vec![
        ("Content-Type", content_type.to_string()),
        ("X-Content-Type-Options", "nosniff".into()),
        ("Accept-Ranges", "bytes".into()),
    ];
    let wanted = range.map_or(Wanted::Ignore, |r| parse_range(r, size));
    let (start, end, partial) = match wanted {
        Wanted::Unsatisfiable => {
            headers.push(("Content-Range", format!("bytes */{size}")));
            return Served {
                status: 416,
                headers,
                body: b"range not satisfiable".to_vec(),
            };
        }
        Wanted::Range(start, end) => (start, end, true),
        // Range 없이 작은 파일은 통째로, 큰 파일은 첫 구간만(206) — 메모리에 다 올리지 않는다
        Wanted::Ignore if size <= STREAM_CHUNK => (0, size.saturating_sub(1), false),
        Wanted::Ignore => (0, size - 1, true),
    };
    let end = if partial {
        end.min(start + STREAM_CHUNK - 1)
    } else {
        end
    };
    let len = if size == 0 { 0 } else { end - start + 1 };
    let Ok(body) = read_span(&full, start, len) else {
        return Served::plain(404, "not found");
    };
    headers.push(("Content-Length", body.len().to_string()));
    if partial {
        headers.push(("Content-Range", format!("bytes {start}-{end}/{size}")));
    }
    Served {
        status: if partial { 206 } else { 200 },
        headers,
        body,
    }
}

/// 여러 보관함에서 순서대로 — 앞 보관함에 없으면(404) 뒤에서 찾는다. 밖 경로·막힌 확장자(403)는 그대로
pub fn serve_first(vaults: &[PathBuf], path: &str, query: &str, range: Option<&str>) -> Served {
    let mut not_found = None;
    for vault in vaults {
        let served = serve(vault, path, query, range);
        if served.status != 404 {
            return served;
        }
        not_found = Some(served);
    }
    not_found.unwrap_or_else(|| Served::plain(403, "forbidden"))
}
