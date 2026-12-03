//! HWP 5.0 바이너리(CFB) → 글. 한컴 "한글문서파일형식 5.0" 레코드를 직접 걷는다:
//! FileHeader(압축·암호 플래그) → BodyText/SectionN(raw deflate) → 레코드(tag 10bit | level 10bit | size 12bit).
//! 문단 = PARA_HEADER(66) 뒤 PARA_TEXT(67, UTF-16LE). 표 칸 안 문단도 문서 순서대로 한 블록씩 나온다.
//! 그림(SHAPE_COMPONENT_PICTURE, 85)은 `[IMAGE]` 자리표.
//! hwpers 0.5 는 PARA_HEADER(0x42)를 SectionDefine 으로 읽어 첫 문단을 버려서 쓰지 않는다(스파이크 B 기록).
//! ui-hangul-ignore: 개발자 주석

use std::io::{Cursor, Read};

use crate::markdown::{cap_text, image_mark};
use crate::{ClipError, Extracted, MAX_CLIP_FILE_BYTES};

const HWP3_SIGNATURE: &[u8] = b"HWP Document File V3";
const HWP5_SIGNATURE: &[u8] = b"HWP Document File";
const TAG_PARA_TEXT: u16 = 67;
const TAG_SHAPE_COMPONENT_PICTURE: u16 = 85;
/// 섹션 하나를 풀어 놓을 상한 — 압축 스트림은 작은 파일이 크게 부풀 수 있다
const SECTION_INFLATE_LIMIT: u64 = 64 * 1024 * 1024;

pub fn extract(bytes: &[u8]) -> Result<Extracted, ClipError> {
    if bytes.starts_with(HWP3_SIGNATURE) {
        return Err(ClipError::Hwp3);
    }
    // cfb 크레이트가 깨진 입력에서 패닉해도 앱이 죽지 않게
    std::panic::catch_unwind(|| read(bytes))
        .map_err(|_| ClipError::Malformed("HWP reader panicked".into()))?
}

fn read(bytes: &[u8]) -> Result<Extracted, ClipError> {
    let padded = pad_cfb(bytes);
    let mut file =
        cfb::CompoundFile::open(Cursor::new(padded.as_ref())).map_err(ClipError::malformed)?;
    let header = read_stream(&mut file, "/FileHeader", 256)?;
    if !header.starts_with(HWP5_SIGNATURE) || header.len() < 40 {
        return Err(ClipError::Malformed("not an HWP 5.0 file".into()));
    }
    let props = u32::from_le_bytes([header[36], header[37], header[38], header[39]]);
    let compressed = props & 1 != 0;
    if props & 0b110 != 0 {
        // 암호(bit1)·배포용(bit2) 문서는 본문이 암호화돼 있다
        return Err(ClipError::Malformed("encrypted or distribution HWP".into()));
    }
    // BodyText 안은 SectionN 스트림뿐이다 — 다른 것이 있으면 모르는 모양이라 부분 글을 내지 않는다
    let mut sections: Vec<(u32, String)> = file
        .read_storage("/BodyText")
        .map_err(ClipError::malformed)?
        .map(|e| {
            let n = e
                .name()
                .strip_prefix("Section")
                .and_then(|n| n.parse().ok())
                .ok_or_else(|| ClipError::Malformed(format!("HWP BodyText has {}", e.name())))?;
            Ok((n, e.path().to_string_lossy().into_owned()))
        })
        .collect::<Result<_, ClipError>>()?;
    sections.sort_by_key(|(n, _)| *n);
    if sections.is_empty() {
        return Err(ClipError::Malformed("HWP has no body section".into()));
    }
    let mut blocks = Vec::new();
    let mut images = 0;
    for (_, path) in sections {
        let raw = read_stream(&mut file, &path, MAX_CLIP_FILE_BYTES as u64)?;
        let data = if compressed { inflate(&raw)? } else { raw };
        walk(&data, &mut blocks, &mut images)?;
    }
    Ok(Extracted {
        text: cap_text(&blocks.join("\n\n")),
        images,
    })
}

fn read_stream<F: Read + std::io::Seek>(
    file: &mut cfb::CompoundFile<F>,
    path: &str,
    limit: u64,
) -> Result<Vec<u8>, ClipError> {
    let stream = file.open_stream(path).map_err(ClipError::malformed)?;
    let mut buf = Vec::new();
    stream
        .take(limit)
        .read_to_end(&mut buf)
        .map_err(ClipError::malformed)?;
    Ok(buf)
}

fn inflate(raw: &[u8]) -> Result<Vec<u8>, ClipError> {
    let mut out = Vec::new();
    flate2::read::DeflateDecoder::new(raw)
        .take(SECTION_INFLATE_LIMIT + 1)
        .read_to_end(&mut out)
        .map_err(ClipError::malformed)?;
    if out.len() as u64 > SECTION_INFLATE_LIMIT {
        return Err(ClipError::ZipTooLarge);
    }
    Ok(out)
}

fn walk(data: &[u8], blocks: &mut Vec<String>, images: &mut usize) -> Result<(), ClipError> {
    let mut at = 0usize;
    while at + 4 <= data.len() {
        let head = u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        at += 4;
        let tag = (head & 0x3ff) as u16;
        let mut size = (head >> 20) as usize;
        if size == 0xfff {
            if at + 4 > data.len() {
                return Err(ClipError::Malformed(
                    "HWP record size runs past the stream".into(),
                ));
            }
            size =
                u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as usize;
            at += 4;
        }
        let Some(body) = data.get(at..at.saturating_add(size)) else {
            return Err(ClipError::Malformed(
                "HWP record runs past the stream".into(),
            ));
        };
        at += size;
        match tag {
            TAG_PARA_TEXT => {
                let text = para_text(body);
                if !text.is_empty() {
                    blocks.push(text);
                }
            }
            TAG_SHAPE_COMPONENT_PICTURE => {
                *images += 1;
                blocks.push(image_mark(None));
            }
            _ => {}
        }
    }
    Ok(())
}

/// PARA_TEXT 의 UTF-16LE — 제어 문자는 규격의 길이대로 건너뛴다(인라인·확장 제어는 8 WCHAR)
fn para_text(body: &[u8]) -> String {
    let units: Vec<u16> = body
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let mut out: Vec<u16> = Vec::with_capacity(units.len());
    let mut i = 0;
    while i < units.len() {
        let c = units[i];
        match c {
            // 문자 제어(1 WCHAR): 줄 나눔·문단 끝·하이픈·묶음 빈칸·고정폭 빈칸
            10 => out.push(u16::from(b'\n')),
            13 => {}
            24 => out.push(u16::from(b'-')),
            30 | 31 => out.push(u16::from(b' ')),
            0 | 25..=29 => {}
            // 탭은 인라인 제어(8 WCHAR)
            9 => {
                out.push(u16::from(b' '));
                i += 7;
            }
            // 나머지 인라인·확장 제어(표·그림·필드…)는 8 WCHAR
            1..=8 | 11 | 12 | 14..=23 => i += 7,
            _ => out.push(c),
        }
        i += 1;
    }
    String::from_utf16_lossy(&out).trim().to_string()
}

/// CFB 마지막 FAT 섹터가 가리키는 칸만큼 파일 끝을 빈 섹터로 채운다.
/// cfb 크레이트는 "FAT 칸 수 > 파일 섹터 수" 를 검증 단계와 무관하게 거절하는데, 끝을 자른 채 쓰는 작성기가 있다 —
/// Electron 판 테스트 빌더(js cfb)가 만든 HWP 가 그렇다. 빈 섹터(FREESECT)는 내용이 아니다.
fn pad_cfb(bytes: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    const SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    if bytes.len() < 512 || bytes[..8] != SIGNATURE {
        return bytes.into();
    }
    let shift = u16::from_le_bytes([bytes[30], bytes[31]]);
    if shift != 9 && shift != 12 {
        return bytes.into();
    }
    let sector = 1usize << shift;
    let fat_sectors = u32::from_le_bytes([bytes[44], bytes[45], bytes[46], bytes[47]]) as usize;
    let needed = fat_sectors
        .saturating_mul(sector / 4)
        .saturating_add(1)
        .saturating_mul(sector);
    if needed <= bytes.len() || needed > MAX_CLIP_FILE_BYTES {
        return bytes.into();
    }
    let mut out = bytes.to_vec();
    out.resize(needed, 0);
    out.into()
}

#[cfg(test)]
mod tests {
    use super::para_text;

    fn le(units: &[u16]) -> Vec<u8> {
        units.iter().flat_map(|u| u.to_le_bytes()).collect()
    }

    #[test]
    fn extended_controls_take_eight_units_and_text_survives() {
        // 표 자리(11) 뒤 7 WCHAR 는 제어 정보다 — 글자로 새면 안 된다
        let mut units = vec![11, 0x6c74, 0x2062, 0, 0, 0, 0, 11];
        units.extend("표 뒤 글".encode_utf16());
        units.push(13);
        assert_eq!(para_text(&le(&units)), "표 뒤 글");
    }

    #[test]
    fn tab_and_line_break() {
        let mut units: Vec<u16> = "가".encode_utf16().collect();
        units.extend([9, 0, 0, 0, 0, 0, 0, 9]);
        units.extend("나".encode_utf16());
        units.push(10);
        units.extend("다".encode_utf16());
        assert_eq!(para_text(&le(&units)), "가 나\n다");
    }
}
