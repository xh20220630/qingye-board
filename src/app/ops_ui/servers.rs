use super::*;
use gpui_component::dialog::{Dialog, DialogFooter};
use std::{os::windows::process::CommandExt, process::Command};

pub(super) const COLORS: [u32; 8] = [
    0xef4444, 0xf97316, 0xeab308, 0x22c55e, 0x06b6d4, 0x3b82f6, 0x8b5cf6, 0x6b7280,
];

fn label(kind: &str) -> &'static str {
    TYPES.iter().find(|v| v.0 == kind).map_or("SSH", |v| v.1)
}

fn protocol(p: &SshProfile) -> &str {
    if p.kind.is_empty() {
        "ssh"
    } else {
        p.kind.as_str()
    }
}

fn valid_host(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && !value.contains(char::is_whitespace)
        && !value.contains(['\0', '/', '\\'])
}

fn positive_port(s: &str) -> bool {
    s.parse::<u16>().is_ok_and(|v| v > 0)
}

fn kind_port(kind: &str) -> &'static str {
    match kind {
        "serial" => "115200",
        "rdp" => "3389",
        "telnet" => "23",
        _ => "22",
    }
}

impl GxboardApp {
    pub(in crate::app) fn new_server_wizard(&mut self, kind: &str, cx: &mut Context<Self>) {
        self.show_server_form(kind, None, cx);
    }

    pub(in crate::app) fn edit_server(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(profile) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| p.id == id && !p.is_local_config())
            .cloned()
        {
            self.show_server_form(protocol(&profile), Some(&profile), cx);
        }
    }

    fn apply_server(&mut self, kind: &str, profile: Option<&SshProfile>) {
        self.features.issues.clear();
        let f = &mut self.features.forms;
        let ui = &mut self.features.ops.detail;
        let option = |key: &str, default: &str| {
            profile
                .and_then(|p| p.options.get(key))
                .cloned()
                .unwrap_or_else(|| default.to_string())
        };
        f.ssh_name = profile.map(|p| p.name.clone()).unwrap_or_default();
        f.ssh_host = profile.map(|p| p.host.clone()).unwrap_or_else(|| {
            if kind == "serial" {
                "COM1".into()
            } else {
                String::new()
            }
        });
        f.ssh_port = profile
            .map(|p| p.port.clone())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| kind_port(kind).to_string());
        f.ssh_user = profile.map(|p| p.username.clone()).unwrap_or_else(|| {
            if matches!(kind, "telnet" | "serial") {
                String::new()
            } else {
                "root".into()
            }
        });
        f.ssh_identity = profile.map(|p| p.identity_file.clone()).unwrap_or_default();
        f.ssh_password = profile.map(|p| p.password.clone()).unwrap_or_default();
        f.ssh_remark = profile.map(|p| p.note.clone()).unwrap_or_default();
        f.ssh_tunnel_port = option("local_port", "13306");
        f.ssh_target = option("target", "127.0.0.1");
        f.ssh_target_port = option("target_port", "3306");
        f.ssh_timeout = option("timeout", "15");
        f.ssh_keepalive = option("heartbeat", "0");
        f.ssh_proxy = option("jump", "");
        f.ssh_env = option("env", "");
        f.ssh_path = option("sftp_path", "");
        ui.color = option("color", "")
            .parse::<usize>()
            .ok()
            .filter(|&n| n < COLORS.len());
        ui.auth = option("auth", if f.ssh_identity.is_empty() { "0" } else { "1" })
            .parse::<usize>()
            .unwrap_or(0)
            .min(3);
        ui.sftp_enabled = option("sftp", "1") == "1";
        ui.forwarding = kind == "ssh-tunnel" || option("forward", "0") == "1";
        ui.x11 = option("x11", "0") == "1";
    }

    fn show_server_form(
        &mut self,
        kind: &str,
        profile: Option<&SshProfile>,
        cx: &mut Context<Self>,
    ) {
        let ui = &mut self.features.ops.detail;
        ui.wizard_kind = kind.to_owned();
        ui.wizard_tab = 0;
        ui.editing = profile.map(|p| p.id.clone());
        ui.wizard_previous = self.features.ops.selected_ssh.clone();
        self.apply_server(kind, profile);
        self.features.active_input = Some(InputId::SshName);
        self.features.ops.ssh_status.clear();
        cx.notify()
    }

    pub(in crate::app) fn close_server_wizard(&mut self, cx: &mut Context<Self>) {
        let ui = &mut self.features.ops.detail;
        ui.wizard_kind.clear();
        ui.editing = None;
        self.features.active_input = None;
        self.features.forms.ssh_password.clear();
        if let Some(previous) = ui.wizard_previous.take()
            && let Some(profile) = self
                .state
                .ssh_profiles
                .iter()
                .find(|p| p.id == previous)
                .cloned()
        {
            self.apply_server(protocol(&profile), Some(&profile));
        }
        cx.notify()
    }

    pub(in crate::app) fn render_server_wizard(
        &self,
        dialog: Dialog,
        kind: &str,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let ui = &self.features.ops.detail;
        let ssh = matches!(kind, "ssh" | "ssh-tunnel");
        let title = if ssh {
            if ui.editing.is_some() {
                "SSH 配置编辑".into()
            } else {
                "新建 SSH".into()
            }
        } else {
            format!(
                "{} {}",
                if ui.editing.is_some() {
                    "编辑"
                } else {
                    "新建"
                },
                label(kind)
            )
        };
        let inner = if ssh {
            self.ssh_form(cx)
        } else {
            let serial = kind == "serial";
            div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(self.ops_field("名称 *", InputId::SshName, "连接名称", cx))
                .child(self.ops_field(
                    if serial { "串口 *" } else { "主机 *" },
                    InputId::SshHost,
                    if serial { "COM1" } else { "192.168.1.1" },
                    cx,
                ))
                .child(self.ops_field(
                    if serial { "波特率" } else { "端口" },
                    InputId::SshPort,
                    kind_port(kind),
                    cx,
                ))
                .when(!serial, |s| {
                    s.child(self.ops_field("用户名", InputId::SshUser, "可选", cx))
                        .child(self.ops_field("密码", InputId::SshPassword, "可选", cx))
                })
                .into_any_element()
        };
        dialog
            .title_with_icon(title, crate::ui::kit_icon("server", 21., fg_color()))
            .when(ssh, |d| {
                d.w(px(680.))
                    .description("填写主机和登录信息，保存前可先测试连接。")
            })
            .child(inner)
            .footer(
                DialogFooter::new()
                    .child(
                        self.dialog_action(
                            "server-test",
                            if self.features.ops.ssh_running {
                                "测试中…"
                            } else {
                                "测试连接"
                            },
                            false,
                            cx,
                            Self::test_server,
                        )
                        .icon(crate::app::menus::icon("plug")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_size(px(12.))
                            .text_color(fg_secondary())
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(self.features.ops.ssh_status.clone()),
                    )
                    .child(
                        self.dialog_action(
                            "server-cancel",
                            "取消",
                            false,
                            cx,
                            Self::close_server_wizard,
                        )
                        .icon(crate::app::menus::icon("x")),
                    )
                    .child(
                        self.dialog_action("server-save", "保存", true, cx, Self::save_server)
                            .icon(crate::app::menus::icon("save")),
                    ),
            )
    }

    fn ssh_form(&self, cx: &mut Context<Self>) -> AnyElement {
        let ui = &self.features.ops.detail;
        let tabs = crate::app::tabs(
            "ssh-settings",
            ui.wizard_tab,
            ["标准", "隧道", "代理", "环境变量", "高级"],
            cx,
            |a, i, _| a.features.ops.detail.wizard_tab = i,
        );
        // 校验信息增加单列高度，同行其他控件保持顶部对齐，避免报错时输入位置跳动。
        let grid = || div().flex().gap(px(16.)).items_start().w_full();
        let field = |id, label, placeholder, cx: &mut Context<Self>| {
            div()
                .flex_1()
                .min_w(px(0.))
                .child(self.ops_field(label, id, placeholder, cx))
        };
        let hidden_hint =
            |text: &'static str| div().text_size(px(12.)).text_color(fg_muted()).child(text);
        let short = self.features.panes.short;
        let body = div()
            .flex()
            .flex_col()
            .gap(px(if short { 8. } else { 12. }));
        let body = match ui.wizard_tab {
            0 => {
                let colors = (0..=COLORS.len())
                    .map(|i| {
                        let selected = ui.color == Some(i);
                        let clr = COLORS.get(i).map_or(border(), |v| rgb(*v));
                        div()
                            .id(format!("server-color-{i}"))
                            .size(px(20.))
                            .rounded_full()
                            .cursor_pointer()
                            .flex()
                            .justify_center()
                            .items_center()
                            .when(selected, |s| s.border_2().border_color(clr))
                            .child(
                                div()
                                    .size(px(14.))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(i < COLORS.len(), |s| s.bg(clr))
                                    .when(i == COLORS.len(), |s| {
                                        s.border_1()
                                            .border_color(border())
                                            .text_size(px(10.))
                                            .child("×")
                                    }),
                            )
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.features.ops.detail.color =
                                    (i < COLORS.len() && !selected).then_some(i);
                                cx.notify()
                            }))
                    })
                    .collect::<Vec<_>>();
                // 认证选项等分表单宽度，切换时仍按原规则清除敏感输入。
                let auth = crate::app::section_tabs(
                    "ssh-auth",
                    ui.auth,
                    ["密码", "私钥", "SSH Agent", "不验证"],
                    cx,
                    |a, i, _| {
                        if a.features.ops.detail.auth != i {
                            a.features.forms.ssh_password.clear();
                        }
                        a.features.ops.detail.auth = i;
                    },
                );
                body.child(
                    grid()
                        .child(field(
                            InputId::SshName,
                            "名称 *",
                            "便于识别，如测试服务器",
                            cx,
                        ))
                        .child(field(
                            InputId::SshHost,
                            "主机 *",
                            "IP 或域名，不含协议和端口",
                            cx,
                        )),
                )
                .child(
                    grid()
                        .child(field(InputId::SshUser, "用户名", "root", cx))
                        .child(field(InputId::SshPort, "端口", "22", cx)),
                )
                .child(auth)
                .child(match ui.auth {
                    1 => grid()
                        .items_end()
                        .child(field(
                            InputId::SshIdentity,
                            "私钥",
                            "选择或填写私钥路径",
                            cx,
                        ))
                        .child(self.dialog_action(
                            "identity-browse",
                            "浏览",
                            false,
                            cx,
                            |app, cx| {
                                app.open_file(cx, |app, path, _| {
                                    app.features.forms.ssh_identity = path.display().to_string()
                                })
                            },
                        ))
                        .child(field(InputId::SshPassword, "私钥口令", "可选", cx))
                        .into_any_element(),
                    2 => {
                        hidden_hint("将使用本机 SSH Agent / Pageant 中的密钥。").into_any_element()
                    }
                    3 => hidden_hint("不验证仅适合已信任的内网主机，服务器仍可能拒绝登录。")
                        .into_any_element(),
                    _ => self.ops_field("密码", InputId::SshPassword, "请输入", cx),
                })
                .when(
                    ui.auth < 2 && !self.features.forms.ssh_password.is_empty(),
                    |s| {
                        s.child(hidden_hint(
                            "使用已保存的密码或私钥口令前，请先在系统 SSH 中核对主机指纹。",
                        ))
                    },
                )
                .child(
                    grid()
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(crate::ui::form::label("颜色标签"))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .h(px(crate::ui::form::HEIGHT))
                                        .gap(px(4.))
                                        .children(colors),
                                ),
                        )
                        .child(field(InputId::SshRemark, "备注", "可选", cx)),
                )
            }
            1 => body
                // 隧道属于当前草稿的布尔设置，切换时不改动已经填写的端口和主机。
                .child(
                    crate::ui::form::switch("tunnel-enable")
                        .label("启用端口转发")
                        .checked(ui.forwarding)
                        .on_click(cx.listener(|app, on: &bool, _, cx| {
                            app.features.ops.detail.forwarding = *on;
                            cx.notify()
                        })),
                )
                .when(ui.forwarding, |s| {
                    s.child(
                        grid()
                            .child(field(InputId::SshTunnelPort, "绑定端口", "13306", cx))
                            .child(field(InputId::SshTarget, "目标 IP", "127.0.0.1", cx))
                            .child(field(InputId::SshTargetPort, "目标端口", "3306", cx)),
                    )
                })
                .when(!ui.forwarding, |s| {
                    s.child(hidden_hint("开启后可配置绑定端口和目标地址"))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|app, _, _, cx| {
                                app.features.ops.detail.forwarding = true;
                                cx.notify()
                            }),
                        )
                }),
            2 => body
                .child(self.ops_field(
                    "代理方式 · SSH 跳板机",
                    InputId::SshProxy,
                    "关闭，或填写 user@host:port",
                    cx,
                ))
                .child(self.ops_field("连接超时(秒)", InputId::SshTimeout, "15", cx)),
            3 => body.child(self.ops_field(
                "SSH 发送变量（由服务端决定是否接受）",
                InputId::SshEnv,
                "每行一个 NAME=value",
                cx,
            )),
            _ => body
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            crate::ui::form::checkbox("enable-sftp")
                                .label("启用 SFTP")
                                .checked(ui.sftp_enabled)
                                .on_click(cx.listener(|app, checked: &bool, _, cx| {
                                    app.features.ops.detail.sftp_enabled = *checked;
                                    cx.notify()
                                })),
                        )
                        .child(
                            crate::ui::form::checkbox("enable-x11")
                                .label("启用 X11 转发")
                                .checked(ui.x11)
                                .on_click(cx.listener(|app, checked: &bool, _, cx| {
                                    app.features.ops.detail.x11 = *checked;
                                    cx.notify()
                                })),
                        ),
                )
                .child(
                    grid()
                        .child(field(InputId::SshKeepalive, "连接心跳时间(秒)", "0", cx))
                        .child(field(InputId::SshTimeout, "连接超时(秒)", "15", cx)),
                )
                .child(self.ops_field("SFTP 默认路径", InputId::SshPath, "/", cx))
                .child(hidden_hint("心跳大于 0 时开启保活")),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(if short { 12. } else { 16. }))
            .child(tabs)
            .child(body)
            .into_any_element()
    }

    fn server_issues(&self, test: bool) -> Vec<(InputId, &'static str)> {
        let f = &self.features.forms;
        let ui = &self.features.ops.detail;
        let serial = ui.wizard_kind == "serial";
        let host = f.ssh_host.trim();
        let user = f.ssh_user.trim();
        let mut issues = vec![];
        let mut check = |ok: bool, id, hint| {
            if !ok {
                issues.push((id, hint))
            }
        };
        check(
            test || !f.ssh_name.trim().is_empty(),
            InputId::SshName,
            "保存前请填写连接名称",
        );
        if serial {
            check(
                host.to_ascii_uppercase()
                    .strip_prefix("COM")
                    .is_some_and(positive_port),
                InputId::SshHost,
                "请输入串口名称，如 COM1",
            );
            check(
                f.ssh_port.trim().parse::<u32>().is_ok_and(|n| n > 0),
                InputId::SshPort,
                "请输入正整数波特率",
            )
        } else {
            check(
                valid_host(host),
                InputId::SshHost,
                "请输入主机名或 IP，请勿包含协议或路径",
            );
            check(
                positive_port(f.ssh_port.trim()),
                InputId::SshPort,
                "请输入 1–65535",
            );
        }
        check(
            !user.starts_with('-') && !user.contains(char::is_whitespace) && !user.contains('@'),
            InputId::SshUser,
            "请只填用户名，去掉 @、主机和空格",
        );
        if ui.forwarding {
            check(
                positive_port(f.ssh_tunnel_port.trim()),
                InputId::SshTunnelPort,
                "请输入 1–65535",
            );
            check(
                valid_host(f.ssh_target.trim()),
                InputId::SshTarget,
                "请填写隧道目标地址",
            );
            check(
                positive_port(f.ssh_target_port.trim()),
                InputId::SshTargetPort,
                "请输入 1–65535",
            )
        }
        check(
            f.ssh_proxy
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ".-_@:[]".contains(ch)),
            InputId::SshProxy,
            "请填写 [用户@]主机[端口]，去掉协议和路径",
        );
        check(
            f.ssh_timeout.parse::<u16>().is_ok(),
            InputId::SshTimeout,
            "请输入 0–65535 秒",
        );
        check(
            f.ssh_keepalive.parse::<u16>().is_ok(),
            InputId::SshKeepalive,
            "请输入 0–65535 秒",
        );
        issues
    }
    fn check_server(&mut self, test: bool, cx: &mut Context<Self>) -> bool {
        let issues = self.server_issues(test);
        if let Some((id, _)) = issues.first() {
            self.features.ops.detail.wizard_tab = match id {
                InputId::SshTunnelPort | InputId::SshTarget | InputId::SshTargetPort => 1,
                InputId::SshProxy => 2,
                InputId::SshTimeout | InputId::SshKeepalive => 4,
                _ => 0,
            };
            self.features.ops.ssh_status.clear();
        }
        self.validate_fields(issues, cx)
    }
    pub(super) fn server_profile(&self, test: bool) -> Result<SshProfile, &'static str> {
        if let Some((_, hint)) = self.server_issues(test).first() {
            return Err(hint);
        }
        let f = &self.features.forms;
        let ui = &self.features.ops.detail;
        let kind = ui.wizard_kind.as_str();
        let name = f.ssh_name.trim();
        let host = f.ssh_host.trim();
        let user = f.ssh_user.trim();
        let mut options = std::collections::BTreeMap::new();
        for (k, v) in [
            ("local_port", &f.ssh_tunnel_port),
            ("target", &f.ssh_target),
            ("target_port", &f.ssh_target_port),
            ("timeout", &f.ssh_timeout),
            ("heartbeat", &f.ssh_keepalive),
            ("jump", &f.ssh_proxy),
            ("env", &f.ssh_env),
            ("sftp_path", &f.ssh_path),
        ] {
            options.insert(k.into(), v.trim().to_string());
        }
        for (k, v) in [
            ("sftp", ui.sftp_enabled),
            ("forward", ui.forwarding),
            ("x11", ui.x11),
        ] {
            options.insert(k.into(), u8::from(v).to_string());
        }
        if let Some(i) = ui.color {
            options.insert("color".into(), i.to_string());
        }
        options.insert("auth".into(), ui.auth.to_string());
        Ok(SshProfile {
            id: ui.editing.clone().unwrap_or_else(|| new_id("ssh")),
            name: name.into(),
            host: host.into(),
            port: f.ssh_port.trim().into(),
            username: if user.is_empty() && kind.starts_with("ssh") {
                "root".into()
            } else {
                user.into()
            },
            password: if ui.auth < 2 {
                f.ssh_password.clone()
            } else {
                String::new()
            },
            identity_file: if ui.auth == 1 {
                f.ssh_identity.trim().into()
            } else {
                String::new()
            },
            note: f.ssh_remark.clone(),
            kind: kind.to_owned(),
            options,
        })
    }

    fn save_server(&mut self, cx: &mut Context<Self>) {
        if !self.check_server(false, cx) {
            return;
        }
        let profile = match self.server_profile(false) {
            Ok(p) => p,
            Err(s) => {
                self.features.ops.ssh_status = s.into();
                cx.notify();
                return;
            }
        };
        let id = profile.id.clone();
        if let Some(p) = self.state.ssh_profiles.iter_mut().find(|p| p.id == id) {
            *p = profile
        } else {
            self.state.ssh_profiles.push(profile)
        }
        if self.features.ops.selected_ssh.as_ref() == Some(&id) {
            self.reset_file_browser();
            self.reset_environment();
            self.reset_projects();
            self.features.studio.terminal = Default::default();
        }
        // 配置即使沿用同一个 ID，目标主机也可能已改变。
        self.features.studio.parked.remove(&id);
        self.features.ops.detail.docker = Default::default();
        self.features.forms.docker_search.clear();
        self.features.ops.detail.forwards.remove(&id);
        self.features.ops.parked_browsers.remove(&id);
        self.features.ops.detail.sessions.retain(|p| p != &id);
        self.close_server_wizard(cx);
        self.ssh_select(&id, cx);
        self.persist();
        self.set_toast("已保存", cx)
    }

    pub(in crate::app) fn ssh_select(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(profile) = self.state.ssh_profiles.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        let connected = self.features.ops.detail.sessions.contains(&id.to_string());
        let tunnel = profile.kind == "ssh-tunnel";
        self.remember(id.to_string());
        if self.features.ops.tab == PROJECTS
            && !matches!(protocol(&profile), "ssh" | SshProfile::LOCAL_CONFIG)
        {
            self.features.ops.tab = 0;
        }
        let changed = self.features.ops.selected_ssh.as_deref() != Some(id);
        if changed {
            // 用户在连接完成前返回网格并打开另一台主机时，允许立即发起新探测。
            let ops = &mut self.features.ops;
            ops.detail.probe_generation = ops.detail.probe_generation.wrapping_add(1);
            ops.ssh_running = false;
            self.reset_environment();
            self.reset_projects();
            self.switch_shells(id);
            self.switch_file_browser(id);
        }
        self.apply_server(protocol(&profile), Some(&profile));
        // 从首页、命令面板或应用网格选中主机时都进入同一工作区。
        self.features.ops.detail.server_open = true;
        self.features.ops.selected_ssh = Some(id.into());
        self.features.ops.detail.deleting = None;
        if changed {
            self.features.ops.detail.files = false;
            self.features.ops.ssh_status.clear();
            self.features.ops.detail.docker = Default::default();
            self.features.forms.docker_search.clear();
            if self.features.ops.tab == 1 {
                self.docker_refresh(cx)
            }
        }
        self.features.ops.detail.files = connected && !tunnel;
        if connected && !tunnel {
            self.show_files(cx);
        }
        self.features.active_input = None;
        cx.notify();
    }

    pub(in crate::app) fn disconnect_selected(&mut self, cx: &mut Context<Self>) {
        self.reset_file_browser();
        // 断开连接同时停止此主机所有交互通道。
        self.reset_environment();
        self.reset_projects();
        self.features.studio.terminal = Default::default();
        let ops = &mut self.features.ops;
        if let Some(id) = &ops.selected_ssh {
            ops.detail.forwards.remove(id);
        }
        ops.detail
            .sessions
            .retain(|id| Some(id) != ops.selected_ssh.as_ref());
        ops.detail.files = false;
        ops.ssh_status.clear();
        ops.detail.docker = Default::default();
        self.features.forms.docker_search.clear();
        cx.notify()
    }

    pub(in crate::app) fn ssh_delete(&mut self, cx: &mut Context<Self>) {
        if self
            .state
            .ssh_profiles
            .iter()
            .any(|p| Some(&p.id) == self.features.ops.selected_ssh.as_ref() && p.is_local_config())
        {
            return;
        }
        self.disconnect_selected(cx);
        if let Some(id) = self.features.ops.selected_ssh.take() {
            self.state.ssh_profiles.retain(|p| p.id != id);
            self.state.tcp_settings.retain(|project| {
                !matches!(
                    &project.target, crate::projects::Target::Ssh { id: owner, .. } if *owner == id
                )
            });
            self.features.forms.ssh_password.clear();
            self.features.ops.detail.deleting = None;
            self.persist();
            self.set_toast("连接已删除", cx)
        }
    }

    fn test_server(&mut self, cx: &mut Context<Self>) {
        if !self.check_server(true, cx) {
            return;
        }
        let p = match self.server_profile(true) {
            Ok(p) => p,
            Err(s) => {
                self.features.ops.ssh_status = s.into();
                cx.notify();
                return;
            }
        };
        if protocol(&p).starts_with("ssh") {
            if self.features.forms.ssh_user.trim().is_empty() {
                self.features.forms.ssh_user = "root".into()
            }
            self.probe_ssh(None, cx)
        } else {
            self.features.ops.ssh_status = "正在测试连接…".into();
            cx.notify();
            let job = cx.background_spawn(async move {
                if protocol(&p) == "serial" {
                    let found = Command::new("powershell.exe")
                        .args([
                            "-NoProfile",
                            "-NonInteractive",
                            "-Command",
                            "[System.IO.Ports.SerialPort]::GetPortNames()",
                        ])
                        .creation_flags(0x08000000)
                        .output()
                        .is_ok_and(|output| {
                            String::from_utf8_lossy(&output.stdout)
                                .lines()
                                .any(|s| s.eq_ignore_ascii_case(&p.host))
                        });
                    if found {
                        format!("串口 {} 可用", p.host)
                    } else {
                        format!("未发现串口 {}", p.host)
                    }
                } else {
                    use std::net::ToSocketAddrs;
                    let result = (p.host.as_str(), p.port.parse::<u16>().unwrap())
                        .to_socket_addrs()
                        .and_then(|mut a| {
                            a.next()
                                .ok_or_else(|| std::io::Error::other("未解析到主机地址"))
                        })
                        .and_then(|addr| {
                            std::net::TcpStream::connect_timeout(
                                &addr,
                                std::time::Duration::from_secs(5),
                            )
                        });
                    match result {
                        Ok(_) => "连接成功".into(),
                        Err(e) => format!("连接失败 · {e}"),
                    }
                }
            });
            cx.spawn(async move |this, cx| {
                let msg = job.await;
                let _ = this.update(cx, |app, cx| {
                    app.features.ops.ssh_status = msg;
                    cx.notify()
                });
            })
            .detach();
        }
    }

    pub(in crate::app) fn connect_selected(&mut self, cx: &mut Context<Self>) {
        if self.features.ops.ssh_running {
            return;
        }
        let Some(id) = self.features.ops.selected_ssh.clone() else {
            return;
        };
        let Some(profile) = self.state.ssh_profiles.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        let mut cmd = match protocol(&profile) {
            "rdp" => {
                let mut cmd = Command::new("mstsc.exe");
                cmd.arg(format!("/v:{}:{}", profile.host, profile.port));
                cmd
            }
            "telnet" => {
                let mut cmd = Command::new("telnet.exe");
                cmd.arg(profile.host).arg(profile.port).creation_flags(0x10);
                cmd
            }
            "serial" => {
                let mut cmd = Command::new("powershell.exe");
                cmd.env("BOARD_COM",&profile.host).env("BOARD_BAUD",&profile.port)
                  .args(["-NoProfile","-NoExit","-Command",r#"$port=[System.IO.Ports.SerialPort]::new($env:BOARD_COM,[int]$env:BOARD_BAUD);$port.Open();try {while($port.IsOpen){[Console]::Write($port.ReadExisting());if([Console]::KeyAvailable){$key=[Console]::ReadKey($true);if($key.Key -eq 'Escape'){break};$port.Write([string]$key.KeyChar)};Start-Sleep -Milliseconds 20}} finally {$port.Close()}"#])
                  .creation_flags(0x10);
                cmd
            }
            "ssh-tunnel" => {
                self.toggle_ssh_tunnel(cx);
                return;
            }
            _ => {
                if profile.username.starts_with('-') || !valid_host(&profile.host) {
                    self.set_toast("请检查主机和账号", cx);
                    return;
                }
                if self.route == crate::app::Route::Ops && self.features.ops.tab == 0 {
                    let sessions = &mut self.features.ops.detail.sessions;
                    if sessions.contains(&id) {
                        self.features.ops.detail.files = true;
                        self.show_files(cx);
                        return;
                    }
                    if profile.is_local_config() {
                        // 使用本机 OpenSSH 配置时直接进入文件视图。
                        sessions.push(id);
                        self.features.ops.detail.files = true;
                        self.preload_files(cx);
                        cx.notify();
                        return;
                    }
                }
                self.probe_ssh(Some(id), cx);
                return;
            }
        };
        if let Err(e) = cmd.spawn() {
            self.set_toast(e.to_string(), cx)
        }
    }

    pub(in crate::app) fn toggle_ssh_tunnel(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| Some(&p.id) == self.features.ops.selected_ssh.as_ref())
            .cloned()
        else {
            self.set_toast("请先选择服务器", cx);
            return;
        };
        let id = profile.id.clone();
        if self.features.ops.detail.forwards.contains_key(&id) {
            self.disconnect_selected(cx);
            self.set_toast("已关闭 SSH 隧道", cx);
            return;
        }
        match crate::remote::Forward::begin(&profile) {
            Err(e) => self.set_toast(e, cx),
            Ok(child) => {
                self.features.ops.detail.forwards.insert(id.clone(), child);
                self.features.ops.ssh_status = "正在建立 SSH 隧道…".into();
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(1))
                            .await;
                        if !this
                            .update(cx, |app, cx| {
                                let ops = &mut app.features.ops;
                                let Some(child) = ops.detail.forwards.get_mut(&id) else {
                                    return false;
                                };
                                if child.running() {
                                    if !ops.detail.sessions.contains(&id) {
                                        ops.detail.sessions.push(id.clone());
                                        if ops.selected_ssh.as_ref() == Some(&id) {
                                            ops.ssh_status = "SSH 端口转发进程运行中".into();
                                        }
                                        cx.notify();
                                    }
                                    true
                                } else {
                                    ops.detail.forwards.remove(&id);
                                    ops.detail.sessions.retain(|sid| sid != &id);
                                    if ops.selected_ssh.as_ref() == Some(&id) {
                                        ops.ssh_status =
                                            "隧道已退出，请检查端口、目标与认证".into();
                                    }
                                    cx.notify();
                                    false
                                }
                            })
                            .unwrap_or(false)
                        {
                            break;
                        }
                    }
                })
                .detach();
                cx.notify();
            }
        }
    }
}
