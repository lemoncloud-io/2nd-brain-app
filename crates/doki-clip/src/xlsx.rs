//! xlsx → 글. 시트마다 `## 시트명` + GFM 표(첫 행이 머리). Electron 판 `xlsx-text.ts` 와 같은 모양.
//! calamine 이 읽는다. 풀기 전에 전 항목을 상한 안에서 풀어 본다(calamine 은 상한이 없다).
//! ui-hangul-ignore: 개발자 주석

use std::io::Cursor;

use calamine::{Data, Reader, Xlsx};

use crate::markdown::{CLIP_TEXT_LIMIT, cap_text, gfm_cell, gfm_row};
use crate::zipped::{ZIP_INFLATE_LIMIT, unzip_within};
use crate::{ClipError, Extracted};

/// 엑셀 일련번호(1900 체계) → YYYY-MM-DD
fn excel_date(serial: f64) -> String {
    let days = serial.floor() as i64 - 25569; // 1970-01-01 기준
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

fn cell(value: &Data) -> String {
    match value {
        Data::Empty | Data::Error(_) => String::new(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => number(*f),
        Data::Bool(b) => b.to_string(),
        Data::String(s) => gfm_cell(s),
        Data::DateTime(dt) => excel_date(dt.as_f64()),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.chars().take(10).collect(),
    }
}

// ui-hangul-ignore: 보관함에 남는 자료 본문 끝 표식(D8)
fn cut_note(kept: usize, sheets_left: usize) -> String {
    let rest = if sheets_left > 0 {
        format!(", 뒤 시트 {sheets_left}개는 옮기지 못했다")
    } else {
        String::new()
    };
    format!("(앞 {kept}행만 옮겼다{rest} — 전체는 원본 파일에 그대로 있다)")
}

pub fn extract(bytes: &[u8]) -> Result<Extracted, ClipError> {
    unzip_within(bytes, |_| true, ZIP_INFLATE_LIMIT)?;
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).map_err(ClipError::malformed)?;
    let mut filled = Vec::new();
    for name in book.sheet_names() {
        let range = book.worksheet_range(&name).map_err(ClipError::malformed)?;
        let (row0, col0) = range.start().unwrap_or((0, 0));
        let rows: Vec<Vec<String>> = range
            .rows()
            .map(|r| {
                let mut cells: Vec<String> = vec![String::new(); col0 as usize];
                cells.extend(r.iter().map(cell));
                while cells.last().is_some_and(String::is_empty) {
                    cells.pop();
                }
                cells
            })
            .collect();
        let mut rows: Vec<Vec<String>> = std::iter::repeat_n(Vec::new(), row0 as usize)
            .chain(rows)
            .collect();
        while rows.last().is_some_and(|r| r.iter().all(String::is_empty)) {
            rows.pop();
        }
        if rows.iter().any(|r| r.iter().any(|c| !c.is_empty())) {
            filled.push((name, rows));
        }
    }
    let mut blocks = Vec::new();
    let mut length = 0usize;
    let total = filled.len();
    for (index, (sheet, rows)) in filled.into_iter().enumerate() {
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        let name = gfm_cell(&sheet);
        // ui-hangul-ignore: 보관함에 남는 자료 본문 제목(D8)
        let name = if name.is_empty() {
            "시트".to_string()
        } else {
            name
        };
        let head = [
            format!("## {name}"),
            String::new(),
            gfm_row(&rows[0], width),
            gfm_row(&vec!["---".to_string(); width], width),
        ];
        let head_len = head.join("\n").chars().count();
        let sheets_left = total - index - 1;
        if length + head_len > CLIP_TEXT_LIMIT {
            blocks.push(cut_note(0, sheets_left + 1));
            break;
        }
        let mut lines: Vec<String> = head.to_vec();
        length += head_len + 2;
        let mut cut = false;
        for (kept, r) in rows.iter().skip(1).enumerate() {
            let line = gfm_row(r, width);
            if length + line.chars().count() + 1 > CLIP_TEXT_LIMIT {
                lines.push(String::new());
                lines.push(cut_note(kept, sheets_left));
                cut = true;
                break;
            }
            length += line.chars().count() + 1;
            lines.push(line);
        }
        blocks.push(lines.join("\n"));
        if cut {
            break;
        }
    }
    Ok(Extracted {
        text: cap_text(&blocks.join("\n\n")),
        images: 0,
    })
}
