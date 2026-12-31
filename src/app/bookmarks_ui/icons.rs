use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::sync::Arc;

fn asset(bytes: &'static [u8], format: ImageFormat, size: f32) -> Img {
    img(Arc::new(Image::from_bytes(format, bytes.to_vec())))
        .object_fit(ObjectFit::Contain)
        .size(px(size))
        .flex_none()
}

pub(super) fn bookmark(size: f32) -> Img {
    asset(
        include_bytes!("../../../assets/bookmarks/bookmark.svg"),
        ImageFormat::Svg,
        size,
    )
}

pub(super) fn folder(open: bool) -> Img {
    let bytes: &[u8] = if open {
        include_bytes!("../../../assets/bookmarks/folder-open.svg")
    } else {
        include_bytes!("../../../assets/bookmarks/folder.svg")
    };
    asset(bytes, ImageFormat::Svg, 21.)
}

pub(super) fn browser(name: &str, size: f32) -> Div {
    // Chrome 和 Edge 的 Windows 图标自带透明留白。
    let (bytes, scale): (&[u8], f32) = match name {
        "Google Chrome" => (include_bytes!("../../../assets/bookmarks/chrome.png"), 1.48),
        "Chrome Beta" => (
            include_bytes!("../../../assets/bookmarks/chrome-beta.png"),
            1.48,
        ),
        "Microsoft Edge" => (include_bytes!("../../../assets/bookmarks/edge.png"), 1.34),
        "Edge Beta" => (
            include_bytes!("../../../assets/bookmarks/edge-beta.png"),
            1.34,
        ),
        "Brave" => (include_bytes!("../../../assets/bookmarks/brave.png"), 1.05),
        "Chromium" => (include_bytes!("../../../assets/bookmarks/chromium.png"), 1.),
        _ => return div().child(folder(false)),
    };
    div()
        .flex()
        .flex_none()
        .size(px(size))
        .items_center()
        .justify_center()
        .child(asset(bytes, ImageFormat::Png, size * scale))
}

pub(super) fn site(link: &Bookmark, size: f32) -> Div {
    let tile = div()
        .flex()
        .flex_none()
        .size(px(size))
        .rounded(px(5.))
        .items_center()
        .justify_center();
    if let Some(origin) = &link.origin
        && !origin.favicon.is_empty()
        && let Ok(bytes) = STANDARD.decode(&origin.favicon)
        && bookmarks::import::valid_icon(&bytes)
    {
        return tile.child(
            img(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
                .size(px(size - 2.))
                .object_fit(ObjectFit::Contain),
        );
    }
    let url = url::Url::parse(&link.url).ok();
    let host = url
        .as_ref()
        .and_then(|url| url.host_str())
        .unwrap_or(&link.title);
    let host = host.strip_prefix("www.").unwrap_or(host);
    let colors = [
        0x3369c5, 0x097e83, 0x8653c4, 0xbd5144, 0x367e54, 0xb53d72, 0x5064bb,
    ];
    let hash = host
        .bytes()
        .fold(0usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize));
    tile.bg(rgb(colors[hash % colors.len()]))
        .text_color(rgb(0xffffff))
        .text_size(px(size * 0.6))
        .line_height(px(size))
        .font_weight(WEIGHT_SEMIBOLD)
        .child(host.chars().take(1).collect::<String>().to_uppercase())
}
