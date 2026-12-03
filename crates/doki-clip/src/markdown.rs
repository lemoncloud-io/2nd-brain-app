//! 변환기가 같이 쓰는 상한·그림 자리표·GFM 표 — Electron 판 `clip-text.ts` 와 같은 규칙
//! ui-hangul-ignore: 개발자 주석

/// 한 자료에서 뽑을 글자 상한(UTF-16 단위가 아니라 글자 단위 — Rust 쪽은 char 로 센다)
pub const CLIP_TEXT_LIMIT: usize = 120_000;

// ui-hangul-ignore: 보관함에 남는 자료 본문 끝 표식(D8)
pub const CLIP_CUT_NOTE: &str =
    "(이 문서는 너무 길어 앞부분만 옮겼다 — 전체는 원본 파일에 그대로 있다)";

pub fn cap_text(all: &str) -> String {
    if all.chars().count() <= CLIP_TEXT_LIMIT {
        return all.to_string();
    }
    let head: String = all.chars().take(CLIP_TEXT_LIMIT).collect();
    format!("{head}\n\n---\n\n{CLIP_CUT_NOTE}")
}

const IMAGE_ALT_LIMIT: usize = 200;

/// 그림 자리표 — 대체 텍스트는 외부 입력이라 줄바꿈을 접고 `]`·`|` 를 뺀다
pub fn image_mark(alt: Option<&str>) -> String {
    let replaced: String = alt
        .unwrap_or("")
        .chars()
        .map(|c| if c == ']' || c == '|' { ' ' } else { c })
        .collect();
    let clean = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = clean.chars().take(IMAGE_ALT_LIMIT).collect();
    let cut = cut.trim();
    if cut.is_empty() {
        "[IMAGE]".to_string()
    } else {
        format!("[IMAGE: {cut}]")
    }
}

/// 병합 칸 폭 상한
pub const MAX_COL_SPAN: usize = 64;
/// 표 하나의 열 상한
pub const MAX_TABLE_COLUMNS: usize = 256;

/// 외부 입력 속성값을 정수 범위로 — 비었거나 숫자가 아니면 min
pub fn clamp_int(raw: Option<&str>, min: usize, max: usize) -> usize {
    raw.and_then(|r| r.trim().parse::<f64>().ok())
        .filter(|n| n.is_finite())
        .map(|n| n.trunc())
        .filter(|n| *n >= 1.0 || min == 0)
        .map(|n| (n as i64).clamp(min as i64, max as i64) as usize)
        .unwrap_or(min)
}

/// 표 한 칸 — 줄바꿈은 공백으로 접고 세로줄은 이스케이프한다
pub fn gfm_cell(text: &str) -> String {
    let folded = text
        .split('\n')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(" ");
    folded.replace('|', "\\|").trim().to_string()
}

pub fn gfm_row(cells: &[String], width: usize) -> String {
    let filled: Vec<&str> = (0..width)
        .map(|i| cells.get(i).map(String::as_str).unwrap_or(""))
        .collect();
    format!("| {} |", filled.join(" | "))
}

/// 첫 행이 헤더인 GFM 표 — budget 에 닿으면 남은 행은 만들지 않는다
pub fn gfm_table(rows: &[Vec<String>], budget: usize) -> String {
    let Some((head, body)) = rows.split_first() else {
        return String::new();
    };
    let width = rows
        .iter()
        .map(Vec::len)
        .max()
        .unwrap_or(0)
        .min(MAX_TABLE_COLUMNS);
    let mut lines = vec![
        gfm_row(head, width),
        gfm_row(&vec!["---".to_string(); width], width),
    ];
    let mut length = lines[0].chars().count() + lines[1].chars().count();
    for row in body {
        if length > budget {
            break;
        }
        let line = gfm_row(row, width);
        length += line.chars().count() + 1;
        lines.push(line);
    }
    lines.join("\n")
}
