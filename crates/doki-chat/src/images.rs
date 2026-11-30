//! 질문에 붙인 그림 — IPC 너머 값은 믿지 않는다. 모양이 틀린 그림은 조용히 뺀다(Electron 판 `chat/images.ts`).
//! ui-hangul-ignore: 개발자 주석

use std::sync::LazyLock;

use regex::Regex;

use crate::types::ChatImage;

/// 한 질문에 붙일 수 있는 그림 수
pub const MAX_CHAT_IMAGES: usize = 5;
/// 그림 한 장의 상한 — Anthropic API 의 이미지 한 장 상한(5MB)
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
static BASE64: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9+/]+={0,2}$").expect("base64 pattern"));

fn decoded_bytes(data: &str) -> usize {
    let pad = if data.ends_with("==") {
        2
    } else {
        usize::from(data.ends_with('='))
    };
    (data.len() * 3 / 4).saturating_sub(pad)
}

pub fn chat_images_of(raw: &[ChatImage]) -> Vec<ChatImage> {
    raw.iter()
        .filter(|image| {
            TYPES.contains(&image.media_type.as_str())
                && !image.data.is_empty()
                && BASE64.is_match(&image.data)
                && decoded_bytes(&image.data) <= MAX_IMAGE_BYTES
        })
        .take(MAX_CHAT_IMAGES)
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(media_type: &str, data: &str) -> ChatImage {
        ChatImage {
            media_type: media_type.into(),
            data: data.into(),
        }
    }

    #[test]
    fn only_the_four_base64_formats_ride() {
        let png = image("image/png", "iVBORw0KGgo=");
        let webp = image("image/webp", "AAAA");
        assert_eq!(
            chat_images_of(&[png.clone(), webp.clone()]),
            vec![png.clone(), webp]
        );
        assert!(chat_images_of(&[image("image/svg+xml", "AAAA")]).is_empty());
        assert!(chat_images_of(&[image("image/png", "data:image/png;base64,AAAA")]).is_empty());
        assert!(chat_images_of(&[image("image/png", "")]).is_empty());
        assert_eq!(
            chat_images_of(&vec![png; MAX_CHAT_IMAGES + 2]).len(),
            MAX_CHAT_IMAGES
        );
        let big = "A".repeat((MAX_IMAGE_BYTES * 4).div_ceil(3) + 4);
        assert!(chat_images_of(&[image("image/png", &big)]).is_empty());
    }
}
