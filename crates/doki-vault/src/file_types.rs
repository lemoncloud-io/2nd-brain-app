//! 보관함 파일 확장자 정본 — 어떤 종류로 보여 주고 어떤 Content-Type 으로 서브하나(Electron 판 `shared/vault-file-types.ts`).
//! 표는 TS 와 같은 공유 픽스처(`tests/fixtures/file-types.json`)로 대조한다. ui-hangul-ignore: 개발자 주석

use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum FileKind {
    Markdown,
    Text,
    Image,
    Audio,
    Video,
    Pdf,
    Json,
    Html,
    Code,
    Base,
    Canvas,
    Office,
    Other,
}

impl FileKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Text => "text",
            Self::Image => "image",
            Self::Audio => "audio",
            Self::Video => "video",
            Self::Pdf => "pdf",
            Self::Json => "json",
            Self::Html => "html",
            Self::Code => "code",
            Self::Base => "base",
            Self::Canvas => "canvas",
            Self::Office => "office",
            Self::Other => "other",
        }
    }
}

const MD: &str = "text/markdown; charset=utf-8";
// json·html·코드는 글자로만 내준다 — 볼트 html 이 실행 가능한 문서로 서브되면 그 글이 곧 페이지가 된다
const PLAIN: &str = "text/plain; charset=utf-8";

/// mime 이 없는 종류는 `vault://` 로 서브하지 않는다 — .base 는 IPC, 워드·파워포인트는 `?preview` 로
const TYPES: &[(&str, FileKind, Option<&str>)] = &[
    (".md", FileKind::Markdown, Some(MD)),
    (".markdown", FileKind::Markdown, Some(MD)),
    (".mdx", FileKind::Markdown, Some(MD)),
    (".txt", FileKind::Text, Some(PLAIN)),
    (".avif", FileKind::Image, Some("image/avif")),
    (".bmp", FileKind::Image, Some("image/bmp")),
    (".gif", FileKind::Image, Some("image/gif")),
    (".jpeg", FileKind::Image, Some("image/jpeg")),
    (".jpg", FileKind::Image, Some("image/jpeg")),
    (".png", FileKind::Image, Some("image/png")),
    (".svg", FileKind::Image, Some("image/svg+xml")),
    (".webp", FileKind::Image, Some("image/webp")),
    (".3gp", FileKind::Audio, Some("audio/3gpp")),
    (".flac", FileKind::Audio, Some("audio/flac")),
    (".m4a", FileKind::Audio, Some("audio/mp4")),
    (".mp3", FileKind::Audio, Some("audio/mpeg")),
    (".ogg", FileKind::Audio, Some("audio/ogg")),
    (".wav", FileKind::Audio, Some("audio/wav")),
    (".mkv", FileKind::Video, Some("video/x-matroska")),
    (".mov", FileKind::Video, Some("video/quicktime")),
    (".mp4", FileKind::Video, Some("video/mp4")),
    (".ogv", FileKind::Video, Some("video/ogg")),
    (".webm", FileKind::Video, Some("video/webm")),
    (".pdf", FileKind::Pdf, Some("application/pdf")),
    (".json", FileKind::Json, Some(PLAIN)),
    (".htm", FileKind::Html, Some(PLAIN)),
    (".html", FileKind::Html, Some(PLAIN)),
    (".base", FileKind::Base, None),
    (".canvas", FileKind::Canvas, None),
    (".docx", FileKind::Office, None),
    (".pptx", FileKind::Office, None),
];

/// 코드로 읽는 확장자 — 실행되지 않게 text/plain 으로만 서브한다
const CODE_EXTS: &[&str] = &[
    ".js", ".mjs", ".cjs", ".jsx", ".ts", ".mts", ".cts", ".tsx", ".sql", ".css", ".scss", ".less",
    ".xml", ".yml", ".yaml", ".toml", ".ini", ".cfg", ".conf", ".csv", ".tsv", ".jsonl", ".ndjson",
    ".diff", ".patch", ".log", ".sh", ".bash", ".zsh", ".py", ".rb", ".php", ".java", ".c", ".h",
    ".cpp", ".hpp", ".cc", ".go", ".rs", ".swift", ".kt", ".kts", ".vue", ".svelte", ".r", ".lua",
    ".pl", ".ps1",
];

/// 소문자 확장자(`.png`) — 점이 없거나 이름이 점으로 시작하면 빈 문자열
pub fn ext_of(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 => name[dot..].to_lowercase(),
        _ => String::new(),
    }
}

fn lookup(path: &str) -> Option<(FileKind, Option<&'static str>)> {
    let ext = ext_of(path);
    if let Some((_, kind, mime)) = TYPES.iter().find(|(e, _, _)| *e == ext) {
        return Some((*kind, *mime));
    }
    CODE_EXTS
        .contains(&ext.as_str())
        .then_some((FileKind::Code, Some(PLAIN)))
}

pub fn file_kind(path: &str) -> FileKind {
    lookup(path).map_or(FileKind::Other, |(kind, _)| kind)
}

/// `vault://` 가 서브할 수 있는 형식이면 Content-Type
pub fn mime_of(path: &str) -> Option<&'static str> {
    lookup(path).and_then(|(_, mime)| mime)
}

/// 글자로 읽는 종류 — 기록(버전 목록·줄 비교)을 볼 수 있다
pub fn is_text_file(path: &str) -> bool {
    matches!(
        file_kind(path),
        FileKind::Markdown | FileKind::Text | FileKind::Code | FileKind::Json | FileKind::Html
    )
}

/// 통째로 읽지 않고 구간으로 내주는 종류 — 영상·소리는 수백 MB 가 되고 탐색이 필요하다
pub fn is_streamed(path: &str) -> bool {
    matches!(file_kind(path), FileKind::Audio | FileKind::Video)
}
