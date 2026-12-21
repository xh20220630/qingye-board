pub use crate::ui::*;
use gpui::*;
use crate::feishu_theme::{self as theme, Theme};

/// 图标资源路径：gpui-kit 内置 Lucide 图标（`gpui-kit-assets` 的 `icons/`），
/// 由宿主注册的 AssetSource 提供，与 gpui-notion 用的是同一套。
pub(crate) fn icon_path(name: &str) -> SharedString {
    SharedString::from(format!("icons/{}.svg", crate::ui::lucide(name)))
}

pub fn popover() -> Div {
    div()
        .bg(crate::theme::raised(Theme::bg_body()))
        .border_1()
        .border_color(Theme::line_border())
        .rounded(px(MENU_RADIUS))
        .shadow(theme::shadow_menu())
        // 菜单可能绘制到独立浮层，不能依赖正文容器继承字体。
        .font_family(crate::embed::ui_font())
        .text_color(Theme::text())
}
pub fn panel() -> Div {
    div()
        .bg(crate::theme::raised(Theme::bg_body()))
        .border_1()
        .border_color(Theme::line_border())
        .rounded(px(MENU_RADIUS))
        .shadow(theme::shadow_panel())
        .font_family(crate::embed::ui_font())
        .text_color(Theme::text())
}
pub use crate::ui::{MENU_RADIUS, ROW_RADIUS, MENU_ROW_H, MENU_PAD_Y, MENU_INSET};

pub fn menu() -> Div { crate::ui::popover() }

// Keep the editor's selection and hover targets fixed while the menu appears.
pub fn reveal(id: &'static str, menu: Stateful<Div>) -> impl IntoElement {
    menu.with_animation(
        id,
        Animation::new(std::time::Duration::from_millis(160)).with_easing(|t| 1. - (1. - t).powi(4)),
        |d, progress| d.opacity(progress),
    )
}

pub fn menu_row(id: impl Into<ElementId>, group: SharedString) -> Stateful<Div> { crate::ui::menu_row(id, group) }
pub fn menu_label(label: impl Into<SharedString>, _group: SharedString, _hover: Hsla) -> Div {
    div().whitespace_nowrap().child(crate::settings::label(label.into()))
}
pub fn menu_glyph(name: &str, size: f32, _group: SharedString) -> Svg { icon(name, size, Theme::icon()) }
