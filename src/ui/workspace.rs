//! 工作区的视觉骨架。只管理层级与手感，滚动句柄、菜单、焦点和业务状态归调用方。
//! 文件夹只画在外层，内嵌的编辑器和表格不再叠加同形的折角。
use super::kit_icon;
use crate::theme::*;
use gpui::{prelude::*, *};

pub(crate) const HEADER: f32 = 50.;
pub(crate) const GUTTER: f32 = 8.;

/// 带页签的工具页在顶部留出银色折痕，服务器的小应用栏独立布局。
pub(crate) fn header() -> Div {
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .w_full()
        .h(px(HEADER))
        .px(px(18.))
        .bg(relief(
            surface_color().blend(fg_color().opacity(0.028)),
            surface_color(),
        ))
        .child(folded_corner())
}

/// 左右两列之间留出窄暗缝。已有顶部页签时复用页签下沿的留白。
pub(crate) fn split(below_header: bool) -> Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .gap(px(GUTTER))
        .px(px(GUTTER))
        .pb(px(GUTTER))
        .when(!below_header, |s| s.pt(px(GUTTER)))
        .bg(rail_color())
        .overflow_hidden()
}

/// 背页下沉 14 px，首行按钮从第 16 px 开始，保证窄侧栏的右侧操作也落在前页内。
pub(crate) fn rail(width: f32) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(width))
        .min_h_0()
        .px(px(11.))
        .pt(px(16.))
        .pb(px(12.))
        .gap(px(10.))
        .child(folder_surface())
}

pub(crate) fn heading(icon: &'static str, title: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .flex_none()
        .min_w_0()
        .pl(px(5.))
        .h(px(34.))
        .gap(px(9.))
        .child(kit_icon(icon, 18., fg_color()))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .truncate()
                .font_weight(WEIGHT_SEMIBOLD)
                .text_size(px(16.))
                .child(title),
        )
}

/// 只在新选中项上绘制短暂入场。列表很长时不为每个可见行分配动画状态。
#[derive(IntoElement)]
struct SelectionEdge;

impl RenderOnce for SelectionEdge {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let animate = super::motion::enabled(window, cx);
        div()
            .absolute()
            .left_0()
            .w(px(3.))
            .rounded_full()
            .bg(accent_color())
            .with_animation(
                "selected-edge",
                super::ease(super::motion::FEEDBACK, animate),
                |s, v| {
                    let inset = px(6. + (1. - v) * 5.);
                    s.top(inset).bottom(inset).opacity(0.45 + v * 0.55)
                },
            )
    }
}

/// 列表只在选中时画短竖线，绝对定位避免切换时文字横移。悬停使用弱填充，不能盖掉选中态。
pub(crate) fn item(id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .flex_none()
        .min_w_0()
        .px(px(10.))
        .gap(px(9.))
        .rounded(px(spacing().radius))
        .text_size(px(typography().body))
        .cursor_pointer()
        .when(selected, |s| {
            s.bg(primary_soft())
                .text_color(accent_ink())
                .child(SelectionEdge)
        })
        .when(!selected, |s| {
            s.text_color(fg_secondary())
                .hover(|s| s.bg(hover_fill()).text_color(fg_color()))
        })
        .active(|s| s.bg(picked_color()))
}

/// 无需独立滚动的卡片、浮层和正文共享哑光材质，只有最外层浮窗负责阴影。
pub(crate) fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .rounded(px(spacing().radius_lg))
        .border_1()
        .border_color(border())
        .bg(relief(
            surface_color().blend(fg_color().opacity(0.021)),
            surface_color(),
        ))
}

pub(crate) fn document() -> Div {
    panel()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .bg(surface_color())
}

/// 会话标签的活动页底色与正文一致。底部不穿过活动标签画分隔线。
pub(crate) fn sessions() -> Div {
    div()
        .flex()
        .items_center()
        .flex_none()
        .h(px(42.))
        .min_w_0()
        .gap(px(6.))
        .px(px(10.))
        .bg(rail_color())
}

/// 页签的底边贴合正文，旁边的折叠与新建按钮仍在工具栏中线对齐。
pub(crate) fn session_slot() -> Div {
    div().flex_1().min_w_0().self_end()
}

/// 操作行与标题栏区分，不在工具条外再画卡片。
pub(crate) fn toolbar() -> Div {
    div()
        .flex()
        .items_center()
        .flex_none()
        .min_w_0()
        .px(px(12.))
        .gap(px(8.))
        .h(px(46.))
        .border_b_1()
        .border_color(border_soft())
}

/// 连接图标和服务标识共用尺寸与圆角，普通图标使用中性底座。
pub(crate) fn well(size: f32) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .size(px(size))
        .rounded(px((size * 0.28).min(spacing().radius_lg)))
        .border_1()
        .border_color(border())
        .bg(relief(
            surface_color().blend(fg_color().opacity(0.085)),
            rail_color(),
        ))
}

/// 空状态复用项目的场景插画。短窗口优先收缩插画，保留说明和可执行的操作。
pub(crate) fn empty(
    scene: &'static super::art::Illustration,
    title: &'static str,
    note: impl Into<SharedString>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .min_w_0()
        .gap(px(8.))
        .text_color(fg_color())
        .child(
            div()
                .w(px(160.))
                .max_w_full()
                .h(px(100.))
                .min_h(px(42.))
                .mb(px(4.))
                .child(scene.image().size_full()),
        )
        .child(
            div()
                .text_size(px(20.))
                .line_height(px(29.))
                .font_weight(WEIGHT_SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .max_w(px(430.))
                .px(px(12.))
                .text_center()
                .text_size(px(13.))
                .line_height(px(21.))
                .text_color(fg_muted())
                .mb(px(8.))
                .child(note.into()),
        )
}

/// 品牌图标保留配套底色，不受主题强调色影响。
pub(crate) fn brand_tile(size: f32, color: u32) -> Div {
    well(size).bg(rgb(color)).border_color(transparent())
}

pub(crate) fn count(value: usize) -> Div {
    div()
        .flex_none()
        .px(px(7.))
        .rounded(px(6.))
        .bg(hover_fill())
        .text_color(fg_secondary())
        .text_size(px(12.))
        .line_height(px(20.))
        .child(value.to_string())
}

pub(crate) fn grid() -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .rounded(px(spacing().radius))
        .overflow_hidden()
        .bg(rail_color())
        .border_1()
        .border_color(border())
}

#[cfg(all(debug_assertions, feature = "dev-tools"))]
pub(crate) fn status(label: impl Into<SharedString>, color: Rgba, ok: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .px(px(6.))
        .text_color(color)
        .font_weight(WEIGHT_SEMIBOLD)
        .text_size(px(13.))
        .child(kit_icon(
            if ok { "circle-check" } else { "circle-alert" },
            16.,
            color,
        ))
        .child(label.into())
}

/// 命令和路径是只读文本，使用内凹底色和稳定的等宽行距，不改变复制内容。
pub(crate) fn code_block() -> Div {
    div()
        .min_w_0()
        .p(px(12.))
        .rounded(px(spacing().radius))
        .border_1()
        .border_color(border_soft())
        .bg(inset_color())
        .font_family(MONO)
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(fg_color())
}
