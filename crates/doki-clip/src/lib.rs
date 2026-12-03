//! 자료 넣기 변환기 — 문서 바이트를 위키화 에이전트가 읽는 markdown 글로 바꾼다.
//! Electron 판 `src/main/clip/*-text.ts` 의 Rust 판. 스파이크 B 는 같은 코퍼스(test/fixtures/corpus)로 유사도를 잰다.
//! ui-hangul-ignore: 개발자 주석

mod docx;
pub mod fetch;
mod hwp;
mod hwpx;
mod markdown;
mod pdf;
mod pptx;
pub mod preview;
pub mod service;
mod web;
mod xlsx;
mod xml;
mod zipped;

pub use markdown::{
    CLIP_CUT_NOTE, CLIP_TEXT_LIMIT, cap_text, gfm_cell, gfm_row, gfm_table, image_mark,
};
pub use zipped::ZIP_INFLATE_LIMIT;

/// 끌어다 놓은 파일 하나의 상한 — Electron 판 `MAX_CLIP_FILE_BYTES` 와 같다
pub const MAX_CLIP_FILE_BYTES: usize = 200 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Hwp,
    Hwpx,
    Docx,
    Xlsx,
    Pptx,
    Web,
}

impl Format {
    /// 확장자(점 없이, 대소문자 무시)로 형식을 고른다
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "pdf" => Some(Self::Pdf),
            "hwp" => Some(Self::Hwp),
            "hwpx" => Some(Self::Hwpx),
            "docx" => Some(Self::Docx),
            "xlsx" => Some(Self::Xlsx),
            "pptx" => Some(Self::Pptx),
            "html" | "htm" => Some(Self::Web),
            _ => None,
        }
    }
}

/// 뽑은 글과 그림 자리 수
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extracted {
    pub text: String,
    pub images: usize,
}

/// 렌더러가 사전으로 문구를 만드는 오류 코드 — 원문은 `detail` 에
#[derive(Debug, thiserror::Error)]
pub enum ClipError {
    #[error("file too large: {0} bytes")]
    FileTooLarge(usize),
    #[error("zip inflates past the limit")]
    ZipTooLarge,
    #[error("HWP 3.0 documents are not supported")]
    Hwp3,
    #[error("document type declarations are refused: {0}")]
    Doctype(String),
    #[error("could not read the document: {0}")]
    Malformed(String),
}

impl ClipError {
    pub(crate) fn malformed(err: impl std::fmt::Display) -> Self {
        Self::Malformed(err.to_string())
    }
}

/// 형식 하나를 읽는 쪽 — 형식마다 크레이트를 바꿔 끼울 수 있게 한 모양으로 둔다(플랜 Seams)
pub trait Extractor {
    fn extract(&self, bytes: &[u8]) -> Result<Extracted, ClipError>;
}

impl Extractor for Format {
    fn extract(&self, bytes: &[u8]) -> Result<Extracted, ClipError> {
        if bytes.len() > MAX_CLIP_FILE_BYTES {
            return Err(ClipError::FileTooLarge(bytes.len()));
        }
        match self {
            Self::Pdf => pdf::extract(bytes),
            Self::Hwp => hwp::extract(bytes),
            Self::Hwpx => hwpx::extract(bytes),
            Self::Docx => docx::extract(bytes),
            Self::Xlsx => xlsx::extract(bytes),
            Self::Pptx => pptx::extract(bytes),
            Self::Web => web::extract(bytes, None),
        }
    }
}

/// 받은 웹 페이지 HTML — 주소가 있으면 상대 링크를 그 기준으로 푼다
pub fn extract_web(html: &[u8], url: Option<&str>) -> Result<Extracted, ClipError> {
    web::extract(html, url)
}
