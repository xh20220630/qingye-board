// 主导航和窗口边界单独维护，页面索引、快捷键和快速访问仍共享本文件的映射。
mod chrome;
use super::{state::InputId, *};
use crate::ui::{
    Slide,
    home::{self, HomeLayout, ResourceLayout},
};
pub(super) use crate::ui::{desk_texture, ease, folded_mark, glyph, mini};
pub(super) use chrome::{LAYOUTS, is_layout};
use gpui_component::dialog::{Dialog, DialogFooter};
use gpui_component::tooltip::Tooltip;

#[derive(Default)]
pub(super) struct Studio {
    // 主机切换整体交换会话组，防止将按键发送到其他服务器。
    pub terminal: super::terminal::Sessions,
    pub parked: std::collections::HashMap<String, super::terminal::Sessions>,
    pub watching_shell: bool,
    rail: Slide,
    nav: Slide,
    hovered_nav: Option<usize>,
    nav_lift: [Slide; 8],
    hovered_tile: Option<usize>,
    tile_lift: [Slide; 3],
    starred: bool,
    searching: bool,
    filter: usize,
    pub palette: bool,
    pub refocus: bool,
    pub cursor: usize,
    pub tools_editor: bool,
    pub pins: Vec<String>,
    pub picker_error: String,
}
fn stack() -> Div {
    div().flex().flex_col().min_w(px(0.))
}
fn row() -> Div {
    div().flex().items_center().min_w(px(0.))
}

const PAGES: [(&str, &str); 8] = [
    ("house", "工作台"),
    ("database", "数据库"),
    ("server", "服务器"),
    ("send", "接口测试"),
    ("layers", "软件服务"),
    ("briefcase", "工具箱"),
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

impl GxboardApp {
    pub(super) fn page_index(&self) -> usize {
        match self.route {
            Route::Home => 0,
            Route::Database => 1,
            Route::Ops => 2,
            Route::Test => 3,
            Route::Software => 4,
            Route::Tools if self.features.toolbox.category == 1 => 6,
            Route::Tools => 5,
            Route::Settings => 7,
        }
    }
    pub(super) fn update_motion(&mut self, window: &mut Window, cx: &mut App) -> usize {
        let page = self.page_index();
        // 先更新侧栏，再用这一帧的真实宽度计算资源栏和助手的排布，避免切换时闪一下。
        let frame = self.frame(window);
        let motion = !self.state.settings.reduced_motion && crate::ui::motion::enabled(window, cx);
        let width = if !frame.side {
            0.
        } else if self.state.settings.collapsed || frame.width < 1000. {
            88.
        } else {
            212.
        };
        let rail = &mut self.features.studio.rail;
        rail.update(width, motion && rail.target > 0. && width > 0., window, cx);
        self.features.panes.short = frame.height < 638.;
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
        let studio = &mut self.features.studio;
        studio.nav.update(page as f32, motion, window, cx);
        for (i, lift) in studio.nav_lift.iter_mut().enumerate() {
            lift.hover(studio.hovered_nav == Some(i), motion, window, cx);
        }
        if page != 0 {
            studio.hovered_tile = None;
        }
        for (i, lift) in studio.tile_lift.iter_mut().enumerate() {
            lift.hover(
                studio.hovered_tile == Some(i),
                motion && page == 0,
                window,
                cx,
            );
        }
        page
    }
    /// 包含工作区两侧的留白和描边。所有工具都用同一宽度扣减，避免窄窗判断漂移。
    pub(super) fn rail_width(&self, w: &Window) -> f32 {
        self.features.studio.rail.value + self.frame(w).edge * 2. + 2.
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
            3 => self.go(Route::Test, cx),
            4 => self.go(Route::Software, cx),
            5 => {
                self.go(Route::Tools, cx);
                if self.features.toolbox.category == 1 {
                    self.pick_tool(0, cx)
                }
            }
            6 => self.open_local_tool(1, cx),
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
    fn display_name(&self) -> &str {
        let name = self.state.settings.display_name.trim();
        if name.is_empty() { "青也" } else { name }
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
    QuickLink {
        key: "cast",
        label: "青野投屏",
        icon: "cast",
        dest: Destination::Tool(cast::TOOL),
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
// 插画和资源配色由 ui 模块管理，本层只负责业务操作及窗口状态。

impl GxboardApp {
    fn open_local_tool(&mut self, i: usize, cx: &mut Context<Self>) {
        if i != cast::TOOL {
            self.go(Route::Tools, cx);
        }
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
            1 => {
                self.go(Route::Test, cx);
                self.open_request_slot(cx);
            }
            _ => {
                self.go(Route::Ops, cx);
                self.features.ops.tab = 0
            }
        }
    }

    /// 首页只提供资源和事件，实际排版与组件预览完全共用。并排助手和折叠导航先扣除宽度。
    pub(super) fn dashboard(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        use gpui_component::menu::DropdownMenu;
        let frame = self.frame(window);
        let layout = HomeLayout::new(
            frame.width - self.rail_width(window) - self.dock_width(window),
            frame.height,
        );
        let motion = !self.state.settings.reduced_motion && crate::ui::motion::enabled(window, cx);
        let owner = cx.weak_entity();
        let new = home::new_button()
            .when(self.features.settings.guide == Some(0), |s| {
                s.border_2().border_color(fg_color()).shadow_md()
            })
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
                    .item(command(&owner, "send", "接口请求", |a, cx| {
                        a.quick_action(1, cx)
                    }))
                    .item(command(&owner, "cast", "青野投屏", |a, cx| {
                        a.open_local_tool(cast::TOOL, cx);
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
        let hero = layout.welcome(
            self.display_name(),
            new,
            home::example_button(self.features.settings.guide == Some(1))
                .on_click(cx.listener(|a, _, _, cx| a.sql_lab(cx))),
            home::open_button().on_click(cx.listener(|a, _, _, cx| a.pick_sqlite(cx))),
            self.features.settings.guide.is_none().then(|| {
                home::guide_button().on_click(cx.listener(|a, _, _, cx| {
                    a.features.home.panel = false;
                    a.features.settings.guide = Some(0);
                    cx.notify()
                }))
            }),
        );
        let shortcuts = layout.shortcuts(
            self.features
                .studio
                .tile_lift
                .each_ref()
                .map(|lift| lift.value),
            motion,
            |i, button| {
                button
                    .on_hover(cx.listener(move |app, hover: &bool, _, cx| {
                        let active = &mut app.features.studio.hovered_tile;
                        if *hover {
                            *active = Some(i);
                        } else if *active == Some(i) {
                            *active = None;
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |a, _, _, cx| a.quick_action(i, cx)))
            },
            home::palette_button().on_click(cx.listener(|a, _, _, cx| a.open_palette(cx))),
        );
        layout.page(hero, shortcuts, self.recent_view(layout.resources, cx))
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
                kind: if c.engine.is_some() { 0 } else { 2 },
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
                kind: 3,
                target: Destination::Note(n.id.clone()),
            })
        }
        for suite in &self.state.api_suites {
            for step in &suite.steps {
                list.push(Resource {
                    id: format!("api:{}", step.id),
                    title: step.name.clone(),
                    detail: format!("{} · {}", step.method, suite.name),
                    kind: 1,
                    target: Destination::Request(suite.id.clone(), step.id.clone()),
                })
            }
        }
        list.push(Resource {
            id: "tool:cast".into(),
            title: "青野投屏".into(),
            detail: "工具箱".into(),
            kind: 4,
            target: Destination::Tool(cast::TOOL),
        });
        list.push(Resource {
            id: "tool:data-url".into(),
            title: "图床".into(),
            detail: "工具箱".into(),
            kind: 4,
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
                if r.kind == 4 && time == 0 && !self.state.pinned_connections.contains(&r.id) {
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

    fn recent_view(&self, layout: ResourceLayout, cx: &mut Context<Self>) -> Div {
        use gpui_component::menu::{ContextMenuExt, DropdownMenu};
        let studio = &self.features.studio;
        let q = self.features.forms.home_search.trim().to_lowercase();
        let filter = studio.filter;
        let owner = cx.weak_entity();
        let tabs =
            home::library_tabs(studio.starred).on_click(cx.listener(|a, i: &usize, _, cx| {
                a.features.studio.starred = *i == 1;
                cx.notify();
            }));
        // 切换布局后输入框可以移至下一行，有过滤词时不能把检索条件隐藏起来。
        let searching = studio.searching || !self.features.forms.home_search.is_empty();
        let input = (layout.inline_search() || searching)
            .then(|| self.input_box(InputId::HomeSearch, "按名称或地址查找", cx));
        let toggle = mini(
            "recent-search",
            if searching { "x" } else { "search" },
            if searching {
                "关闭搜索"
            } else {
                "查找资源"
            },
        )
        .on_click(cx.listener(move |a, _, _, cx| {
            a.features.studio.searching = !searching;
            a.features.forms.home_search.clear();
            a.features.active_input = (!searching).then_some(InputId::HomeSearch);
            cx.notify()
        }));
        let filter_button = home::filter_button(filter).dropdown_menu_with_anchor(
            Anchor::TopRight,
            move |m, _, _| {
                super::menus::choices(
                    m.min_w(px(188.)).accessibility_label("按类型筛选"),
                    &owner,
                    home::TYPES,
                    filter,
                    |label| match label {
                        "数据库" => "database",
                        "接口请求" => "send",
                        "服务器" => "server",
                        "笔记" => "notebook-pen",
                        "工具" => "blocks",
                        _ => "layout-grid",
                    },
                    |app, i| app.features.studio.filter = i,
                )
            },
        );
        let mut body = home::resource_list();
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
            let key = r.id.clone();
            let target = r.target.clone();
            let owner = cx.weak_entity();
            let connection = matches!(target, Destination::Connection(_));
            let menu_owner = owner.clone();
            let menu_id = key.clone();
            // 行点击与星标、更多菜单保持独立命中区，收藏不会顺带打开连接。
            let item = layout
                .resource(
                    format!("recent-{key}"),
                    r.kind,
                    r.title.clone(),
                    r.detail.clone(),
                    last_used(t),
                )
                .child(
                    home::favorite_button(format!("fav-{key}"), pinned).on_click(cx.listener(
                        move |a, _, _, cx| {
                            cx.stop_propagation();
                            if !a.state.pinned_connections.remove(&key) {
                                a.state.pinned_connections.insert(key.clone());
                            }
                            a.persist();
                            cx.notify();
                        },
                    )),
                )
                .child(
                    mini(format!("more-{}", r.id), "ellipsis", "更多操作")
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
            body = body.child(home::empty_list(
                label,
                if filtered {
                    "换个关键词或筛选条件再试试"
                } else if studio.starred {
                    "点击资源旁的星标，方便下次直接打开"
                } else {
                    "使用过的连接、请求、笔记和工具会显示在这里"
                },
                self.action(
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
                ),
            ));
        }
        layout.panel(tabs, input, toggle, filter_button, body)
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
        // 仅为已连接的 SSH 主机提供直达命令，不复用旧版独立终端的路由。
        if self.state.ssh_profiles.iter().any(|p| {
            Some(&p.id) == self.features.ops.selected_ssh.as_ref()
                && self.features.ops.detail.sessions.contains(&p.id)
                && (p.is_local_config() || matches!(p.kind.as_str(), "" | "ssh"))
        }) {
            add(
                "Shell",
                "运维",
                "square-terminal",
                "终端 ssh",
                D::Ops(ops_ui::SHELL),
            );
            add(
                "环境变量",
                "运维",
                "configure",
                "env pid",
                D::Ops(ops_ui::ENV),
            );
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
        add("青野投屏", "工具箱", "cast", "手机投屏 安卓 cast", D::Tool(cast::TOOL));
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
                if matches!(i, ops_ui::ENV | ops_ui::SHELL) {
                    self.features.ops.detail.server_open = true;
                    self.features.ops.detail.files = false;
                    self.features.studio.refocus = true;
                }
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
        } else if self.terminal_visible() && self.terminal_keys(event, window, cx) {
            // 终端消费的组合键不能再次触发工作台导航。
        } else if self.route == Route::Test
            && (self.features.api.tab == 1 || self.reviewing_request())
            && self.http_shortcut(ctrl, &key.key, cx)
        {
        } else if ctrl
            && self.route == Route::Database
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
        {
            self.note_save(cx)
        } else if ctrl && key.key == "n" {
            self.db_new_draft(cx)
        } else if ctrl
            && let Ok(idx) = key.key.parse::<usize>()
            && (1..=8).contains(&idx)
        {
            self.visit_page(idx - 1, cx)
        } else if ctrl && key.key == "," {
            self.visit_page(7, cx)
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
                                // 复用资源行的选中条和键盘即时反馈，结果条数和按键处理仍由命令面板控制。
                                ws::item(format!("command-{idx}"), idx == cursor)
                                    .h(px(42.))
                                    .gap(px(12.))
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
                                        div().text_color(accent_ink()).child((n + 1).to_string()),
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
                            .text_color(danger_text())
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
