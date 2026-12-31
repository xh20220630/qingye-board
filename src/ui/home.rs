//! 首页的版式与可复用部件。所有数据与行为都由调用方提供，组件目录可用本地样例完整渲染。
//! 这里的尺寸始终是扣除导航、窗口外沿和并排助手后的逻辑像素。
use super::{art, command_button, kit_icon, motion, text_tabs};
use crate::theme::*;
use gpui::{prelude::*, *};
use gpui_component::{
    button::{Button, ButtonVariants},
    tab::TabBar,
};

pub(crate) const TYPES: &[&str] = &["全部类型", "服务器", "笔记", "应用"];
const ICONS: [&str; 3] = ["server", "notebook-pen", "blocks"];
const RESOURCE_TONES: [usize; 3] = [3, 4, 5];

fn row() -> Div {
    div().flex().items_center().min_w_0()
}
fn column() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}

pub(crate) fn library_tabs(starred: bool) -> TabBar {
    text_tabs(
        "recent-tabs",
        usize::from(starred),
        &["最近使用", "我的收藏"],
    )
}
pub(crate) fn filter_button(index: usize) -> Button {
    // 与表单选择器共用状态和轮廓，在首页工具栏里使用紧凑高度。
    super::form::select_base("resource-filter")
        .h(px(super::form::COMPACT))
        .text_size(px(typography().button))
        .accessibility_label("按类型筛选")
        .tooltip("按类型筛选")
        .child(kit_icon("list-filter", 16., fg_secondary()))
        .child(TYPES.get(index).copied().unwrap_or(TYPES[0]))
        .child(kit_icon("chevron-down", 13., fg_muted()))
        .when(index != 0, |b| {
            b.bg(primary_soft())
                .border_color(primary_ring())
                .text_color(accent_ink())
        })
}

/// 星标在固定的按钮内部变换，切换收藏时只改变图形与衬底，避免相邻的更多菜单发生位移。
#[derive(IntoElement)]
struct FavoriteStar(bool);

impl RenderOnce for FavoriteStar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let animate = motion::enabled(window, cx);
        let progress = gpui_base::motion::transition(
            "favorite-ink",
            if self.0 { 1_f32 } else { 0. },
            motion::transition(motion::FEEDBACK, animate),
            window,
            cx,
        );
        let scale = if animate { 0.94 + 0.06 * progress } else { 1. };
        // 收藏使用独立的琥珀色，与面板选中和当前焦点区分。
        let gold = tone(3);
        row()
            .size(px(26.))
            .justify_center()
            .rounded(px(7.))
            .bg(gold.opacity(0.13 * progress))
            .child(
                kit_icon("star", 16., fg_muted().blend(gold.opacity(progress)))
                    .with_transformation(Transformation::scale(size(scale, scale))),
            )
    }
}

pub(crate) fn favorite_button(id: impl Into<ElementId>, pinned: bool) -> Button {
    let label = if pinned {
        "取消收藏"
    } else {
        "加入收藏"
    };
    command_button(id, false)
        .ghost()
        .size(px(32.))
        .p_0()
        .accessibility_label(label)
        .tooltip(label)
        .child(FavoriteStar(pinned))
}

/// 资源面板也可单独嵌入组件库。断点依据面板自身的可用宽度计算，不依赖宿主窗口或快捷栏。
#[derive(Clone, Copy)]
pub(crate) struct ResourceLayout {
    width: f32,
}

impl ResourceLayout {
    pub(crate) fn new(width: f32) -> Self {
        Self { width }
    }

    pub(crate) fn inline_search(self) -> bool {
        self.width >= 604.
    }

    /// 工具条固定在资源面板顶端，独立的搜索行只在组合宽度不足时使用。
    pub(crate) fn panel(
        self,
        tabs: TabBar,
        field: Option<AnyElement>,
        toggle: Button,
        filter: impl IntoElement,
        list: Stateful<Div>,
    ) -> Div {
        let inline = self.inline_search();
        let searching = field.is_some();
        let mut field = field;
        let small = self.width < 420.;
        let controls = row()
            .gap(px(6.))
            .flex_none()
            .when(inline, |v| {
                v.child(
                    div()
                        .w(px((self.width * 0.27).clamp(170., 288.)))
                        .children(field.take()),
                )
            })
            .when(!inline, |v| v.child(toggle))
            .child(filter);
        let mut controls = Some(controls);
        column()
            .flex_1()
            .relative()
            .px(px(if small { 9. } else { 16. }))
            .pb(px(10.))
            .child(
                row()
                    .h(px(if small { 48. } else { 56. }))
                    .flex_none()
                    .child(div().w(px(202.)).flex_none().child(tabs))
                    .child(div().flex_1())
                    .when(!small, |el| el.children(controls.take())),
            )
            .when_some(controls, |el, buttons| {
                el.child(row().w_full().justify_end().mb(px(4.)).child(buttons))
            })
            .when_some(field, |el, input| el.child(div().mb(px(8.)).child(input)))
            // 页签自带底线，只有工具栏另起一行时才在列表上方补一条分隔线。
            .when(small || (!inline && searching), |el| {
                el.child(div().h(px(1.)).flex_none().bg(border_soft()))
            })
            .child(list)
    }

    /// 名称在窄窗里优先。地址缩入第二行，极窄时省略时间列，星标和上下文菜单保留。
    pub(crate) fn resource(
        self,
        id: impl Into<ElementId>,
        kind: usize,
        title: String,
        detail: String,
        time: String,
    ) -> Stateful<Div> {
        let narrow = self.width < 560.;
        let color = tone(RESOURCE_TONES[kind]);
        let mut label = column().flex_1().gap(px(2.)).child(
            div()
                .truncate()
                .font_weight(WEIGHT_MEDIUM)
                .text_size(px(typography().body))
                .child(title),
        );
        if narrow {
            label = label.child(
                div()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(fg_muted())
                    .child(detail.clone()),
            );
        }
        row()
            .id(id)
            .flex_none()
            .h(px(if narrow { 58. } else { 51. }))
            .gap(px(if narrow { 5. } else { 9. }))
            .px(px(if narrow { 2. } else { 8. }))
            // 资源行以留白分组，悬停覆盖整行，尾部命中区始终存在。
            .rounded(px(spacing().radius))
            .cursor_pointer()
            .hover(|s| s.bg(hover_fill()))
            .active(|s| s.bg(primary_soft()))
            .child(
                row()
                    .flex_none()
                    .size(px(32.))
                    .rounded(px(9.))
                    .bg(color.opacity(if is_dark() { 0.11 } else { 0.08 }))
                    .justify_center()
                    .child(kit_icon(ICONS[kind], 18., color)),
            )
            .child(label)
            .when(!narrow, |v| {
                v.child(
                    div()
                        .w(relative(0.30))
                        .truncate()
                        .text_size(px(13.))
                        .text_color(fg_muted())
                        .child(detail),
                )
            })
            .when(self.width >= 432., |v| {
                v.child(
                    div()
                        .w(px(99.))
                        .truncate()
                        .text_size(px(12.))
                        .text_color(fg_muted())
                        .child(time),
                )
            })
    }
}

/// 单独的滚动区让过滤工具和标题保持可见，空状态仍能容纳一个明确的恢复动作。
pub(crate) fn resource_list() -> Stateful<Div> {
    column()
        .id("home-resource-list")
        .py(px(6.))
        .gap(px(2.))
        .flex_1()
        .overflow_y_scroll()
}

pub(crate) fn empty_list(title: &'static str, detail: &'static str, action: Button) -> Div {
    column()
        .flex_none()
        .py(px(24.))
        .gap(px(7.))
        .items_center()
        .child(art::FOLDER.image().w(px(132.)).h(px(82.)).flex_none())
        .child(
            div()
                .text_size(px(15.))
                .font_weight(WEIGHT_SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(fg_muted())
                .child(detail),
        )
        .child(action)
}
