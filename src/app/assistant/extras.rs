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
        cx: &mut Context<Self>,
    ) -> Result<Work, String> {
        let id = &a.target.id;
        let op = a.spec.name;
        let s = a.input.as_str();
        let text = match op {
            "recent" => {
                let current = self.active_resource_ids();
                let recent = self
                    .state
                    .recent_items
                    .iter()
                    .filter(|(id, _)| current.contains(id))
                    .take(20)
                    .map(|(id, _)| id.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                let pinned = self
                    .state
                    .pinned_connections
                    .intersection(&current)
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
                format!("最近使用\n{recent}\n收藏\n{pinned}")
            }
            "search" => {
                let input = match self.page_index() {
                    0 => {
                        if self.nav_locked() {
                            return Err("请先处理工作区中的对话框".into());
                        }
                        self.open_desktop_app(DesktopApp::Library, cx);
                        InputId::HomeSearch
                    }
                    2 => InputId::SshSearch,
                    5 => InputId::BookmarkSearch,
                    9 if self.in_live_room() => {
                        self.features.toolbox.live.scroll_to_latest();
                        InputId::LiveSearch
                    }
                    9 => return Err("请在抖音频道中自行输入关键词".into()),
                    6 => InputId::NoteSearch,
                    8 => {
                        if self.project_input_locked() {
                            return Err("请先完成端口设置或确认操作".into());
                        }
                        self.project_search_changed();
                        InputId::ProjectSearch
                    }
                    7 => InputId::SettingsSearch,
                    _ => return Err("当前应用不支持搜索".into()),
                };
                *self.input_value_mut(input) = s.to_string();
                "搜索条件已应用".into()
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
            "upload_image" => {
                if self.state.webdav.folder.is_empty() {
                    return Err("请先在图床中配置 WebDAV".into());
                }
                let cfg = self.state.webdav.clone();
                let path = s.to_owned();
                return Ok(Box::new(move || storage::upload_image(&cfg, &path)));
            }
            "import_note" => {
                let (title, body) = notebook::read_markdown(&file_path(s, "md")?)?;
                let id = self.new_note(&format!("{title}\n{body}"))?;
                return Ok(Box::new(move || Ok(format!("笔记已保存 · {id}"))));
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
                    "collapsed" => cfg.collapsed = x,
                    _ => return Err("不允许通过此入口更改该设置".into()),
                }
                crate::tray::configure(cfg.tray_enabled, cfg.close_to_tray);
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
