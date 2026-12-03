//! 스파이크 B — Rust 추출기가 기존 JS 변환과 같은 글을 내는가.
//! 코퍼스 = test/fixtures/corpus/<이름>.<확장자> + <이름>.<확장자>.expected.txt (픽스처 동결 — 만들던 scripts/export-clip-corpus.test.ts 는 Electron 판과 함께 지웠다).
//! 판정 = 글의 유사도 — markdown 표기(표 구분 줄·`|`·줄머리 `#`·글머리 `-`/`*`/`1.`)를 덜고 공백을 한 칸으로 접고
//! NFC 로 맞춘 뒤 글자 단위 정규화 레벤슈타인 유사도 >= 0.95(플랜 Checklist s02). 표기를 더는 까닭: 웹 페이지에서
//! turndown 은 표를 칸마다 문단으로 풀고 htmd 는 GFM 표로 남긴다 — 같은 글이 표기만 다르다. 표기 자체는 형식별
//! 원문 비교(raw)로 따로 적어 둔다.
//! ui-hangul-ignore: 테스트 주석

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use doki_clip::{ClipError, Extractor, Format, ZIP_INFLATE_LIMIT};
use unicode_normalization::UnicodeNormalization;

const THRESHOLD: f64 = 0.95;

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures/corpus")
}

fn fold(text: &str) -> String {
    let nfc: String = text.nfc().collect();
    nfc.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// markdown 표기를 던 글
fn plain(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .filter(|l| {
            let t = l.trim();
            // 표 구분 줄 `| --- | --- |`
            !(t.starts_with('|') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')))
        })
        .map(|l| {
            let t = l.trim_start();
            let t = t.trim_start_matches('#');
            let t = t
                .strip_prefix("- ")
                .or_else(|| t.strip_prefix("* "))
                .or_else(|| {
                    let digits = t.chars().take_while(char::is_ascii_digit).count();
                    (digits > 0)
                        .then(|| t[digits..].strip_prefix(". "))
                        .flatten()
                })
                .unwrap_or(t);
            t.replace("\\|", "\u{1}")
                .replace('|', " ")
                .replace('\u{1}', "|")
        })
        .collect();
    fold(&lines.join("\n"))
}

fn similarity(a: &str, b: &str) -> f64 {
    strsim::normalized_levenshtein(&plain(a), &plain(b))
}

fn raw_similarity(a: &str, b: &str) -> f64 {
    strsim::normalized_levenshtein(&fold(a), &fold(b))
}

fn cases(dir: &Path) -> Vec<(PathBuf, Format, String)> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).expect("corpus dir") {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if name.ends_with(".expected.txt") {
            continue;
        }
        let Some(format) = path
            .extension()
            .and_then(|e| e.to_str())
            .and_then(Format::from_extension)
        else {
            continue;
        };
        let expected = fs::read_to_string(dir.join(format!("{name}.expected.txt")))
            .unwrap_or_else(|_| panic!("missing expected for {name}"));
        out.push((path, format, expected));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[test]
fn every_format_matches_the_js_converter() {
    let cases = cases(&corpus_dir());
    // 0 개 비교로 초록이 되지 않게 — 7 형식이 모두 있어야 한다
    let formats: BTreeSet<String> = cases.iter().map(|(_, f, _)| format!("{f:?}")).collect();
    assert_eq!(formats.len(), 7, "formats in corpus: {formats:?}");
    let mut failures = Vec::new();
    for (path, format, expected) in &cases {
        let bytes = fs::read(path).unwrap();
        let got = format.extract(&bytes);
        let (score, raw) = match &got {
            Ok(e) => (
                similarity(&e.text, expected),
                raw_similarity(&e.text, expected),
            ),
            Err(_) => (0.0, 0.0),
        };
        let name = path.file_name().unwrap().to_string_lossy();
        println!("| {name} | {format:?} | {score:.4} | raw {raw:.4} |");
        if score < THRESHOLD {
            failures.push(format!("{name}: {score:.4} {got:?}"));
        }
        // 유사도는 짧은 첫 문단(제목) 하나를 잃어도 기준을 넘는다 — 첫 블록은 따로 본다
        let first = expected
            .lines()
            .map(plain)
            .find(|l| !l.is_empty())
            .unwrap_or_default();
        if let Ok(e) = &got
            && !plain(&e.text).contains(&first)
        {
            failures.push(format!("{name}: first block {first:?} missing"));
        }
    }
    assert!(
        failures.is_empty(),
        "below {THRESHOLD}:\n{}",
        failures.join("\n")
    );
}

#[test]
fn normalization_folds_whitespace_and_nfd_hangul() {
    // NFD(자모 분리) 한글과 NFC 한글은 같은 글이다 — macOS 파일 이름·일부 PDF 가 NFD 를 낸다
    let nfd: String = "한글 문서".nfd().collect();
    assert_ne!(nfd, "한글 문서");
    assert_eq!(similarity(&nfd, "한글   문서\n"), 1.0);
    assert!(similarity("가나다라", "가나다마") < 0.8);
    // 표기만 다른 같은 표는 같은 글이다 — 칸 안 `\|` 는 글자 그대로 남는다
    assert_eq!(
        similarity("| 가 | 나\\|다 |\n| --- | --- |", "가\n\n나\\|다"),
        1.0
    );
    assert_eq!(
        similarity("## 제목\n\n-   항목\n1.  첫째", "제목 항목 첫째"),
        1.0
    );
}

#[test]
fn broken_files_are_errors_not_panics() {
    // 서명 검사를 지나 파서까지 가는 입력 — 코퍼스 실물을 반으로 자르고, 앞 1KB 뒤의 바이트를 뒤튼다
    let cases = cases(&corpus_dir());
    for (path, format, _) in &cases {
        let whole = fs::read(path).unwrap();
        let half = whole[..whole.len() / 2].to_vec();
        let mut flipped = whole.clone();
        for i in (1024.min(whole.len() / 2)..whole.len()).step_by(97) {
            flipped[i] ^= 0x5a;
        }
        for (what, bytes) in [("half", half), ("flipped", flipped)] {
            let got = std::panic::catch_unwind(|| format.extract(&bytes));
            assert!(got.is_ok(), "{format:?} {what} {} panicked", path.display());
        }
    }
    // 서명조차 없는 바이트는 모든 형식이 오류로 끝난다(웹은 글로 읽으므로 뺀다)
    let garbage: Vec<u8> = (0..4096u32).map(|i| (i * 7919 % 251) as u8).collect();
    for format in [
        Format::Pdf,
        Format::Hwp,
        Format::Hwpx,
        Format::Docx,
        Format::Xlsx,
        Format::Pptx,
    ] {
        assert!(
            format.extract(&garbage).is_err(),
            "{format:?} accepted garbage"
        );
    }
}

fn bomb(entry: &str) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file(entry, opts).unwrap();
        let zeros = vec![b' '; 1024 * 1024];
        for _ in 0..(ZIP_INFLATE_LIMIT / (1024 * 1024) + 2) {
            zip.write_all(&zeros).unwrap();
        }
        zip.finish().unwrap();
    }
    buf.into_inner()
}

#[test]
fn zip_bomb_stops_at_the_inflate_limit() {
    for (format, entry) in [
        (Format::Hwpx, "Contents/section0.xml"),
        (Format::Docx, "word/document.xml"),
        (Format::Pptx, "ppt/presentation.xml"),
        (Format::Xlsx, "xl/workbook.xml"),
    ] {
        let bytes = bomb(entry);
        assert!(
            bytes.len() < 1024 * 1024,
            "bomb should be small: {}",
            bytes.len()
        );
        assert!(
            matches!(format.extract(&bytes), Err(ClipError::ZipTooLarge)),
            "{format:?} did not stop at the limit"
        );
    }
}
