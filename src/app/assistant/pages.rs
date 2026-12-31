use super::*;
type Handler = fn(&mut GxboardApp, &mut Context<GxboardApp>);
type Command = (&'static str, Handler);

impl GxboardApp {
    fn page_commands(&self) -> Vec<Command> {
        let mut commands: Vec<Command> = match self.page_index() {
            0 => vec![("编辑快捷入口", Self::edit_links)],
            2 => vec![
                ("连接所选服务器", Self::connect_selected),
                ("断开所选服务器", Self::disconnect_selected),
                ("文件管理", Self::show_files),
                ("刷新目录", Self::visit_path),
                ("加载远程文件", |a, c| a.edit_sftp(false, c)),
                ("保存当前远程文件", |a, c| a.edit_sftp(true, c)),
                ("刷新容器", Self::docker_refresh),
                ("保存站点", Self::site_add),
                ("生成证书", Self::ssl_generate),
                ("申请证书", |a, c| a.acme(false, c)),
                ("续签证书", |a, c| a.acme(true, c)),
                ("新建监控", |a, c| {
                    a.features.ops.tab = 4;
                    a.open_monitor(None, c)
                }),
                ("新建穿透", |a, c| {
                    a.features.ops.tab = 5;
                    a.open_tunnel(None, c)
                }),
                ("切换内网穿透", Self::tunnel_toggle),
            ],
            7 => vec![
                ("检查更新", Self::check_release),
                ("查看使用引导", |a, c| {
                    a.features.settings.guide = Some(0);
                    c.notify()
                }),
            ],
            _ => vec![],
        };
        commands.push(("打开设置", |a, c| a.visit_page(7, c)));
        commands
    }
    pub(super) fn page_stamp(&self) -> String {
        let mut f = self.features.forms.clone();
        f.chat_input.clear();
        f.instruction_text.clear();
        f.project_start.clear();
        f.project_stop.clear();
        f.project_url.clear();
        f.bookmark_search.clear();
        f.bookmark_filter.clear();
        format!(
            "{:?}{:?}{}",
            self.current_resource(),
            f,
            self.features.ops.tab
        )
    }
    pub(super) fn page_job(&mut self, a: &Action, cx: &mut Context<Self>) -> Output {
        let input = a.input.as_str();
        let id = &a.target.id;
        let op = a.spec.name;
        if op == "palette" {
            return Ok(self
                .command_catalog(if input == "*" { "" } else { input })
                .into_iter()
                .take(45)
                .map(|(k, v)| format!("{k} / {v}"))
                .collect::<Vec<_>>()
                .join("\n"));
        }
        if op == "page_actions" {
            return Ok(self
                .page_commands()
                .iter()
                .map(|(n, _)| *n)
                .collect::<Vec<_>>()
                .join("\n"));
        }
        if self.nav_locked() {
            return Err("请先处理工作区中的对话框".into());
        }
        match op {
            "page_action" => {
                let (_, f) = self
                    .page_commands()
                    .into_iter()
                    .find(|(n, _)| *n == input)
                    .ok_or("当前页面无此操作")?;
                f(self, cx)
            }
            "local_projects" => self.go(crate::app::Route::LocalProjects, cx),
            "open" => {
                if a.target.page == DesktopApp::Activity as usize {
                    self.launch_activity(cx)?;
                    return Ok("已请求打开青野足迹。请在独立窗口手动开始记录。".into());
                }
                self.visit_page(a.target.page, cx);
                if self.page_index() != a.target.page {
                    return Err("未能切换到目标应用".into());
                }
                return Ok(if self.desktop.active().is_none() {
                    "已返回桌面。".into()
                } else {
                    format!("已打开「{}」。", a.target.label)
                });
            }
            "window" => {
                let app = self.desktop.active().ok_or("当前没有前台应用")?;
                if app as usize != a.target.page {
                    return Err("前台应用已切换，请重新指定窗口".into());
                }
                let window = if a.call.is_empty() {
                    format!("「{}」窗口", app.name())
                } else {
                    "当前应用窗口".to_string()
                };
                match input {
                    "minimize" => {
                        self.minimize_desktop_app(app, cx);
                        return Ok(format!("{window}已最小化，可从 Dock 恢复。"));
                    }
                    "maximize" | "restore" => {
                        let maximize = input == "maximize";
                        if self.desktop.maximized(app) != maximize {
                            self.toggle_desktop_zoom(cx);
                        }
                        let state = if maximize {
                            "最大化"
                        } else {
                            "还原至普通大小"
                        };
                        return Ok(format!("{window}已{state}。"));
                    }
                    _ => return Err("窗口操作无效".into()),
                }
            }
            "navigate" => self.open_named_command(input, cx)?,
            "settings" => {
                let i = SETTINGS_KEYS
                    .iter()
                    .position(|v| *v == input)
                    .ok_or("设置分类无效")?;
                self.visit_page(7, cx);
                self.settings_open_section(i, cx);
                return Ok(format!("已打开设置中的「{}」。", SECTIONS[i]));
            }
            "new_server" => {
                if !matches!(input, "ssh" | "telnet" | "rdp" | "serial" | "ssh-tunnel") {
                    return Err("连接类型无效".into());
                }
                self.new_server_wizard(input, cx)
            }
            "connect" | "disconnect" | "edit_connection" | "remove_connection" => {
                let c = self
                    .connections()
                    .into_iter()
                    .find(|c| c.id == *id)
                    .ok_or("连接已移除")?;
                if op == "remove_connection" {
                    self.ssh_select(id, cx);
                    self.ssh_delete(cx)
                } else {
                    self.home_command(
                        &c,
                        match op {
                            "connect" => "打开连接",
                            "disconnect" => "关闭连接",
                            _ => "编辑",
                        },
                        cx,
                    )
                }
            }
            _ => return Err("不支持此操作或参数无效".into()),
        }
        Ok("已调用工作区操作，请在目标页面查看进度或完成输入".into())
    }
}
