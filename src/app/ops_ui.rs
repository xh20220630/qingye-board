//! Server sessions, Docker commands and HTTP monitoring.

use crate::ui::workspace as ws;
use gpui::prelude::*;
use gpui::*;
use gpui_component::{
    InteractiveElementExt as _,
    menu::{ContextMenuExt, DropdownMenu, PopupMenu},
    scroll::ScrollableMask,
};

use crate::brand_assets::ui_icon;
use crate::store::{Monitor, SshProfile};
use crate::theme::*;

use super::GxboardApp;
use super::state::InputId;

pub(super) mod docker;
mod environment;
mod glyphs;
mod monitor;
mod projects;
mod servers;
use glyphs::symbol;

// 索引与命令面板一致，图标和主题色随入口一起维护。
pub(super) const SHELL: usize = 6;
pub(super) const ENV: usize = 7;
pub(super) const PROJECTS: usize = 8;
const APP_ORDER: [usize; 9] = [0, SHELL, PROJECTS, ENV, 1, 2, 3, 4, 5];
const APP_WIDTH: f32 = 80.;
const APP_GAP: f32 = 6.;
const OPS_APPS: &[(&str, &str, usize, &str)] = &[
    ("远程文件", "Server", 3, "folder"),
    ("Docker", "Cube", 0, "box"),
    ("网站部署", "Globe", 5, "globe"),
    ("SSL 证书", "ShieldCheckmark", 1, "shield-check"),
    ("网页监控", "Pulse", 4, "activity"),
    ("内网穿透", "GitNetwork", 2, "cable"),
    ("Shell", "Terminal", 5, "square-terminal"),
    ("环境变量", "configure", 1, "variable"),
    ("TCP 项目", "network", 2, "network"),
];
const TYPES: &[(&str, &str, &str)] = &[
    ("ssh", "SSH", "Terminal"),
    ("ssh-tunnel", "SSH 隧道", "GitNetwork"),
    ("rdp", "RDP", "ops"),
    ("telnet", "Telnet", "Terminal"),
    ("serial", "串口", "configure"),
];

fn docker_command(op: &str, name: &str) -> Result<String, ()> {
    if !matches!(
        op,
        "logs --tail 100" | "inspect" | "start" | "stop" | "restart"
    ) || !name
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
    {
        return Err(());
    }
    Ok(format!("docker {op} {name}"))
}

#[derive(Default)]
pub(super) struct OpsDetail {
    apps_scroll: ScrollHandle,
    apps_reveal: std::cell::Cell<Option<(usize, usize, Pixels)>>,
    docker: docker::Docker,
    environment: environment::Environment,
    projects: projects::Projects,
    pub wizard_kind: String,
    wizard_tab: usize,
    wizard_previous: Option<String>,
    editing: Option<String>,
    auth: usize,
    color: Option<usize>,
    sftp_enabled: bool,
    x11: bool,
    forwarding: bool,
    deleting: Option<String>,
    pub(super) sessions: Vec<String>,
    forwards: std::collections::HashMap<String, crate::remote::Forward>,
    pub(super) files: bool,
    // 回到启动页时保留选中主机和会话，避免中断传输或丢失当前目录。
    pub(super) server_open: bool,
    // 切换主机后旧探测可能晚于新请求完成，序号用来隔离它们的状态回写。
    probe_generation: u64,
    pub(super) monitor_form: bool,
    monitor_edit: Option<String>,
    pub(super) tunnel_form: bool,
    pub(super) alert_form: bool,
    alert_feishu: bool,
    monitor_notify: bool,
    monitor_enabled: bool,
    expanded: Option<String>,
    tunnel_edit: Option<usize>,
    active_tunnel: Option<String>,
}

/// 图标底色跟随主题，浅色标记用深色前景，保持自定义黄色等颜色下的可读性。
fn app_icon(glyph: &str, color: Rgba, size: f32) -> Div {
    let ink = if color.r * 0.299 + color.g * 0.587 + color.b * 0.114 > 0.62 {
        rgb(0x182032)
    } else {
        rgb(0xffffff)
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(size * 0.28))
        .bg(relief(color.blend(rgb(0xffffff).opacity(0.12)), color))
        .child(symbol(glyph, size * 0.56, ink))
}

impl OpsDetail {
    /// 隧道进程启动到首次心跳之间尚未登记会话，再次调用连接会反向关闭隧道。
    fn needs_connection(&self, id: &str) -> bool {
        !self.sessions.iter().any(|active| active == id) && !self.forwards.contains_key(id)
    }
}

fn empty(kind: usize, title: &'static str, description: &'static str) -> Div {
    // 远程连接使用工作站插画，配置和报告列表使用文件夹。预览复用这两种场景。
    let scene = match kind {
        0 | 1 | 5 => &crate::ui::art::STATION,
        _ => &crate::ui::art::FOLDER,
    };
    ws::empty(scene, title, description).flex_1()
}

fn icon(name: &str, size: f32, color: Rgba) -> Svg {
    svg()
        .size(px(size))
        .data(ui_icon(name).as_bytes())
        .text_color(color)
}

fn new_id(prefix: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|v| v.as_nanos())
        .unwrap_or_default();
    format!("{prefix}-{now}")
}

/// 返回网格时仍有选中记录，不能仅凭记录判断页面。命令面板可直达工具，
/// 但主机已经删除时只有全局功能仍能独立打开。
fn app_heading(
    tab: usize,
    profile: Option<&SshProfile>,
    server_open: bool,
) -> Option<(String, String)> {
    match profile {
        _ if matches!(tab, 4 | 5) => Some(("全局工具".into(), "所有服务器".into())),
        Some(p) if server_open || tab != 0 => Some((p.name.clone(), p.address())),
        _ => None,
    }
}

fn available_apps(profile: Option<&SshProfile>) -> Vec<usize> {
    let ssh = profile.is_some_and(|p| p.is_local_config() || matches!(p.kind.as_str(), "" | "ssh"));
    APP_ORDER
        .into_iter()
        .filter(|i| match *i {
            4 | 5 => true,
            SHELL | ENV | PROJECTS => ssh,
            _ => profile.is_some(),
        })
        .collect()
}

impl GxboardApp {
    pub(super) fn mask_environment(&mut self) {
        self.features.ops.detail.environment.hide_values();
    }

    pub(super) fn prepare_host_apps(&mut self, cx: &mut Context<Self>) {
        if self.terminal_visible() {
            self.ensure_shell(cx);
        }
        self.prepare_environment(cx);
        self.prepare_projects(cx);
    }

    pub(super) fn render_ops_workspace(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ops = &self.features.ops;
        let tab = ops.tab.min(OPS_APPS.len() - 1);
        let profile = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| Some(&p.id) == ops.selected_ssh.as_ref());
        let Some((title, subtitle)) = app_heading(tab, profile, ops.detail.server_open) else {
            ops.detail.apps_reveal.set(None);
            return self.server_launcher(cx);
        };
        let apps = available_apps(profile);
        let width = self.frame(window).width - self.rail_width(window);
        let padding = 16.;
        let gap = 12.;
        let host_width = 148.;
        let strip_width = width - padding * 2. - gap * 3. - 32. - host_width - 1.;
        let overflow = strip_width < apps.len() as f32 * (APP_WIDTH + APP_GAP) - APP_GAP;
        let scroll = &ops.detail.apps_scroll;
        // 命令编号不等于当前主机的显示顺序。只在导航或可用宽度改变时定位，保留手动滚动。
        let selection = (tab, apps.len(), px(strip_width));
        if ops.detail.apps_reveal.replace(Some(selection)) != Some(selection)
            && let Some(index) = apps.iter().position(|&i| i == tab)
        {
            scroll.scroll_to_item(index);
        }
        let content = match tab {
            4 => self.monitor_workspace(cx),
            5 => self.tunnel_workspace(cx),
            _ => self.remote_workspace(tab, window, cx),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            // 外框自行绘制圆角，顶部保留透明边距，避免矩形背景和折角越过圆弧。
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .px(px(padding))
                    .h(px(82.))
                    .gap(px(gap))
                    .child(
                        crate::ui::mini("ops-back", "arrow-left", "全部服务器").on_click(
                            cx.listener(|app, _, _, cx| {
                                app.features.ops.detail.server_open = false;
                                app.features.ops.tab = 0;
                                app.features.active_input = None;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(host_width))
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(WEIGHT_SEMIBOLD)
                                    .text_size(px(15.))
                                    .child(title),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(fg_muted())
                                    .child(subtitle),
                            ),
                    )
                    .child(div().flex_none().h(px(30.)).w(px(1.)).bg(border_soft()))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(
                                div()
                                    .id("ops-apps")
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_x_scroll()
                                    .lock_scroll_axis()
                                    .track_scroll(scroll)
                                    .gap(px(APP_GAP))
                                    .children(apps.iter().map(|&i| self.ops_app(i, tab, cx))),
                            )
                            .child(ScrollableMask::vertical_wheel(scroll)),
                    )
                    .when(overflow, |s| s.child(self.ops_app_menu(apps, tab, cx))),
            )
            .child(
                ws::split(true).child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .child(content)
                        .with_animation(
                            ("ops-enter", tab),
                            crate::ui::ease(
                                crate::ui::motion::REVEAL,
                                crate::ui::motion::enabled(window, cx),
                            ),
                            |s, t| s.opacity(0.65 + t * 0.35),
                        ),
                ),
            )
            .into_any_element()
    }

    fn ops_app_menu(&self, apps: Vec<usize>, current: usize, cx: &mut Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        crate::ui::mini("ops-apps-menu", "layout-grid", "切换服务器工具")
            .dropdown_menu(move |m, _, _| {
                let mut menu = m
                    .accessibility_label("服务器工具")
                    .scrollable(true)
                    .min_w(px(188.))
                    .check_side(gpui_component::Side::Right);
                for &i in &apps {
                    let (label, _, _, icon) = OPS_APPS[i];
                    menu = menu.item(
                        super::menus::command(&owner, icon, label, move |app, cx| {
                            app.select_ops_app(i, cx)
                        })
                        .checked(i == current),
                    );
                }
                menu
            })
            .anchor(Anchor::TopRight)
            .into_any_element()
    }

    fn ops_app(&self, i: usize, current: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let (label, glyph, palette, _) = OPS_APPS[i];
        let selected = current == i;
        let color = tone(palette);
        div()
            .id(("ops-app", i))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .w(px(APP_WIDTH))
            .h(px(66.))
            .gap(px(3.))
            .rounded(px(12.))
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(fg_secondary())
            .when(selected, |s| {
                s.bg(primary_soft())
                    .text_color(fg_color())
                    .font_weight(WEIGHT_SEMIBOLD)
            })
            .when(!selected, |s| s.hover(|s| s.bg(hover_fill())))
            .child(app_icon(glyph, color, 32.))
            .child(label)
            .on_click(cx.listener(move |app, _, _, cx| app.select_ops_app(i, cx)))
    }

    /// 菜单打开后主机可能已切换。重新核对可见范围，不主动建立新连接。
    pub(super) fn select_ops_app(&mut self, i: usize, cx: &mut Context<Self>) {
        let ops = &mut self.features.ops;
        let profile = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| Some(&p.id) == ops.selected_ssh.as_ref());
        if !available_apps(profile).contains(&i) {
            return;
        }
        ops.detail.apps_reveal.set(None);
        if ops.tab == i {
            cx.notify();
            return;
        }
        if i != ENV {
            ops.detail.environment.hide_values();
        }
        // 从搜索框或文件输入框切回来时，键盘事件必须重新交给终端画布。
        if i == SHELL {
            self.features.studio.refocus = true;
        }
        ops.tab = i;
        ops.detail.server_open = true;
        ops.detail.files = i == 0
            && ops
                .selected_ssh
                .as_ref()
                .is_some_and(|id| ops.detail.sessions.contains(id));
        if i == 1 {
            self.docker_refresh(cx);
        }
        self.features.active_input = None;
        cx.notify();
    }

    fn server_commands(m: PopupMenu, owner: &WeakEntity<Self>, id: &str, cx: &App) -> PopupMenu {
        use super::menus::command;
        let (active, local_config) = owner
            .read_with(cx, |app, _| {
                (
                    app.features.ops.detail.sessions.iter().any(|s| s == id),
                    app.state
                        .ssh_profiles
                        .iter()
                        .any(|p| p.id == id && p.is_local_config()),
                )
            })
            .unwrap_or_default();
        let connect_id = id.to_string();
        let edit_id = id.to_string();
        let remove_id = id.to_string();
        let (glyph, title) = if active {
            ("unplug", "断开连接")
        } else {
            ("plug", "连接")
        };
        let m = m.accessibility_label("服务器操作").item(command(
            owner,
            glyph,
            title,
            move |app, cx| {
                if app.features.ops.selected_ssh.as_deref() != Some(&connect_id) {
                    app.ssh_select(&connect_id, cx);
                }
                if app.features.ops.selected_ssh.as_deref() == Some(&connect_id) {
                    if active {
                        app.disconnect_selected(cx)
                    } else {
                        app.connect_selected(cx)
                    }
                }
            },
        ));
        if local_config {
            return m;
        }
        m.item(command(owner, "pencil", "编辑连接", move |app, cx| {
            app.edit_server(&edit_id, cx)
        }))
        .separator()
        .item(command(owner, "trash", "删除连接", move |app, _| {
            app.features.home.connection_info = Some((remove_id.clone(), true));
        }))
    }

    fn server_launcher(&self, cx: &mut Context<Self>) -> AnyElement {
        let ops = &self.features.ops;
        let search = self.features.forms.ssh_search.trim().to_lowercase();
        let profiles = self
            .state
            .ssh_profiles
            .iter()
            .filter(|p| {
                format!("{} {} {} {}", p.name, p.host, p.port, p.username)
                    .to_lowercase()
                    .contains(&search)
            })
            .collect::<Vec<_>>();
        let count = profiles.len();
        let has_profiles = !self.state.ssh_profiles.is_empty();
        let rows = profiles
            .into_iter()
            .map(|p| {
                let id = p.id.clone();
                let menu_id = id.clone();

                let owner = cx.weak_entity();
                let context_owner = owner.clone();

                let active = ops.detail.sessions.contains(&id);
                let sym = TYPES
                    .iter()
                    .find(|t| t.0 == p.kind)
                    .map_or("Terminal", |t| t.2);
                let tint = p
                    .options
                    .get("color")
                    .and_then(|c| c.parse::<usize>().ok())
                    .and_then(|i| servers::COLORS.get(i))
                    .map_or_else(
                        || {
                            // 默认颜色按稳定 ID 分配，过滤或排序后仍可凭颜色辨认主机。
                            let index = id.bytes().fold(0usize, |n, b| (n * 31 + b as usize) % 6);
                            tone(index)
                        },
                        |v| rgb(*v),
                    );
                let addr = if p.is_local_config() {
                    "本机 SSH 配置".into()
                } else {
                    p.address()
                };
                // 菜单和启动按钮是同级元素，编辑或右键时不触发打开主机。
                let context_id = p.id.clone();
                div()
                    .relative()
                    .flex_none()
                    .w(px(158.))
                    .h(px(146.))
                    .child(
                        div()
                            .id(format!("server-{id}"))
                            .size_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(5.))
                            .px(px(7.))
                            .rounded(px(16.))
                            .cursor_pointer()
                            .hover(|s| s.bg(hover_fill()))
                            .active(|s| s.bg(picked_color()))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                // 只有点击图标才自动连接，编辑、删除等操作仍然只选中记录。
                                app.ssh_select(&id, cx);
                                if app.features.ops.detail.needs_connection(&id) {
                                    app.connect_selected(cx);
                                }
                            }))
                            .child(
                                app_icon(sym, tint, 60.)
                                    .relative()
                                    .mb(px(5.))
                                    .shadow_sm()
                                    .child(
                                        div()
                                            .absolute()
                                            .right(px(-3.))
                                            .bottom(px(-3.))
                                            .size(px(15.))
                                            .rounded_full()
                                            .border_2()
                                            .border_color(surface_color())
                                            .bg(if active { success_color() } else { fg_muted() }),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_center()
                                    .truncate()
                                    .text_size(px(14.))
                                    .font_weight(WEIGHT_SEMIBOLD)
                                    .child(p.name.clone()),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_center()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(fg_muted())
                                    .child(addr),
                            ),
                    )
                    .child(
                        div().absolute().top(px(6.)).right(px(5.)).child(
                            super::studio::mini(format!("more-{}", p.id), "ellipsis", "服务器操作")
                                .size(px(24.))
                                .dropdown_menu(move |m, _, cx| {
                                    Self::server_commands(m, &owner, &menu_id, cx)
                                }),
                        ),
                    )
                    .context_menu(move |m, _, cx| {
                        Self::server_commands(m, &context_owner, &context_id, cx)
                    })
            })
            .collect::<Vec<_>>();
        let owner = cx.weak_entity();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .px(px(24.))
            .py(px(18.))
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .child("服务器"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(fg_muted())
                            .child(format!("{count} 台 · {} 已连接", ops.detail.sessions.len())),
                    )
                    .child(div().flex_1())
                    .child(div().w(px(238.)).min_w_0().child(self.input_box(
                        InputId::SshSearch,
                        "搜索名称、地址或用户",
                        cx,
                    )))
                    .child(
                        crate::ui::mini("ssh-add", "plus", "新建远程连接").dropdown_menu(
                            move |mut m, _, _| {
                                m = m.min_w(px(202.)).accessibility_label("新建远程连接");
                                for &(kind, label, _) in TYPES {
                                    let glyph = match kind {
                                        "ssh-tunnel" => "network",
                                        "rdp" => "monitor",
                                        "serial" => "cable",
                                        "telnet" => "terminal",
                                        _ => "square-terminal",
                                    };
                                    m = m.item(super::menus::command(
                                        &owner,
                                        glyph,
                                        label,
                                        move |app, cx| app.new_server_wizard(kind, cx),
                                    ));
                                }
                                m
                            },
                        ),
                    ),
            )
            .child(
                div()
                    .id("server-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(div().flex().flex_wrap().gap(px(8.)).children(rows))
                    .when(count == 0, |s| {
                        s.child(
                            div()
                                .id("empty-server")
                                .mt(px(24.))
                                .w_full()
                                .h(px(54.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.))
                                .text_color(fg_muted())
                                .bg(inset_color())
                                .rounded(px(8.))
                                .border_1()
                                .border_dashed()
                                .border_color(border())
                                .when(!has_profiles, |s| {
                                    s.cursor_pointer()
                                        .hover(|s| {
                                            s.text_color(accent_ink())
                                                .border_color(primary_ring())
                                                .bg(primary_soft())
                                        })
                                        .on_click(cx.listener(|app, _, _, cx| {
                                            app.new_server_wizard("ssh", cx)
                                        }))
                                })
                                .child(if has_profiles {
                                    "没有匹配的连接"
                                } else {
                                    "新建 SSH 连接"
                                }),
                        )
                    }),
            )
            .into_any_element()
    }

    fn remote_workspace(&self, tab: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let ops = &self.features.ops;
        let selected = ops
            .selected_ssh
            .as_ref()
            .and_then(|id| self.state.ssh_profiles.iter().find(|p| p.id == *id));
        let connected = selected.is_some_and(|p| ops.detail.sessions.contains(&p.id));
        let tunnel = selected.is_some_and(|p| p.kind == "ssh-tunnel");
        let sftp_enabled = selected.is_some_and(|p| {
            p.kind != "ssh-tunnel" && !p.options.get("sftp").is_some_and(|v| v == "0")
        });
        // 建连期间只展示进度，避免误以为需要再确认一次。
        let pending =
            ops.ssh_running || selected.is_some_and(|p| ops.detail.forwards.contains_key(&p.id));
        let content = match (tab, connected) {
            (_, false) if pending => {
                empty(tab, OPS_APPS[tab].0, "正在连接服务器…").into_any_element()
            }
            (_, false) => empty(
                tab,
                OPS_APPS[tab].0,
                match tab {
                    1 => "连接服务器后查看容器、镜像和资源用量",
                    2 => "连接服务器后管理站点配置和项目发布",
                    3 => "连接服务器后查看证书有效期、申请和续期",
                    PROJECTS => "连接 SSH 主机后查看 TCP 项目",
                    _ => "连接服务器后浏览远程文件",
                },
            )
            .when_some(selected, |s, p| {
                s.child(self.icon_action(
                    "ssh-connect",
                    "plug",
                    if ops.ssh_status.is_empty() {
                        format!("连接 {}", p.name)
                    } else {
                        format!("重新连接 {}", p.name)
                    },
                    true,
                    cx,
                    Self::connect_selected,
                ))
            })
            .when(!ops.ssh_status.is_empty() && selected.is_some(), |s| {
                s.child(
                    div()
                        .text_size(px(12.))
                        .text_color(fg_muted())
                        .child(ops.ssh_status.clone()),
                )
            })
            .into_any_element(),
            (SHELL, true) => return self.terminal_view(window, cx),
            (ENV, true) => return self.environment_view(window, cx),
            (PROJECTS, true) => return self.projects_view(window, cx),
            (1, true) => self.render_ops_docker(window, cx),
            (2, true) => self.render_ops_sites(cx),
            (3, true) => self.render_ops_ssl(cx),
            (0, true) if tunnel => empty(0, "SSH 隧道", "端口转发进程运行中").into_any_element(),
            (0, true) if !sftp_enabled => {
                empty(0, "远程文件", "该连接已关闭 SFTP 文件浏览").into_any_element()
            }
            (0, true) => self.render_ops_sftp(window, cx),
            _ => empty(0, "远程文件", "请先连接服务器").into_any_element(),
        };
        ws::document()
            .when(!ops.detail.sessions.is_empty(), |s| {
                s.child(
                    ws::sessions()
                        .child({
                            let sessions = self
                                .state
                                .ssh_profiles
                                .iter()
                                .filter(|p| ops.detail.sessions.contains(&p.id))
                                .collect::<Vec<_>>();
                            let selected = sessions
                                .iter()
                                .position(|p| ops.selected_ssh.as_ref() == Some(&p.id))
                                .unwrap_or(usize::MAX);
                            let ids = sessions.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
                            ws::session_slot().child(super::session_tabs(
                                "ssh-sessions",
                                selected,
                                sessions.iter().map(|p| p.name.clone()),
                                cx,
                                move |a, i, _, cx| {
                                    if let Some(id) = ids.get(i) {
                                        a.ssh_select(id, cx);
                                    }
                                },
                            ))
                        })
                        .when(connected, |s| {
                            s.child(
                                super::studio::mini("ssh-close", "unplug", "断开当前连接")
                                    .size(px(28.))
                                    .on_click(cx.listener(|a, _, _, cx| a.disconnect_selected(cx))),
                            )
                        }),
                )
            })
            .child(content)
            .into_any_element()
    }

    fn ops_field(
        &self,
        label: &'static str,
        id: InputId,
        placeholder: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // 字段标题与输入框的间距跟随预览中的统一表单规范。
        crate::ui::form::stacked(label, self.input_box(id, placeholder, cx))
            .w_full()
            .into_any_element()
    }

    fn probe_ssh(&mut self, connecting: Option<String>, cx: &mut Context<Self>) {
        if self.features.ops.ssh_running {
            return;
        }

        let profile = if !self.features.ops.detail.wizard_kind.is_empty() {
            self.server_profile(true)
        } else {
            self.state
                .ssh_profiles
                .iter()
                .find(|p| Some(&p.id) == self.features.ops.selected_ssh.as_ref())
                .cloned()
                .ok_or("请先选择一条 SSH 连接")
        };
        let profile = match profile {
            Ok(v) => v,
            Err(e) => {
                self.set_toast(e, cx);
                return;
            }
        };
        let timeout = profile
            .options
            .get("timeout")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(15)
            .clamp(1, 120);
        let selected = self.features.ops.selected_ssh.clone();
        let generation = self.features.ops.detail.probe_generation;
        self.features.ops.ssh_running = true;
        self.features.ops.ssh_status = "正在测试 SSH 连接…".into();
        self.features.active_input = None;
        cx.notify();

        let task = cx.background_spawn(async move {
            crate::remote::exec(&profile, "echo GXBOARD_OK", timeout + 3)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                // 过期请求不能清除另一台主机的连接中状态，即使用户已经切回原主机。
                if this.features.ops.detail.probe_generation != generation {
                    return;
                }
                this.features.ops.ssh_running = false;
                if this.features.ops.selected_ssh != selected {
                    cx.notify();
                    return;
                }
                let ok = result.code == Some(0) && result.stdout.contains("GXBOARD_OK");
                let error = result.error.as_deref().unwrap_or(&result.stderr);
                this.features.ops.ssh_status = if ok {
                    format!("连接成功 · {} ms", result.elapsed_ms)
                } else {
                    format!(
                        "连接失败 · {}",
                        error.lines().last().unwrap_or("请检查主机和认证设置")
                    )
                };
                if let Some(id) = connecting {
                    if ok {
                        if !this.features.ops.detail.sessions.contains(&id) {
                            this.features.ops.detail.sessions.push(id);
                            this.features.ops.detail.files = true;
                            this.preload_files(cx);
                        }
                        if this.features.ops.tab == 1 {
                            this.docker_refresh(cx);
                        }
                    } else {
                        this.set_toast(this.features.ops.ssh_status.clone(), cx)
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn monitor_tick(&mut self, cx: &mut Context<Self>) {
        if self.features.ops.monitor_running.is_some() {
            return;
        }
        let now = std::time::Instant::now();
        let next = self.state.monitors.iter().find(|m| {
            m.enabled
                && self
                    .services
                    .next_checks
                    .get(&m.id)
                    .is_none_or(|t| *t <= now)
        });
        if let Some(m) = next {
            self.monitor_check(m.id.clone(), cx)
        }
    }

    pub(super) fn monitor_check(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(monitor) = self.state.monitors.iter().find(|m| m.id == id).cloned() else {
            return;
        };
        if self.features.ops.monitor_running.is_some() {
            return;
        }
        self.services.next_checks.insert(
            id.clone(),
            std::time::Instant::now()
                + std::time::Duration::from_secs(monitor.interval_sec.max(10) as u64),
        );
        self.features.ops.monitor_running = Some(id.clone());
        cx.notify();
        let url = monitor.url.clone();
        let timeout = if monitor.timeout_sec == 0 {
            10
        } else {
            monitor.timeout_sec
        };
        let task = cx.background_spawn(async move {
            crate::net::http_request("GET", &url, "", "", timeout.into())
        });
        cx.spawn(async move |this, cx| {
            let response = task.await;
            let _ = this.update(cx, |this, cx| {
                let mut notice = None;
                let mut deliver = false;
                if let Some(monitor) =
                    this.state.monitors.iter_mut().find(|m| {
                        m.id == id && m.url == monitor.url && m.keyword == monitor.keyword
                    })
                {
                    (notice, deliver) = record_sample(monitor, &response);
                    this.services.next_checks.insert(
                        id.clone(),
                        std::time::Instant::now()
                            + std::time::Duration::from_secs(monitor.interval_sec.max(10) as u64),
                    );
                }
                if let Some(message) = notice {
                    this.set_toast(message, cx)
                }
                if deliver && let Some(m) = this.state.monitors.iter().find(|m| m.id == id) {
                    this.deliver_alert(m, cx)
                }
                this.features.ops.monitor_running = None;
                this.persist();
                cx.notify();
            });
        })
        .detach();
    }
}

fn record_sample(
    monitor: &mut Monitor,
    response: &crate::net::HttpResponse,
) -> (Option<String>, bool) {
    let mut notice = None;
    let (mut ok, mut message) = if let Some(error) = &response.error {
        (false, error.clone())
    } else if let Some(status) = response.status {
        ((200..400).contains(&status), format!("HTTP {status}"))
    } else {
        (false, "没有 HTTP 状态".to_string())
    };
    if ok && !monitor.keyword.is_empty() && !response.body.contains(&monitor.keyword) {
        ok = false;
        message = "响应中未找到关键字".to_string();
    }
    if monitor.last_ok == Some(!ok) || (!ok && monitor.last_ok.is_none()) {
        notice = Some(format!(
            "{} · {}",
            monitor.name,
            if ok {
                "监控已恢复"
            } else {
                "监控异常"
            }
        ));
    }
    monitor.last_ok = Some(ok);
    monitor.last_status = response.status;
    monitor.last_latency_ms = Some(response.elapsed_ms as u64);
    monitor.last_message = message;
    monitor.last_checked = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let limit = monitor.retries.max(1);
    let deliver = monitor.enabled
        && monitor.notify
        && ((ok && monitor.fail_streak >= limit)
            || (!ok && monitor.fail_streak.saturating_add(1) == limit));
    monitor.fail_streak = if ok {
        0
    } else {
        monitor.fail_streak.saturating_add(1)
    };
    monitor.samples.push(crate::store::MonitorSample {
        time: monitor.last_checked.clone(),
        ok,
        status: response.status,
        latency_ms: response.elapsed_ms as u64,
        message: monitor.last_message.clone(),
    });
    if monitor.samples.len() > 288 {
        monitor.samples.drain(..monitor.samples.len() - 288);
    }
    (notice, deliver)
}
fn send_alert(monitor: &Monitor, url: &str, feishu: bool) -> crate::net::HttpResponse {
    let state = if monitor.last_ok == Some(true) {
        "正常"
    } else {
        "异常"
    };
    let body=if feishu{
            serde_json::json!({"msg_type":"text","content":{"text":format!("{} · {state}\n{}\n{}\n{}",monitor.name,monitor.url,monitor.last_message,monitor.last_checked)}})
        }else{
            serde_json::json!({"monitor":monitor.name,"url":monitor.url,"status":state,"message":monitor.last_message,"time":monitor.last_checked})
        }.to_string();

    crate::net::request_bytes(
        "POST",
        url,
        "Content-Type: application/json",
        body.as_bytes(),
        15,
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::{Monitor, docker_command, record_sample, send_alert};

    #[test]
    fn host_app_menu_keeps_display_order_and_ssh_scope() {
        use super::{ENV, PROJECTS, SHELL, SshProfile, available_apps};

        assert_eq!(available_apps(None), [4, 5]);
        for kind in ["ssh", "", SshProfile::LOCAL_CONFIG] {
            let host = SshProfile {
                kind: kind.into(),
                ..Default::default()
            };
            assert_eq!(
                available_apps(Some(&host)),
                [0, SHELL, PROJECTS, ENV, 1, 2, 3, 4, 5]
            );
        }
        for kind in ["ssh-tunnel", "rdp", "serial", "telnet"] {
            let host = SshProfile {
                kind: kind.into(),
                ..Default::default()
            };
            assert_eq!(available_apps(Some(&host)), [0, 1, 2, 3, 4, 5]);
        }
    }

    #[test]
    fn opening_host_reuses_only_its_own_session() {
        // 已连接的主机只恢复视图，其他主机首次打开和断开后都需要发起连接。
        let mut detail = super::OpsDetail::default();
        detail.sessions.push("dev".into());
        assert!(!detail.needs_connection("dev"));
        assert!(detail.needs_connection("test"));
        detail.sessions.clear();
        assert!(detail.needs_connection("dev"));
    }

    #[test]
    fn launcher_preserves_selection_and_handles_removed_hosts() {
        // 覆盖返回、重新进入、命令面板直达和删除当前主机后的回退。
        let host = super::SshProfile {
            name: "dev".into(),
            host: "example.test".into(),
            port: "22".into(),
            ..Default::default()
        };
        assert!(super::app_heading(0, Some(&host), false).is_none());
        let heading = Some(("dev".into(), "example.test:22".into()));
        assert_eq!(super::app_heading(0, Some(&host), true), heading);
        assert_eq!(super::app_heading(1, Some(&host), false), heading);
        for tab in 0..4 {
            assert!(super::app_heading(tab, None, true).is_none());
        }
        for tab in 4..=5 {
            assert!(super::app_heading(tab, None, false).is_some());
        }
    }

    #[test]
    fn failure_threshold_and_recovery_reach_webhook() {
        let srv = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", srv.server_addr());
        let server = std::thread::spawn(move || {
            for path in ["/health", "/health", "/alerts", "/health", "/alerts"]
                .into_iter()
                .enumerate()
            {
                let mut req = srv
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap()
                    .unwrap();
                assert_eq!(req.url(), path.1);
                if req.url() == "/alerts" {
                    let data: serde_json::Value = serde_json::from_reader(req.as_reader()).unwrap();
                    if path.0 == 2 {
                        assert_eq!(data["status"], "异常");
                    } else {
                        assert!(data["content"]["text"].as_str().unwrap().contains("正常"))
                    }
                }
                req.respond(tiny_http::Response::from_string(if path.0 < 2 {
                    "busy"
                } else {
                    "ready"
                }))
                .unwrap();
            }
        });
        let mut monitor = Monitor {
            name: "service".into(),
            url: format!("{base}/health"),
            enabled: true,
            notify: true,
            keyword: "ready".into(),
            retries: 2,
            ..Default::default()
        };
        for i in 0..3 {
            let response = crate::net::http_request("GET", &monitor.url, "", "", 4);
            let (_, deliver) = record_sample(&mut monitor, &response);
            assert_eq!(deliver, i >= 1);
            if deliver {
                let res = send_alert(&monitor, &format!("{base}/alerts"), i == 2);
                assert_eq!(res.status, Some(200));
            }
        }
        assert_eq!(monitor.samples.len(), 3);
        assert_eq!(monitor.last_ok, Some(true));
        assert_eq!(monitor.fail_streak, 0);
        server.join().unwrap();
    }
    #[test]
    fn container_commands_bind_one_operand() {
        assert_eq!(
            docker_command("logs --tail 100", "api-01").unwrap(),
            "docker logs --tail 100 api-01"
        );
        for name in ["--help", "a b", "a;echo", "x\n", ""] {
            assert!(docker_command("restart", name).is_err())
        }
    }
}
