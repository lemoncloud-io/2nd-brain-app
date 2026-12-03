//! .pptx(PresentationML) → markdown. Electron 판 `pptx-text.ts` 와 같은 걷기 — 발표 순서는
//! presentation.xml 의 sldIdLst → presentation.xml.rels 의 Target.
//! ui-hangul-ignore: 개발자 주석

use std::collections::{BTreeMap, BTreeSet};

use roxmltree::Node;

use crate::markdown::{
    CLIP_TEXT_LIMIT, MAX_TABLE_COLUMNS, cap_text, clamp_int, gfm_cell, gfm_table, image_mark,
};
use crate::xml::{self, attr, children, local, path};
use crate::zipped::{ZIP_INFLATE_LIMIT, unzip_within, utf8};
use crate::{ClipError, Extracted};

const PRESENTATION: &str = "ppt/presentation.xml";
const PRESENTATION_RELS: &str = "ppt/_rels/presentation.xml.rels";

pub(crate) struct Slide {
    /// 발표 순서(0부터)
    pub index: usize,
    /// zip 안 슬라이드 경로 — 그림 관계 파일을 찾는다
    pub name: String,
    pub title: String,
    pub blocks: Vec<String>,
    /// 그림 자리표 블록의 위치와 그 그림의 관계 id(`r:embed`) — 미리보기가 그림으로 바꾼다
    pub pictures: Vec<(usize, Option<String>)>,
    images: usize,
    left: i64,
}

impl Slide {
    fn add(&mut self, block: String) {
        self.left -= block.chars().count() as i64 + 2;
        self.blocks.push(block);
    }
}

fn paragraph_text(p: Node<'_, '_>) -> String {
    let mut out = String::new();
    for item in p.children().filter(|c| c.is_element()) {
        match local(item) {
            "br" => out.push(' '),
            "r" | "fld" => {
                for t in children(item, "t") {
                    out.push_str(t.text().unwrap_or(""));
                }
            }
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn paragraphs_of<'a, 'i>(tx_body: Option<Node<'a, 'i>>) -> Vec<Node<'a, 'i>> {
    tx_body
        .map(|b| children(b, "p").collect())
        .unwrap_or_default()
}

fn bullet_of(p_pr: Option<Node<'_, '_>>, body_placeholder: bool) -> Option<&'static str> {
    let props: Vec<&str> = p_pr
        .map(|n| n.children().filter(|c| c.is_element()).map(local).collect())
        .unwrap_or_default();
    if props.contains(&"buNone") {
        None
    } else if props.contains(&"buAutoNum") {
        Some("1.")
    } else if props.contains(&"buChar") || body_placeholder {
        Some("-")
    } else {
        None
    }
}

fn shape(sp: Node<'_, '_>, slide: &mut Slide) {
    let ph = path(sp, &["nvSpPr", "nvPr", "ph"]);
    let kind = ph.map(|p| attr(p, "type").unwrap_or(""));
    if let Some(k) = kind
        && matches!(k, "dt" | "sldNum" | "hdr" | "ftr")
    {
        return;
    }
    let paragraphs = paragraphs_of(path(sp, &["txBody"]));
    let is_title = matches!(kind, Some("title" | "ctrTitle"));
    if is_title && slide.title.is_empty() {
        slide.title = paragraphs
            .iter()
            .map(|p| paragraph_text(*p))
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if !slide.title.is_empty() {
            return;
        }
    }
    let body_placeholder =
        matches!(kind, Some(k) if k != "subTitle" && k != "title" && k != "ctrTitle");
    let mut list: Vec<String> = Vec::new();
    for p in paragraphs {
        let text = paragraph_text(p);
        if text.is_empty() {
            continue;
        }
        let p_pr = path(p, &["pPr"]);
        match bullet_of(p_pr, body_placeholder) {
            None => {
                if !list.is_empty() {
                    slide.add(list.join("\n"));
                    list.clear();
                }
                slide.add(text);
            }
            Some(bullet) => {
                let level = clamp_int(p_pr.and_then(|n| attr(n, "lvl")), 0, 8);
                list.push(format!("{}{bullet} {text}", "  ".repeat(level)));
            }
        }
    }
    if !list.is_empty() {
        slide.add(list.join("\n"));
    }
}

fn merged(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true"))
}

fn table(frame: Node<'_, '_>, slide: &mut Slide) {
    let Some(tbl) = path(frame, &["graphic", "graphicData", "tbl"]) else {
        return;
    };
    let rows: Vec<Vec<String>> = children(tbl, "tr")
        .map(|tr| {
            children(tr, "tc")
                .take(MAX_TABLE_COLUMNS)
                .map(|tc| {
                    if merged(attr(tc, "hMerge")) || merged(attr(tc, "vMerge")) {
                        String::new()
                    } else {
                        gfm_cell(
                            &paragraphs_of(path(tc, &["txBody"]))
                                .into_iter()
                                .map(paragraph_text)
                                .filter(|t| !t.is_empty())
                                .collect::<Vec<_>>()
                                .join(" "),
                        )
                    }
                })
                .collect::<Vec<_>>()
        })
        .filter(|r| !r.is_empty())
        .collect();
    if !rows.is_empty() {
        let budget = slide.left.max(0) as usize;
        slide.add(gfm_table(&rows, budget));
    }
}

fn walk(node: Node<'_, '_>, slide: &mut Slide) {
    for child in node.children().filter(|c| c.is_element()) {
        if slide.left <= 0 {
            return;
        }
        match local(child) {
            "sp" => shape(child, slide),
            "graphicFrame" => table(child, slide),
            "grpSp" => walk(child, slide),
            "pic" => {
                slide.images += 1;
                let props = path(child, &["nvPicPr", "cNvPr"]);
                let alt = props.and_then(|p| {
                    attr(p, "descr")
                        .map(str::trim)
                        .filter(|d| !d.is_empty())
                        .or_else(|| attr(p, "title"))
                });
                let embed = path(child, &["blipFill", "blip"])
                    .and_then(|b| attr(b, "embed"))
                    .map(str::to_string);
                slide.pictures.push((slide.blocks.len(), embed));
                slide.add(image_mark(alt));
            }
            "AlternateContent" => {
                if let Some(choice) = children(child, "Choice").next() {
                    walk(choice, slide);
                }
            }
            _ => {}
        }
    }
}

/// zip 안 경로를 ppt/ 기준으로 정규화한다(`..` 를 접는다)
fn resolve(target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return abs.to_string();
    }
    let mut parts: Vec<&str> = vec!["ppt"];
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn slide_order(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<String>, ClipError> {
    let (Some(pres), Some(rels)) = (files.get(PRESENTATION), files.get(PRESENTATION_RELS)) else {
        return Err(ClipError::Malformed("pptx has no presentation list".into()));
    };
    let pres = utf8(pres, PRESENTATION)?;
    let pres = xml::parse(&pres, PRESENTATION)?;
    let ids: Vec<String> = path(pres.root_element(), &["sldIdLst"])
        .map(|l| {
            children(l, "sldId")
                .filter_map(rel_id)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let rels = utf8(rels, PRESENTATION_RELS)?;
    let rels = xml::parse(&rels, PRESENTATION_RELS)?;
    let targets: BTreeMap<&str, &str> = children(rels.root_element(), "Relationship")
        .filter_map(|n| Some((attr(n, "Id")?, attr(n, "Target").unwrap_or(""))))
        .collect();
    let mut seen = BTreeSet::new();
    let mut order = Vec::new();
    for id in ids {
        let target = targets
            .get(id.as_str())
            .ok_or_else(|| ClipError::Malformed(format!("pptx slide {id} has no relationships")))?;
        let p = resolve(target);
        if seen.insert(p.clone()) {
            order.push(p);
        }
    }
    Ok(order)
}

/// p:sldId 의 r:id — 같은 지역 이름 `id` 가 둘이라(접두 없는 id 와 r:id) 이름공간으로 고른다
fn rel_id<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == "id" && a.namespace().is_some())
        .map(|a| a.value())
}

/// 발표 순서대로 슬라이드를 글자 상한까지 걷는다 — (걸은 슬라이드, 전체 슬라이드 수)
pub(crate) fn read_slides(bytes: &[u8]) -> Result<(Vec<Slide>, usize), ClipError> {
    let meta = unzip_within(
        bytes,
        |n| n == PRESENTATION || n == PRESENTATION_RELS,
        ZIP_INFLATE_LIMIT,
    )?;
    let order = slide_order(&meta)?;
    let wanted: BTreeSet<&str> = order.iter().map(String::as_str).collect();
    let files = unzip_within(bytes, |n| wanted.contains(n), ZIP_INFLATE_LIMIT)?;
    let mut slides = Vec::new();
    let mut length: i64 = 0;
    for (index, name) in order.iter().enumerate() {
        let body = files
            .get(name)
            .ok_or_else(|| ClipError::Malformed(format!("pptx slide {name} is missing")))?;
        let text = utf8(body, name)?;
        let doc = xml::parse(&text, name)?;
        let tree = path(doc.root_element(), &["cSld", "spTree"])
            .ok_or_else(|| ClipError::Malformed(format!("pptx slide {name} has no body tree")))?;
        let mut slide = Slide {
            index,
            name: name.clone(),
            title: String::new(),
            blocks: Vec::new(),
            pictures: Vec::new(),
            images: 0,
            left: CLIP_TEXT_LIMIT as i64 - length,
        };
        walk(tree, &mut slide);
        length += slide.title.chars().count() as i64
            + slide
                .blocks
                .iter()
                .map(|b| b.chars().count() as i64 + 2)
                .sum::<i64>();
        slides.push(slide);
        if length > CLIP_TEXT_LIMIT as i64 {
            break;
        }
    }
    Ok((slides, order.len()))
}

pub fn extract(bytes: &[u8]) -> Result<Extracted, ClipError> {
    let (slides, _) = read_slides(bytes)?;
    let mut sections = Vec::new();
    let mut images = 0;
    let mut has_text = false;
    for slide in slides {
        images += slide.images;
        if !(slide.title.is_empty() && slide.blocks.is_empty()) {
            has_text |= !slide.title.is_empty() || slide.blocks.len() > slide.images;
            // ui-hangul-ignore: 보관함에 남는 자료 본문 제목(D8)
            let title = if slide.title.is_empty() {
                format!("슬라이드 {}", slide.index + 1)
            } else {
                slide.title
            };
            let mut parts = vec![format!("## {title}")];
            parts.extend(slide.blocks);
            sections.push(parts.join("\n\n"));
        }
    }
    Ok(Extracted {
        text: if has_text {
            cap_text(&sections.join("\n\n"))
        } else {
            String::new()
        },
        images,
    })
}
