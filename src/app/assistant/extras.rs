use super::*;
use std::io::Write;
use std::path::{Path, PathBuf};

fn file_path(input: &str, ext: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(input);
    if !p.is_absolute()
        || p.extension().is_none_or(|e| !e.eq_ignore_ascii_case(ext))
        || input.starts_with("\\\\")
        || input.chars().skip(2).any(|c| c == ':' || c.is_control())
    {
        return Err(format!("请指定本机 .{ext} 文件的完整路径"));
    }
    Ok(p)
}
fn write_new(p: &Path, data: &[u8]) -> Output {
    let mut tmp = tempfile::NamedTempFile::new_in(p.parent().ok_or("无效文件路径")?)
        .map_err(|e| e.to_string())?;
    tmp.write_all(data).map_err(|e| e.to_string())?;
    tmp.persist_noclobber(p).map_err(|e| e.error.to_string())?;
    Ok(format!("已保存到 {}", p.display()))
}
impl GxboardApp {
    pub(super) fn extra_work(
        &mut self,
        a: &Action,
        stop: Stop,
        cx: &mut Context<Self>,
    ) -> Result<Work, String> {
        let id = &a.target.id;
        let op = a.spec.name;
        let s = a.input.as_str();
        let text = match op {
            "recent" => format!(
                "最近使用\n{}\n收藏\n{}",
                self.state
                    .recent_items
                    .iter()
                    .take(20)
                    .map(|(key, _)| key.clone())
                    .collect::<Vec<_>>()
                    .join("\n"),
                self.state
                    .pinned_connections
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
            "search" => {
                let input = match self.page_index() {
                    0 => InputId::HomeSearch,
                    1 => InputId::DbSearch,
                    2 => InputId::SshSearch,
                    3 => InputId::TerminalSearch,
                    4 => InputId::ApiLibrary,
                    5 => InputId::SoftwareSearch,
                    6 => InputId::AiCatalogSearch,
                    7 => InputId::NoteSearch,
                    _ => InputId::SettingsSearch,
                };
                *self.input_value_mut(input) = s.to_string();
                if input == InputId::TerminalSearch {
                    self.find_output(cx)
                }
                "搜索条件已应用".into()
            }
            "selection" => {
                if self.features.db.selected.as_ref() != Some(id) {
                    return Err("请选中指定连接中的 SQL".into());
                }
                let editor = self
                    .features
                    .db
                    .editor
                    .borrow()
                    .as_ref()
                    .and_then(|e| e.upgrade())
                    .ok_or("编辑器未打开")?;
                if editor.read(cx).selected_range().is_empty() {
                    return Err("没有 SQL 选区".into());
                }
                editor.read(cx).selected_text().to_string()
            }
            "query_history" => self.query_history(id),
            "export_sql" | "import_csv" => {
                let p = self
                    .state
                    .databases
                    .iter()
                    .find(|p| p.id == *id)
                    .ok_or("连接已移除")?
                    .clone();
                if op == "export_sql" {
                    let path = file_path(s, "sql")?;
                    return Ok(Box::new(move || {
                        db_export::dump_to_path(&p, &path, &stop)
                            .map(|_| format!("已导出至 {}", path.display()))
                            .map_err(|e| e.to_string())
                    }));
                }
                let (name, path) = s.split_once(' ').ok_or("请指定表名与文件路径")?;
                if p.kind != "sqlite" {
                    return Err("此操作仅支持 SQLite".into());
                }
                let name = name.to_string();
                let path = file_path(path, "csv")?;
                return Ok(Box::new(move || {
                    insights::import_csv(p.path, path, &name).map(|n| format!("已导入 {n} 行"))
                }));
            }
            "export_csv" => {
                let path = file_path(s, "csv")?;
                let db = &self.features.db;
                if self.stale_rows()
                    || db.selected.as_ref() != Some(id)
                    || db.busy
                    || db.result_columns.is_empty()
                {
                    return Err("请先在该连接上生成结果".into());
                }
                let cols = db.result_columns.clone();
                let data = db.result_rows.clone();
                return Ok(Box::new(move || {
                    let mut out = csv::Writer::from_writer(vec![]);
                    for row in std::iter::once(&cols).chain(data.iter()) {
                        out.write_record(row).map_err(|e| e.to_string())?
                    }
                    write_new(&path, &out.into_inner().map_err(|e| e.to_string())?)
                }));
            }
            "edit_monitor" => {
                self.visit_page(2, cx);
                self.features.ops.tab = 4;
                self.open_monitor(Some(id), cx);
                "已打开监控配置".into()
            }
            "check_monitor" => {
                self.monitor_check(id.clone(), cx);
                "已触发检测，请在监控页核对状态".into()
            }
            "focus_terminal" | "close_terminal" => {
                if !self
                    .features
                    .studio
                    .terminal
                    .live()
                    .iter()
                    .any(|(k, _)| k == id)
                {
                    return Err("原会话已关闭".into());
                }
                if op == "focus_terminal" {
                    self.features.studio.terminal.focus_id(id);
                    self.show_terminal(cx);
                    "已选中指定会话".into()
                } else {
                    self.features.studio.terminal.remove_approved(id);
                    if self.features.studio.terminal.live().is_empty() {
                        self.features.studio.terminal_open = false
                    }
                    "会话已关闭".into()
                }
            }
            "api_history" => self
                .features
                .api
                .history
                .iter()
                .take(20)
                .map(|s| {
                    format!(
                        "{}  {}",
                        s.method,
                        s.url.split('?').next().unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
            "import_suite" => {
                let path = file_path(s, "json")?;
                if path.metadata().map_err(|e| e.to_string())?.len() > 8 * 1024 * 1024 {
                    return Err("文件超过 8 MiB".into());
                }
                let suite =
                    api_cases::import_suite(&std::fs::read(path).map_err(|e| e.to_string())?)?;
                let name = suite.name.clone();
                self.state.api_suites.push(suite);
                format!("已导入测试集 · {name}")
            }
            "export_suite" => {
                let path = file_path(s, "json")?;
                let suite = self
                    .state
                    .api_suites
                    .iter()
                    .find(|s| s.id == *id)
                    .ok_or("套件已移除")?
                    .clone();
                return Ok(Box::new(move || {
                    write_new(
                        &path,
                        &serde_json::to_vec_pretty(&suite).map_err(|e| e.to_string())?,
                    )
                }));
            }
            "use_version" | "uninstall" | "open_dir" => {
                let sw = self
                    .catalog
                    .iter()
                    .find(|p| p.id == *id)
                    .ok_or("软件已移除")?;
                let v = sw
                    .versions
                    .iter()
                    .find(|v| v.installed && v.version == s)
                    .ok_or("指定版本未安装")?;
                if op == "open_dir" {
                    cx.open_with_system(Path::new(&v.install_dir));
                    "已请求打开目录".into()
                } else if op == "use_version" {
                    self.use_version(id, s, cx);
                    format!("已选择 {s}")
                } else {
                    self.remove_installed_version(id, s, cx)?
                }
            }
            "upload_image" => {
                if self.state.webdav.folder.is_empty() {
                    return Err("请先在图床中配置 WebDAV".into());
                }
                let cfg = self.state.webdav.clone();
                let path = s.to_owned();
                return Ok(Box::new(move || storage::upload_image(&cfg, &path)));
            }
            "open_tool" => {
                if !id.starts_with("https://") && !id.starts_with("http://") {
                    return Err("工具链接无效".into());
                }
                cx.open_url(id);
                "已在浏览器打开工具".into()
            }
            "import_note" => {
                let (title, body) = notebook::read_markdown(&file_path(s, "md")?)?;
                let id = self.new_note(&format!("{title}\n{body}"));
                format!("笔记已保存 · {id}")
            }
            "export_note" => {
                let path = file_path(s, "md")?;
                let body = self
                    .state
                    .notes
                    .iter()
                    .find(|n| n.id == *id)
                    .ok_or("笔记已移除")?
                    .body
                    .clone();
                return Ok(Box::new(move || write_new(&path, body.as_bytes())));
            }
            "layout" if super::super::studio::is_layout(s) => {
                // 按命令原有流程统一持久化，直接重新布局，不重复调用页面导航。
                self.set_navigation(s);
                let label = super::super::studio::LAYOUTS
                    .iter()
                    .find(|v| v.0 == s)
                    .map_or(s, |v| v.1);
                format!("已切换到{label}")
            }
            "preference" => {
                let (k, v) = s.split_once(' ').ok_or("请指定选项和 on 或 off")?;
                if !matches!(v, "on" | "off") {
                    return Err("非法选项值".into());
                }
                let x = v == "on";
                // 与设置页保持一致，开发实例不应报告已修改实际不会生效的系统选项。
                if crate::DEVELOPMENT && matches!(k, "tray" | "close_to_tray" | "startup") {
                    return Err("开发模式下托盘和开机自启动已停用".into());
                }
                let cfg = &mut self.state.settings;
                match k {
                    "tray" => cfg.tray_enabled = x,
                    "close_to_tray" => cfg.close_to_tray = x,
                    "startup" => {
                        cfg.launch_at_startup = x;
                        crate::tray::set_launch_at_startup(x)
                    }
                    "table_comments" => cfg.show_table_comments = x,
                    "field_types" => cfg.show_field_types = x,
                    "collapsed" => cfg.collapsed = x,
                    _ => return Err("不允许通过此入口更改该设置".into()),
                }
                crate::tray::configure(cfg.tray_enabled, cfg.close_to_tray, cfg.minimize_to_tray);
                format!("已修改 {k} · {v}")
            }
            "account" => {
                self.profile(cx);
                "已打开账号与同步，请本人操作".into()
            }
            _ => self.page_job(a, cx)?,
        };
        if a.spec.risk != Risk::Read {
            self.persist();
            if let Some(e) = self.save_error.clone() {
                return Err(e);
            }
        }
        Ok(Box::new(move || {
            Ok(if text.trim().is_empty() {
                "未找到内容".into()
            } else {
                text
            })
        }))
    }
}
