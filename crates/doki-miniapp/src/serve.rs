//! 미니앱 파일 서빙 — 그 앱 dist 안 파일만. 밖(.. · 심링크 · 다른 앱)은 403, 없음 404, 너무 큼 413.
//! 누가 물었는지(어느 창·주소 호스트)는 앱 셸이 확인하고 여기에는 앱 id 만 넘긴다. ui-hangul-ignore: 개발자 주석

use std::fs;
use std::path::Path;

use crate::manifest::is_inner_path;

/// 한 파일 상한
pub const FILE_MAX: u64 = 20 * 1024 * 1024;

/// 미니앱 페이지의 울타리 — 자기 dist 만 읽고 밖으로 내보내지 않는다(connect·frame·form 이 자기 출처뿐)
pub const CSP: &str = "default-src 'self'; script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; media-src 'self' data: blob:; connect-src 'self'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Served {
    fn plain(status: u16, text: &str) -> Self {
        Self {
            status,
            headers: vec![
                ("Content-Type", "text/plain; charset=utf-8".into()),
                ("X-Content-Type-Options", "nosniff".into()),
            ],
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

pub fn content_type_of(path: &str) -> &'static str {
    let ext = path
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
}

/// 앱 id 의 dist 에서 url_path(퍼센트 인코딩 그대로, / 로 시작)를 찾는다. / 는 entry
pub fn serve(vault: &Path, id: &str, url_path: &str) -> Served {
    let Ok((manifest, dist)) = crate::find(vault, id) else {
        return Served::plain(404, "no such mini app");
    };
    let Ok(decoded) = percent_encoding::percent_decode_str(url_path).decode_utf8() else {
        return Served::plain(403, "forbidden");
    };
    let rel = decoded.strip_prefix('/').unwrap_or(&decoded);
    let rel = if rel.is_empty() {
        manifest.entry.as_str()
    } else {
        rel
    };
    if !is_inner_path(rel) {
        return Served::plain(403, "forbidden");
    }
    let Ok(real) = fs::canonicalize(dist.join(rel)) else {
        return Served::plain(404, "not found");
    };
    // 심링크로 dist 밖(같은 보관함의 문서·다른 앱 포함)을 가리키면 거절
    if !real.starts_with(&dist) {
        return Served::plain(403, "forbidden");
    }
    let Ok(meta) = fs::metadata(&real) else {
        return Served::plain(404, "not found");
    };
    if !meta.is_file() {
        return Served::plain(404, "not found");
    }
    if meta.len() > FILE_MAX {
        return Served::plain(413, "too large");
    }
    let Ok(body) = fs::read(&real) else {
        return Served::plain(404, "not found");
    };
    Served {
        status: 200,
        headers: vec![
            ("Content-Type", content_type_of(rel).into()),
            ("Content-Security-Policy", CSP.into()),
            ("X-Content-Type-Options", "nosniff".into()),
            ("Cache-Control", "no-store".into()),
        ],
        body,
    }
}
