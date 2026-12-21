//! 请求视觉规则只依赖方法名和文本，工作区、保存弹窗、组件预览都能复用。
use crate::theme::*;
use gpui::{prelude::*, *};

/// 动词是实际操作类型，不能套用面板强调色。读取为绿、新建为琥珀、覆盖为蓝、部分修改为青。
/// 未知扩展方法仍保留完整标签，不能被误认为一次读取或删除。
pub(crate) fn method_color(method: &str) -> Rgba {
    match method {
        "GET" => success_text_color(),
        "POST" => tone(3),
        "PUT" => tone(0),
        "PATCH" => tone(5),
        "DELETE" => rgb(if is_dark() { 0xff8980 } else { 0xb42318 }),
        "HEAD" => rgb(if is_dark() { 0xc3aaff } else { 0x6946c7 }),
        "OPTIONS" => tone(4),
        _ => fg_secondary(),
    }
}

pub(crate) fn method_badge(method: &'static str) -> Div {
    let color = method_color(method);
    div()
        .text_color(color)
        .bg(color.opacity(0.09))
        .rounded(px(4.))
        .text_size(px(11.))
        .px(px(5.))
        .font_weight(WEIGHT_BOLD)
        .child(method)
}

/// 只给格式化后的 JSON 加颜色。限定字节数和色段数，避免大响应在切换视图时阻塞 UI。
/// 匹配得到的范围就是原文的 UTF-8 字节位置，复制、检索与导出始终使用原文。
pub(crate) fn response_text(text: String, json: bool) -> StyledText {
    if !json || text.len() > 128 * 1024 {
        return StyledText::new(text);
    }
    static TOKEN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#""(?:[^"\\]|\\.)*"|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|true|false|null"#)
            .unwrap()
    });
    let highlights = TOKEN
        .find_iter(&text)
        .take(4096)
        .map(|m| {
            let color = match m.as_str().as_bytes()[0] {
                // 仍按语法区分键和值，切色不改变原文或用于选择、复制的字节范围。
                b'"' if text[m.end()..].starts_with(':') => tone(2),
                b'"' => {
                    if is_dark() {
                        rgb(0xdef07c)
                    } else {
                        rgb(0x496700)
                    }
                }
                b't' | b'f' | b'n' => {
                    if is_dark() {
                        rgb(0xc3aaff)
                    } else {
                        rgb(0x6946c7)
                    }
                }
                _ => tone(0),
            };
            (
                m.range(),
                HighlightStyle {
                    color: Some(color.into()),
                    ..Default::default()
                },
            )
        })
        .collect::<Vec<_>>();
    StyledText::new(text).with_highlights(highlights)
}
