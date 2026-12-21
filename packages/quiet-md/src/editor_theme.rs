pub use crate::theme::{craft, c, ca, rgbaf, ta, TITLE, UI_FONT, MONO_FONT, BlockMetrics};
pub use crate::theme::{accent, accent_active, accent_hover, accent_tint};
/// The active theme's resolved style (themes.rs).
pub fn style() -> &'static crate::themes::Style { crate::themes::active() }
pub fn body_size() -> f32 { style().num("page.size") }
pub fn body_line() -> f32 { style().num("page.line") }
pub fn block_gap() -> f32 { style().num("p.gap") }
fn h(level: u8) -> u8 { level.clamp(1, 9) }
pub fn heading_metrics(level: u8) -> BlockMetrics {
    let (s, l) = (style(), h(level));
    BlockMetrics { size: s.num(&format!("h{l}.size")), line_height: s.num(&format!("h{l}.line")), mt: s.num(&format!("h{l}.mt")), mb: s.num(&format!("h{l}.mb")) }
}
pub fn heading_weight(level: u8) -> gpui::FontWeight { gpui::FontWeight(style().num(&format!("h{}.weight", h(level)))) }
/// 仅在绘制时解析通用界面字族。显式指定的正文字体和代码块使用各自的样式。
pub(crate) fn document_font(key: &str) -> &'static str {
    match style().font(key) {
        crate::themes::SYSTEM => crate::embed::ui_font(),
        family => family,
    }
}
pub fn heading_font(level: u8) -> &'static str { document_font(&format!("h{}.font", h(level))) }
pub fn heading_color(level: u8) -> Option<gpui::Hsla> { style().color(&format!("h{}.color", h(level))) }

/// 标题真正画在屏幕上的四个排版值。
///
/// 编辑器有两条渲染路径：Craft 读 active style 的 `h*.size/line/weight`，
/// 飞书走 [`crate::feishu_theme::heading_metrics`] 的硬编码值（还带 -0.02em
/// 字距）。宿主的笔记标题过去只读 active style 的 `h1.*`；嵌入宿主时
/// `settings::feishu()`（来自 preferences）和已载入的 style 可能不是同一套
/// base（主题文件没加载时 ACTIVE 仍是 Craft 的 plain style），于是标题拿到
/// 21/27/700、正文 H1 却是 26/36.4/500 —— 字号、粗细、行距全对不上。
/// 这里做唯一真值，两条渲染路径和宿主标题都从这里取，不再各读一套。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeadingTypography {
    pub size: f32,
    pub line_height: f32,
    pub weight: f32,
    pub letter_spacing: f32,
}

/// 指定 base 的标题排版（拆出来方便测试，不碰全局主题状态）。
pub fn heading_typography_for(feishu: bool, level: u8) -> HeadingTypography {
    if feishu {
        let m = crate::feishu_theme::heading_metrics(level);
        HeadingTypography {
            size: m.size,
            line_height: m.line_height,
            weight: gpui::FontWeight::MEDIUM.0,
            letter_spacing: m.size * -0.02,
        }
    } else {
        let m = heading_metrics(level);
        HeadingTypography {
            size: m.size,
            line_height: m.line_height,
            weight: heading_weight(level).0,
            letter_spacing: 0.,
        }
    }
}

/// 当前 base 的标题排版。
pub fn heading_typography(level: u8) -> HeadingTypography {
    heading_typography_for(crate::settings::feishu(), level)
}

/// The page title.
pub fn title() -> BlockMetrics { BlockMetrics { size: style().num("title.size"), line_height: style().num("title.line"), mt: 0., mb: 0. } }
/// 正文默认沿用宿主界面字体，单独配置的文档字族不受影响。
pub fn body_font() -> &'static str { document_font("page.font") }
/// Document colour tokens: a theme file may override any of them by name
/// (docs/THEMES.md); otherwise they come from the base style.
macro_rules! tokens {
    ($($n:ident),* $(,)?) => {
        #[allow(non_camel_case_types)]
        #[derive(Clone, Copy)]
        enum Tok { $($n),* }
        /// Names a theme file uses for the colour tokens, in index order.
        pub const TOKENS: &[&str] = &[$(stringify!($n)),*];
        /// The base style's value of token `i`.
        pub fn base_color(i: usize, feishu: bool) -> gpui::Hsla {
            const ALL: &[(fn() -> gpui::Hsla, fn() -> gpui::Hsla)] = &[$((crate::feishu_theme::Theme::$n, crate::theme::Theme::$n)),*];
            let base = if feishu { (ALL[i].0)() } else { (ALL[i].1)() };
            // 宿主设了主色时，强调色相关的 token 跟着换（见 theme::accent_override）。
            crate::theme::accent_override(TOKENS[i], base)
        }
        pub struct Theme;
        impl Theme {
            $(pub fn $n() -> gpui::Hsla { crate::themes::color(Tok::$n as usize).unwrap_or_else(|| base_color(Tok::$n as usize, crate::settings::feishu())) })*
        }
    };
}
tokens!(
    text, text_caption, text_placeholder, block_placeholder, text_disabled, text_code,
    link, link_hover, primary, primary_500, primary_fill_1, bg_body,
    bg_overlay, line_divider, line_border, fill_hover, fill_hover_strong, fill_pressed,
    fill_turninto_active, selection, block_hover, block_selected, handle_active, size_cell,
    size_cell_border, size_cell_active, size_cell_disabled, swatch_border, block_bg_area, todo_done,
    scrollbar_thumb, shadow, code_hover_ring, quote_bar, caret, pinned,
    table_header, table_line, table_bar_hover, table_bar_selected, danger_bar, danger_cell,
    danger, window, sidebar_text, sidebar_hover, sidebar_selected, sidebar_section,
    button_border, code_chip, code_chip_border, code_bg, code_gutter, code_gutter_line,
    code_border, code_line_number, caption, menu_highlight, popover_bg, separator_dots,
    todo_box, code_text,
);
fn hue(name: &str) -> &str { name.strip_prefix("light-").or_else(|| name.strip_prefix("medium-")).unwrap_or(name) }
pub fn text_color(name: &str) -> Option<gpui::Hsla> { style().palette("color", name).or_else(|| if crate::settings::feishu() { crate::feishu_theme::text_color(name) } else { crate::theme::text_color(name) }) }
pub fn bg_color(name: &str) -> Option<gpui::Hsla> { style().palette("highlight", name).or_else(|| if crate::settings::feishu() { crate::feishu_theme::bg_color(name) } else { crate::theme::bg_color(name) }) }
pub fn block_bg(name: &str) -> Option<gpui::Hsla> { style().palette("background", name).or_else(|| if crate::settings::feishu() { crate::feishu_theme::block_bg(name) } else { crate::theme::block_bg(name) }) }
pub fn bg_swatch(name: &str) -> Option<gpui::Hsla> { if crate::settings::feishu() { crate::feishu_theme::bg_swatch(name) } else { crate::theme::bg_swatch(name) } }
pub fn callout_bg(name: &str) -> Option<gpui::Hsla> { style().palette("callout", name).or_else(|| if crate::settings::feishu() { crate::feishu_theme::callout_bg(name) } else { crate::theme::callout_bg(name) }) }
pub fn callout_border(name: &str) -> Option<gpui::Hsla> { style().palette("border", hue(name)).or_else(|| if crate::settings::feishu() { crate::feishu_theme::callout_border(name) } else { crate::theme::callout_border(name) }) }
pub fn callout_border_swatch(name: &str) -> Option<gpui::Hsla> { if crate::settings::feishu() { crate::feishu_theme::callout_border_swatch(name) } else { crate::theme::callout_border_swatch(name) } }
pub use crate::theme::{shadow_button, shadow_menu, shadow_panel, shadow_dialog};

pub fn mono_font() -> &'static str { style().font("pre.font") }

impl Theme {
    pub fn icon() -> gpui::Hsla { if crate::theme::dark() { Self::text_code() } else { crate::theme::Theme::icon() } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_typography_matches_each_base() {
        let craft = heading_typography_for(false, 1);
        let cm = heading_metrics(1);
        assert_eq!(craft.size, cm.size);
        assert_eq!(craft.line_height, cm.line_height);
        assert_eq!(craft.weight, heading_weight(1).0);
        assert_eq!(craft.letter_spacing, 0.);

        let feishu = heading_typography_for(true, 1);
        let fm = crate::feishu_theme::heading_metrics(1);
        assert_eq!(feishu.size, fm.size);
        assert_eq!(feishu.line_height, fm.line_height);
        assert_eq!(feishu.weight, gpui::FontWeight::MEDIUM.0);
        assert!((feishu.letter_spacing - fm.size * -0.02).abs() < 1e-6);
    }

    #[test]
    fn feishu_keeps_its_letter_spacing() {
        // 两个 base 的字距不同：谁把排版合并成一套，这条就会挂。
        assert!(heading_typography_for(true, 1).letter_spacing < 0.);
        assert_eq!(heading_typography_for(false, 1).letter_spacing, 0.);
    }
}
