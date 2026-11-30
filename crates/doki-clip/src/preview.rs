//! 워드·파워포인트 미리보기 — 보관함의 .docx·.pptx 를 그림까지 담은 HTML 한 장으로(Electron 판 `office-preview.ts`).
//! 결과는 `vault://…?preview` 가 내주고, 렌더러가 fetch 로 받아 sandbox="" iframe 의 srcdoc 으로 띄운다.
//! 문서는 외부 입력이다: 글자는 모두 이스케이프하고, 그림은 알려진 형식만 data: 로 싣는다(바깥 주소를 부르지 않는다).
//! 읽는 길은 자료 넣기와 같다 — zip 상한·DOCTYPE 거절을 그대로 거친다.
//! 워드는 Electron 판이 mammoth 로 그렸다: 제목·문단·굵게·기울임·목록·표·그림만 같은 모양으로 낸다(링크·각주는 글자만).
//! 슬라이드 글자 상한에서 멈추면 `<p class="cut" data-cut-from="N">` 자리만 남긴다 — 문장은 렌더러가 사전으로 채운다.
//! ui-hangul-ignore: 개발자 주석

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use doki_vault::{FileKind, MAX_BYTES, Served, file_kind, resolve_in_vault};
use roxmltree::Node;

use crate::ClipError;
use crate::markdown::{MAX_COL_SPAN, clamp_int};
use crate::pptx::read_slides;
use crate::xml::{self, attr, child, children, local, path};
use crate::zipped::{ZIP_INFLATE_LIMIT, unzip_within, utf8};

/// 그림 하나·합계 상한 — 넘는 그림은 싣지 않고 자리만 남긴다
pub const IMAGE_BYTES: usize = 5 * 1024 * 1024;
pub const IMAGES_TOTAL: usize = 20 * 1024 * 1024;

/// `?preview` 응답을 주소로 바로 열 때의 울타리 — 스크립트도 바깥 자원도 없다
pub const OFFICE_PREVIEW_CSP: &str =
    "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:";

/// 싣는 그림 형식 — emf·wmf·tiff 는 브라우저가 못 그리고, svg 는 싣지 않는다
fn image_mime(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "bmp" => Some("image/bmp"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

pub(crate) fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(TABLE[((n >> shift) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

const STYLE: &str = "
body { margin: 0; padding: 24px 32px; font: 15px/1.6 -apple-system, \"Segoe UI\", sans-serif; color: #1f1f1f; background: #fff; }
img { max-width: 100%; height: auto; }
table { border-collapse: collapse; margin: 12px 0; }
td, th { border: 1px solid #d0d0d0; padding: 4px 8px; vertical-align: top; }
section { border: 1px solid #e2e2e2; border-radius: 6px; padding: 16px 20px; margin: 0 0 16px; }
section h2 { margin: 0 0 8px; font-size: 18px; }
section .n { color: #888; font-size: 12px; margin: 0 0 4px; }
section p { white-space: pre-wrap; margin: 6px 0; }
.cut { color: #888; }
";

fn page(body: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><style>{STYLE}</style></head><body>{body}</body></html>"
    )
}

/// 그림 예산 — 하나·합계 상한 안의 것만 싣는다
struct Budget {
    used: usize,
}

impl Budget {
    fn fits(&mut self, bytes: usize) -> bool {
        if bytes > IMAGE_BYTES || self.used + bytes > IMAGES_TOTAL {
            return false;
        }
        self.used += bytes;
        true
    }
}

/// zip 안 경로 정규화 — `..` 를 접고, 뿌리 위로 넘는 `..` 는 남겨 둔다(`posix.normalize`)
fn normalize(base_dir: &str, target: &str) -> String {
    let joined = match target.strip_prefix('/') {
        Some(abs) => abs.to_string(),
        None if base_dir.is_empty() => target.to_string(),
        None => format!("{base_dir}/{target}"),
    };
    let mut parts: Vec<&str> = Vec::new();
    for seg in joined.split('/') {
        match seg {
            "" | "." => {}
            ".." if parts.last().is_some_and(|p| *p != "..") => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn dir_of(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn rels_of(part: &str) -> String {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    if dir.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{dir}/_rels/{file}.rels")
    }
}

/// 관계 id → zip 안 그림 경로. 바깥 주소(TargetMode External)와 `media` 밖·모르는 형식은 버린다
/// — 그림 칸으로 다른 부분을 읽지 못하게
fn media_targets(
    part: &str,
    rels: &[u8],
    media_dir: &str,
) -> Result<BTreeMap<String, String>, ClipError> {
    let name = rels_of(part);
    let text = utf8(rels, &name)?;
    let doc = xml::parse(&text, &name)?;
    let mut found = BTreeMap::new();
    for node in children(doc.root_element(), "Relationship") {
        if attr(node, "TargetMode") == Some("External") {
            continue;
        }
        let (Some(id), Some(target)) = (attr(node, "Id"), attr(node, "Target")) else {
            continue;
        };
        let full = normalize(dir_of(part), target);
        if full.starts_with(media_dir) && image_mime(&full).is_some() {
            found.insert(id.to_string(), full);
        }
    }
    Ok(found)
}

/// 고른 그림만 합계 상한까지 푼다 — 넘으면 그림 없이 글만 보인다
fn media(bytes: &[u8], wanted: &BTreeSet<String>) -> BTreeMap<String, Vec<u8>> {
    if wanted.is_empty() {
        return BTreeMap::new();
    }
    unzip_within(bytes, |n| wanted.contains(n), IMAGES_TOTAL as u64).unwrap_or_default()
}

fn img(path: &str, bytes: &[u8], alt: &str) -> String {
    let mime = image_mime(path).unwrap_or("image/png");
    format!(
        "<img src=\"data:{mime};base64,{}\" alt=\"{}\">",
        base64(bytes),
        escape_html(alt)
    )
}

// ---- 파워포인트

fn pptx_html(bytes: &[u8]) -> Result<String, ClipError> {
    let (slides, total) = read_slides(bytes)?;
    let rel_names: BTreeSet<String> = slides
        .iter()
        .filter(|s| !s.pictures.is_empty())
        .map(|s| rels_of(&s.name))
        .collect();
    let rels = unzip_within(bytes, |n| rel_names.contains(n), ZIP_INFLATE_LIMIT)?;
    let mut targets: BTreeMap<&str, BTreeMap<String, String>> = BTreeMap::new();
    for s in &slides {
        if let Some(xml) = rels.get(&rels_of(&s.name)) {
            targets.insert(&s.name, media_targets(&s.name, xml, "ppt/media/")?);
        }
    }
    let wanted: BTreeSet<String> = targets.values().flat_map(|m| m.values().cloned()).collect();
    let media = media(bytes, &wanted);
    let mut budget = Budget { used: 0 };
    let mut out = String::new();
    for s in slides
        .iter()
        .filter(|s| !s.title.is_empty() || !s.blocks.is_empty())
    {
        let pictures: BTreeMap<usize, &Option<String>> =
            s.pictures.iter().map(|(at, embed)| (*at, embed)).collect();
        out.push_str(&format!("<section><p class=\"n\">{}</p>", s.index + 1));
        if !s.title.is_empty() {
            out.push_str(&format!("<h2>{}</h2>", escape_html(&s.title)));
        }
        for (at, block) in s.blocks.iter().enumerate() {
            let found = pictures
                .get(&at)
                .and_then(|embed| embed.as_ref())
                .and_then(|embed| targets.get(s.name.as_str())?.get(embed))
                .and_then(|path| Some((path, media.get(path)?)))
                .filter(|(_, bytes)| budget.fits(bytes.len()));
            match found {
                Some((path, bytes)) => {
                    // 자리표(`[IMAGE: 설명]`)의 설명만 대체 글로
                    let alt = block
                        .strip_prefix("[IMAGE")
                        .map(|rest| rest.trim_start_matches(':').trim_start_matches(' '))
                        .map_or(block.as_str(), |rest| {
                            rest.strip_suffix(']').unwrap_or(rest)
                        });
                    out.push_str(&img(path, bytes, alt));
                }
                None => out.push_str(&format!("<p>{}</p>", escape_html(block))),
            }
        }
        out.push_str("</section>");
    }
    // 글자 상한에서 멈췄으면 그렇다고 — 뒤 슬라이드가 말없이 사라지지 않게
    let read = slides.last().map_or(0, |s| s.index + 1);
    if read < total {
        out.push_str(&format!(
            "<p class=\"cut\" data-cut-from=\"{}\"></p>",
            read + 1
        ));
    }
    Ok(out)
}

// ---- 워드

/// 그림·포함 개체·글꼴은 글과 같이 풀지 않는다 — 그림은 고른 것만 따로
fn docx_part(name: &str) -> bool {
    !(name.starts_with("word/media/")
        || name.starts_with("word/embeddings/")
        || name.starts_with("word/fonts/"))
}

struct Word<'a> {
    headings: BTreeMap<String, usize>,
    ordered: BTreeMap<String, BTreeMap<usize, bool>>,
    targets: &'a BTreeMap<String, String>,
    media: &'a BTreeMap<String, Vec<u8>>,
    budget: Budget,
}

fn on(props: Option<Node<'_, '_>>, name: &'static str) -> bool {
    props
        .and_then(|p| child(p, name))
        .is_some_and(|n| !matches!(attr(n, "val"), Some("0" | "false" | "off")))
}

impl Word<'_> {
    fn image(&mut self, drawing: Node<'_, '_>) -> String {
        let alt = drawing
            .descendants()
            .find(|d| d.is_element() && local(*d) == "docPr")
            .and_then(|d| {
                attr(d, "descr")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .or_else(|| attr(d, "title"))
            });
        let found = drawing
            .descendants()
            .find(|d| d.is_element() && local(*d) == "blip")
            .and_then(|b| attr(b, "embed"))
            .and_then(|id| self.targets.get(id))
            .and_then(|path| Some((path, self.media.get(path)?)));
        match found {
            Some((path, bytes)) if self.budget.fits(bytes.len()) => {
                img(path, bytes, alt.unwrap_or(""))
            }
            _ => escape_html(&crate::markdown::image_mark(alt)),
        }
    }

    /// 문단 안 — 런은 굵게·기울임만 옮기고, 링크·필드는 글자만
    fn inline(&mut self, node: Node<'_, '_>, out: &mut String) {
        for c in node.children().filter(|c| c.is_element()) {
            match local(c) {
                "r" => {
                    let mut text = String::new();
                    self.run(c, &mut text);
                    if text.is_empty() {
                        continue;
                    }
                    let props = child(c, "rPr");
                    let (bold, italic) = (on(props, "b"), on(props, "i"));
                    if bold {
                        out.push_str("<strong>");
                    }
                    if italic {
                        out.push_str("<em>");
                    }
                    out.push_str(&text);
                    if italic {
                        out.push_str("</em>");
                    }
                    if bold {
                        out.push_str("</strong>");
                    }
                }
                "pPr" | "rPr" | "instrText" | "delText" | "del" => {}
                _ => self.inline(c, out),
            }
        }
    }

    fn run(&mut self, r: Node<'_, '_>, out: &mut String) {
        for c in r.children().filter(|c| c.is_element()) {
            match local(c) {
                "t" => out.push_str(&escape_html(c.text().unwrap_or(""))),
                "tab" => out.push('\t'),
                "br" | "cr" => out.push_str("<br>"),
                "drawing" | "pict" => out.push_str(&self.image(c)),
                "AlternateContent" => {
                    if let Some(choice) = child(c, "Choice") {
                        self.run(choice, out);
                    }
                }
                _ => {}
            }
        }
    }

    fn paragraph(&mut self, p: Node<'_, '_>) -> String {
        let mut out = String::new();
        self.inline(p, &mut out);
        out.trim().to_string()
    }

    fn is_ordered(&self, num_id: &str, level: usize) -> bool {
        self.ordered
            .get(num_id)
            .and_then(|l| l.get(&level))
            .copied()
            .unwrap_or(false)
    }

    fn flush(&self, list: &mut Vec<(usize, String, String)>, out: &mut String) {
        // 열린 목록 단계마다 (ol 인가)
        let mut open: Vec<bool> = Vec::new();
        for (level, num_id, html) in list.drain(..) {
            let depth = level + 1;
            while open.len() > depth {
                let ordered = open.pop().unwrap_or(false);
                out.push_str(if ordered { "</li></ol>" } else { "</li></ul>" });
            }
            // 같은 단계에서 번호·글머리가 바뀌면 다른 목록이다
            let ordered_here = self.is_ordered(&num_id, level);
            if open.len() == depth && open.last() != Some(&ordered_here) {
                let ordered = open.pop().unwrap_or(false);
                out.push_str(if ordered { "</li></ol>" } else { "</li></ul>" });
            }
            if open.len() == depth {
                out.push_str("</li>");
            }
            while open.len() < depth {
                let ordered = self.is_ordered(&num_id, open.len());
                out.push_str(if ordered { "<ol>" } else { "<ul>" });
                open.push(ordered);
            }
            out.push_str("<li>");
            out.push_str(&html);
        }
        while let Some(ordered) = open.pop() {
            out.push_str(if ordered { "</li></ol>" } else { "</li></ul>" });
        }
    }

    fn table(&mut self, tbl: Node<'_, '_>) -> String {
        // 행마다 (격자 칸, 칸 노드, 가로 병합 수, 세로 병합 이어짐)
        let rows: Vec<Vec<(usize, Node<'_, '_>, usize, bool)>> = children(tbl, "tr")
            .map(|tr| {
                let mut at = 0;
                children(tr, "tc")
                    .map(|tc| {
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
                        let cell = (at, tc, span, continues);
                        at += span;
                        cell
                    })
                    .collect()
            })
            .collect();
        let mut out = String::from("<table>");
        for (r, row) in rows.iter().enumerate() {
            out.push_str("<tr>");
            for &(at, tc, span, continues) in row {
                if continues {
                    continue;
                }
                let down = rows[r + 1..]
                    .iter()
                    .take_while(|next| next.iter().any(|&(a, _, _, c)| a == at && c))
                    .count();
                out.push_str("<td");
                if span > 1 {
                    out.push_str(&format!(" colspan=\"{span}\""));
                }
                if down > 0 {
                    out.push_str(&format!(" rowspan=\"{}\"", down + 1));
                }
                out.push('>');
                let mut inner = String::new();
                self.body(tc, &mut inner);
                out.push_str(&inner);
                out.push_str("</td>");
            }
            out.push_str("</tr>");
        }
        out.push_str("</table>");
        out
    }

    fn body(&mut self, node: Node<'_, '_>, out: &mut String) {
        let mut list: Vec<(usize, String, String)> = Vec::new();
        for c in node.children().filter(|c| c.is_element()) {
            match local(c) {
                "p" => {
                    let ppr = child(c, "pPr");
                    let style = ppr
                        .and_then(|p| child(p, "pStyle"))
                        .and_then(|s| attr(s, "val"))
                        .unwrap_or("");
                    let html = self.paragraph(c);
                    if let Some(num) = ppr
                        .and_then(|p| child(p, "numPr"))
                        .filter(|_| !html.is_empty())
                    {
                        let level =
                            clamp_int(child(num, "ilvl").and_then(|l| attr(l, "val")), 0, 8);
                        let num_id = child(num, "numId")
                            .and_then(|n| attr(n, "val"))
                            .unwrap_or("");
                        list.push((level, num_id.to_string(), html));
                        continue;
                    }
                    self.flush(&mut list, out);
                    if html.is_empty() {
                        continue;
                    }
                    match self.headings.get(style) {
                        Some(level) => out.push_str(&format!("<h{level}>{html}</h{level}>")),
                        None => out.push_str(&format!("<p>{html}</p>")),
                    }
                }
                "tbl" => {
                    self.flush(&mut list, out);
                    let table = self.table(c);
                    out.push_str(&table);
                }
                "sdt" => {
                    self.flush(&mut list, out);
                    if let Some(content) = child(c, "sdtContent") {
                        self.body(content, out);
                    }
                }
                _ => {}
            }
        }
        self.flush(&mut list, out);
    }
}

fn docx_html(bytes: &[u8]) -> Result<String, ClipError> {
    let files = unzip_within(bytes, docx_part, ZIP_INFLATE_LIMIT)?;
    let text_of = |name: &str| -> Result<Option<String>, ClipError> {
        files.get(name).map(|b| utf8(b, name)).transpose()
    };
    let document = text_of("word/document.xml")?
        .ok_or_else(|| ClipError::Malformed("docx has no word/document.xml".into()))?;
    let headings = crate::docx::heading_levels(text_of("word/styles.xml")?.as_deref())?;
    let ordered = crate::docx::list_kinds(text_of("word/numbering.xml")?.as_deref())?;
    let targets = match files.get("word/_rels/document.xml.rels") {
        Some(rels) => media_targets("word/document.xml", rels, "word/media/")?,
        None => BTreeMap::new(),
    };
    let wanted: BTreeSet<String> = targets.values().cloned().collect();
    let media = media(bytes, &wanted);
    let doc = xml::parse(&document, "word/document.xml")?;
    let body = path(doc.root_element(), &["body"])
        .ok_or_else(|| ClipError::Malformed("docx has no body".into()))?;
    let mut word = Word {
        headings,
        ordered,
        targets: &targets,
        media: &media,
        budget: Budget { used: 0 },
    };
    let mut out = String::new();
    word.body(body, &mut out);
    Ok(out)
}

/// 미리보기를 그릴 수 있는 형식
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfficeKind {
    Docx,
    Pptx,
}

impl OfficeKind {
    pub fn of(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "docx" => Some(Self::Docx),
            "pptx" => Some(Self::Pptx),
            _ => None,
        }
    }
}

/// .docx·.pptx 바이트를 미리보기 HTML 한 장으로 — 읽지 못하면 오류(호출자가 422 로)
pub fn office_preview_html(bytes: &[u8], kind: OfficeKind) -> Result<String, ClipError> {
    let body = match kind {
        OfficeKind::Docx => docx_html(bytes)?,
        OfficeKind::Pptx => pptx_html(bytes)?,
    };
    Ok(page(&body))
}

fn plain(status: u16, text: &str) -> Served {
    Served {
        status,
        headers: vec![("Content-Type", "text/plain; charset=utf-8".into())],
        body: text.as_bytes().to_vec(),
    }
}

/// `vault://<호스트>/<상대경로>?preview` 한 보관함에서 — 거절 403, 없음 404, 20MB 넘음 413,
/// 읽지 못함(손상·너무 크게 풀림·DOCTYPE·다른 형식) 422. 렌더러가 상태로 문구를 고른다
pub fn serve_preview(vault: &Path, url_path: &str) -> Served {
    let decoded = percent_encoding::percent_decode_str(url_path).decode_utf8_lossy();
    let rel = decoded.strip_prefix('/').unwrap_or(&decoded);
    let Some(full) = resolve_in_vault(vault, rel) else {
        return plain(403, "forbidden");
    };
    if file_kind(&full.to_string_lossy()) != FileKind::Office {
        return plain(403, "forbidden");
    }
    let Some(meta) = std::fs::metadata(&full)
        .ok()
        .filter(std::fs::Metadata::is_file)
    else {
        return plain(404, "not found");
    };
    if meta.len() > MAX_BYTES {
        return plain(413, "too big");
    }
    let rendered = std::fs::read(&full)
        .map_err(ClipError::malformed)
        .and_then(|bytes| {
            let kind = OfficeKind::of(&full)
                .ok_or_else(|| ClipError::Malformed("not a preview format".into()))?;
            office_preview_html(&bytes, kind)
        });
    match rendered {
        Ok(html) => Served {
            status: 200,
            headers: vec![
                ("Content-Type", "text/html; charset=utf-8".into()),
                ("Content-Security-Policy", OFFICE_PREVIEW_CSP.into()),
            ],
            body: html.into_bytes(),
        },
        Err(err) => {
            eprintln!("[doki] document preview failed {rel}: {err}");
            plain(422, "unreadable")
        }
    }
}

/// 여러 보관함에서 순서대로 — 앞 보관함에 없으면(404) 뒤에서 찾는다(`serve_first` 와 같은 규칙)
pub fn serve_preview_first(vaults: &[PathBuf], url_path: &str) -> Served {
    let mut last = plain(404, "not found");
    for vault in vaults {
        let served = serve_preview(vault, url_path);
        if served.status != 404 {
            return served;
        }
        last = served;
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_alphabet_with_padding() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"png bytes"), "cG5nIGJ5dGVz");
    }

    #[test]
    fn zip_paths_fold_dots_but_keep_climbs_above_the_root() {
        assert_eq!(normalize("ppt/slides", "../media/a.png"), "ppt/media/a.png");
        assert_eq!(
            normalize("ppt/slides", "../../docProps/x.png"),
            "docProps/x.png"
        );
        assert_eq!(
            normalize("ppt/slides", "../../../ppt/media/a.png"),
            "../ppt/media/a.png"
        );
        assert_eq!(normalize("word", "/word/media/a.png"), "word/media/a.png");
        assert_eq!(
            rels_of("ppt/slides/slide1.xml"),
            "ppt/slides/_rels/slide1.xml.rels"
        );
    }

    #[test]
    fn every_markup_character_is_escaped() {
        assert_eq!(
            escape_html(r#"<img src=x onerror='a'>&"#),
            "&lt;img src=x onerror=&#39;a&#39;&gt;&amp;"
        );
    }
}
