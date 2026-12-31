// 主导航和窗口边界单独维护，页面索引、快捷键和快速访问仍共享本文件的映射。
mod chrome;
mod history;
use super::{state::InputId, *};
use crate::ui::{
    Slide,
    home::{self, ResourceLayout},
};
pub(super) use crate::ui::{ease, folded_mark, glyph, mini};
pub(super) use chrome::{LAYOUTS, is_layout};
use gpui_component::dialog::{Dialog, DialogFooter};
use gpui_component::input::{Enter, MoveDown, MoveUp};
use gpui_component::tooltip::Tooltip;

#[derive(Default)]
pub(super) struct Studio {
    // 主机切换整体交换会话组，防止将按键发送到其他服务器。
    pub terminal: super::terminal::Sessions,
    pub parked: std::collections::HashMap<String, super::terminal::Sessions>,
    pub watching_shell: bool,
    history: history::History,
    hovered_nav: Option<usize>,
    nav_lift: [Slide; DesktopApp::ALL.len()],
    starred: bool,
    searching: bool,
    filter: usize,
    pub palette: bool,
    pub refocus: bool,
    pub cursor: usize,
    palette_scroll: UniformListScrollHandle,
    pub tools_editor: bool,
    pub pins: Vec<String>,
    pub picker_error: String,
}

impl Studio {
    pub(super) fn reset_results(&mut self) {
        self.cursor = 0;
        self.palette_scroll.scroll_to_item(0, ScrollStrategy::Top);
    }
}
fn row() -> Div {
    div().flex().items_center().min_w(px(0.))
}

fn entry_icon(symbol: &'static str, size: f32, color: Rgba) -> AnyElement {
    if symbol == "douyin" {
        entertainment::logo(size).into_any_element()
    } else {
        kit_icon(symbol, size, color).into_any_element()
    }
}

impl GxboardApp {
    pub(super) fn page_index(&self) -> usize {
        self.desktop.page() as usize
    }
    pub(super) fn update_motion(&mut self, window: &mut Window, cx: &mut App) {
        self.record_location();
        let frame = self.frame(window);
        self.features.panes.short = frame.height < 638.;
        let width = frame.width - self.rail_width(window);
        self.features.panes.compact = Some(width < 790.);
        let motion = !self.state.settings.reduced_motion && crate::ui::motion::enabled(window, cx);
        let studio = &mut self.features.studio;
        for (i, lift) in studio.nav_lift.iter_mut().enumerate() {
            lift.hover(studio.hovered_nav == Some(i), motion, window, cx);
        }
    }
    pub(super) fn rail_width(&self, w: &Window) -> f32 {
        let f = self.frame(w);
        f.width - f.content_width
    }
    pub(super) fn visit_page(&mut self, page: usize, cx: &mut Context<Self>) {
        let Some(&app) = DesktopApp::ALL.get(page) else {
            return;
        };
        match app {
            DesktopApp::Notes => self.open_notebook_window(cx),
            DesktopApp::Canvas => self.open_logic_canvas(cx),
            DesktopApp::Cast => self.open_cast(cx),
            DesktopApp::Voice => self.open_voice_studio(cx),
            _ => self.open_desktop_app(app, cx),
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
        self.recovery.exit_warning.is_some()
            || self.importing_bookmarks()
            || self.features.notes.publishing.open
            || !self.features.ops.detail.wizard_kind.is_empty()
            || self.features.home.account
            || self.features.settings.guide.is_some()
            || self.features.home.connection_info.is_some()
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
        key: "data-url",
        label: "图床",
        icon: "cloud-upload",
        dest: Destination::Tool(2),
    },
    QuickLink {
        key: "bookmarks",
        label: "浏览器书签",
        icon: "bookmark",
        dest: Destination::Tool(3),
    },
    QuickLink {
        key: "douyin",
        label: "抖音",
        icon: "douyin",
        dest: Destination::Douyin,
    },
    QuickLink {
        key: "live",
        label: "青野直播间",
        icon: "tv-minimal-play",
        dest: Destination::Tool(live_ui::TOOL),
    },
    QuickLink {
        key: "ssl",
        label: "SSL 证书",
        icon: "shield-check",
        dest: Destination::Ops(3),
    },
    QuickLink {
        key: "logic-canvas",
        label: "逻辑画布",
        icon: "workflow",
        dest: Destination::Tool(logic_canvas::TOOL),
    },
    QuickLink {
        key: "voice-studio",
        label: "语音工作室",
        icon: "audio-lines",
        dest: Destination::Tool(voice_studio::TOOL),
    },
    QuickLink {
        key: "cast",
        label: "青野设备",
        icon: "cast",
        dest: Destination::Tool(cast::TOOL),
    },
    QuickLink {
        key: "activity",
        label: "行为记录",
        icon: "route",
        dest: Destination::Activity,
    },
];
const DEFAULT_TOOLS: [&str; 4] = ["live", "bookmarks", "logic-canvas", "monitor"];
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
        result.extend(
            DEFAULT_TOOLS
                .iter()
                .filter_map(|key| LINKS.iter().position(|t| t.key == *key)),
        );
    }
    result
}
impl GxboardApp {
    fn open_local_tool(&mut self, i: usize, cx: &mut Context<Self>) {
        self.pick_tool(i, cx)
    }

    pub(super) fn remember(&mut self, id: String) {
        if Self::record_recent(&mut self.state.recent_items, id) {
            self.persist();
        }
    }

    pub(super) fn record_recent(recent: &mut Vec<(String, i64)>, id: String) -> bool {
        let now = chrono::Local::now().timestamp();
        if recent
            .first()
            .is_some_and(|(key, t)| key == &id && now - *t < 30)
        {
            return false;
        }
        recent.retain(|(k, _)| *k != id);
        recent.insert(0, (id, now));
        recent.truncate(80);
        true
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
    pub(super) fn active_resource_ids(&self) -> std::collections::HashSet<String> {
        self.resources()
            .into_iter()
            .map(|(resource, _)| resource.id)
            .collect()
    }
    fn resources(&self) -> Vec<(Resource, i64)> {
        let mut list = self
            .connections()
            .into_iter()
            .map(|c| Resource {
                kind: 0,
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
                kind: 1,
                target: Destination::Note(n.id.clone()),
            })
        }
        list.push(Resource {
            id: "tool:douyin".into(),
            title: "抖音".into(),
            detail: "娱乐".into(),
            kind: 2,
            target: Destination::Douyin,
        });
        list.push(Resource {
            id: "tool:live".into(),
            title: "青野直播间".into(),
            detail: "娱乐 · 抖音".into(),
            kind: 2,
            target: Destination::Tool(live_ui::TOOL),
        });
        list.push(Resource {
            id: "tool:bookmarks".into(),
            title: "浏览器书签".into(),
            detail: "应用".into(),
            kind: 2,
            target: Destination::Tool(3),
        });
        list.push(Resource {
            id: "tool:logic-canvas".into(),
            title: "逻辑画布".into(),
            detail: "应用".into(),
            kind: 2,
            target: Destination::Tool(logic_canvas::TOOL),
        });
        list.push(Resource {
            id: "tool:cast".into(),
            title: "青野设备".into(),
            detail: "应用".into(),
            kind: 2,
            target: Destination::Tool(cast::TOOL),
        });
        list.push(Resource {
            id: "tool:voice-studio".into(),
            title: "青野语音工作室".into(),
            detail: "应用".into(),
            kind: 2,
            target: Destination::Tool(voice_studio::TOOL),
        });
        list.push(Resource {
            id: "tool:data-url".into(),
            title: "图床".into(),
            detail: "应用".into(),
            kind: 2,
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
                if r.kind == 2 && time == 0 && !self.state.pinned_connections.contains(&r.id) {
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

    pub(super) fn recent_view(&self, layout: ResourceLayout, cx: &mut Context<Self>) -> Div {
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
                        "服务器" => "server",
                        "笔记" => "notebook-pen",
                        "应用" => "blocks",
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
                    "打开笔记、服务器或应用后，可以从这里继续"
                },
                self.icon_action(
                    "empty-action",
                    if filtered {
                        "x"
                    } else if studio.starred {
                        "history"
                    } else {
                        "notebook-pen"
                    },
                    if filtered {
                        "清除筛选"
                    } else if studio.starred {
                        "浏览最近使用"
                    } else {
                        "新建笔记"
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
                            a.run_entry(Destination::NewNote, cx);
                        }
                        cx.notify()
                    },
                ),
            ));
        }
        layout.panel(tabs, input, toggle, filter_button, body)
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Destination {
    Route(Route),
    Activity,
    Douyin,
    DouyinAccounts,
    Tool(usize),
    Live(live_ui::Provider),
    Connection(String),
    Note(String),
    NewNote,
    NewServer,
    Theme,
    Ops(usize),
    Library,
    Ai,
}
struct Entry {
    label: String,
    category: &'static str,
    symbol: &'static str,
    dest: Destination,
}

fn palette_rows(window: &Window) -> usize {
    ((window.viewport_size().height.as_f32() - 260.) / 42.).clamp(2., 8.) as usize
}

impl GxboardApp {
    fn entries(&self) -> Vec<Entry> {
        let q = &self.features.forms.palette;
        let mut items = self.catalog_entries(q);
        items.retain(|e| !matches!(e.dest, Destination::Note(_)));
        let query = q.to_lowercase();
        for (label, symbol, aliases, dest) in [
            (
                "新建笔记",
                "notebook-pen",
                "写笔记 记笔记 note markdown",
                Destination::NewNote,
            ),
            (
                "新建服务器连接",
                "server",
                "ssh 主机 添加",
                Destination::NewServer,
            ),
        ] {
            let text = format!("{label} {aliases}").to_lowercase();
            if query.split_whitespace().all(|word| text.contains(word)) {
                items.push(Entry {
                    label: label.into(),
                    category: "操作",
                    symbol,
                    dest,
                });
            }
        }
        if q.trim().is_empty() {
            let pins = chosen_tools(&self.state.quick_tools);
            items.sort_by_key(|entry| {
                pins.iter()
                    .position(|&i| LINKS[i].dest == entry.dest)
                    .unwrap_or(pins.len())
            });
        } else if let Some(provider) = live_ui::Provider::search(q) {
            let name = match provider {
                live_ui::Provider::Bilibili => "Bilibili",
                live_ui::Provider::Sdk => "抖音 SDK",
                live_ui::Provider::Companion => "抖音直播伴侣",
                live_ui::Provider::Local => "其他平台",
            };
            items.retain(|item| item.dest != Destination::Tool(live_ui::TOOL));
            items.insert(
                0,
                Entry {
                    label: format!("青野直播间 · {name}"),
                    category: "娱乐",
                    symbol: "tv-minimal-play",
                    dest: Destination::Live(provider),
                },
            );
        }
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
    fn named_destination(&self, label: &str) -> Result<Destination, String> {
        let label = label.replacen("工具箱 / ", "应用 / ", 1);
        let mut entries = self
            .catalog_entries("")
            .into_iter()
            .filter(|e| format!("{} / {}", e.category, e.label) == label);
        let e = entries.next().ok_or("命令已失效")?;
        if entries.next().is_some() {
            return Err("名称不唯一，请使用资源操作".into());
        }
        Ok(e.dest)
    }
    pub(super) fn is_page_command(&self, label: &str) -> bool {
        use Destination as D;
        matches!(
            self.named_destination(label),
            Ok(D::Route(_) | D::Douyin | D::DouyinAccounts | D::Tool(live_ui::TOOL))
        )
    }
    pub(super) fn open_named_command(
        &mut self,
        label: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.run_entry(self.named_destination(label)?, cx);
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
            "最近使用与收藏",
            "页面",
            "history",
            "收藏夹 历史 recent favorites",
            D::Library,
        );
        add(
            "青野 AI 助手",
            "操作",
            "sparkles",
            "ai assistant agent Ctrl+J",
            D::Ai,
        );
        add(
            "切换浅色 / 深色",
            "外观",
            "sun-moon",
            "theme 主题",
            D::Theme,
        );
        for c in self.connections() {
            add(&c.name, c.label, "server", &c.address, D::Connection(c.id))
        }
        for route in Route::ALL {
            if route == Route::Tools {
                continue;
            }
            add(
                route.label(),
                "页面",
                route.icon(),
                if route == Route::LocalProjects {
                    "本机项目 本地 端口 port tcp localhost 前端 后端 npm local-projects"
                } else {
                    route.key()
                },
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
            add(
                "服务器 TCP 项目",
                "运维",
                "network",
                "端口 port tcp ssh",
                D::Ops(ops_ui::PROJECTS),
            );
        }
        add(
            "逻辑画布",
            "应用",
            "workflow",
            "青野 流程图 架构图 逻辑图 子流程 logic canvas flowchart diagram",
            D::Tool(logic_canvas::TOOL),
        );
        add(
            "青野设备",
            "应用",
            "cast",
            "青野投屏 青野手机 设备管理 局域网 文字消息 文件互传 文件传输 安卓 手机投屏 无线 屏幕镜像 二维码 android cast mirror devices",
            D::Tool(cast::TOOL),
        );
        add(
            "青野语音工作室",
            "应用",
            "audio-lines",
            "声笺 声剪 视频取音 音频提取 说话人 分轨 音色 录音 朗读 合成 TTS voice",
            D::Tool(voice_studio::TOOL),
        );
        add("笔记", "应用", "notebook-pen", "notes markdown", D::Tool(1));
        add(
            "行为记录",
            "应用",
            "route",
            "青野足迹 记录器 录制 屏幕 悬浮 时间线 用户画像 标签 activity recorder",
            D::Activity,
        );
        add(
            "浏览器书签",
            "应用",
            "bookmark",
            "青野 书签栏 收藏网页 悬浮 导入 chrome edge bookmarks",
            D::Tool(3),
        );
        add("抖音", "娱乐", "douyin", "douyin 推荐 视频 频道", D::Douyin);
        add(
            "多账号管理",
            "设置",
            "users",
            "抖音绑定 douyin 登录",
            D::DouyinAccounts,
        );
        add(
            "青野直播间",
            "娱乐 · 抖音",
            "tv-minimal-play",
            "抖音 直播伴侣 实时弹幕 互动 douyin live sdk danmu bilibili b站 哔哩哔哩 websocket",
            D::Tool(live_ui::TOOL),
        );
        add("图床", "应用", "cloud-upload", "webdav 图片", D::Tool(2));
        for n in &self.state.notes {
            add(
                &n.title,
                "笔记",
                "notebook-pen",
                "markdown",
                D::Note(n.id.clone()),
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
        self.dismiss_assistant();
        self.features.forms.palette.clear();
        self.features.studio.reset_results();
        self.features.studio.palette = true;
        self.features.active_input = Some(InputId::Palette);
        cx.notify()
    }
    fn run_entry(&mut self, d: Destination, cx: &mut Context<Self>) {
        self.features.studio.palette = false;
        self.features.active_input = None;
        use Destination as D;
        match d {
            D::Activity => self.open_desktop_app(DesktopApp::Activity, cx),
            D::Library => self.open_desktop_app(DesktopApp::Library, cx),
            D::Route(r) => self.go(r, cx),
            D::Douyin => self.show_entertainment(entertainment::Tab::Home, cx),
            D::DouyinAccounts => self.open_douyin_accounts(cx),
            D::Tool(i) => self.open_local_tool(i, cx),
            D::Live(provider) => {
                self.open_local_tool(live_ui::TOOL, cx);
                self.choose_live_provider(provider, cx);
            }
            D::Ops(i) => {
                self.go(Route::Ops, cx);
                self.features.ops.tab = i;
                if matches!(i, ops_ui::ENV | ops_ui::SHELL | ops_ui::PROJECTS) {
                    self.features.ops.detail.server_open = true;
                    self.features.ops.detail.files = false;
                    self.features.studio.refocus = true;
                }
                if i == 1 {
                    self.docker_refresh(cx)
                }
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
            D::NewNote => {
                self.open_local_tool(1, cx);
                self.note_new(cx);
            }
            D::NewServer => self.new_server_wizard("ssh", cx),
            D::Theme => self.theme_toggle(cx),
            D::Ai => self.show_assistant(cx),
        }
        cx.notify()
    }
    fn palette_key(&mut self, key: &str, window: &Window, cx: &mut Context<Self>) {
        if !self.features.studio.palette {
            return;
        }
        let items = self.entries();
        let n = items.len();
        let cursor = self.features.studio.cursor.min(n.saturating_sub(1));
        if key == "enter" {
            if let Some(entry) = items.into_iter().nth(cursor) {
                self.run_entry(entry.dest, cx);
            }
        } else if n > 0 {
            let next = match key {
                "down" => (cursor + 1) % n,
                "up" => (cursor + n - 1) % n,
                "pageup" => cursor.saturating_sub(palette_rows(window)),
                "pagedown" => (cursor + palette_rows(window)).min(n - 1),
                _ => return,
            };
            self.features.studio.cursor = next;
            self.features
                .studio
                .palette_scroll
                .scroll_to_item(next, ScrollStrategy::Center);
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn studio_keys(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        let ctrl = key.modifiers.control && !key.modifiers.alt && !key.modifiers.shift;
        if self.dialog.is_none() && !self.nav_locked() && !self.features.studio.palette {
            if ctrl && key.key == "j" {
                if !event.is_held {
                    self.toggle_assistant(cx);
                }
                window.prevent_default();
                cx.stop_propagation();
                return;
            }
            if self.features.assistant.visible {
                let handled = if ctrl && key.key == "k" {
                    self.open_palette(cx);
                    true
                } else if key.key == "j"
                    && key.modifiers.control
                    && key.modifiers.shift
                    && !key.modifiers.alt
                {
                    if !event.is_held {
                        self.dictate_shortcut(window, cx);
                    }
                    true
                } else if self.composer_focused(window, cx) || key.key == "escape" {
                    self.composer_key(event, cx)
                } else {
                    false
                };
                if handled {
                    window.prevent_default();
                    cx.stop_propagation();
                }
                return;
            }
        }
        if self.features.studio.palette {
            if !matches!(
                key.key.as_str(),
                "down" | "up" | "pageup" | "pagedown" | "enter"
            ) {
                return;
            }
            self.palette_key(&key.key, window, cx);
            window.prevent_default();
            return;
        } else if self.nav_locked() {
            return;
        } else if self.terminal_visible() && self.terminal_keys(event, window, cx) {
            // 终端消费的组合键不能再次触发工作台导航。
        } else if key.modifiers == Modifiers::alt()
            && matches!(key.key.as_str(), "left" | "right")
            && self.focus_handle.is_focused(window)
            && !self.terminal_visible()
        {
            self.travel(key.key == "right", cx);
        } else if key.key == "escape" && self.bookmark_back(cx) {
        } else if key.key == "escape" && self.live_back() {
        } else if self.live_keys(event, window) {
        } else if self.douyin_keys(key, window, cx) {
        } else if self.project_keys(event, window, cx) {
        } else if ctrl && key.key == "k" {
            self.open_palette(cx)
        } else if ctrl
            && key.key == "m"
            && let Some(app) = self.desktop.active()
        {
            self.minimize_desktop_app(app, cx);
        } else if self.route == Route::Home && ctrl && key.key == "f" {
            self.open_desktop_app(DesktopApp::Library, cx);
            self.features.studio.searching = true;
            self.features.active_input = Some(InputId::HomeSearch);
        } else if self.desktop.page() == DesktopApp::Library
            && key.key == "escape"
            && (self.features.studio.searching || !self.features.forms.home_search.is_empty())
        {
            self.features.studio.searching = false;
            self.features.forms.home_search.clear();
            self.features.active_input = None;
            self.features.studio.refocus = true;
        } else if ctrl && key.key == "n" {
            match self.page_index() {
                2 => self.new_server_wizard("ssh", cx),
                0 | 11 => self.run_entry(Destination::NewNote, cx),
                _ => return,
            }
        } else if self.desktop.page() == DesktopApp::Notes
            && matches!(key.key.as_str(), "1" | "2" | "3")
        {
            return;
        } else if ctrl && key.key == "0" {
            self.visit_page(9, cx)
        } else if ctrl
            && let Ok(idx) = key.key.parse::<usize>()
            && (1..=9).contains(&idx)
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
    pub(in crate::app) fn palette_view(
        &self,
        dialog: Dialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let items = self.entries();
        let n = items.len();
        let cursor = self.features.studio.cursor.min(n.saturating_sub(1));
        let rows = palette_rows(window).min(n);
        dialog
            .title("命令面板")
            .w(px(568.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .capture_key_down(cx.listener(Self::studio_keys))
                    // 搜索框的按键绑定会先于普通键盘事件触发。
                    .capture_action(
                        cx.listener(|a, _: &MoveDown, w, cx| a.palette_key("down", w, cx)),
                    )
                    .capture_action(cx.listener(|a, _: &MoveUp, w, cx| a.palette_key("up", w, cx)))
                    .capture_action(
                        cx.listener(|a, _: &Enter, w, cx| a.palette_key("enter", w, cx)),
                    )
                    .child(self.input_box(
                        InputId::Palette,
                        "搜索应用、命令、服务器、笔记与草稿…",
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
                    .when(n > 0, |view| {
                        view.child(
                            uniform_list(
                                "command-results",
                                n,
                                cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                                    range
                                        .map(|idx| {
                                            let e = &items[idx];
                                            let dest = e.dest.clone();
                                            ws::item(format!("command-{idx}"), idx == cursor)
                                                .w_full()
                                                .h(px(42.))
                                                .gap(px(12.))
                                                .child(entry_icon(
                                                    e.symbol,
                                                    16.,
                                                    if idx == cursor {
                                                        accent_color()
                                                    } else {
                                                        fg_secondary()
                                                    },
                                                ))
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .flex_1()
                                                        .child(e.label.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_color(fg_muted())
                                                        .text_size(px(12.))
                                                        .child(e.category),
                                                )
                                                .on_click(cx.listener(move |a, _, _, cx| {
                                                    cx.stop_propagation();
                                                    a.run_entry(dest.clone(), cx)
                                                }))
                                        })
                                        .collect()
                                }),
                            )
                            .w_full()
                            .h(px(rows as f32 * 42.))
                            .track_scroll(&self.features.studio.palette_scroll),
                        )
                    }),
            )
            .footer(
                DialogFooter::new()
                    .text_color(fg_muted())
                    .text_size(px(12.))
                    .child(shortcut("↑ ↓"))
                    .child("选择")
                    .child(shortcut("PgUp / PgDn"))
                    .child("翻页")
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
                            .child("按选择顺序显示在快捷访问和命令面板顶部，最多可选 8 项。"),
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
                                .child(entry_icon(symbol, 15., fg_secondary()))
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
    use super::{LINKS, chosen_tools};
    #[test]
    fn shortcuts_ignore_removed_tools_and_preserve_choices() {
        assert_eq!(
            chosen_tools(&["sql".into(), "api".into(), "catalog".into()])
                .into_iter()
                .map(|i| LINKS[i].key)
                .collect::<Vec<_>>(),
            super::DEFAULT_TOOLS
        );
        let pins = chosen_tools(&["docker".into(), "qr".into(), "docker".into()]);
        assert_eq!(pins.len(), 1);
        assert_eq!(LINKS[pins[0]].key, "docker");
    }
}
