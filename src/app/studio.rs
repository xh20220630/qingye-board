use super::{state::InputId, *};
use chrono::{Datelike, Timelike};
use gpui_component::dialog::{Dialog, DialogFooter};
use gpui_component::tooltip::Tooltip;
use std::sync::{Arc, OnceLock};

#[derive(Default)]
pub(super) struct Studio {
    rail: Slide,
    nav: Slide,
    hovered_tile: Option<usize>,
    tile_lift: [Slide; 4],
    starred: bool,
    searching: bool,
    filter: usize,
    pub palette: bool,
    pub refocus: bool,
    pub cursor: usize,
    pub tools_editor: bool,
    pub terminal_open: bool,
    pub terminal: super::terminal::Sessions,
    pub pins: Vec<String>,
    pub picker_error: String,
}
pub(super) fn ease(ms: u64, motion: bool) -> Animation {
    Animation::new(Duration::from_millis(if motion { ms } else { 1 }))
        .with_easing(move |t| if motion { 1. - (1. - t).powi(4) } else { 1. })
}

fn graphic(cache: &'static OnceLock<Arc<Image>>, bytes: &'static [u8]) -> Img {
    img(cache
        .get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.to_vec())))
        .clone())
}
pub(super) fn glyph(size: f32) -> impl IntoElement + use<> {
    static ICON: OnceLock<Arc<Image>> = OnceLock::new();
    graphic(&ICON, include_bytes!("../../assets/studio/glyph.svg"))
        .size(px(size))
        .flex_none()
}
fn stack() -> Div {
    div().flex().flex_col().min_w(px(0.))
}
fn row() -> Div {
    div().flex().items_center().min_w(px(0.))
}

#[derive(Default)]
struct Slide {
    value: f32,
    from: f32,
    target: f32,
    started: Option<std::time::Instant>,
}

impl Slide {
    fn update(&mut self, target: f32, motion: bool, window: &Window) {
        if self.started.is_none() || !motion {
            self.value = target;
            self.from = target;
            self.target = target;
            self.started = Some(std::time::Instant::now());
        }
        if self.target != target {
            self.from = self.value;
            self.target = target;
            self.started = Some(std::time::Instant::now());
        }
        if self.value != target {
            let k = (self.started.unwrap().elapsed().as_secs_f32() / 0.225).min(1.);
            self.value = target + (self.from - target) * (1. - k).powi(3);
            window.request_animation_frame();
        }
    }
}

const PAGES: [(&str, &str); 9] = [
    ("house", "工作台"),
    ("database", "数据库"),
    ("server", "服务器"),
    ("square-terminal", "终端"),
    ("send", "接口测试"),
    ("layers", "软件服务"),
    ("blocks", "工具箱"),
    ("notebook-pen", "笔记"),
    ("settings", "设置"),
];

fn rail_item(
    id: impl Into<ElementId>,
    icon: &'static str,
    title: &'static str,
    active: bool,
    compact: bool,
) -> Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .rounded(px(9.))
        .h(px(42.))
        .gap(px(12.))
        .px(px(if compact { 0. } else { 13. }))
        .when(compact, |s| {
            s.justify_center()
                .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
        })
        .cursor_pointer()
        .text_size(px(14.))
        .text_color(if active { fg_color() } else { fg_secondary() })
        .when(active, |s| s.font_weight(WEIGHT_SEMIBOLD))
        .when(!active, |s| {
            s.hover(|s| s.bg(primary_soft()).text_color(fg_color()))
        })
        .active(|s| s.bg(picked_color()).opacity(0.72))
        .child(kit_icon(
            icon,
            18.,
            if active { fg_color() } else { fg_secondary() },
        ))
        .when(!compact, |s| s.child(div().truncate().child(title)))
}

pub(super) fn mini(
    id: impl Into<ElementId>,
    symbol: &'static str,
    title: &'static str,
) -> gpui_component::button::Button {
    use gpui_component::{
        Sizable,
        button::{Button, ButtonVariants},
    };
    Button::new(id)
        .small()
        .ghost()
        .size(px(32.))
        .p_0()
        .flex_none()
        .accessibility_label(title)
        .tooltip(title)
        .child(kit_icon(symbol, 17., fg_secondary()))
}

impl GxboardApp {
    pub(super) fn page_index(&self) -> usize {
        if self.features.studio.terminal_open {
            return 3;
        }
        match self.route {
            Route::Home => 0,
            Route::Database => 1,
            Route::Ops => 2,
            Route::Test => 4,
            Route::Software => 5,
            Route::Tools if self.features.toolbox.category == 1 => 7,
            Route::Tools => 6,
            Route::Settings => 8,
        }
    }
    pub(super) fn update_motion(&mut self, window: &Window, cx: &App) -> usize {
        let page = self.page_index();
        let top = self.state.settings.layout != "side";
        self.features.panes.short =
            window.viewport_size().height.as_f32() < if top { 742. } else { 700. };
        let space = window.viewport_size().width.as_f32()
            - self.rail_width(window)
            - self.dock_width(window);
        if let Some(previous) = self.features.panes.compact.replace(space < 790.) {
            if previous != (space < 790.) {
                let p = &mut self.features.panes;
                if previous {
                    p.api_hidden = p.saved.0;
                    p.db_hidden = p.saved.1;
                    self.features.notes.collapsed = p.saved.2;
                } else {
                    p.saved = (p.api_hidden, p.db_hidden, self.features.notes.collapsed);
                    p.api_hidden = true;
                    p.db_hidden = true;
                    self.features.notes.collapsed = true;
                }
            }
        } else if space < 790. {
            self.features.panes.api_hidden = true;
            self.features.panes.db_hidden = true;
            self.features.notes.collapsed = true
        }
        let motion = !self.state.settings.reduced_motion && !cx.reduce_motion();
        let width = if self.state.settings.layout != "side" {
            0.
        } else if self.state.settings.collapsed || window.viewport_size().width.as_f32() < 1000. {
            70.
        } else {
            226.
        };
        let studio = &mut self.features.studio;
        studio.rail.update(
            width,
            motion && studio.rail.target > 0. && width > 0.,
            window,
        );
        studio.nav.update(
            page as f32,
            motion && page < 8 && studio.nav.target < 8.,
            window,
        );
        if page != 0 {
            studio.hovered_tile = None;
        }
        for (i, lift) in studio.tile_lift.iter_mut().enumerate() {
            lift.update(
                if studio.hovered_tile == Some(i) {
                    1.
                } else {
                    0.
                },
                motion && page == 0,
                window,
            );
        }
        page
    }
    pub(super) fn rail_width(&self, _: &Window) -> f32 {
        self.features.studio.rail.value
    }
    pub(super) fn visit_page(&mut self, page: usize, cx: &mut Context<Self>) {
        match page {
            0 => self.go(Route::Home, cx),
            1 => self.go(Route::Database, cx),
            2 => {
                self.go(Route::Ops, cx);
                if self.features.ops.tab == 4 {
                    self.features.ops.tab = 0;
                }
            }
            3 => self.show_terminal(cx),
            4 => self.go(Route::Test, cx),
            5 => self.go(Route::Software, cx),
            6 => {
                self.go(Route::Tools, cx);
                if self.features.toolbox.category == 1 {
                    self.pick_tool(0, cx)
                }
            }
            7 => self.open_local_tool(1, cx),
            _ => self.go(Route::Settings, cx),
        }
    }
    pub(super) fn edit_links(&mut self, cx: &mut Context<Self>) {
        self.features.studio.pins = chosen_tools(&self.state.quick_tools)
            .into_iter()
            .map(|i| LINKS[i].key.to_string())
            .collect();
        self.features.studio.picker_error.clear();
        self.features.studio.tools_editor = true;
        cx.notify()
    }
    pub(super) fn profile(&mut self, cx: &mut Context<Self>) {
        self.features.forms.display_name = self.state.settings.display_name.clone();
        self.features.home.account = true;
        self.features.forms.account_name = self.state.account.name.clone();
        self.features.forms.account_endpoint = self.state.account.endpoint.clone();
        self.clear_credentials();
        self.features.home.account_notice.clear();
        cx.notify()
    }
    fn theme_toggle(&mut self, cx: &mut Context<Self>) {
        self.state.settings.theme = if is_dark() { "light" } else { "dark" }.into();
        apply_theme(&self.state.settings.theme, &self.state.settings.accent);
        sync_components(cx);
        self.persist();
        cx.notify()
    }
    pub(super) fn nav_locked(&self) -> bool {
        self.features.db.adding
            || !self.features.ops.detail.wizard_kind.is_empty()
            || self.features.home.account
            || self.features.settings.guide.is_some()
            || self.features.home.connection_info.is_some()
            || self.overlay.is_some()
            || self.features.studio.tools_editor
    }
    pub(super) fn navigation(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let width = self.rail_width(window);
        let side = self.state.settings.layout == "side";
        let compact = side && width < 150.;
        let top_compact = !side && window.viewport_size().width.as_f32() < 1240.;
        let active = self.page_index();
        let mut nav = div()
            .flex()
            .relative()
            .flex_none()
            .overflow_hidden()
            .gap(px(4.))
            .when(side, |s| {
                s.flex_col()
                    .w(px(width))
                    .h_full()
                    .px(px(12.))
                    .pb(px(11.))
                    .border_r_1()
            })
            .when(!side, |s| {
                s.h(px(54.))
                    .w_full()
                    .items_center()
                    .px(px(12.))
                    .border_b_1()
            })
            .border_color(border())
            .bg(rail_color())
            .child(
                row()
                    .h(px(if side { 78. } else { 52. }))
                    .gap(px(10.))
                    .flex_none()
                    .when(compact, |s| s.justify_center())
                    .when(!compact && !top_compact, |s| s.pl(px(10.)).pr(px(12.)))
                    .window_control_area(WindowControlArea::Drag)
                    .child(glyph(31.))
                    .when(!compact && !top_compact, |s| {
                        s.child(
                            div()
                                .text_size(px(22.))
                                .font_weight(WEIGHT_BOLD)
                                .child(APP_NAME),
                        )
                    }),
            );
        let mut items = div()
            .relative()
            .flex()
            .flex_none()
            .gap(px(4.))
            .when(side, |s| s.flex_col().w_full());
        if side && active < 8 {
            items = items.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(self.features.studio.nav.value * 46.))
                    .h(px(42.))
                    .rounded(px(9.))
                    .bg(picked_color()),
            );
        }
        for (i, &(icon, name)) in PAGES.iter().enumerate().take(if side {
            8
        } else if top_compact {
            5
        } else {
            9
        }) {
            items = items.child(
                rail_item(format!("workspace-{i}"), icon, name, i == active, compact)
                    .when(!side && active == i, |s| {
                        s.bg(primary_soft())
                            .border_1()
                            .border_color(primary_ring())
                            .text_color(accent_color())
                    })
                    .when(top_compact, |s| s.px_2().gap_2())
                    .on_click(cx.listener(move |a, _, _, cx| a.visit_page(i, cx))),
            );
        }
        if top_compact {
            use gpui_component::menu::DropdownMenu;
            let owner = cx.weak_entity();
            items = items.child(
                super::command_button("workspace-more", false)
                    .h(px(42.))
                    .when(active >= 5, |s| {
                        s.bg(primary_soft()).border_color(primary_ring())
                    })
                    .child(if active >= 5 {
                        PAGES[active.min(8)].1
                    } else {
                        "更多"
                    })
                    .child(kit_icon("chevron-down", 14., fg_secondary()))
                    .dropdown_menu(move |mut m, _, _| {
                        for (i, &(icon, title)) in PAGES.iter().enumerate().skip(5) {
                            if i == 8 {
                                m = m.separator()
                            }
                            m = m.item(
                                super::menus::command(&owner, icon, title, move |a, cx| {
                                    a.visit_page(i, cx)
                                })
                                .checked(i == active),
                            )
                        }
                        m
                    }),
            );
        }
        nav = nav.child(items);
        if side {
            let mut links = stack()
                .flex_1()
                .min_h(px(0.))
                .id("quick-links")
                .overflow_y_scroll()
                .gap(px(2.));
            if !compact {
                links = links.child(
                    row()
                        .flex_none()
                        .h(px(34.))
                        .pl(px(13.))
                        .pr(px(4.))
                        .text_size(px(12.))
                        .text_color(fg_muted())
                        .child("快捷访问")
                        .child(div().flex_1())
                        .child(
                            mini("edit-links", "plus", "自定义快捷访问")
                                .on_click(cx.listener(|a, _, _, cx| a.edit_links(cx))),
                        ),
                );
            }
            let pinned = chosen_tools(&self.state.quick_tools);
            for i in pinned {
                let item = &LINKS[i];
                links = links.child(
                    rail_item(
                        format!("shortcut-{i}"),
                        item.icon,
                        item.label,
                        false,
                        compact,
                    )
                    .h(px(37.))
                    .text_size(px(13.))
                    .on_click(cx.listener(move |a, _, _, cx| a.run_entry(item.dest.clone(), cx))),
                );
            }
            nav = nav
                .child(div().h(px(1.)).mx(px(10.)).my(px(13.)).bg(border()))
                .child(links)
                .child(
                    rail_item("nav-settings", "settings", "设置", active == 8, compact)
                        .when(active == 8, |s| s.bg(picked_color()))
                        .on_click(cx.listener(|a, _, _, cx| a.visit_page(8, cx))),
                )
                .child(div().h(px(1.)).my(px(6.)).bg(border()));
        } else {
            nav = nav.child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            );
        }
        let who = self.display_name();
        nav.child(
            row()
                .id("account")
                .h(px(54.))
                .flex_none()
                .rounded(px(10.))
                .cursor_pointer()
                .gap(px(10.))
                .hover(|s| s.bg(primary_soft()))
                .active(|s| s.opacity(0.7))
                .when(compact, |s| s.justify_center())
                .when(!compact, |s| s.px(px(10.)))
                .child(
                    row()
                        .justify_center()
                        .flex_none()
                        .size(px(34.))
                        .rounded_full()
                        .bg(fg_color())
                        .text_color(surface_color())
                        .font_weight(WEIGHT_SEMIBOLD)
                        .child(who.chars().take(1).collect::<String>().to_uppercase()),
                )
                .when(side && !compact, |s| {
                    s.child(
                        stack()
                            .flex_1()
                            .gap(px(1.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(14.))
                                    .font_weight(WEIGHT_MEDIUM)
                                    .child(who.to_string()),
                            )
                            .child(
                                div()
                                    .text_color(fg_muted())
                                    .text_size(px(11.))
                                    .child("个人空间"),
                            ),
                    )
                    .child(kit_icon("chevrons-up-down", 14., fg_muted()))
                })
                .on_click(cx.listener(|a, _, _, cx| a.profile(cx))),
        )
        .into_any_element()
    }

    fn display_name(&self) -> &str {
        let name = self.state.settings.display_name.trim();
        if name.is_empty() { "开发者" } else { name }
    }
    pub(super) fn studio_bar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let side = self.state.settings.layout == "side";
        let narrow = window.viewport_size().width.as_f32() < 1000.;
        let terminal = self.features.studio.terminal_open;
        let dark = is_dark();
        let route = self.route;
        row()
            .flex_none()
            .h(px(if side { 62. } else { 50. }))
            .w_full()
            .bg(surface_color())
            .border_b_1()
            .border_color(border_soft())
            .pl(px(22.))
            .gap(px(11.))
            .when(side && !narrow, |s| {
                s.child(
                    mini(
                        "collapse-left",
                        if self.state.settings.collapsed {
                            "panel-left-open"
                        } else {
                            "panel-left-close"
                        },
                        "折叠或展开侧栏",
                    )
                    .on_click(cx.listener(|a, _, _, cx| {
                        a.state.settings.collapsed = !a.state.settings.collapsed;
                        a.persist();
                        cx.notify()
                    })),
                )
            })
            .child(
                row()
                    .h_full()
                    .gap(px(10.))
                    .flex_1()
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(fg_muted())
                            .child("个人空间"),
                    )
                    .child(kit_icon("chevron-right", 14., fg_muted()))
                    .child(div().font_weight(WEIGHT_SEMIBOLD).text_size(px(14.)).child(
                        if terminal {
                            "终端"
                        } else if route == Route::Tools && self.features.toolbox.category == 1 {
                            "笔记"
                        } else if route == Route::Ops && self.features.ops.tab == 4 {
                            "网站监控"
                        } else {
                            route.label()
                        },
                    )),
            )
            .child(
                super::command_button("search-everywhere", false)
                    .accessibility_label("搜索命令或资源")
                    .when(self.features.settings.guide == Some(2), |s| {
                        s.border_2().border_color(accent_color())
                    })
                    .h(px(34.))
                    .w(px(222.))
                    .bg(inset_color())
                    .rounded(px(9.))
                    .border_color(if self.features.settings.guide == Some(2) {
                        accent_color()
                    } else {
                        transparent()
                    })
                    .gap(px(8.))
                    .child(kit_icon("search", 15., fg_muted()))
                    .child(
                        div()
                            .flex_1()
                            .text_color(fg_muted())
                            .text_size(px(12.))
                            .child("搜索命令或资源"),
                    )
                    .child(shortcut("Ctrl K"))
                    .on_click(cx.listener(|app, _, _, cx| app.open_palette(cx))),
            )
            .child(
                mini("daylight", if dark { "sun" } else { "moon" }, "切换外观")
                    .on_click(cx.listener(|a, _, _, cx| a.theme_toggle(cx))),
            )
            .child(
                super::command_button("open-assistant", self.features.settings.guide == Some(3))
                    .h(px(34.))
                    .child(kit_icon("sparkles", 16., accent_color()))
                    .child(match &self.features.assistant.task {
                        Some(t) if t.review || t.waiting => "等待确认",
                        Some(_) => "执行中",
                        None => "AI 助手",
                    })
                    .on_click(cx.listener(|app, _, _, cx| {
                        if !app.nav_locked() {
                            app.toggle_assistant(cx);
                            cx.notify()
                        }
                    })),
            )
            .child(div().h(px(18.)).w(px(1.)).ml(px(5.)).bg(border()))
            .child(self.window_buttons())
            .into_any_element()
    }
}

fn shortcut(text: &'static str) -> Div {
    row()
        .text_color(fg_muted())
        .bg(surface_color())
        .rounded(px(5.))
        .px(px(5.))
        .h(px(21.))
        .border_1()
        .border_color(border())
        .text_size(px(11.))
        .child(text)
}

struct QuickLink {
    key: &'static str,
    label: &'static str,
    icon: &'static str,
    dest: Destination,
}
const LINKS: &[QuickLink] = &[
    QuickLink {
        key: "sql",
        label: "SQL 练习场",
        icon: "file-code",
        dest: Destination::Lab,
    },
    QuickLink {
        key: "api",
        label: "测试用例",
        icon: "list-checks",
        dest: Destination::Api(3),
    },
    QuickLink {
        key: "monitor",
        label: "网站监控",
        icon: "activity",
        dest: Destination::Ops(4),
    },
    QuickLink {
        key: "docker",
        label: "Docker",
        icon: "container",
        dest: Destination::Ops(1),
    },
    QuickLink {
        key: "deploy",
        label: "网站部署",
        icon: "globe",
        dest: Destination::Ops(2),
    },
    QuickLink {
        key: "stress",
        label: "接口压测",
        icon: "gauge",
        dest: Destination::Api(2),
    },
    QuickLink {
        key: "capture",
        label: "抓包调试",
        icon: "radio",
        dest: Destination::Api(0),
    },
    QuickLink {
        key: "open",
        label: "打开 SQLite",
        icon: "folder-open",
        dest: Destination::Open,
    },
    QuickLink {
        key: "new",
        label: "新建连接",
        icon: "plug",
        dest: Destination::New,
    },
    QuickLink {
        key: "data-url",
        label: "图床",
        icon: "cloud-upload",
        dest: Destination::Tool(2),
    },
    QuickLink {
        key: "catalog",
        label: "AI 工具集",
        icon: "sparkles",
        dest: Destination::Tool(0),
    },
    QuickLink {
        key: "ssl",
        label: "SSL 证书",
        icon: "shield-check",
        dest: Destination::Ops(3),
    },
];
const DEFAULT_TOOLS: [&str; 3] = ["sql", "api", "monitor"];
fn chosen_tools(ids: &[String]) -> Vec<usize> {
    let mut result = Vec::new();
    for name in ids {
        if let Some(pos) = LINKS.iter().position(|t| t.key == name)
            && !result.contains(&pos)
        {
            result.push(pos)
        }
        if result.len() == 8 {
            break;
        }
    }
    if result.is_empty() {
        result.extend(0..DEFAULT_TOOLS.len());
    }
    result
}
fn greeting(hour: u32) -> &'static str {
    match hour {
        5..=10 => "早上好",
        11..=13 => "中午好",
        14..=17 => "下午好",
        18..=23 => "晚上好",
        _ => "夜深了",
    }
}
pub(super) fn action_tile(id: usize) -> Img {
    static ICONS: [OnceLock<Arc<Image>>; 4] = [const { OnceLock::new() }; 4];
    let bytes: [&[u8]; 4] = [
        include_bytes!("../../assets/studio/art-db.svg"),
        include_bytes!("../../assets/studio/art-term.svg"),
        include_bytes!("../../assets/studio/art-api.svg"),
        include_bytes!("../../assets/studio/art-server.svg"),
    ];
    graphic(&ICONS[id], bytes[id])
}

pub(super) fn network_art() -> Img {
    illustration(1)
}

pub(super) fn illustration(id: usize) -> Img {
    static ICONS: [OnceLock<Arc<Image>>; 8] = [const { OnceLock::new() }; 8];
    let raw = [
        include_str!("../../assets/studio/art-folder.svg"),
        include_str!("../../assets/studio/art-station.svg"),
        include_str!("../../assets/studio/art-fly.svg"),
        include_str!("../../assets/studio/helper.svg"),
    ][id];
    let dark = is_dark();
    img(ICONS[id + 4 * usize::from(dark)]
        .get_or_init(|| {
            let data = if dark {
                raw.replace("#2e404b", "#b0c5cc")
                    .replace("#5985a5", "#95bbcd")
                    .replace("#dc5933", "#ff997a")
            } else {
                raw.to_string()
            };
            Arc::new(Image::from_bytes(ImageFormat::Svg, data.into_bytes()))
        })
        .clone())
    .object_fit(ObjectFit::Contain)
}

impl GxboardApp {
    fn open_local_tool(&mut self, i: usize, cx: &mut Context<Self>) {
        self.go(Route::Tools, cx);
        self.pick_tool(i, cx)
    }
    pub(super) fn pick_sqlite(&mut self, cx: &mut Context<Self>) {
        self.open_file(cx, |a, path, cx| {
            if let Err(e) = rusqlite::Connection::open_with_flags(
                &path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .and_then(|c| c.query_row("PRAGMA schema_version", [], |row| row.get::<_, i64>(0)))
            {
                a.set_toast(format!("无法读取 SQLite 库 · {e}"), cx);
                return;
            }
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            a.open_sqlite(&path, &name, cx)
        })
    }
    fn open_sqlite(&mut self, path: &std::path::Path, name: &str, cx: &mut Context<Self>) {
        if self.hold_pending(cx) {
            return;
        }
        let path = path.to_string_lossy().into_owned();
        let id = match self
            .state
            .databases
            .iter()
            .find(|p| p.kind == "sqlite" && p.path == path)
        {
            Some(p) => p.id.clone(),
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                self.state.databases.push(crate::store::DbProfile {
                    id: id.clone(),
                    name: name.to_string(),
                    path,
                    kind: "sqlite".into(),
                    ..Default::default()
                });
                id
            }
        };
        self.state.home_selected = Some(id.clone());
        self.persist();
        self.go(Route::Database, cx);
        self.db_select(&id, cx);
    }
    pub(super) fn sql_lab(&mut self, cx: &mut Context<Self>) {
        if self.hold_pending(cx) {
            return;
        }
        let dir = PersistentState::store_dir();
        let path = dir.join("playground.sqlite");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.set_toast(e.to_string(), cx);
            return;
        }
        let created = !path.exists();
        if created
            && let Err(e) = rusqlite::Connection::open(&path).and_then(|c| c.execute_batch(SAMPLE))
        {
            self.set_toast(e.to_string(), cx);
            return;
        }
        self.open_sqlite(&path, "SQL 练习场", cx);
        if created
            || self.features.forms.db_sql
                == "SELECT name, sql FROM sqlite_master WHERE type IN ('table','view') ORDER BY name;"
        {
            self.features.forms.db_sql="SELECT service AS 服务, latency_ms AS 延迟毫秒, requests AS 请求数\nFROM samples ORDER BY requests DESC;".into();
            self.set_toast(
                if created {
                    "已创建本地示例库，按 F5 查询示例数据"
                } else {
                    "按 F5 查询示例数据"
                },
                cx,
            );
        }
    }
    pub(super) fn remember(&mut self, id: String) {
        let recent = &mut self.state.recent_items;
        let now = chrono::Local::now().timestamp();
        if recent
            .first()
            .is_some_and(|(key, t)| key == &id && now - *t < 30)
        {
            return;
        }
        recent.retain(|(k, _)| *k != id);
        recent.insert(0, (id, now));
        recent.truncate(80);
        self.persist();
    }

    fn quick_action(&mut self, id: usize, cx: &mut Context<Self>) {
        match id {
            0 => self.go(Route::Database, cx),
            1 => self.show_terminal(cx),
            2 => {
                self.go(Route::Test, cx);
                self.open_request_slot(cx);
            }
            _ => {
                self.go(Route::Ops, cx);
                self.features.ops.tab = 0
            }
        }
    }

    pub(super) fn dashboard(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        use gpui_component::{
            button::{Button, ButtonVariants},
            menu::DropdownMenu,
        };
        let now = chrono::Local::now();
        let hour = now.hour();
        let date = format!(
            "{} 年 {} 月 {} 日   ·   星期{}",
            now.year(),
            now.month(),
            now.day(),
            ["一", "二", "三", "四", "五", "六", "日"]
                [now.weekday().num_days_from_monday() as usize]
        );
        let height = window.viewport_size().height.as_f32();
        let width = window.viewport_size().width.as_f32() - self.dock_width(window);
        let dense = width - self.rail_width(window) < 800.;
        let tiny = width - self.rail_width(window) < 640.;
        let pad = if dense {
            20.
        } else {
            (width * 0.0415).clamp(32., 70.)
        };
        let hero = (height * 0.256).clamp(195., 264.);
        let card_h = (height * 0.168).clamp(126., 148.);
        let motion = !self.state.settings.reduced_motion && !cx.reduce_motion();
        let owner = cx.weak_entity();
        let new = Button::new("home-new")
            .accessibility_label("新建")
            .primary()
            .when(self.features.settings.guide == Some(0), |s| {
                s.border_2().border_color(fg_color()).shadow_md()
            })
            .h(px(37.))
            .rounded(px(9.))
            .px(px(13.))
            .child(kit_icon("plus", 16., on_accent()))
            .child("新建")
            .child(kit_icon("chevron-down", 14., on_accent()))
            .dropdown_menu(move |m, _, _| {
                use super::menus::{command, described};
                m.min_w(px(230.))
                    .accessibility_label("新建")
                    .item(command(
                        &owner,
                        "database",
                        "数据库连接",
                        Self::db_new_draft,
                    ))
                    .item(command(&owner, "server", "服务器连接", |a, cx| {
                        a.new_server_wizard("ssh", cx)
                    }))
                    .item(command(
                        &owner,
                        "square-terminal",
                        "终端会话",
                        |a, cx| a.start_local(true, cx),
                    ))
                    .item(command(&owner, "send", "接口请求", |a, cx| {
                        a.quick_action(2, cx)
                    }))
                    .item(command(&owner, "notebook-pen", "笔记", |a, cx| {
                        a.open_local_tool(1, cx);
                        a.note_new(cx);
                    }))
                    .separator()
                    .item(described(
                        &owner,
                        "flask-conical",
                        "SQL 练习场",
                        "使用本地示例数据练习查询",
                        Self::sql_lab,
                    ))
            });
        let intro = row()
            .h(px(hero))
            .flex_none()
            .justify_between()
            .child(
                stack()
                    .flex_1()
                    .items_start()
                    .child(
                        row()
                            .gap(px(8.))
                            .text_color(fg_muted())
                            .text_size(px(13.))
                            .child(kit_icon(
                                if (6..=18).contains(&hour) {
                                    "sun"
                                } else {
                                    "moon-star"
                                },
                                16.,
                                tone(3),
                            ))
                            .child(date)
                            .when(self.features.settings.guide.is_none(), |s| {
                                s.child(
                                    self.action("home-tour", "快速上手", false, cx, |a, cx| {
                                        a.features.home.panel = false;
                                        a.features.settings.guide = Some(0);
                                        cx.notify()
                                    })
                                    .ghost()
                                    .text_color(accent_color()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .mt(px(10.))
                            .mb(px(21.))
                            .font_weight(WEIGHT_CARD_TITLE)
                            .text_size(px((width * 0.0245).clamp(29., 38.)))
                            .child(format!("{}，{}", greeting(hour), self.display_name())),
                    )
                    .child(
                        row()
                            .gap(px(10.))
                            .child(new)
                            .child(
                                self.action(
                                    "example-sql",
                                    "SQL 练习场",
                                    self.features.settings.guide == Some(1),
                                    cx,
                                    Self::sql_lab,
                                )
                                .h(px(37.))
                                .tooltip("使用本地示例库练习查询"),
                            )
                            .child(
                                Button::new("home-open")
                                    .h(px(37.))
                                    .rounded(px(9.))
                                    .px(px(14.))
                                    .child(kit_icon("folder-open", 16., fg_color()))
                                    .child("打开")
                                    .tooltip("打开本地 SQLite 文件")
                                    .on_click(cx.listener(|a, _, _, cx| a.pick_sqlite(cx))),
                            ),
                    ),
            )
            .when(!tiny, |s| {
                s.child(
                    illustration(3)
                        .w(relative(0.46))
                        .max_w(px(454.))
                        .h(px((hero * 0.9).min(228.)))
                        .self_end()
                        .mr(px(14.))
                        .mb(px(5.)),
                )
            });
        let tiles = row()
            .flex_none()
            .gap(px(if dense { 9. } else { 16. }))
            .children(
                [
                    ("连接数据库", "浏览表与执行 SQL"),
                    ("打开终端", "本地与 SSH 会话"),
                    ("新建请求", "调试 HTTP 接口"),
                    ("管理服务器", "连接与管理主机"),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (title, detail))| {
                    let tint = tone(i);
                    let lift = self.features.studio.tile_lift[i].value;
                    let shade = if is_dark() { 0.11 } else { 0.05 };
                    stack()
                        .relative()
                        .id(format!("launch-{i}"))
                        .flex_1()
                        .h(px(card_h))
                        .justify_center()
                        .rounded(px(15.))
                        .px(px(if tiny {
                            7.
                        } else if dense {
                            13.
                        } else {
                            20.
                        }))
                        .border_1()
                        .border_color(border().blend(tint.opacity(lift * 0.54)))
                        .bg(surface_color().blend(tint.opacity(lift * shade)))
                        .cursor_pointer()
                        .on_hover(cx.listener(move |app, hover: &bool, _, cx| {
                            let active = &mut app.features.studio.hovered_tile;
                            if *hover {
                                *active = Some(i);
                            } else if *active == Some(i) {
                                *active = None;
                            }
                            cx.notify();
                        }))
                        .active(move |s| {
                            s.bg(surface_color().blend(tint.opacity(0.16))).opacity(0.8)
                        })
                        .on_click(cx.listener(move |a, _, _, cx| a.quick_action(i, cx)))
                        .child(div().absolute().top(px(17.)).right(px(16.)).child(kit_icon(
                            "arrow-up-right",
                            17.,
                            fg_muted(),
                        )))
                        .child(
                            action_tile(i)
                                .w(px(49.))
                                .h(px(43.))
                                .object_fit(ObjectFit::Contain),
                        )
                        .child(
                            div()
                                .mt(px(10.))
                                .text_size(px(if tiny { 14. } else { 16. }))
                                .font_weight(WEIGHT_SEMIBOLD)
                                .child(title),
                        )
                        .when(!tiny, |card| {
                            card.child(
                                div()
                                    .mt(px(3.))
                                    .text_size(px(if dense { 12. } else { 13. }))
                                    .text_color(fg_muted())
                                    .truncate()
                                    .child(detail),
                            )
                        })
                        .with_animation(
                            format!("enter-launch-{i}"),
                            ease(180 + i as u64 * 18, motion),
                            move |card, t| {
                                card.top(px((1. - t) * 6. - 2. * lift))
                                    .opacity(0.65 + t * 0.35)
                            },
                        )
                }),
            );
        stack()
            .id("dashboard")
            .size_full()
            .bg(surface_color())
            .items_center()
            .overflow_y_scroll()
            .child(
                stack()
                    .w_full()
                    .max_w(px(1200.))
                    .px(px(pad))
                    .pb(px(32.))
                    .flex_none()
                    .child(intro)
                    .child(tiles)
                    .child(self.recent_view((height * 0.057).clamp(26., 46.), cx)),
            )
            .into_any_element()
    }
}

#[derive(Clone)]
struct Resource {
    id: String,
    title: String,
    detail: String,
    kind: usize,
    target: Destination,
}

fn last_used(timestamp: i64) -> String {
    if timestamp == 0 {
        return "已保存".into();
    }
    let secs = chrono::Local::now().timestamp().saturating_sub(timestamp);
    match secs {
        ..=59 => "刚刚".into(),
        60..=3599 => format!("{} 分钟前", secs / 60),
        3600..=86399 => format!("{} 小时前", secs / 3600),
        _ => chrono::DateTime::from_timestamp(timestamp, 0)
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format("%m-%d  %H:%M")
                    .to_string()
            })
            .unwrap_or_default(),
    }
}

impl GxboardApp {
    fn resources(&self) -> Vec<(Resource, i64)> {
        let mut list = self
            .connections()
            .into_iter()
            .map(|c| Resource {
                kind: if c.engine.is_some() { 0 } else { 3 },
                title: c.name,
                detail: format!("{} · {}", c.label, c.address),
                id: c.id.clone(),
                target: Destination::Connection(c.id),
            })
            .collect::<Vec<_>>();
        for n in &self.state.notes {
            list.push(Resource {
                id: format!("note:{}", n.id),
                title: n.title.clone(),
                detail: if n.quiet_xml.is_some() {
                    "笔记 · 富文本"
                } else {
                    "笔记 · Markdown"
                }
                .into(),
                kind: 4,
                target: Destination::Note(n.id.clone()),
            })
        }
        for suite in &self.state.api_suites {
            for step in &suite.steps {
                list.push(Resource {
                    id: format!("api:{}", step.id),
                    title: step.name.clone(),
                    detail: format!("{} · {}", step.method, suite.name),
                    kind: 2,
                    target: Destination::Request(suite.id.clone(), step.id.clone()),
                })
            }
        }
        list.push(Resource {
            id: "terminal".into(),
            title: "本地终端".into(),
            detail: "PowerShell · CMD".into(),
            kind: 1,
            target: Destination::Terminal,
        });
        list.push(Resource {
            id: "tool:data-url".into(),
            title: "图床".into(),
            detail: "工具箱".into(),
            kind: 5,
            target: Destination::Tool(2),
        });
        let mut rows = list
            .into_iter()
            .filter_map(|r| {
                let time = self
                    .state
                    .recent_items
                    .iter()
                    .find(|(k, _)| *k == r.id)
                    .map_or(0, |(_, t)| *t);
                if matches!(r.kind, 1 | 5)
                    && time == 0
                    && !self.state.pinned_connections.contains(&r.id)
                {
                    None
                } else {
                    Some((r, time))
                }
            })
            .collect::<Vec<_>>();
        rows.sort_by_key(|(r, t)| {
            (
                std::cmp::Reverse(*t),
                !self.state.pinned_connections.contains(&r.id),
            )
        });
        rows
    }

    fn recent_view(&self, gap: f32, cx: &mut Context<Self>) -> AnyElement {
        use gpui_component::menu::ContextMenuExt;
        use gpui_component::{
            button::{Button, ButtonVariants},
            menu::DropdownMenu,
        };
        let studio = &self.features.studio;
        let q = self.features.forms.home_search.trim().to_lowercase();
        let filter = studio.filter;
        let owner = cx.weak_entity();
        let types: &[&str] = &[
            "全部类型",
            "数据库",
            "终端",
            "接口请求",
            "服务器",
            "笔记",
            "工具",
        ];
        let header = row()
            .flex_none()
            .h(px(50.))
            .gap(px(9.))
            .relative()
            .border_b_1()
            .border_color(border())
            .child(div().w(px(222.)).child(super::section_tabs(
                "recent-tabs",
                usize::from(studio.starred),
                ["最近使用", "我的收藏"],
                cx,
                |a, i, _| {
                    a.features.studio.starred = i == 1;
                },
            )))
            .child(div().flex_1())
            .child(
                row()
                    .gap(px(5.))
                    .when(studio.searching, |s| {
                        s.child(div().w(px(150.)).child(self.input_box(
                            InputId::HomeSearch,
                            "按名称或地址查找",
                            cx,
                        )))
                    })
                    .child(
                        mini(
                            "recent-search",
                            if studio.searching { "x" } else { "search" },
                            "查找资源",
                        )
                        .on_click(cx.listener(|a, _, _, cx| {
                            let show = !a.features.studio.searching;
                            a.features.studio.searching = show;
                            a.features.forms.home_search.clear();
                            a.features.active_input = show.then_some(InputId::HomeSearch);
                            cx.notify()
                        })),
                    )
                    .child(
                        Button::new("resource-filter")
                            .ghost()
                            .child(kit_icon("list-filter", 17., fg_secondary()))
                            .child(if filter == 0 {
                                "全部类型"
                            } else {
                                types[filter]
                            })
                            .when(filter != 0, |b| {
                                b.bg(primary_soft()).text_color(accent_color())
                            })
                            .tooltip("按类型筛选")
                            .dropdown_menu_with_anchor(Anchor::TopRight, move |m, _, _| {
                                super::menus::choices(
                                    m.min_w(px(188.)).accessibility_label("按类型筛选"),
                                    &owner,
                                    types,
                                    filter,
                                    |label| match label {
                                        "数据库" => "database",
                                        "终端" => "square-terminal",
                                        "接口请求" => "send",
                                        "服务器" => "server",
                                        "笔记" => "notebook-pen",
                                        "工具" => "blocks",
                                        _ => "layout-grid",
                                    },
                                    |app, i| app.features.studio.filter = i,
                                )
                            }),
                    ),
            );
        let mut body = stack().mt(px(gap)).child(header);
        let mut count = 0;
        for (r, t) in self.resources() {
            let pinned = self.state.pinned_connections.contains(&r.id);
            if (studio.starred && !pinned)
                || (filter != 0 && filter != r.kind + 1)
                || !format!("{} {}", r.title, r.detail)
                    .to_lowercase()
                    .contains(&q)
            {
                continue;
            }
            count += 1;
            let tint = tone(r.kind);
            let ico = [
                "database",
                "square-terminal",
                "send",
                "server",
                "notebook-pen",
                "braces",
            ][r.kind];
            let key = r.id.clone();
            let target = r.target.clone();
            let owner = cx.weak_entity();
            let connection = matches!(target, Destination::Connection(_));
            let menu_owner = owner.clone();
            let menu_id = key.clone();
            let item = row()
                .id(format!("recent-{key}"))
                .flex_none()
                .h(px(63.))
                .gap(px(12.))
                .px(px(5.))
                .border_b_1()
                .border_color(border_soft())
                .cursor_pointer()
                .hover(|s| s.bg(inset_color()))
                .active(|s| s.opacity(0.78))
                .child(
                    row()
                        .size(px(35.))
                        .flex_none()
                        .justify_center()
                        .rounded(px(10.))
                        .bg(tint.opacity(0.10))
                        .border_1()
                        .border_color(tint.opacity(0.14))
                        .child(kit_icon(ico, 17., tint)),
                )
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_size(px(14.))
                        .font_weight(WEIGHT_MEDIUM)
                        .child(r.title.clone()),
                )
                .child(
                    div()
                        .w(relative(0.31))
                        .truncate()
                        .text_size(px(13.))
                        .text_color(fg_muted())
                        .child(r.detail.clone()),
                )
                .child(
                    div()
                        .w(relative(0.14))
                        .truncate()
                        .text_size(px(13.))
                        .text_color(fg_muted())
                        .child(last_used(t)),
                )
                .child(
                    super::command_button(format!("fav-{key}"), false)
                        .ghost()
                        .size(px(32.))
                        .p_0()
                        .tooltip(if pinned {
                            "取消收藏"
                        } else {
                            "加入收藏"
                        })
                        .accessibility_label(if pinned {
                            "取消收藏"
                        } else {
                            "加入收藏"
                        })
                        .child(kit_icon(
                            "star",
                            16.,
                            if pinned {
                                tone(3)
                            } else {
                                fg_muted().opacity(0.55)
                            },
                        ))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            cx.stop_propagation();
                            if !a.state.pinned_connections.remove(&key) {
                                a.state.pinned_connections.insert(key.clone());
                            }
                            a.persist();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new(format!("more-{}", r.id))
                        .ghost()
                        .size(px(26.))
                        .p_0()
                        .rounded(px(8.))
                        .accessibility_label("更多操作")
                        .child(kit_icon("ellipsis", 16., fg_muted()))
                        .tooltip("更多操作")
                        .dropdown_menu_with_anchor(Anchor::TopRight, move |m, _, cx| {
                            if connection {
                                if let Some(card) = owner
                                    .read_with(cx, |a, _| {
                                        a.connections().into_iter().find(|c| c.id == r.id)
                                    })
                                    .ok()
                                    .flatten()
                                {
                                    return super::home_ui::connection_menu(m, &owner, &card);
                                }
                            }
                            let t = r.target.clone();
                            let title = r.title.clone();
                            m.min_w(px(186.))
                                .accessibility_label("更多操作")
                                .item(super::menus::command(
                                    &owner,
                                    "folder-open",
                                    "打开",
                                    move |a, cx| a.run_entry(t.clone(), cx),
                                ))
                                .item(super::menus::command(
                                    &owner,
                                    "copy",
                                    "复制名称",
                                    move |_, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            title.clone(),
                                        ))
                                    },
                                ))
                        }),
                )
                .on_click(cx.listener(move |a, _, _, cx| a.run_entry(target.clone(), cx)));
            body = if connection {
                body.child(item.context_menu(move |menu, _, cx| {
                    match menu_owner
                        .read_with(cx, |app, _| {
                            app.connections().into_iter().find(|c| c.id == menu_id)
                        })
                        .ok()
                        .flatten()
                    {
                        Some(card) => super::home_ui::connection_menu(menu, &menu_owner, &card),
                        None => menu,
                    }
                }))
            } else {
                body.child(item)
            };
        }
        if count == 0 {
            let filtered = filter != 0 || !q.is_empty();
            let label = if filtered {
                "没有匹配的资源"
            } else if studio.starred {
                "还没有收藏"
            } else {
                "还没有最近使用的资源"
            };
            body = body.child(
                stack()
                    .items_center()
                    .mt(px(16.))
                    .gap(px(7.))
                    .child(illustration(0).w(px(135.)).h(px(84.)))
                    .child(div().font_weight(WEIGHT_SEMIBOLD).child(label))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(fg_muted())
                            .child(if filtered {
                                "换个关键词或筛选条件再试试"
                            } else if studio.starred {
                                "点击资源旁的星标，方便下次直接打开"
                            } else {
                                "使用过的连接、请求、笔记和工具会显示在这里"
                            }),
                    )
                    .child(self.action(
                        "empty-action",
                        if filtered {
                            "清除筛选"
                        } else if studio.starred {
                            "浏览最近使用"
                        } else {
                            "打开 SQL 练习场"
                        },
                        false,
                        cx,
                        move |a, cx| {
                            if filtered {
                                a.features.forms.home_search.clear();
                                a.features.studio.filter = 0;
                            } else if a.features.studio.starred {
                                a.features.studio.starred = false;
                            } else {
                                a.sql_lab(cx);
                            }
                            cx.notify()
                        },
                    )),
            );
        }
        body.into_any_element()
    }
}

const SAMPLE: &str = "BEGIN;CREATE TABLE samples (id INTEGER PRIMARY KEY,service TEXT NOT NULL,latency_ms INTEGER,requests INTEGER);INSERT INTO samples(service,latency_ms,requests) VALUES ('Gateway',32,428),('Search',76,282),('Storage',43,358),('Worker',56,310),('Auth',18,529),('Queue',64,163);COMMIT;";

#[derive(Clone)]
enum Destination {
    Route(Route),
    Tool(usize),
    Connection(String),
    Note(String),
    Request(String, String),
    Software(String),
    New,
    Lab,
    Open,
    Terminal,
    Theme,
    Ops(usize),
    Api(usize),
    Ai,
}
struct Entry {
    label: String,
    category: &'static str,
    symbol: &'static str,
    dest: Destination,
}
impl GxboardApp {
    fn entries(&self) -> Vec<Entry> {
        let q = &self.features.forms.palette;
        let mut items = self.catalog_entries(q);
        items.retain(|e| !matches!(e.dest, Destination::Note(_)));
        for d in self.documents(q) {
            items.push(Entry {
                label: format!("{}   ·   {}", d.title, d.snippet),
                category: if d.draft { "笔记草稿" } else { "笔记" },
                symbol: "notebook-pen",
                dest: Destination::Note(d.id),
            })
        }
        items
    }
    pub(super) fn command_catalog(&self, q: &str) -> Vec<(String, String)> {
        self.catalog_entries(q)
            .into_iter()
            .map(|e| (e.category.to_string(), e.label))
            .collect()
    }
    pub(super) fn open_named_command(
        &mut self,
        label: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let mut entries = self
            .catalog_entries("")
            .into_iter()
            .filter(|e| format!("{} / {}", e.category, e.label) == label);
        let e = entries.next().ok_or("命令已失效")?;
        if entries.next().is_some() {
            return Err("名称不唯一，请使用资源操作".into());
        }
        self.run_entry(e.dest, cx);
        Ok(())
    }
    fn catalog_entries(&self, q: &str) -> Vec<Entry> {
        let q = q.trim().to_lowercase();
        let mut items = vec![];
        let mut add = |label: &str,
                       category: &'static str,
                       symbol: &'static str,
                       other: &str,
                       dest: Destination| {
            let hay = format!("{label} {category} {other}").to_lowercase();
            if q.split_whitespace().all(|part| hay.contains(part)) {
                items.push(Entry {
                    label: label.into(),
                    category,
                    symbol,
                    dest,
                });
            }
        };
        use Destination as D;
        add(
            "新建连接",
            "操作",
            "plus",
            "mysql ssh 数据库 server",
            D::New,
        );
        add("SQL 练习场", "操作", "file-code", "sqlite 示例", D::Lab);
        add(
            "打开 SQLite 文件",
            "操作",
            "folder-open",
            "sqlite 本地",
            D::Open,
        );
        add(
            "交互终端",
            "操作",
            "square-terminal",
            "cmd powershell terminal ssh",
            D::Terminal,
        );
        add("AI 助手", "操作", "sparkles", "ai assistant", D::Ai);
        add(
            "切换浅色 / 深色",
            "外观",
            "sun-moon",
            "theme 主题",
            D::Theme,
        );
        for c in self.connections() {
            add(
                &c.name,
                c.label,
                if c.engine.is_some() {
                    "database"
                } else {
                    "server"
                },
                &c.address,
                D::Connection(c.id),
            )
        }
        for route in Route::ALL {
            add(
                route.label(),
                "页面",
                route.icon(),
                route.key(),
                D::Route(route),
            )
        }
        for (i, t) in [
            "服务器",
            "Docker",
            "网站部署",
            "SSL 证书",
            "网站监控",
            "内网穿透",
        ]
        .iter()
        .enumerate()
        {
            add(t, "运维", "server", "", D::Ops(i))
        }
        for (i, t) in ["抓包调试", "API 请求", "接口压测", "测试用例"]
            .iter()
            .enumerate()
        {
            add(t, "接口测试", "flask-conical", "http", D::Api(i))
        }
        add(
            "笔记",
            "工具箱",
            "notebook-pen",
            "notes markdown",
            D::Tool(1),
        );
        add("图床", "工具箱", "cloud-upload", "webdav 图片", D::Tool(2));
        add("AI 工具集", "工具箱", "sparkles", "工具目录", D::Tool(0));
        for n in &self.state.notes {
            add(
                &n.title,
                "笔记",
                "notebook-pen",
                "markdown",
                D::Note(n.id.clone()),
            );
        }
        for sw in &self.catalog {
            add(
                &sw.name,
                "软件",
                "box",
                &sw.description,
                D::Software(sw.id.clone()),
            );
        }
        if !q.is_empty() {
            items.sort_by_key(|e| !e.label.to_lowercase().starts_with(&q));
        }
        items
    }
    pub(super) fn open_palette(&mut self, cx: &mut Context<Self>) {
        if self.nav_locked() {
            return;
        }
        self.features.forms.palette.clear();
        self.features.studio.cursor = 0;
        self.features.studio.palette = true;
        self.features.active_input = Some(InputId::Palette);
        cx.notify()
    }
    fn run_entry(&mut self, d: Destination, cx: &mut Context<Self>) {
        self.features.studio.palette = false;
        self.features.active_input = None;
        use Destination as D;
        match d {
            D::Route(r) => self.go(r, cx),
            D::Tool(i) => self.open_local_tool(i, cx),
            D::Ops(i) => {
                self.go(Route::Ops, cx);
                self.features.ops.tab = i;
                if i == 1 {
                    self.docker_refresh(cx)
                }
            }
            D::Api(i) => {
                self.go(Route::Test, cx);
                self.features.api.tab = i
            }
            D::Connection(id) => {
                if let Some(c) = self.connections().into_iter().find(|c| c.id == id) {
                    self.home_command(&c, "打开连接", cx)
                }
            }
            D::Note(id) => {
                self.open_local_tool(1, cx);
                self.note_select(&id, cx)
            }
            D::Request(suite, id) => {
                if let Some(step) = self
                    .state
                    .api_suites
                    .iter()
                    .find(|s| s.id == suite)
                    .and_then(|s| s.steps.iter().find(|step| step.id == id))
                    .cloned()
                {
                    self.go(Route::Test, cx);
                    self.library_request(&step, Some(suite), cx)
                }
            }
            D::Software(id) => {
                self.go(Route::Software, cx);
                self.open_software_details(&id, DetailTab::Versions, cx)
            }
            D::New => self.db_new_draft(cx),
            D::Lab => self.sql_lab(cx),
            D::Open => self.pick_sqlite(cx),
            D::Theme => self.theme_toggle(cx),
            D::Terminal => self.show_terminal(cx),
            D::Ai => {
                self.features.home.panel = true;
                self.features.active_input = Some(InputId::ChatInput);
            }
        }
        cx.notify()
    }
    pub(super) fn studio_keys(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composer_focused(window, cx) && !self.features.studio.palette {
            if self.composer_key(event, cx) {
                window.prevent_default();
                cx.stop_propagation();
            }
            return;
        }
        let key = &event.keystroke;
        let ctrl = key.modifiers.control && !key.modifiers.alt && !key.modifiers.shift;
        if self.features.studio.palette {
            let items = self.entries();
            let n = items.len();
            let cursor = self.features.studio.cursor;
            match key.key.as_str() {
                "down" if n > 0 => self.features.studio.cursor = (cursor + 1) % n,
                "up" if n > 0 => self.features.studio.cursor = (cursor + n - 1) % n,
                "enter" => {
                    if let Some(entry) = items.into_iter().nth(cursor) {
                        self.run_entry(entry.dest, cx)
                    }
                }
                _ => return,
            }
        } else if self.nav_locked() {
            return;
        } else if (self.terminal_visible() && self.terminal_keys(event, window, cx))
            || (!self.features.studio.terminal_open
                && self.route == Route::Test
                && (self.features.api.tab == 1 || self.reviewing_request())
                && self.http_shortcut(ctrl, &key.key, cx))
        {
        } else if ctrl
            && self.route == Route::Database
            && !self.features.studio.terminal_open
            && self
                .selected_db_profile()
                .is_some_and(|p| p.kind != "redis")
            && self.features.db.wizard.confirm.is_none()
            && matches!(key.key.as_str(), "s" | "t" | "enter")
        {
            match key.key.as_str() {
                "s" => self.save_query(cx),
                "t" => self.new_query_tab(cx),
                _ if self.features.db.panel.view < 3 => self.db_run_sql(cx),
                _ => return,
            }
        } else if ctrl && key.key == "k" {
            self.open_palette(cx)
        } else if ctrl
            && key.key == "s"
            && self.route == Route::Tools
            && self.features.toolbox.category == 1
            && !self.features.studio.terminal_open
        {
            self.note_save(cx)
        } else if ctrl && key.key == "n" {
            self.db_new_draft(cx)
        } else if ctrl && key.key == "`" {
            self.show_terminal(cx)
        } else if ctrl
            && let Ok(idx) = key.key.parse::<usize>()
            && (1..=8).contains(&idx)
        {
            self.visit_page(idx - 1, cx)
        } else if ctrl && key.key == "," {
            self.visit_page(8, cx)
        } else {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify()
    }
    pub(in crate::app) fn palette_view(&self, dialog: Dialog, cx: &mut Context<Self>) -> Dialog {
        let items = self.entries();
        let n = items.len();
        let cursor = self.features.studio.cursor;
        let start = cursor.saturating_sub(6);
        dialog
            .title("命令面板")
            .w(px(568.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .capture_key_down(cx.listener(Self::studio_keys))
                    .child(self.input_box(
                        InputId::Palette,
                        "搜索命令、连接、工具、笔记正文与草稿…",
                        cx,
                    ))
                    .child(
                        row()
                            .px(px(8.))
                            .py(px(10.))
                            .text_color(fg_muted())
                            .text_size(px(12.))
                            .child(if n == 0 {
                                "没有匹配的命令".to_owned()
                            } else {
                                format!("第 {} / {} 项", cursor + 1, n)
                            }),
                    )
                    .children(
                        items
                            .into_iter()
                            .enumerate()
                            .skip(start)
                            .take(8)
                            .map(|(idx, e)| {
                                row()
                                    .id(format!("command-{idx}"))
                                    .h(px(42.))
                                    .px(px(13.))
                                    .rounded(px(8.))
                                    .gap(px(12.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(inset_color()))
                                    .when(idx == cursor, |s| {
                                        s.bg(primary_soft()).text_color(accent_color())
                                    })
                                    .child(kit_icon(
                                        e.symbol,
                                        16.,
                                        if idx == cursor {
                                            accent_color()
                                        } else {
                                            fg_secondary()
                                        },
                                    ))
                                    .child(div().truncate().flex_1().child(e.label))
                                    .child(
                                        div()
                                            .text_color(fg_muted())
                                            .text_size(px(12.))
                                            .child(e.category),
                                    )
                                    .on_click(cx.listener(move |a, _, _, cx| {
                                        cx.stop_propagation();
                                        a.run_entry(e.dest.clone(), cx)
                                    }))
                            }),
                    ),
            )
            .footer(
                DialogFooter::new()
                    .text_color(fg_muted())
                    .text_size(px(12.))
                    .child(shortcut("↑ ↓"))
                    .child("选择")
                    .child(shortcut("Enter"))
                    .child("打开")
                    .child(div().flex_1())
                    .child(shortcut("Esc"))
                    .child("关闭"),
            )
    }
    pub(in crate::app) fn tool_picker(&self, dialog: Dialog, cx: &mut Context<Self>) -> Dialog {
        let draft = &self.features.studio.pins;
        dialog
            .title(format!("自定义快捷访问  ·  {} / 8", draft.len()))
            .w(px(610.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_color(fg_secondary())
                            .text_size(px(13.))
                            .child("按选择顺序显示在侧栏，最多可选 8 项。"),
                    )
                    .child(
                        div()
                            .id("picker-list")
                            .overflow_y_scroll()
                            .flex()
                            .flex_wrap()
                            .min_h(px(0.))
                            .gap(px(7.))
                            .children(LINKS.iter().enumerate().map(|(i, t)| {
                                let key = t.key;
                                let (name, symbol) = (t.label, t.icon);
                                let pinned = draft.iter().position(|id| id == key);
                                {
                                    use gpui_component::Selectable;
                                    super::command_button(format!("picker-{i}"), false)
                                        .accessibility_label(name)
                                        .selected(pinned.is_some())
                                        .w(px(182.))
                                        .h(px(39.))
                                        .gap(px(7.))
                                        .px(px(8.))
                                        .rounded(px(9.))
                                }
                                .child(kit_icon(symbol, 15., fg_secondary()))
                                .child(div().flex_1().truncate().child(name))
                                .when_some(pinned, |s, n| {
                                    s.child(
                                        div().text_color(accent_color()).child((n + 1).to_string()),
                                    )
                                })
                                .on_click(cx.listener(
                                    move |a, _, _, cx| {
                                        let ui = &mut a.features.studio;
                                        ui.picker_error.clear();
                                        if ui.pins.iter().any(|k| k == key) {
                                            ui.pins.retain(|k| k != key)
                                        } else if ui.pins.len() < 8 {
                                            ui.pins.push(key.into())
                                        } else {
                                            ui.picker_error = "请先取消一项".into()
                                        }
                                        cx.notify()
                                    },
                                ))
                            })),
                    ),
            )
            .footer(
                DialogFooter::new()
                    .child(
                        self.dialog_action("defaults", "恢复默认", false, cx, |a, cx| {
                            a.features.studio.pins =
                                DEFAULT_TOOLS.iter().map(|k| k.to_string()).collect();
                            a.features.studio.picker_error.clear();
                            cx.notify()
                        }),
                    )
                    .child(
                        div()
                            .text_color(rgb(0xea704e))
                            .child(self.features.studio.picker_error.clone()),
                    )
                    .child(div().flex_1())
                    .child(
                        self.dialog_action("cancel-pins", "取消", false, cx, |a, cx| {
                            a.features.studio.tools_editor = false;
                            cx.notify()
                        }),
                    )
                    .child(self.dialog_action("save-pins", "保存", true, cx, |a, cx| {
                        if a.features.studio.pins.is_empty() {
                            a.features.studio.picker_error = "请至少选择 1 项".into();
                            cx.notify();
                            return;
                        }
                        a.state.quick_tools = a.features.studio.pins.clone();
                        a.features.studio.tools_editor = false;
                        a.persist();
                        cx.notify()
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{LINKS, SAMPLE, chosen_tools};
    #[test]
    fn shortcuts_ignore_removed_tools_and_preserve_choices() {
        assert_eq!(
            chosen_tools(&["pretty".into(), "stamp".into()]),
            vec![0, 1, 2]
        );
        let pins = chosen_tools(&["docker".into(), "qr".into(), "docker".into()]);
        assert_eq!(pins.len(), 1);
        assert_eq!(LINKS[pins[0]].key, "docker");
    }
    #[test]
    fn playground_is_an_executable_example() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(SAMPLE).unwrap();
        assert_eq!(
            db.query_row("SELECT sum(requests) FROM samples", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2070
        );
    }
}
