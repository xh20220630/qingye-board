//! 首页的版式与可复用部件。所有数据与行为都由调用方提供，组件目录可用本地样例完整渲染。
//! 这里的尺寸始终是扣除导航、窗口外沿和并排助手后的逻辑像素。
use super::{action_button, art, command_button, kit_icon, motion, text_tabs};
use crate::theme::*;
use chrono::{Datelike, Timelike};
use gpui::{prelude::*, *};
use gpui_component::{
    button::{Button, ButtonVariants},
    tab::TabBar,
    tooltip::Tooltip,
};

pub(crate) const TYPES: &[&str] = &[
    "全部类型",
    "数据库",
    "终端",
    "接口请求",
    "服务器",
    "笔记",
    "工具",
];
const ICONS: [&str; 6] = [
    "database",
    "square-terminal",
    "send",
    "server",
    "notebook-pen",
    "braces",
];
// 入口和最近使用列表共用数据库蓝、终端绿、请求橙和服务器黄。
pub(crate) const LAUNCHERS: [(&art::Illustration, &str, &str); 4] = [
    (&art::DATABASE, "连接数据库", "浏览表与执行 SQL"),
    (&art::TERMINAL, "打开终端", "本地与 SSH 会话"),
    (&art::REQUEST, "新建请求", "调试 HTTP 接口"),
    (&art::SERVER, "管理服务器", "连接与管理主机"),
];

fn row() -> Div {
    div().flex().items_center().min_w_0()
}
fn column() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}

pub(crate) fn new_button() -> Button {
    action_button("home-new", "plus", "新建", true).child(kit_icon(
        "chevron-down",
        14.,
        on_accent(),
    ))
}
pub(crate) fn example_button(highlight: bool) -> Button {
    action_button("example-sql", "database", "SQL 练习场", highlight)
        .tooltip("使用本地示例库练习查询")
}
pub(crate) fn open_button() -> Button {
    action_button("home-open", "folder-open", "打开", false).tooltip("打开本地 SQLite 文件")
}
pub(crate) fn guide_button() -> Button {
    command_button("home-tour", false)
        .ghost()
        .text_color(fg_secondary())
        .child("快速上手")
        .child(kit_icon("arrow-up-right", 14., fg_muted()))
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

#[derive(Clone, Copy)]
pub(crate) struct HomeLayout {
    width: f32,
    pad: f32,
    hero: f32,
    deck: f32,
    rail: f32,
    gap: f32,
    strip: f32,
    pub(crate) resources: ResourceLayout,
    compact: bool,
    wrap: bool,
}

impl HomeLayout {
    pub(crate) fn new(width: f32, height: f32) -> Self {
        // 宽屏固定列表与标题，紧凑窗口先合并快捷入口，再将四个入口拆成两行。
        // 极矮窗口允许外层滚动，避免在缩小窗口或展开助手时裁掉主操作。
        let width = width.clamp(280., 1480.);
        let compact = width < 868. || height < 527.;
        let wrap = width < 598.;
        let pad = if wrap {
            10.
        } else if compact {
            14.
        } else {
            (width * 0.018).clamp(16., 28.)
        };
        let gap = if compact { 10. } else { 14. };
        let rail = if compact {
            0.
        } else {
            (width * 0.23).clamp(222., 316.)
        };
        let list_width = width - pad * 2. - if compact { 0. } else { rail + gap };
        let hero = if wrap {
            163.
        } else {
            (height * 0.29).clamp(168., 244.)
        };
        // 入口条本身和列表之间的间距只计算一次，避免整页与列表各自产生一段多余的滚动。
        let strip = if !compact {
            0.
        } else if wrap {
            100.
        } else {
            56.
        };
        let min_deck = if compact {
            strip + gap + if list_width < 420. { 292. } else { 244. }
        } else {
            332.
        };
        let deck = (height - hero - pad).max(min_deck);
        Self {
            width,
            pad,
            hero,
            deck,
            rail,
            gap,
            strip,
            resources: ResourceLayout::new(list_width),
            compact,
            wrap,
        }
    }

    /// 问候和日期从系统本地时间派生，字号受可用高度限制。机器人插画与文字互不覆盖。
    pub(crate) fn welcome(
        self,
        name: &str,
        new: impl IntoElement,
        lab: Button,
        open: Button,
        guide: Option<Button>,
    ) -> Div {
        let now = chrono::Local::now();
        let hour = now.hour();
        let greeting = match hour {
            5..=10 => "早上好",
            11..=13 => "中午好",
            14..=17 => "下午好",
            18..=23 => "晚上好",
            _ => "夜深了",
        };
        let day = ["一", "二", "三", "四", "五", "六", "日"]
            [now.weekday().num_days_from_monday() as usize];
        let date = if self.wrap {
            format!("{} 月 {} 日　星期{day}", now.month(), now.day())
        } else {
            format!(
                "{} 年 {} 月 {} 日　星期{day}",
                now.year(),
                now.month(),
                now.day()
            )
        };
        let small = self.width < 390.;
        let show_art = self.width >= 610.;
        let title_size = (self.width * 0.037).clamp(28., (self.hero * 0.20).min(46.));
        row()
            .h(px(self.hero))
            .flex_none()
            .px(px(if self.wrap { 4. } else { self.pad + 6. }))
            .child(
                column()
                    .flex_1()
                    .items_start()
                    .justify_center()
                    .child(
                        row()
                            .gap(px(9.))
                            .h(px(30.))
                            .text_size(px(13.))
                            .text_color(fg_muted())
                            .child(kit_icon(
                                if (6..=18).contains(&hour) {
                                    "sun"
                                } else {
                                    "moon-star"
                                },
                                18.,
                                if (6..=18).contains(&hour) {
                                    tone(3)
                                } else {
                                    tone(0)
                                },
                            ))
                            .child(date)
                            .when_some(guide, |el, guide| {
                                el.child(div().ml(px(3.)).h(px(13.)).w(px(1.)).bg(border()))
                                    .child(guide)
                            }),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .mt(px(if self.hero < 190. { 5. } else { 11. }))
                            .mb(px(if self.hero < 190. { 15. } else { 23. }))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .text_size(px(title_size))
                            .line_height(px(title_size * 1.24))
                            .child(format!("{greeting}，{name}")),
                    )
                    .child(
                        row()
                            .gap(px(if small { 5. } else { 10. }))
                            .child(new)
                            .children([lab, open].map(|b| {
                                b.when(small, |b| b.px(px(6.)).gap(px(4.)).text_size(px(12.)))
                            })),
                    ),
            )
            .when(show_art, |el| {
                el.child(
                    // 问候区宽度优先留给本人昵称和常用操作，机器人随可用高度等比缩放。
                    art::HELPER
                        .image()
                        .w(px((self.width * 0.415).min((self.hero - 12.) * 1.94)))
                        .h(px(self.hero - 12.))
                        .mr(px(self.pad))
                        .flex_none(),
                )
            })
    }

    /// 左侧只保留一张折页。图标和箭头响应悬停，按钮本身不位移，连续操作时命中区不漂移。
    pub(crate) fn shortcuts(
        self,
        lifts: [f32; 4],
        motion: bool,
        bind: impl Fn(usize, Stateful<Div>) -> Stateful<Div>,
        palette: Button,
    ) -> Div {
        let control = |i: usize| {
            let (icon, title, desc) = LAUNCHERS[i];
            // 悬停只在底色和图标上反馈。减少动效时保留色差，文字、点击区和箭头都留在原位。
            let strength = lifts[i].clamp(0., 1.);
            let lift = if motion { strength } else { 0. };
            let tint = tone(i);
            let art_width = if self.compact {
                27.
            } else if self.rail < 248. {
                38.
            } else {
                46.
            };
            let button = row()
                .relative()
                .id(format!("launch-{i}"))
                .aria_label(title)
                .flex_1()
                .min_h_0()
                .cursor_pointer()
                .gap(px(if self.compact { 7. } else { 11. }))
                .px(px(if self.compact { 4. } else { 10. }))
                .rounded(px(10.))
                .bg(tint.opacity(0.085 * strength))
                .when(self.compact, |v| {
                    v.h_full()
                        .justify_center()
                        .tooltip(move |w, cx| Tooltip::new(desc).build(w, cx))
                })
                .active(|v| v.bg(primary_soft()))
                .child(
                    // 固定容器保证焦点和命中区不动，只有插画在悬停时抬起。
                    div()
                        .flex_none()
                        .w(px(art_width))
                        .h(px(art_width * 0.87))
                        .relative()
                        .top(px(-2.5 * lift))
                        .child(icon.image().size_full()),
                )
                .child(
                    column()
                        .when(!self.compact, |v| v.flex_1())
                        .gap(px(4.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(if self.compact { 13. } else { 14. }))
                                .font_weight(WEIGHT_MEDIUM)
                                .child(title),
                        )
                        .when(!self.compact, |v| {
                            v.child(
                                div()
                                    .truncate()
                                    .text_color(fg_muted())
                                    .text_size(px(12.))
                                    .child(desc),
                            )
                        }),
                )
                .when(!self.compact, |v| {
                    v.child(
                        kit_icon(
                            "arrow-up-right",
                            15.,
                            fg_muted().blend(tint.opacity(strength)),
                        )
                        .opacity(0.55 + strength * 0.45)
                        .with_transformation(Transformation::translate(point(
                            px(2. * lift),
                            px(-2. * lift),
                        ))),
                    )
                });
            bind(i, button)
        };
        if self.compact {
            let strip = |ids: std::ops::Range<usize>| {
                let start = ids.start;
                let mut part = row().flex_1().w_full().min_h_0();
                for i in ids {
                    if i != start {
                        part = part.child(div().w(px(1.)).h(px(21.)).bg(border()));
                    }
                    part = part.child(control(i));
                }
                part
            };
            return column()
                .h(px(self.strip))
                .flex_none()
                .border_y_1()
                .border_color(border_soft())
                .py(px(3.))
                .child(strip(0..if self.wrap { 2 } else { 4 }))
                .when(self.wrap, |v| v.child(strip(2..4)));
        }
        column()
            .relative()
            .w(px(self.rail))
            .h_full()
            .flex_none()
            .child(folder_surface())
            .px(px(10.))
            .pb(px(11.))
            .child(
                row()
                    .flex_none()
                    .h(px(60.))
                    .px(px(12.))
                    .gap(px(10.))
                    .child(kit_icon("layout-grid", 19., fg_secondary()))
                    .child(
                        div()
                            .font_weight(WEIGHT_SEMIBOLD)
                            .text_size(px(16.))
                            .child("快捷入口"),
                    ),
            )
            .child(div().mx(px(11.)).h(px(1.)).bg(border_soft()))
            .child(
                column()
                    .flex_1()
                    .py(px(6.))
                    .gap(px(2.))
                    .children((0..4).map(control)),
            )
            .child(palette)
    }

    pub(crate) fn page(self, hero: Div, shortcuts: Div, library: Div) -> AnyElement {
        column()
            .relative()
            .id("dashboard")
            .size_full()
            .items_center()
            .overflow_y_scroll()
            // 中性桌面衬托前面的两张折页，保留右上角与闪电呼应的斜切边。
            .bg(inset_color())
            .child(folded_corner())
            .child(
                column()
                    .flex_none()
                    .w_full()
                    .max_w(px(self.width))
                    .px(px(self.pad))
                    .pb(px(self.pad))
                    .child(hero)
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .min_w_0()
                            .flex_none()
                            .gap(px(self.gap))
                            .h(px(self.deck))
                            .when(self.compact, |v| v.flex_col())
                            .child(shortcuts)
                            .child(library),
                    ),
            )
            .into_any_element()
    }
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
            .child(collection_surface())
            .px(px(if small { 9. } else { 16. }))
            .pb(px(10.))
            .child(
                row()
                    // 折页右肩比左侧低 17 px。左右同排时让控件在肩部下方居中，避免贴住折边。
                    .h(px(if small { 51. } else { 68. }))
                    .pt(px(if small { 7. } else { 17. }))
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
        let color = tone(kind);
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

pub(crate) fn palette_button() -> Button {
    command_button("home-palette", false)
        .h(px(36.))
        .w_full()
        .child(kit_icon("search", 16., fg_secondary()))
        .child("搜索命令")
        .child(div().flex_1())
        // 键帽只提供快捷键提示，不抢走整个命令入口的鼠标事件。
        .child(row().gap(px(3.)).children(["Ctrl", "K"].map(|key| {
            div()
                .text_color(fg_secondary())
                .text_size(px(11.))
                .line_height(px(18.))
                .px(px(5.))
                .rounded(px(4.))
                .bg(hover_fill())
                .child(key)
        })))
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
