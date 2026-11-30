//! PDF → 글. pdf_oxide 가 쪽마다 글을 뽑는다. 스캔 이미지 PDF 는 글자가 없어 빈 글이다.
//! 파서가 깨진 입력에서 패닉해도 앱(명령 스레드)이 죽지 않게 열기·쪽 수·쪽별 추출을 한 `catch_unwind` 로 감싼다.
//! ui-hangul-ignore: 개발자 주석

use crate::markdown::cap_text;
use crate::{ClipError, Extracted};

fn pages(bytes: &[u8]) -> Result<Vec<String>, ClipError> {
    let doc = pdf_oxide::PdfDocument::from_bytes(bytes.to_vec()).map_err(ClipError::malformed)?;
    let count = doc.page_count().map_err(ClipError::malformed)?;
    let mut pages = Vec::new();
    for page in 0..count {
        let text = doc.extract_text(page).map_err(ClipError::malformed)?;
        let text = text
            .lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string();
        if !text.is_empty() {
            pages.push(text);
        }
    }
    Ok(pages)
}

pub fn extract(bytes: &[u8]) -> Result<Extracted, ClipError> {
    if !bytes.starts_with(b"%PDF-") {
        return Err(ClipError::Malformed("not a PDF".into()));
    }
    let pages = std::panic::catch_unwind(|| pages(bytes))
        .map_err(|_| ClipError::Malformed("PDF parser panicked".into()))??;
    Ok(Extracted {
        text: cap_text(&pages.join("\n\n")),
        images: 0,
    })
}
