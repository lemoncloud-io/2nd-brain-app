//! HWPX(OWPML, zip + XML) → 글. Electron 판 `hwpx-text.ts` 와 같은 걷기:
//! hs:sec > hp:p > hp:run > hp:t 가 문단, hp:tbl > hp:tr > hp:tc > hp:subList > hp:p 가 표, hp:pic 이 그림.
//! ui-hangul-ignore: 개발자 주석

use roxmltree::Node;

use crate::markdown::{
    CLIP_TEXT_LIMIT, MAX_COL_SPAN, cap_text, clamp_int, gfm_cell, gfm_table, image_mark,
};
use crate::xml::{self, attr, children, local};
use crate::zipped::{ZIP_INFLATE_LIMIT, unzip_within, utf8};
use crate::{ClipError, Extracted};

#[derive(Default)]
struct Walk {
    blocks: Vec<String>,
    images: usize,
}

fn run_text(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for c in node.children() {
        if c.is_text() {
            out.push_str(c.text().unwrap_or(""));
        } else if c.is_element() {
            match local(c) {
                "tab" => out.push(' '),
                "lineBreak" => out.push('\n'),
                _ => out.push_str(&run_text(c)),
            }
        }
    }
    out
}

fn paragraph(node: Node<'_, '_>, out: &mut Walk) {
    let mut text = String::new();
    let flush = |text: &mut String, out: &mut Walk| {
        let t = text.trim();
        if !t.is_empty() {
            out.blocks.push(t.to_string());
        }
        text.clear();
    };
    for run in children(node, "run") {
        for item in run.children().filter(|c| c.is_element()) {
            match local(item) {
                "t" => text.push_str(&run_text(item)),
                "tbl" => {
                    flush(&mut text, out);
                    let rows = table(item, out);
                    if !rows.is_empty() {
                        out.blocks.push(gfm_table(&rows, CLIP_TEXT_LIMIT));
                    }
                }
                "pic" => {
                    flush(&mut text, out);
                    out.images += 1;
                    out.blocks.push(image_mark(None));
                }
                _ => {}
            }
        }
    }
    flush(&mut text, out);
}

fn cells(tc: Node<'_, '_>, out: &mut Walk) -> Vec<String> {
    let mut inner = Walk::default();
    let mut span = 1;
    for child in tc.children().filter(|c| c.is_element()) {
        match local(child) {
            "cellSpan" => span = clamp_int(attr(child, "colSpan"), 1, MAX_COL_SPAN),
            "subList" => {
                for p in children(child, "p") {
                    paragraph(p, &mut inner);
                }
            }
            _ => {}
        }
    }
    out.images += inner.images;
    let mut row = vec![gfm_cell(&inner.blocks.join(" "))];
    row.extend(std::iter::repeat_n(String::new(), span - 1));
    row
}

fn table(node: Node<'_, '_>, out: &mut Walk) -> Vec<Vec<String>> {
    children(node, "tr")
        .map(|tr| {
            children(tr, "tc")
                .flat_map(|tc| cells(tc, out))
                .collect::<Vec<_>>()
        })
        .filter(|row| !row.is_empty())
        .collect()
}

fn section_number(name: &str) -> Option<u32> {
    name.strip_prefix("Contents/section")?
        .strip_suffix(".xml")?
        .parse()
        .ok()
}

pub fn extract(bytes: &[u8]) -> Result<Extracted, ClipError> {
    // 그림(BinData/)은 풀지 않는다 — 본문 섹션만
    let files = unzip_within(bytes, |n| section_number(n).is_some(), ZIP_INFLATE_LIMIT)?;
    let mut sections: Vec<(u32, &Vec<u8>)> = files
        .iter()
        .filter_map(|(n, b)| section_number(n).map(|k| (k, b)))
        .collect();
    if sections.is_empty() {
        return Err(ClipError::Malformed("HWPX has no body section".into()));
    }
    sections.sort_by_key(|(k, _)| *k);
    let mut out = Walk::default();
    for (_, body) in sections {
        let text = utf8(body, "HWPX body")?;
        let doc = xml::parse(&text, "HWPX body")?;
        let root = doc.root_element();
        // 본문 구역의 뿌리가 sec 가 아니면 모르는 모양이다 — 부분 글을 내지 않고 읽지 못한 문서로
        if local(root) != "sec" {
            return Err(ClipError::Malformed(format!(
                "HWPX section root is {}",
                local(root)
            )));
        }
        for p in children(root, "p") {
            paragraph(p, &mut out);
        }
    }
    Ok(Extracted {
        text: cap_text(&out.blocks.join("\n\n")),
        images: out.images,
    })
}
