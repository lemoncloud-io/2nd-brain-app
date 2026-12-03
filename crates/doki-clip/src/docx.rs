//! .docx → markdown. Electron 판은 mammoth(HTML) → turndown 이고 표만 직접 GFM 으로 썼다.
//! 여기서는 word/document.xml 을 직접 걸어 같은 모양을 낸다: 제목 스타일은 `#`, 글머리는 `-   `·번호는 `1.  `
//! (turndown 모양, 단계마다 네 칸), 표는 GFM(가로 병합은 빈 칸, 세로 병합 이어짐은 빈 칸), 그림은 `[IMAGE: 대체 텍스트]`.
//! ui-hangul-ignore: 개발자 주석

use std::collections::BTreeMap;

use roxmltree::Node;

use crate::markdown::{
    CLIP_TEXT_LIMIT, MAX_COL_SPAN, MAX_TABLE_COLUMNS, cap_text, clamp_int, gfm_cell, gfm_table,
    image_mark,
};
use crate::xml::{self, attr, child, children, local, path};
use crate::zipped::{ZIP_INFLATE_LIMIT, unzip_within, utf8};
use crate::{ClipError, Extracted};

/// 그림·포함 개체·글꼴은 풀지 않는다(Electron 판 NOT_READ)
fn read(name: &str) -> bool {
    !(name.starts_with("word/media/")
        || name.starts_with("word/embeddings/")
        || name.starts_with("word/fonts/"))
}

struct Numbering {
    /// numId → (단계 → 번호 형식)
    formats: BTreeMap<String, BTreeMap<usize, String>>,
}

impl Numbering {
    fn parse(xml_text: Option<&str>) -> Result<Self, ClipError> {
        let mut formats = BTreeMap::new();
        let Some(text) = xml_text else {
            return Ok(Self { formats });
        };
        let doc = xml::parse(text, "word/numbering.xml")?;
        let root = doc.root_element();
        let mut abstracts: BTreeMap<&str, BTreeMap<usize, String>> = BTreeMap::new();
        for a in children(root, "abstractNum") {
            let id = attr(a, "abstractNumId").unwrap_or("");
            let levels = children(a, "lvl")
                .map(|l| {
                    let lvl = clamp_int(attr(l, "ilvl"), 0, 8);
                    let fmt = child(l, "numFmt")
                        .and_then(|f| attr(f, "val"))
                        .unwrap_or("bullet");
                    (lvl, fmt.to_string())
                })
                .collect();
            abstracts.insert(id, levels);
        }
        for n in children(root, "num") {
            let id = attr(n, "numId").unwrap_or("").to_string();
            let abs = child(n, "abstractNumId")
                .and_then(|a| attr(a, "val"))
                .unwrap_or("");
            formats.insert(id, abstracts.get(abs).cloned().unwrap_or_default());
        }
        Ok(Self { formats })
    }

    fn ordered(&self, num_id: &str, level: usize) -> bool {
        self.formats
            .get(num_id)
            .and_then(|l| l.get(&level))
            .is_some_and(|f| f != "bullet" && f != "none")
    }
}

/// numId → (단계 → 번호 목록인가) — 미리보기가 ol·ul 을 고른다
pub(crate) fn list_kinds(
    xml_text: Option<&str>,
) -> Result<BTreeMap<String, BTreeMap<usize, bool>>, ClipError> {
    let numbering = Numbering::parse(xml_text)?;
    Ok(numbering
        .formats
        .keys()
        .map(|id| {
            let levels = (0..9).map(|l| (l, numbering.ordered(id, l))).collect();
            (id.clone(), levels)
        })
        .collect())
}

/// styleId → 제목 단계(스타일 이름 `heading N`, mammoth 기본 대응)
pub(crate) fn heading_levels(xml_text: Option<&str>) -> Result<BTreeMap<String, usize>, ClipError> {
    let mut out = BTreeMap::new();
    let Some(text) = xml_text else {
        return Ok(out);
    };
    let doc = xml::parse(text, "word/styles.xml")?;
    for s in children(doc.root_element(), "style") {
        let id = attr(s, "styleId").unwrap_or("");
        let name = child(s, "name")
            .and_then(|n| attr(n, "val"))
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some(n) = name
            .strip_prefix("heading ")
            .and_then(|n| n.trim().parse::<usize>().ok())
            && (1..=6).contains(&n)
        {
            out.insert(id.to_string(), n);
        }
    }
    Ok(out)
}

enum Piece {
    Text(String),
    Image(Option<String>),
}

/// 문단 안의 글·그림 — 런·하이퍼링크·필드 안까지
fn pieces(node: Node<'_, '_>, out: &mut Vec<Piece>) {
    for c in node.children().filter(|c| c.is_element()) {
        match local(c) {
            "t" => out.push(Piece::Text(c.text().unwrap_or("").to_string())),
            "tab" => out.push(Piece::Text("\t".into())),
            "br" | "cr" => out.push(Piece::Text("\n".into())),
            "drawing" | "pict" => {
                let alt = c
                    .descendants()
                    .find(|d| d.is_element() && local(*d) == "docPr")
                    .and_then(|d| {
                        attr(d, "descr")
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .or_else(|| attr(d, "title"))
                    })
                    .map(str::to_string);
                out.push(Piece::Image(alt));
            }
            "pPr" | "rPr" | "instrText" | "delText" => {}
            _ => pieces(c, out),
        }
    }
}

struct Ctx<'a> {
    headings: &'a BTreeMap<String, usize>,
    numbering: &'a Numbering,
    images: usize,
}

struct ListItem {
    level: usize,
    num_id: String,
    text: String,
}

fn paragraph_text(p: Node<'_, '_>, ctx: &mut Ctx<'_>) -> (String, Vec<Option<String>>) {
    let mut parts = Vec::new();
    pieces(p, &mut parts);
    let mut text = String::new();
    let mut images = Vec::new();
    for piece in parts {
        match piece {
            Piece::Text(t) => text.push_str(&t),
            Piece::Image(alt) => {
                ctx.images += 1;
                images.push(alt);
            }
        }
    }
    (text.trim().to_string(), images)
}

fn flush_list(list: &mut Vec<ListItem>, blocks: &mut Vec<String>, numbering: &Numbering) {
    if list.is_empty() {
        return;
    }
    let mut counters = [0usize; 9];
    let mut lines = Vec::new();
    for item in list.iter() {
        let level = item.level.min(8);
        counters[level] += 1;
        for c in counters.iter_mut().skip(level + 1) {
            *c = 0;
        }
        let marker = if numbering.ordered(&item.num_id, level) {
            let n = format!("{}.", counters[level]);
            format!("{n:<4}")
        } else {
            "-   ".to_string()
        };
        lines.push(format!("{}{marker}{}", "    ".repeat(level), item.text));
    }
    blocks.push(lines.join("\n"));
    list.clear();
}

fn table(tbl: Node<'_, '_>, ctx: &mut Ctx<'_>) -> Vec<Vec<String>> {
    children(tbl, "tr")
        .map(|tr| {
            let mut row = Vec::new();
            for tc in children(tr, "tc") {
                if row.len() >= MAX_TABLE_COLUMNS {
                    break;
                }
                let props = child(tc, "tcPr");
                let span = clamp_int(
                    props
                        .and_then(|p| child(p, "gridSpan"))
                        .and_then(|g| attr(g, "val")),
                    1,
                    MAX_COL_SPAN,
                );
                let continues = props
                    .and_then(|p| child(p, "vMerge"))
                    .is_some_and(|v| attr(v, "val").is_none_or(|val| val == "continue"));
                let text = if continues {
                    String::new()
                } else {
                    children(tc, "p")
                        .map(|p| {
                            let (t, imgs) = paragraph_text(p, ctx);
                            let marks: Vec<String> =
                                imgs.iter().map(|a| image_mark(a.as_deref())).collect();
                            [t].into_iter()
                                .chain(marks)
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .filter(|t| !t.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                row.push(gfm_cell(&text));
                row.extend(std::iter::repeat_n(String::new(), span - 1));
            }
            row
        })
        .filter(|r| !r.is_empty())
        .collect()
}

fn body(node: Node<'_, '_>, ctx: &mut Ctx<'_>, blocks: &mut Vec<String>, list: &mut Vec<ListItem>) {
    for c in node.children().filter(|c| c.is_element()) {
        match local(c) {
            "p" => {
                let ppr = child(c, "pPr");
                let style = ppr
                    .and_then(|p| child(p, "pStyle"))
                    .and_then(|s| attr(s, "val"))
                    .unwrap_or("");
                let num = ppr.and_then(|p| child(p, "numPr"));
                let (text, images) = paragraph_text(c, ctx);
                if let Some(num) = num.filter(|_| !text.is_empty()) {
                    list.push(ListItem {
                        level: clamp_int(child(num, "ilvl").and_then(|l| attr(l, "val")), 0, 8),
                        num_id: child(num, "numId")
                            .and_then(|n| attr(n, "val"))
                            .unwrap_or("")
                            .to_string(),
                        text,
                    });
                    continue;
                }
                flush_list(list, blocks, ctx.numbering);
                if !text.is_empty() {
                    match ctx.headings.get(style) {
                        Some(level) => blocks.push(format!("{} {text}", "#".repeat(*level))),
                        None => blocks.push(text),
                    }
                }
                for alt in images {
                    blocks.push(image_mark(alt.as_deref()));
                }
            }
            "tbl" => {
                flush_list(list, blocks, ctx.numbering);
                let rows = table(c, ctx);
                if !rows.is_empty() {
                    blocks.push(gfm_table(&rows, CLIP_TEXT_LIMIT));
                }
            }
            "sdt" => {
                if let Some(content) = child(c, "sdtContent") {
                    body(content, ctx, blocks, list);
                }
            }
            _ => {}
        }
    }
}

pub fn extract(bytes: &[u8]) -> Result<Extracted, ClipError> {
    let files = unzip_within(bytes, read, ZIP_INFLATE_LIMIT)?;
    let text_of = |name: &str| -> Result<Option<String>, ClipError> {
        files.get(name).map(|b| utf8(b, name)).transpose()
    };
    let document = text_of("word/document.xml")?
        .ok_or_else(|| ClipError::Malformed("docx has no word/document.xml".into()))?;
    let headings = heading_levels(text_of("word/styles.xml")?.as_deref())?;
    let numbering = Numbering::parse(text_of("word/numbering.xml")?.as_deref())?;
    let doc = xml::parse(&document, "word/document.xml")?;
    let Some(root_body) = path(doc.root_element(), &["body"]) else {
        return Err(ClipError::Malformed("docx has no body".into()));
    };
    let mut ctx = Ctx {
        headings: &headings,
        numbering: &numbering,
        images: 0,
    };
    let mut blocks = Vec::new();
    let mut list = Vec::new();
    body(root_body, &mut ctx, &mut blocks, &mut list);
    flush_list(&mut list, &mut blocks, &numbering);
    Ok(Extracted {
        text: cap_text(&blocks.join("\n\n")),
        images: ctx.images,
    })
}
