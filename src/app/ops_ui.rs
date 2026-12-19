//! Server sessions, Docker commands and HTTP monitoring.

use gpui::prelude::*;
use gpui::*;
use gpui_component::menu::{ContextMenuExt, DropdownMenu, PopupMenu};

use crate::brand_assets::ui_icon;
use crate::store::{Monitor, SshProfile};
use crate::theme::*;

use super::GxboardApp;
use super::state::InputId;

pub(super) mod docker;
mod glyphs;
mod monitor;
mod servers;
use glyphs::symbol;

const OPS_TABS: &[(&str, &str)] = &[
    ("服务器", "Server"),
    ("Docker", "Cube"),
    ("网站部署", "Globe"),
    ("SSL 证书", "ShieldCheckmark"),
    ("网页监控", "Pulse"),
    ("内网穿透", "GitNetwork"),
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
        "logs --tail 100" | "inspect" | "start" | "stop" | "restart" | docker::NETWORK_SETTINGS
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
    docker: docker::Docker,
    pub wizard_kind: String,
    wizard_tab: usize,
    wizard_previous: Option<String>,
    from_selector: bool,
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
    pub(super) width: f32,
    drag: Option<(Pixels, f32)>,
    monitor_form: bool,
    monitor_edit: Option<String>,
    pub(super) tunnel_form: bool,
    alert_form: bool,
    alert_feishu: bool,
    monitor_notify: bool,
    monitor_enabled: bool,
    expanded: Option<String>,
    tunnel_edit: Option<usize>,
    active_tunnel: Option<String>,
}

fn empty(kind: usize, title: &'static str, description: &'static str) -> Div {
    div()
        .flex()
        .flex_1()
        .min_w(px(0.))
        .flex_col()
        .justify_center()
        .items_center()
        .gap(px(8.))
        .text_color(fg_color())
        .child(
            super::studio::illustration(if kind <= 1 { 1 } else { 0 })
                .w(px(180.))
                .h(px(112.)),
        )
        .child(
            div()
                .text_size(px(20.))
                .font_weight(WEIGHT_SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(fg_secondary())
                .mb(px(8.))
                .child(description),
        )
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

impl GxboardApp {
    pub(super) fn render_ops_workspace(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = self.features.ops.tab.min(5);
        let detail = &self.features.ops.detail;
        let width = detail.width.max(220.);
        let items = OPS_TABS.iter().enumerate().map(|(i, &(label, glyph))| {
            gpui_component::tab::Tab::new()
                .prefix(symbol(
                    glyph,
                    16.,
                    if tab == i {
                        on_accent()
                    } else {
                        fg_secondary()
                    },
                ))
                .label(label)
        });
        use gpui_component::Sizable;
        let tabs = super::tabs("ops-sections", tab, items, cx, |app, i, cx| {
            let ops = &mut app.features.ops;
            if ops.tab == i {
                return;
            }
            ops.tab = i;
            if i == 1 {
                ops.detail.files = false;
                app.docker_refresh(cx);
            }
            app.features.active_input = None;
        })
        .pill()
        .with_size(gpui_component::Size::Medium);
        let content = match tab {
            4 => self.monitor_workspace(cx),
            5 => self.tunnel_workspace(cx),
            _ => self.remote_workspace(tab, window, cx),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .bg(surface_color())
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .overflow_hidden()
                    .on_mouse_move(cx.listener(move |app, e: &MouseMoveEvent, _, cx| {
                        if let Some((start, old)) = app.features.ops.detail.drag {
                            if e.pressed_button == Some(MouseButton::Left) {
                                app.features.ops.detail.width =
                                    (old + f32::from(e.position.x - start)).clamp(220., 520.);
                            } else {
                                app.features.ops.detail.drag = None
                            }
                            cx.notify()
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|app, _, _, _| app.features.ops.detail.drag = None),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(3.))
                            .h(px(45.))
                            .flex_none()
                            .w_full()
                            .px(px(12.))
                            .border_b_1()
                            .border_color(border())
                            .child(tabs),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h(px(0.))
                            .min_w(px(0.))
                            .overflow_hidden()
                            .when(tab < 4, |s| s.child(self.server_sidebar(width, cx)))
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .min_h(px(0.))
                                    .child(content)
                                    .with_animation(
                                        ("ops-enter", tab),
                                        super::studio::ease(
                                            150,
                                            !self.state.settings.reduced_motion
                                                && !cx.reduce_motion(),
                                        ),
                                        |s, t| s.opacity(0.65 + t * 0.35),
                                    ),
                            ),
                    )
                    .when(tab < 4, |s| {
                        s.child(
                            div()
                                .absolute()
                                .top(px(45.))
                                .bottom_0()
                                .left(px(width - 4.))
                                .w(px(8.))
                                .cursor_col_resize()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                                        app.features.ops.detail.drag = Some((e.position.x, width));
                                        cx.stop_propagation()
                                    }),
                                ),
                        )
                    }),
            )
            .into_any_element()
    }

    fn server_commands(m: PopupMenu, owner: &WeakEntity<Self>, id: &str, cx: &App) -> PopupMenu {
        use super::menus::command;
        let active = owner
            .read_with(cx, |app, _| {
                app.features.ops.detail.sessions.iter().any(|s| s == id)
            })
            .unwrap_or(false);
        let connect_id = id.to_string();
        let edit_id = id.to_string();
        let remove_id = id.to_string();
        let (glyph, title) = if active {
            ("unplug", "断开连接")
        } else {
            ("plug", "连接")
        };
        m.accessibility_label("服务器操作")
            .item(command(owner, glyph, title, move |app, cx| {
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
            }))
            .item(command(owner, "pencil", "编辑连接", move |app, cx| {
                app.edit_server(&edit_id, cx)
            }))
            .separator()
            .item(command(owner, "trash", "删除连接", move |app, _| {
                app.features.home.connection_info = Some((remove_id.clone(), true));
            }))
    }

    fn server_sidebar(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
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
                let context_id = id.clone();
                let owner = cx.weak_entity();
                let context_owner = owner.clone();
                let selected = ops.selected_ssh.as_deref() == Some(&id);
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
                    .map_or(fg_muted(), |v| rgb(*v));
                let addr = if p.kind == "serial" {
                    p.host.clone()
                } else {
                    format!("{}:{}", p.host, p.port)
                };
                div().flex_none().flex().flex_col().gap(px(4.)).child(
                    div()
                        .id(format!("server-{id}"))
                        .flex()
                        .items_center()
                        .h(px(54.))
                        .px(px(10.))
                        .gap(px(10.))
                        .border_1()
                        .border_color(if selected {
                            primary_ring()
                        } else {
                            transparent()
                        })
                        .rounded(px(8.))
                        .when(selected, |s| s.bg(primary_soft()))
                        .hover(|s| s.bg(inset_color()))
                        .cursor_pointer()
                        .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                            app.ssh_select(&id, cx);
                            if e.click_count() >= 2 {
                                app.connect_selected(cx)
                            }
                        }))
                        .child(
                            div()
                                .size(px(30.))
                                .flex_none()
                                .bg(inset_color())
                                .rounded(px(6.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .relative()
                                .child(symbol(sym, 17., tint))
                                .child(
                                    div()
                                        .absolute()
                                        .right_0()
                                        .bottom_0()
                                        .size(px(7.))
                                        .rounded_full()
                                        .bg(if active {
                                            success_color()
                                        } else {
                                            rgb(0xd1d5db)
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .flex_1()
                                .min_w(px(0.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(fg_color())
                                        .font_weight(WEIGHT_SEMIBOLD)
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(p.name.clone()),
                                )
                                .child(
                                    div()
                                        .font_family(MONO)
                                        .text_size(px(11.))
                                        .text_color(fg_secondary())
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(addr),
                                ),
                        )
                        .when(selected, |s| {
                            s.child(
                                super::studio::mini(
                                    format!("more-{}", p.id),
                                    "ellipsis",
                                    "服务器操作",
                                )
                                .size(px(26.))
                                .rounded(px(8.))
                                .dropdown_menu(move |m, _, cx| {
                                    Self::server_commands(m, &owner, &menu_id, cx)
                                }),
                            )
                        })
                        .context_menu(move |m, _, cx| {
                            let _ = context_owner.update(cx, |app, cx| {
                                if app.features.ops.selected_ssh.as_deref() != Some(&context_id) {
                                    app.ssh_select(&context_id, cx);
                                }
                            });
                            Self::server_commands(m, &context_owner, &context_id, cx)
                        }),
                )
            })
            .collect::<Vec<_>>();
        let owner = cx.weak_entity();
        div()
            .w(px(width))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(border())
            .bg(surface_color())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .pt(px(10.))
                    .pb(px(8.))
                    .px(px(10.))
                    .gap(px(6.))
                    .border_b_1()
                    .border_color(border_soft())
                    .child(div().flex_1().min_w(px(0.)).child(self.input_box(
                        InputId::SshSearch,
                        "搜索连接",
                        cx,
                    )))
                    .child(
                        crate::app::command_button("ssh-add", false)
                            .accessibility_label("新建远程连接")
                            .child(symbol("Add", 17., accent_color()))
                            .child("新建")
                            .child(super::kit_icon("chevron-down", 14., fg_secondary()))
                            .dropdown_menu(move |mut m, _, _| {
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
                                        move |app, cx| app.show_server_form(kind, None, false, cx),
                                    ));
                                }
                                m
                            }),
                    ),
            )
            .when(has_profiles, |s| {
                s.child(
                    div()
                        .flex()
                        .justify_between()
                        .text_size(px(11.))
                        .text_color(fg_secondary())
                        .pt(px(12.))
                        .pb(px(2.))
                        .px(px(14.))
                        .child(format!("连接列表 · {count}"))
                        .child(format!("{} 已连接", ops.detail.sessions.len())),
                )
            })
            .child(
                div()
                    .id("server-list")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .p(px(8.))
                    .gap(px(4.))
                    .children(rows)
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
                                            s.text_color(accent_color())
                                                .border_color(primary_ring())
                                                .bg(primary_soft())
                                        })
                                        .on_click(cx.listener(|app, _, _, cx| {
                                            app.show_server_form("ssh", None, false, cx)
                                        }))
                                })
                                .child(if has_profiles {
                                    "没有匹配的连接"
                                } else {
                                    "点击新建添加远程连接"
                                }),
                        )
                    }),
            )
            .into_any_element()
    }

    fn server_modes(&self, show_files: bool, cx: &mut Context<Self>) -> Div {
        use gpui_component::button::ButtonVariants;
        let modes = [(false, "terminal", "终端"), (true, "folder-open", "文件")];
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(3.))
            .children(modes.into_iter().map(|(files, icon, title)| {
                let active = files == show_files;
                let color = if active { fg_color() } else { fg_secondary() };
                super::command_button(("server-mode", usize::from(files)), false)
                    .ghost()
                    .aria_selected(active)
                    .accessibility_label(title)
                    .rounded(px(5.))
                    .gap(px(6.))
                    .text_color(color)
                    .when(active, |b| b.bg(picked_color()).font_weight(WEIGHT_MEDIUM))
                    .child(super::kit_icon(icon, 15., color))
                    .child(title)
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.features.ops.detail.files = files;
                        if files {
                            a.show_files(cx);
                        } else {
                            a.features.studio.refocus = true;
                        }
                        cx.notify();
                    }))
            }))
    }

    fn remote_workspace(&self, tab: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let ops = &self.features.ops;
        let selected = ops
            .selected_ssh
            .as_ref()
            .and_then(|id| self.state.ssh_profiles.iter().find(|p| p.id == *id));
        let connected = selected.is_some_and(|p| ops.detail.sessions.contains(&p.id));
        let tunnel = selected.is_some_and(|p| p.kind == "ssh-tunnel");
        let show_files = ops.detail.files && !tunnel;
        let content = match (tab, connected) {
            (0, false) => empty(
                0,
                "远程终端",
                if selected.is_some() {
                    "双击左侧连接，或连接当前选中的主机"
                } else {
                    "从左侧新建连接，打开终端或浏览远程文件"
                },
            )
            .when(selected.is_none(), |s| {
                s.child(
                    div()
                        .mt(px(12.))
                        .flex()
                        .gap(px(9.))
                        .child(self.action(
                            "ops-new-ssh",
                            "新建 SSH 连接",
                            true,
                            cx,
                            |a, cx| a.new_server_wizard("ssh", cx),
                        ))
                        .child(self.action(
                            "ops-open-terminal",
                            "本地终端",
                            false,
                            cx,
                            Self::show_terminal,
                        )),
                )
            })
            .when_some(selected, |s, p| {
                s.child(self.action(
                    "ssh-connect",
                    if ops.ssh_running {
                        "连接中…".into()
                    } else {
                        format!("连接 {}", p.name)
                    },
                    true,
                    cx,
                    Self::connect_selected,
                ))
                .when(matches!(p.kind.as_str(), "" | "ssh"), |s| {
                    s.child(self.server_database_button(p, cx))
                })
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
            (1, false) => empty(1, "Docker 管理", "连接服务器后查看容器、镜像和资源用量")
                .when_some(selected, |d, p| {
                    d.child(self.action(
                        "docker-connect",
                        if ops.ssh_running {
                            "连接中…".to_string()
                        } else {
                            format!("连接 {}", p.name)
                        },
                        true,
                        cx,
                        Self::connect_selected,
                    ))
                })
                .into_any_element(),
            (2, false) => {
                empty(2, "网站部署", "双击左侧连接，管理站点配置和项目发布").into_any_element()
            }
            (3, false) => {
                empty(3, "SSL 证书", "双击左侧连接，查看证书有效期、申请和续期").into_any_element()
            }
            (1, true) => self.render_ops_docker(window, cx),
            (2, true) => self.render_ops_sites(cx),
            (3, true) => self.render_ops_ssl(cx),
            (_, true) if show_files => self.render_ops_sftp(window, cx),
            _ if tunnel => empty(0, "SSH 隧道", "端口转发进程运行中").into_any_element(),
            _ => self.server_terminal_view(window, cx),
        };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .min_h(px(0.))
            .min_w(px(0.))
            .overflow_hidden()
            .when(!ops.detail.sessions.is_empty(), |s| {
                s.child(
                    div()
                        .flex()
                        .h(px(42.))
                        .flex_none()
                        .px(px(12.))
                        .gap(px(6.))
                        .items_center()
                        .border_b_1()
                        .border_color(border())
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
                            div().flex_1().min_w_0().child(super::session_tabs(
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
                        .when_some(
                            selected.filter(|p| {
                                connected && tab <= 1 && matches!(p.kind.as_str(), "" | "ssh")
                            }),
                            |s, p| {
                                s.child(self.server_database_button(p, cx))
                                    .child(div().flex_none().h(px(16.)).w(px(1.)).bg(border()))
                            },
                        )
                        .when(
                            tab == 0 && connected && !tunnel && ops.detail.sftp_enabled,
                            |s| {
                                s.child(self.server_modes(show_files, cx))
                                    .child(div().flex_none().h(px(16.)).w(px(1.)).bg(border()))
                            },
                        )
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
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .w_full()
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(WEIGHT_MEDIUM)
                    .text_color(fg_color())
                    .child(label),
            )
            .child(self.input_box(id, placeholder, cx))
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
