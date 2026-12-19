use super::*;
type Handler = fn(&mut GxboardApp, &mut Context<GxboardApp>);
type Command = (&'static str, Handler);

impl GxboardApp {
    fn page_commands(&self) -> Vec<Command> {
        let mut commands: Vec<Command> = match self.page_index() {
            0 => vec![
                ("编辑快捷入口", Self::edit_links),
                ("新建连接", Self::db_new_draft),
                ("选择 SQLite 文件", Self::pick_sqlite),
                ("SQL 练习场", Self::sql_lab),
            ],
            1 => vec![
                ("新建查询", Self::new_query_tab),
                ("格式化 SQL", Self::format_query),
                ("保存查询", Self::save_query),
                ("刷新表", Self::db_load_tables),
                ("测试数据库连接", Self::db_test_selected),
                ("切换图表", |a, c| {
                    a.features.db.panel.view = 1;
                    c.notify()
                }),
                ("打开表设计", |a, c| {
                    a.features.db.panel.view = 3;
                    c.notify()
                }),
                ("打开查询历史", |a, c| {
                    a.features.db.panel.view = 2;
                    c.notify()
                }),
                ("复制结果", Self::copy_rows),
                ("导出 SQL", Self::export_sql),
                ("刷新 Redis", Self::redis_load),
            ],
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
            3 => vec![
                ("切换终端分屏", Self::toggle_split),
                ("清屏", Self::clear_output),
                ("复制终端选区", Self::copy_output),
                ("查找终端内容", Self::find_output),
                ("增大终端字体", |a, c| a.zoom_terminal(1, c)),
                ("缩小终端字体", |a, c| a.zoom_terminal(-1, c)),
            ],
            4 => vec![
                ("从文件导入测试集", |a, c| a.api_restore_suite(c)),
                ("新建请求", Self::new_request),
                ("保存当前请求", Self::api_suite_save_current),
                ("发送当前请求", Self::send_api_request),
                ("切换当前接口压测", Self::benchmark),
                ("开始抓包", Self::capture_start),
                ("停止抓包", Self::capture_stop),
                ("清空抓包记录", Self::capture_clear),
            ],
            5 => vec![
                ("刷新软件列表", Self::refresh_software),
                ("设置安装目录", |a, c| {
                    a.features.forms.install_root = a.state.install_root.clone();
                    a.overlay = Some(Overlay::Root);
                    c.notify()
                }),
            ],
            6 => vec![
                ("打开图床", |a, c| a.pick_tool(2, c)),
                ("打开工具目录", |a, c| a.pick_tool(0, c)),
                ("查看收藏", |a, c| {
                    a.features.toolbox.favorites = true;
                    a.pick_tool(0, c)
                }),
            ],
            7 => vec![
                ("新建空白笔记", Self::note_new),
                ("保存笔记", Self::note_save),
                ("导入 Markdown", Self::import_note),
                ("推送笔记至 WebDAV", |a, c| a.sync_notes(true, c)),
                ("从 WebDAV 合并笔记", |a, c| a.sync_notes(false, c)),
            ],
            _ => vec![
                ("检查更新", Self::check_release),
                ("查看使用引导", |a, c| {
                    a.features.settings.guide = Some(0);
                    c.notify()
                }),
            ],
        };
        commands.push(("打开设置", |a, c| a.visit_page(8, c)));
        commands
    }
    pub(super) fn page_stamp(&self) -> String {
        let mut f = self.features.forms.clone();
        f.chat_input.clear();
        f.instruction_text.clear();
        format!(
            "{:?}{:?}{}{}{:?}",
            self.current_resource(),
            f,
            self.features.api.tab,
            self.features.ops.tab,
            self.api_request_step_from_forms()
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
            "open" => self.visit_page(page(input).ok_or("未找到该模块")?, cx),
            "navigate" => self.open_named_command(input, cx)?,
            "settings" => {
                let i = [
                    "appearance",
                    "general",
                    "database",
                    "ai",
                    "updates",
                    "about",
                ]
                .iter()
                .position(|v| *v == input)
                .ok_or("设置分类无效")?;
                self.visit_page(8, cx);
                self.settings_open_section(i, cx)
            }
            "new_database" => self.db_new_draft(cx),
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
                if c.engine.is_some() && self.hold_pending(cx) {
                    return Err("请先处理数据库更改".into());
                }
                if op == "remove_connection" {
                    if c.engine.is_some() {
                        self.db_delete_profile(id, cx)
                    } else {
                        self.ssh_select(id, cx);
                        self.ssh_delete(cx)
                    }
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
            "draft_sql" => {
                if self.hold_pending(cx) {
                    return Err("请先处理数据库更改".into());
                }
                self.visit_page(1, cx);
                if self.features.db.selected.as_ref() == Some(id) {
                    self.new_query_tab(cx)
                } else {
                    self.open_database(id, true, cx)
                }
                self.features.forms.db_sql = input.into()
            }
            "new_terminal" if matches!(input, "powershell" | "cmd") => {
                self.start_local(input == "powershell", cx)
            }
            "server_terminal" => {
                self.ssh_select(id, cx);
                self.remote_console(false, cx)
            }
            _ => return Err("不支持此操作或参数无效".into()),
        }
        if self.state.assistant.layout == Layout::Full {
            self.state.assistant.layout = Layout::Dock
        }
        Ok("已调用工作区操作，请在目标页面查看进度或完成输入".into())
    }
}
