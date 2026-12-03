//! 워드·파워포인트 미리보기 HTML(s18) — Electron 판 `office-preview.test.ts` 와 같은 장면을 Rust 변환기로.
//! 글자는 이스케이프되고, 그림은 media 안의 알려진 형식만 data: 로 실린다. 응답 상태는 렌더러가 문구를 고르는 값 그대로.
//! ui-hangul-ignore: 테스트 — 문서 속 글자

use std::fs;
use std::io::{Cursor, Write};

use doki_clip::preview::{OFFICE_PREVIEW_CSP, OfficeKind, office_preview_html, serve_preview};

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const REL: &str = r#"xmlns="http://schemas.openxmlformats.org/package/2006/relationships""#;
const OD: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
const PA: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

fn zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut buf);
    let opts = zip::write::SimpleFileOptions::default();
    for (name, body) in files {
        zip.start_file(*name, opts).unwrap();
        zip.write_all(body).unwrap();
    }
    zip.finish().unwrap();
    buf.into_inner()
}

fn b64(bytes: &[u8]) -> String {
    // 시험 쪽 기대값은 손으로 — 짧은 글자만 쓴다
    match bytes {
        b"png bytes" => "cG5nIGJ5dGVz".into(),
        b"not really a png" => "bm90IHJlYWxseSBhIHBuZw==".into(),
        _ => unreachable!(),
    }
}

// ---- docx

fn w_p(text: &str, style: Option<&str>, list: Option<(u32, u32)>) -> String {
    let mut props = String::new();
    if let Some(s) = style {
        props.push_str(&format!(r#"<w:pStyle w:val="{s}"/>"#));
    }
    if let Some((num, lvl)) = list {
        props.push_str(&format!(
            r#"<w:numPr><w:ilvl w:val="{lvl}"/><w:numId w:val="{num}"/></w:numPr>"#
        ));
    }
    let ppr = if props.is_empty() {
        String::new()
    } else {
        format!("<w:pPr>{props}</w:pPr>")
    };
    format!(r#"<w:p>{ppr}<w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

fn w_pic(alt: &str, embed: &str) -> String {
    format!(
        r#"<w:p><w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><wp:docPr id="1" name="p" descr="{alt}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:blipFill><a:blip r:embed="{embed}" xmlns:r="{OD}"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    )
}

fn docx(body: &str, extra: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let styles = format!(
        r#"{XML}<w:styles {W}><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style></w:styles>"#
    );
    let numbering = format!(
        r#"{XML}<w:numbering {W}><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#
    );
    let rels = format!(
        r#"{XML}<Relationships {REL}><Relationship Id="rIdImg" Type="{OD}/image" Target="media/image1.png"/><Relationship Id="rIdEmf" Type="{OD}/image" Target="media/image2.emf"/><Relationship Id="rIdOut" Type="{OD}/image" Target="../docProps/thumb.png"/><Relationship Id="rIdWeb" Type="{OD}/image" Target="https://example.com/x.png" TargetMode="External"/></Relationships>"#
    );
    let document = format!(r#"{XML}<w:document {W}><w:body>{body}</w:body></w:document>"#);
    let mut files = vec![
        ("word/styles.xml", styles.into_bytes()),
        ("word/numbering.xml", numbering.into_bytes()),
        ("word/_rels/document.xml.rels", rels.into_bytes()),
        ("word/media/image1.png", b"not really a png".to_vec()),
        ("word/media/image2.emf", b"emf".to_vec()),
        ("docProps/thumb.png", b"secret".to_vec()),
        ("word/document.xml", document.into_bytes()),
    ];
    files.retain(|(name, _)| !extra.iter().any(|(n, _)| n == name));
    files.extend(extra.iter().cloned());
    zip(&files)
}

fn word(body: &str) -> String {
    office_preview_html(&docx(body, &[]), OfficeKind::Docx).unwrap()
}

#[test]
fn word_headings_and_paragraphs_become_html_and_markup_stays_text() {
    let html = word(
        &(w_p("보고", Some("Heading1"), None)
            + &w_p("본문 &lt;script&gt;alert(1)&lt;/script&gt;", None, None)),
    );
    assert!(html.starts_with("<!doctype html>"), "{html}");
    assert!(html.contains("<h1>보고</h1>"), "{html}");
    assert!(
        html.contains("<p>본문 &lt;script&gt;alert(1)&lt;/script&gt;</p>"),
        "{html}"
    );
    assert!(!html.contains("<script"), "{html}");
}

#[test]
fn word_runs_lists_and_tables_keep_their_shape() {
    let bold = r#"<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>굵게</w:t></w:r><w:r><w:rPr><w:i/><w:b w:val="0"/></w:rPr><w:t>기울임</w:t></w:r></w:p>"#;
    let list = w_p("하나", None, Some((1, 0)))
        + &w_p("하나 아래", None, Some((1, 1)))
        + &w_p("둘", None, Some((1, 0)))
        + &w_p("첫째", None, Some((2, 0)));
    let cell = |text: &str, props: &str| {
        format!(
            "<w:tc><w:tcPr>{props}</w:tcPr>{}</w:tc>",
            w_p(text, None, None)
        )
    };
    let table = format!(
        "<w:tbl><w:tr>{}{}</w:tr><w:tr>{}{}{}</w:tr><w:tr>{}{}{}</w:tr></w:tbl>",
        cell("머리", r#"<w:gridSpan w:val="2"/>"#),
        cell("끝", ""),
        cell("세로", r#"<w:vMerge w:val="restart"/>"#),
        cell("가", ""),
        cell("나", ""),
        cell("", "<w:vMerge/>"),
        cell("다", ""),
        cell("라", ""),
    );
    let html = word(&format!("{bold}{list}{table}"));
    assert!(
        html.contains("<p><strong>굵게</strong><em>기울임</em></p>"),
        "{html}"
    );
    assert!(
        html.contains(
            "<ul><li>하나<ul><li>하나 아래</li></ul></li><li>둘</li></ul><ol><li>첫째</li></ol>"
        ),
        "{html}"
    );
    assert!(
        html.contains(r#"<tr><td colspan="2"><p>머리</p></td><td><p>끝</p></td></tr>"#),
        "{html}"
    );
    assert!(
        html.contains(r#"<tr><td rowspan="2"><p>세로</p></td><td><p>가</p></td><td><p>나</p></td></tr><tr><td><p>다</p></td><td><p>라</p></td></tr>"#),
        "{html}"
    );
}

#[test]
fn word_pictures_only_from_word_media_in_known_formats() {
    let html = word(
        &(w_pic("차트", "rIdImg")
            + &w_pic("도형", "rIdEmf")
            + &w_pic("밖", "rIdOut")
            + &w_pic("웹", "rIdWeb")),
    );
    assert!(
        html.contains(&format!(
            r#"<img src="data:image/png;base64,{}" alt="차트">"#,
            b64(b"not really a png")
        )),
        "{html}"
    );
    assert_eq!(html.matches("<img ").count(), 1, "{html}");
    assert!(
        !html.contains("c2VjcmV0"),
        "a part outside word/media leaked: {html}"
    );
    assert!(!html.contains("example.com"), "{html}");
    for alt in ["도형", "밖", "웹"] {
        assert!(html.contains(&format!("[IMAGE: {alt}]")), "{alt}: {html}");
    }
}

// ---- pptx

fn a_p(text: &str) -> String {
    format!("<a:p><a:r><a:t>{text}</a:t></a:r></a:p>")
}

fn p_sp(paras: &[String], ph: Option<&str>) -> String {
    let ph = match ph {
        None => String::new(),
        Some("") => r#"<p:ph idx="1"/>"#.into(),
        Some(kind) => format!(r#"<p:ph type="{kind}" idx="1"/>"#),
    };
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="s"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/>{}</p:txBody></p:sp>"#,
        paras.join("")
    )
}

fn pic(embed: &str, alt: &str) -> String {
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="4" name="p" descr="{alt}"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip xmlns:r="{OD}" r:embed="{embed}"/></p:blipFill><p:spPr/></p:pic>"#
    )
}

fn pptx(slides: &[String], extra: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let ids: String = (0..slides.len())
        .map(|i| format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 256 + i, i + 10))
        .collect();
    let rels: String = (0..slides.len())
        .map(|i| {
            format!(
                r#"<Relationship Id="rId{}" Type="{OD}/slide" Target="slides/slide{}.xml"/>"#,
                i + 10,
                i + 1
            )
        })
        .collect();
    let mut files: Vec<(String, Vec<u8>)> = vec![
        (
            "ppt/presentation.xml".into(),
            format!(r#"{XML}<p:presentation {PA} xmlns:r="{OD}"><p:sldIdLst>{ids}</p:sldIdLst></p:presentation>"#).into_bytes(),
        ),
        (
            "ppt/_rels/presentation.xml.rels".into(),
            format!("{XML}<Relationships {REL}>{rels}</Relationships>").into_bytes(),
        ),
    ];
    for (i, body) in slides.iter().enumerate() {
        files.push((
            format!("ppt/slides/slide{}.xml", i + 1),
            format!(r#"{XML}<p:sld {PA}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{body}</p:spTree></p:cSld></p:sld>"#).into_bytes(),
        ));
    }
    for (name, body) in extra {
        match files.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = body.clone(),
            None => files.push(((*name).to_string(), body.clone())),
        }
    }
    let borrowed: Vec<(&str, Vec<u8>)> =
        files.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
    zip(&borrowed)
}

fn slide_rels(rels: &[(&str, &str, bool)]) -> Vec<u8> {
    let body: String = rels
        .iter()
        .map(|(id, target, external)| {
            format!(
                r#"<Relationship Id="{id}" Type="{OD}/image" Target="{target}"{}/>"#,
                if *external {
                    r#" TargetMode="External""#
                } else {
                    ""
                }
            )
        })
        .collect();
    format!("<Relationships {REL}>{body}</Relationships>").into_bytes()
}

fn sections(html: &str) -> Vec<&str> {
    html.split("<section>")
        .skip(1)
        .map(|s| s.split("</section>").next().unwrap())
        .collect()
}

#[test]
fn slides_become_sections_in_show_order_with_escaped_text() {
    let bytes = pptx(
        &[
            p_sp(&[a_p("첫 장")], Some("title"))
                + &p_sp(&[a_p("&lt;img src=x onerror=alert(1)&gt;")], Some("")),
            p_sp(&[a_p("둘째 장 본문")], None),
        ],
        &[],
    );
    let html = office_preview_html(&bytes, OfficeKind::Pptx).unwrap();
    let found = sections(&html);
    assert_eq!(found.len(), 2, "{html}");
    assert!(found[0].contains("<h2>첫 장</h2>"), "{html}");
    assert!(
        found[0].contains("&lt;img src=x onerror=alert(1)&gt;"),
        "{html}"
    );
    assert!(found[1].contains("둘째 장 본문"), "{html}");
    assert!(!html.contains("<img src=x"), "{html}");
}

#[test]
fn slide_pictures_only_from_ppt_media_in_known_formats() {
    let bytes = pptx(
        &[pic("rIdOk", "차트")
            + &pic("rIdOut", "밖")
            + &pic("rIdWeb", "웹")
            + &pic("rIdEmf", "도형")
            + &pic("rIdNone", "없음")],
        &[
            (
                "ppt/slides/_rels/slide1.xml.rels",
                slide_rels(&[
                    ("rIdOk", "../media/image1.png", false),
                    ("rIdOut", "../../docProps/app.png", false),
                    ("rIdWeb", "https://example.com/x.png", true),
                    ("rIdEmf", "../media/image2.emf", false),
                ]),
            ),
            ("ppt/media/image1.png", b"png bytes".to_vec()),
            ("ppt/media/image2.emf", b"emf bytes".to_vec()),
            ("docProps/app.png", b"secret".to_vec()),
        ],
    );
    let html = office_preview_html(&bytes, OfficeKind::Pptx).unwrap();
    assert!(
        html.contains(&format!(
            r#"<img src="data:image/png;base64,{}" alt="차트">"#,
            b64(b"png bytes")
        )),
        "{html}"
    );
    assert_eq!(html.matches("<img ").count(), 1, "{html}");
    assert!(!html.contains("c2VjcmV0"), "{html}");
    assert!(!html.contains("example.com"), "{html}");
    for alt in ["밖", "웹", "도형", "없음"] {
        assert!(
            html.contains(&format!("<p>[IMAGE: {alt}]</p>")),
            "{alt}: {html}"
        );
    }
}

#[test]
fn a_cut_at_the_text_limit_leaves_a_marker_for_the_sentence() {
    let long = "ㄱ".repeat(70_000);
    let bytes = pptx(
        &[
            p_sp(&[a_p(&long)], None),
            p_sp(&[a_p(&long)], None),
            p_sp(&[a_p("끝 장")], None),
        ],
        &[],
    );
    let html = office_preview_html(&bytes, OfficeKind::Pptx).unwrap();
    assert_eq!(sections(&html).len(), 2);
    assert!(!html.contains("끝 장"));
    assert!(
        html.contains(r#"<p class="cut" data-cut-from="3"></p>"#),
        "cut marker"
    );
    let short =
        office_preview_html(&pptx(&[p_sp(&[a_p("한 장")], None)], &[]), OfficeKind::Pptx).unwrap();
    assert!(!short.contains("data-cut-from"));
}

#[test]
fn pictures_over_five_megabytes_are_left_as_marks() {
    let bytes = pptx(
        &[pic("rIdBig", "큰 그림")],
        &[
            (
                "ppt/slides/_rels/slide1.xml.rels",
                slide_rels(&[("rIdBig", "../media/big.png", false)]),
            ),
            ("ppt/media/big.png", vec![0u8; 5 * 1024 * 1024 + 1]),
        ],
    );
    let html = office_preview_html(&bytes, OfficeKind::Pptx).unwrap();
    assert!(!html.contains("<img "));
    assert!(html.contains("[IMAGE: 큰 그림]"));
}

#[test]
fn broken_files_and_doctype_documents_are_errors() {
    assert!(office_preview_html(b"not a zip", OfficeKind::Docx).is_err());
    let doctype = pptx(
        &[p_sp(&[a_p("x")], None)],
        &[(
            "ppt/presentation.xml",
            br#"<!DOCTYPE x [<!ENTITY a "b">]><p:presentation/>"#.to_vec(),
        )],
    );
    assert!(office_preview_html(&doctype, OfficeKind::Pptx).is_err());
    let word_doctype = docx(
        "",
        &[("word/document.xml", b"<!DOCTYPE x><w:document/>".to_vec())],
    );
    assert!(office_preview_html(&word_doctype, OfficeKind::Docx).is_err());
}

#[test]
fn preview_requests_answer_with_the_status_the_screen_reads() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = fs::canonicalize(tmp.path()).unwrap();
    fs::write(
        vault.join("a.pptx"),
        pptx(&[p_sp(&[a_p("한 장")], None)], &[]),
    )
    .unwrap();
    fs::write(vault.join("broken.docx"), b"not a zip").unwrap();
    fs::write(vault.join("note.md"), "# A\n").unwrap();
    let big = fs::File::create(vault.join("big.docx")).unwrap();
    big.set_len(20 * 1024 * 1024 + 1).unwrap();

    let ok = serve_preview(&vault, "/a.pptx");
    assert_eq!(ok.status, 200);
    assert_eq!(
        ok.header("Content-Security-Policy"),
        Some(OFFICE_PREVIEW_CSP)
    );
    assert_eq!(ok.header("Content-Type"), Some("text/html; charset=utf-8"));
    assert!(String::from_utf8(ok.body).unwrap().contains("한 장"));

    assert_eq!(serve_preview(&vault, "/broken.docx").status, 422);
    assert_eq!(serve_preview(&vault, "/big.docx").status, 413);
    assert_eq!(serve_preview(&vault, "/gone.docx").status, 404);
    assert_eq!(serve_preview(&vault, "/note.md").status, 403);
    assert_eq!(serve_preview(&vault, "/..%2Fescape.docx").status, 403);
}
