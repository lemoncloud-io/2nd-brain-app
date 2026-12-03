//! roxmltree 위의 작은 도우미 — DTD 는 roxmltree 기본값대로 거절한다(Electron 판 `assertNoDoctype`)
//! ui-hangul-ignore: 개발자 주석

use roxmltree::{Document, Node, ParsingOptions};

use crate::ClipError;

pub fn parse<'a>(text: &'a str, what: &str) -> Result<Document<'a>, ClipError> {
    let options = ParsingOptions {
        allow_dtd: false,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(text, options).map_err(|e| match e {
        roxmltree::Error::DtdDetected => ClipError::Doctype(what.to_string()),
        other => ClipError::Malformed(format!("{what}: {other}")),
    })
}

/// 지역 이름(접두 없이)이 같은 자식 요소들
pub fn children<'a, 'i>(
    node: Node<'a, 'i>,
    local: &'static str,
) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children()
        .filter(move |c| c.is_element() && c.tag_name().name() == local)
}

pub fn child<'a, 'i>(node: Node<'a, 'i>, local: &'static str) -> Option<Node<'a, 'i>> {
    children(node, local).next()
}

/// 지역 이름 경로를 따라 첫 요소
pub fn path<'a, 'i>(node: Node<'a, 'i>, steps: &[&'static str]) -> Option<Node<'a, 'i>> {
    let mut at = node;
    for step in steps {
        at = child(at, step)?;
    }
    Some(at)
}

/// 접두 없이 지역 이름으로 속성을 찾는다(`r:embed` → `embed`)
pub fn attr<'a>(node: Node<'a, '_>, local: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == local)
        .map(|a| a.value())
}

pub fn local<'a>(node: Node<'a, '_>) -> &'a str {
    node.tag_name().name()
}
