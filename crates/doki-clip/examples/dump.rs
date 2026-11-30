//! 코퍼스 한 파일을 Rust 추출기로 뽑아 찍는다 — 스파이크 판정 때 차이를 눈으로 보려고. ui-hangul-ignore: 개발 도구
use doki_clip::{Extractor, Format};

fn main() {
    let path = std::env::args().nth(1).expect("path");
    let ext = std::path::Path::new(&path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    let format = Format::from_extension(ext).expect("known format");
    let bytes = std::fs::read(&path).expect("read");
    match format.extract(&bytes) {
        Ok(e) => println!("{}", e.text),
        Err(e) => eprintln!("error: {e}"),
    }
}
