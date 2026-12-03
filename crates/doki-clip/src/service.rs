//! 자료 넣기 — 끌어다 놓은 파일·붙여 넣은 주소를 보관함 `Clippings/` 입력함의 글로 만든다(Electron 판 `clip-service.ts`).
//! .md·.markdown 은 그대로 복사, .txt 는 본문 그대로, 문서(PDF·HWP·HWPX·DOCX·XLSX·PPTX)와 웹 페이지는 뽑은 글에
//! frontmatter(title·source·clipped)를 붙인 `<UTC 날짜>-<이름>.md` 다. 이름이 겹치면 `-1`·`-2` 를 붙여 빈 파일로 먼저 맡는다.
//! 거절은 문장 대신 종류(`ClipRefusal`) — 화면 사전(`clipMain.*`)이 옛 판과 같은 문장으로 바꾼다.
//! ui-hangul-ignore: 개발자 주석

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use serde::Serialize;
use specta::Type;
use url::Url;

use crate::fetch::{
    Page, PageFailure, PageLimits, decode_page, fetch_page, is_inside, starts_inside,
};
use crate::markdown::cap_text;
use crate::{ClipError, Extractor, Format, MAX_CLIP_FILE_BYTES};

/// 웹 페이지 하나의 상한(옛 판 `MAX_PAGE_BYTES`)
pub const MAX_PAGE_BYTES: u64 = 10 * 1024 * 1024;
const PAGE_SILENCE: Duration = Duration::from_secs(30);

/// 넣을 수 있는 파일 — 거절 문구·파일 고르기 필터가 같은 목록을 쓴다(옛 판 `CLIP_FILE_TYPES`)
pub const CLIP_FILE_TYPES: [&str; 9] = [
    ".md",
    ".markdown",
    ".txt",
    ".pdf",
    ".hwpx",
    ".hwp",
    ".xlsx",
    ".docx",
    ".pptx",
];

/// 글로 읽을 수 있는 응답 형식(옛 판 `PAGE_TYPES`)
const PAGE_TYPES: [&str; 3] = ["text/html", "text/markdown", "text/plain"];

/// 열지 못한 문서의 종류 — 문장 머리(`clipMain.hwpUnreadable` …)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum DocKind {
    Hwp,
    Word,
    Ppt,
}

/// 보관함을 쓰는 중인 일 — 자료 넣기를 미룬다(`vaultMain.clipIngest` …)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum ClipBusy {
    Ingest,
    Finalize,
    Note,
}

/// 자료 넣기를 거절한 이유
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum ClipRefusal {
    NoVault,
    /// 읽기 중심으로 연 폴더 — 입력함이 없다
    ReadOnlyFolder,
    Busy {
        activity: ClipBusy,
    },
    NoFilePath,
    NoUrl,
    /// 옛 형식(.xls·.doc·.ppt) — 새 형식으로 저장하라는 안내
    OldFormat {
        ext: String,
    },
    /// 받지 않는 확장자 — 빈 글자면 확장자 없음
    Unsupported {
        ext: String,
    },
    GoneAfterDrop,
    TooBig,
    FileUnreadable,
    PdfUnreadable,
    PdfNoText,
    Damaged {
        doc: DocKind,
    },
    DocImagesOnly,
    DocNoText,
    XlsxUnreadable,
    XlsxEmpty,
    ZipTooLarge,
    Hwp3,
    BadFileName,
    BadTitle,
    NotWebAddress,
    Silent,
    Redirects,
    PageTooBig {
        megabytes: u32,
    },
    Timeout,
    /// 웹 탭이 그려진 페이지를 읽어 주지 못했다(멈춤·시간 초과·탭 없음) — 다 뜬 뒤 다시 누르게 한다
    PageUnreadable,
    /// 같은 웹 탭을 이미 담는 중이다
    PageSaving,
    /// 바깥 주소에서 시작해 이 컴퓨터·사내망 주소로 넘어갔다
    Inside,
    Unreachable {
        detail: String,
    },
    HttpFailed {
        status: u16,
    },
    /// 글이 아닌 응답 — 빈 글자면 형식 모름
    NotText {
        content_type: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum ClipOutcome {
    /// 만든 파일의 절대경로
    Added {
        path: String,
    },
    Refused {
        reason: ClipRefusal,
    },
}

impl ClipOutcome {
    fn refused(reason: ClipRefusal) -> Self {
        Self::Refused { reason }
    }
}

/// 자료를 만든 때 — 이름의 날짜와 `clipped` (UTC, 옛 판 `toISOString`)
#[derive(Debug, Clone, Copy)]
pub struct ClipTime(pub jiff::Timestamp);

impl ClipTime {
    pub fn now() -> Self {
        Self(jiff::Timestamp::now())
    }

    fn date(self) -> String {
        self.0.strftime("%Y-%m-%d").to_string()
    }

    fn iso(self) -> String {
        self.0.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
    }
}

static NOT_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").expect("slug pattern"));
static IMAGE_MARK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[IMAGE(?:: [^\]\n]*)?\]").expect("image mark pattern"));

/// 파일 이름 조각 — 글자·숫자 밖은 `-` 하나로, 앞뒤 `-` 는 뗀다. 비면 `fallback`(옛 판 `slugOf`)
pub fn slug_of(title: &str, fallback: &str) -> String {
    let slug = NOT_WORD.replace_all(title, "-");
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        fallback.to_string()
    } else {
        slug.to_string()
    }
}

/// 그림 자리표를 뺀 글 — 자리표(와 대체 텍스트)만 남은 문서는 글자가 없는 문서다
pub fn strip_image_marks(text: &str) -> String {
    IMAGE_MARK.replace_all(text, "").into_owned()
}

/// frontmatter 값 하나 — 줄바꿈을 접고, 평문으로 쓸 수 없으면 큰따옴표로 감싼다(옛 판 `yamlScalar`, npm yaml 규칙)
pub fn yaml_scalar(value: &str) -> String {
    let folded = Regex::new(r"[\r\n]+")
        .map(|re| re.replace_all(value, " ").into_owned())
        .unwrap_or_else(|_| value.to_string());
    let text = folded.trim();
    // 문서 경계 표식은 평문·따옴표 대신 블록으로 쓴다(npm yaml 과 같다)
    if text == "---" || text == "..." {
        return format!("|-\n  {text}");
    }
    if plain_ok(text) {
        return text.to_string();
    }
    // 큰따옴표가 들고 작은따옴표가 없으면 작은따옴표로 감싼다 — 작은따옴표 안에는 이스케이프가 없다
    if text.contains('"') && !text.contains('\'') {
        return format!("'{text}'");
    }
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\x{:02X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// YAML 1.2 core 스키마에서 글자 그대로 읽히는 평문인가
fn plain_ok(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "true" | "false" | "null" | "~" | ".nan" | ".inf" | "-.inf" | "+.inf"
    ) {
        return false;
    }
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^(?:[-+]?(?:[0-9][0-9_]*)?\.?[0-9]+(?:[eE][-+]?[0-9]+)?|0x[0-9a-fA-F]+|0o[0-7]+)$",
        )
        .expect("number pattern")
    });
    if NUMBER.is_match(text) {
        return false;
    }
    let first = text.chars().next().unwrap_or(' ');
    if "-?:,[]{}#&*!|>'\"%@`".contains(first) {
        // `-`·`?`·`:` 는 뒤에 글자가 붙으면 평문이 될 수 있지만 옛 판(npm yaml)도 따옴표를 붙인다
        let second = text.chars().nth(1);
        let plain_indicator = matches!(first, '-' | '?' | ':')
            && second.is_some_and(|c| !c.is_whitespace() && !",[]{}".contains(c));
        if !plain_indicator {
            return false;
        }
    }
    if text.contains(": ") || text.contains(" #") || text.ends_with(':') {
        return false;
    }
    !text
        .chars()
        // 탭은 평문에 둔다(npm yaml 과 같다)
        .any(|c| (c != '\t' && (c as u32) < 0x20) || c == '\u{7f}' || c == '\u{feff}')
}

/// 보관함 안 `Clippings/<name>` 인가 — 밖·숨은 자리·이상한 이름은 거절한다
fn inside_clippings(vault: &Path, name: &str) -> bool {
    !name.contains('/')
        && doki_vault::resolve_in_vault(vault, &format!("Clippings/{name}")).is_some()
}

/// 같은 이름이 있으면 `-1`·`-2` 를 붙여 빈 파일로 먼저 맡는다 — 두 창이 겹쳐 눌러도 덮어쓰지 않는다(옛 판 `claimUniquePath`)
pub fn claim_unique_path(dir: &Path, name: &str) -> io::Result<PathBuf> {
    let (stem, ext) = match name.strip_suffix(".md") {
        Some(stem) => (stem, ".md"),
        None => (name, ""),
    };
    for n in 0u32.. {
        let candidate = if n == 0 {
            dir.join(name)
        } else {
            dir.join(format!("{stem}-{n}{ext}"))
        };
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => return Ok(candidate),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
    }
    unreachable!("u32 names run out")
}

fn clippings_dir(vault: &Path) -> io::Result<PathBuf> {
    let dir = vault.join("Clippings");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn write_clipping(
    vault: &Path,
    slug: &str,
    title: &str,
    source: &str,
    body: &str,
    at: ClipTime,
) -> ClipOutcome {
    let name = format!("{}-{slug}.md", at.date());
    if !inside_clippings(vault, &name) {
        return ClipOutcome::refused(ClipRefusal::BadTitle);
    }
    // 제목·출처는 외부 입력이다 — 줄바꿈이나 `---` 로 frontmatter 를 끝내거나 키를 더하지 못하게 YAML 스칼라로 쓴다
    let frontmatter = format!(
        "---\ntitle: {}\nsource: {}\nclipped: {}\n---\n\n",
        yaml_scalar(title),
        yaml_scalar(source),
        at.iso()
    );
    let written = clippings_dir(vault)
        .and_then(|dir| claim_unique_path(&dir, &name))
        .and_then(|dest| {
            let mut file = fs::File::create(&dest)?;
            file.write_all(frontmatter.as_bytes())?;
            file.write_all(body.as_bytes())?;
            Ok(dest)
        });
    match written {
        Ok(dest) => ClipOutcome::Added {
            path: dest.to_string_lossy().into_owned(),
        },
        Err(err) => {
            eprintln!("[doki-clip] could not write a clipping: {err}");
            ClipOutcome::refused(ClipRefusal::FileUnreadable)
        }
    }
}

fn old_format(ext: &str) -> bool {
    matches!(ext, ".xls" | ".doc" | ".ppt")
}

/// 끌어다 놓은 파일 하나를 넣는다
pub fn add_file(vault: &Path, src: &Path, at: ClipTime) -> ClipOutcome {
    let name = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = Path::new(&name)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    if old_format(&ext) {
        return ClipOutcome::refused(ClipRefusal::OldFormat { ext });
    }
    if !CLIP_FILE_TYPES.contains(&ext.as_str()) {
        return ClipOutcome::refused(ClipRefusal::Unsupported { ext });
    }
    // 통째로 메모리에 올리는 길이다 — 크기부터 본다. 드롭 뒤 지워졌으면 거절
    let Ok(meta) = fs::metadata(src) else {
        return ClipOutcome::refused(ClipRefusal::GoneAfterDrop);
    };
    if meta.len() > MAX_CLIP_FILE_BYTES as u64 {
        return ClipOutcome::refused(ClipRefusal::TooBig);
    }
    let title = name[..name.len() - ext.len()].to_string();
    match ext.as_str() {
        ".txt" => match fs::read(src) {
            Ok(raw) => {
                let text = String::from_utf8_lossy(&raw);
                write_clipping(
                    vault,
                    &slug_of(&title, "note"),
                    &title,
                    &name,
                    &cap_text(&text),
                    at,
                )
            }
            Err(_) => ClipOutcome::refused(ClipRefusal::FileUnreadable),
        },
        ".md" | ".markdown" => copy_note(vault, src, &title),
        _ => document(vault, src, &ext, &title, &name, at),
    }
}

/// .md·.markdown 은 그대로 `Clippings/<이름>.md` 로 — 이름은 바깥 파일명이라 보관함 안인지 먼저 본다
fn copy_note(vault: &Path, src: &Path, title: &str) -> ClipOutcome {
    let name = format!("{title}.md");
    if !inside_clippings(vault, &name) {
        return ClipOutcome::refused(ClipRefusal::BadFileName);
    }
    let copied = clippings_dir(vault)
        .and_then(|dir| claim_unique_path(&dir, &name))
        .and_then(|dest| fs::copy(src, &dest).map(|_| dest));
    match copied {
        Ok(dest) => ClipOutcome::Added {
            path: dest.to_string_lossy().into_owned(),
        },
        Err(_) => ClipOutcome::refused(ClipRefusal::FileUnreadable),
    }
}

fn document(
    vault: &Path,
    src: &Path,
    ext: &str,
    title: &str,
    name: &str,
    at: ClipTime,
) -> ClipOutcome {
    let Ok(bytes) = fs::read(src) else {
        return ClipOutcome::refused(ClipRefusal::FileUnreadable);
    };
    let format = Format::from_extension(ext.trim_start_matches('.')).expect("listed document type");
    let extracted = format.extract(&bytes);
    let refusal = |err: &ClipError, unreadable: ClipRefusal| match err {
        ClipError::FileTooLarge(_) => ClipRefusal::TooBig,
        ClipError::ZipTooLarge => ClipRefusal::ZipTooLarge,
        ClipError::Hwp3 => ClipRefusal::Hwp3,
        _ => unreadable,
    };
    let (text, fallback) = match (format, extracted) {
        (Format::Pdf, Err(err)) => {
            eprintln!("[doki-clip] PDF read failed {}: {err}", src.display());
            return ClipOutcome::refused(refusal(&err, ClipRefusal::PdfUnreadable));
        }
        (Format::Pdf, Ok(found)) => {
            if found.text.is_empty() {
                // 스캔한 이미지 PDF — 글자가 없다
                return ClipOutcome::refused(ClipRefusal::PdfNoText);
            }
            (found.text, "document")
        }
        (Format::Xlsx, Err(err)) => {
            eprintln!("[doki-clip] xlsx read failed {}: {err}", src.display());
            return ClipOutcome::refused(refusal(&err, ClipRefusal::XlsxUnreadable));
        }
        (Format::Xlsx, Ok(found)) => {
            if found.text.is_empty() {
                return ClipOutcome::refused(ClipRefusal::XlsxEmpty);
            }
            (found.text, "sheet")
        }
        (kind, Err(err)) => {
            eprintln!("[doki-clip] document read failed {}: {err}", src.display());
            let doc = match kind {
                Format::Docx => DocKind::Word,
                Format::Pptx => DocKind::Ppt,
                _ => DocKind::Hwp,
            };
            return ClipOutcome::refused(refusal(&err, ClipRefusal::Damaged { doc }));
        }
        (_, Ok(found)) => {
            // 그림 자리표(와 대체 텍스트)만 남은 문서는 글자가 없는 문서다
            if strip_image_marks(&found.text).trim().is_empty() {
                return ClipOutcome::refused(if found.images > 0 {
                    ClipRefusal::DocImagesOnly
                } else {
                    ClipRefusal::DocNoText
                });
            }
            (found.text, "document")
        }
    };
    write_clipping(
        vault,
        &slug_of(title, fallback),
        title,
        name,
        &format!("{text}\n"),
        at,
    )
}

/// http(s) 주소만 — 아니면 None
fn web_url_of(raw: &str) -> Option<Url> {
    Url::parse(raw.trim())
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
}

/// 붙여 넣은 주소 하나를 받아 넣는다 — 안쪽 주소로 넘어가는 것을 막는다. 사내 주소를 직접 넣었으면 그 호스트만 읽는다
pub fn add_url(vault: &Path, raw: &str, at: ClipTime) -> ClipOutcome {
    add_url_judged(vault, raw, at, is_inside)
}

/// `add_url` 의 안쪽 주소 판정을 갈아 끼운 판 — 시험 서버(127.0.0.1)를 바깥으로 치고 넘어간 곳만 막아 보려고
pub fn add_url_judged(
    vault: &Path,
    raw: &str,
    at: ClipTime,
    inside: fn(IpAddr) -> bool,
) -> ClipOutcome {
    let Some(url) = web_url_of(raw) else {
        return ClipOutcome::refused(ClipRefusal::NotWebAddress);
    };
    let limits = PageLimits {
        silence: PAGE_SILENCE,
        max_bytes: MAX_PAGE_BYTES,
        refuse: Some(inside),
        trust_start: starts_inside(&url, inside),
    };
    add_fetched(vault, &url, fetch_page(&url, &limits), at)
}

/// 웹 탭이 읽어 준 그려진 html 을 넣는다(옛 판 `addPage`) — 서버에서 다시 받지 않아 로그인 뒤 페이지도 담긴다.
/// `raw` 는 탭이 지금 보는 주소(상대 링크의 기준·출처). html 바이트가 상한을 넘으면 거절한다
pub fn add_page(vault: &Path, raw: &str, html: &str, at: ClipTime) -> ClipOutcome {
    let Some(url) = web_url_of(raw) else {
        return ClipOutcome::refused(ClipRefusal::NotWebAddress);
    };
    if html.len() as u64 > MAX_PAGE_BYTES {
        return ClipOutcome::refused(ClipRefusal::PageTooBig {
            megabytes: (MAX_PAGE_BYTES / 1024 / 1024) as u32,
        });
    }
    let page = Page::Fetched {
        status: 200,
        content_type: "text/html".into(),
        charset: Some("utf-8".into()),
        body: html.as_bytes().to_vec(),
        url: url.clone(),
    };
    add_fetched(vault, &url, page, at)
}

/// 받은 응답을 넣는다 — 받기와 나눠 둔 것은 시험이 가짜 응답으로 부르기 위해서다
pub fn add_fetched(vault: &Path, url: &Url, page: Page, at: ClipTime) -> ClipOutcome {
    let (status, content_type, charset, body) = match page {
        Page::Failed { failure, detail } => {
            return ClipOutcome::refused(match failure {
                PageFailure::Silent => ClipRefusal::Silent,
                PageFailure::Redirects => ClipRefusal::Redirects,
                PageFailure::TooBig => ClipRefusal::PageTooBig {
                    megabytes: (MAX_PAGE_BYTES / 1024 / 1024) as u32,
                },
                PageFailure::Timeout => ClipRefusal::Timeout,
                PageFailure::Inside => ClipRefusal::Inside,
                PageFailure::Unreachable => ClipRefusal::Unreachable { detail },
            });
        }
        Page::Fetched {
            status,
            content_type,
            charset,
            body,
            ..
        } => (status, content_type, charset, body),
    };
    if status != 200 {
        return ClipOutcome::refused(ClipRefusal::HttpFailed { status });
    }
    if !PAGE_TYPES.contains(&content_type.as_str()) {
        return ClipOutcome::refused(ClipRefusal::NotText { content_type });
    }
    let html = content_type == "text/html";
    let text = decode_page(&body, charset.as_deref(), html);
    let (title, body) = if html {
        match crate::web::page(text.as_bytes(), Some(url.as_str())) {
            Ok(found) => found,
            Err(err) => {
                eprintln!("[doki-clip] page conversion failed {url}: {err}");
                return ClipOutcome::refused(ClipRefusal::Unreachable {
                    detail: err.to_string(),
                });
            }
        }
    } else {
        (url.host_str().unwrap_or("").to_string(), text)
    };
    write_clipping(
        vault,
        &slug_of(&title, "clipping"),
        &title,
        url.as_str(),
        &body,
        at,
    )
}
