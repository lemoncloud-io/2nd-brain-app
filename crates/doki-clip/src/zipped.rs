//! zip 계열 문서(HWPX·xlsx·docx·pptx)를 상한 안에서 푼다 — 선언 크기를 믿지 않고 실제로 풀며 센다
//! ui-hangul-ignore: 개발자 주석

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use crate::ClipError;

/// 압축 해제 뒤 합계 상한 — Electron 판 `ZIP_INFLATE_LIMIT` 과 같다
pub const ZIP_INFLATE_LIMIT: u64 = 32 * 1024 * 1024;

/// 고른 항목만 푼다 — 고르지 않은 항목(그림 등)은 풀지도 세지도 않는다
pub fn unzip_within(
    data: &[u8],
    want: impl Fn(&str) -> bool,
    limit: u64,
) -> Result<BTreeMap<String, Vec<u8>>, ClipError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(ClipError::malformed)?;
    let mut out = BTreeMap::new();
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(ClipError::malformed)?;
        // 이름을 못 읽는 항목은 고를 수도 없다 — 문서 전체를 버리지 않고 건너뛴다
        let Ok(name) = entry.name().map(|n| n.to_string()) else {
            continue;
        };
        if entry.is_dir() || !want(&name) {
            continue;
        }
        let mut buf = Vec::new();
        let left = limit.saturating_sub(total);
        entry
            .take(left + 1)
            .read_to_end(&mut buf)
            .map_err(ClipError::malformed)?;
        total += buf.len() as u64;
        if total > limit {
            return Err(ClipError::ZipTooLarge);
        }
        out.insert(name, buf);
    }
    Ok(out)
}

pub fn utf8(bytes: &[u8], what: &str) -> Result<String, ClipError> {
    String::from_utf8(bytes.to_vec()).map_err(|e| ClipError::Malformed(format!("{what}: {e}")))
}
