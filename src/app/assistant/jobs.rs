use super::*;
use crate::net::CommandResult;
use crate::store::SshProfile;

fn toggle(input: &str) -> Result<bool, String> {
    match input {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err("请输入 on 或 off".into()),
    }
}
fn output(r: CommandResult) -> Output {
    if let Some(e) = r.error {
        return Err(e);
    }
    let body = format!(
        "{}{}{}",
        r.stdout,
        if r.stderr.is_empty() { "" } else { "\n" },
        r.stderr
    );
    if r.code != Some(0) {
        Err(format!("退出码 {:?}\n{body}", r.code))
    } else if body.is_empty() {
        Ok("进程已退出 · 0".into())
    } else {
        Ok(body)
    }
}
fn remote_command(op: &str, s: &str) -> Output {
    match op {
        "status" => Ok("uptime; df -h; free -m".into()),

        "container" | "logs" => {
            let (action, name) = if op == "logs" {
                ("logs --tail 100", s)
            } else {
                let (k, v) = s.split_once(' ').ok_or("请指定容器名")?;
                if !matches!(k, "start" | "stop" | "restart" | "rm") {
                    return Err("不支持此容器操作".into());
                }
                (k, v)
            };
            if !name
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
            {
                return Err("无效容器标识".into());
            }
            Ok(format!("docker {action} {name}"))
        }
        "files" | "read_file" => {
            if !s.starts_with('/') || s.chars().any(char::is_control) {
                return Err("请给出绝对路径".into());
            }
            let path = s.replace('\'', "'\\''");
            let cmd = if op == "files" {
                "ls -la --"
            } else {
                "head -c 16384 --"
            };
            Ok(format!("{cmd} '{path}'"))
        }
        "ssh" => Ok(s.to_owned()),
        _ => Err("未知服务器操作".into()),
    }
}
fn remote_job(p: SshProfile, op: &str, input: &str, stop: &AtomicBool) -> Output {
    if !matches!(p.kind.as_str(), "ssh" | "") {
        return Err("命令要求标准 SSH 连接".into());
    }
    if matches!(op, "docker" | "inventory") {
        let kind = if op == "docker" { "containers" } else { input };
        let cmd = ops_ui::docker::inventory_cmd(kind)?;
        let result = crate::remote::run_remote(&p, cmd, 45, stop);
        if result.code == Some(0) && result.stdout.trim().is_empty() {
            return Ok("没有匹配的资源".into());
        }
        let raw = output(result)?;
        if kind == "version" {
            return Ok(raw);
        }
        let (names, rows) = ops_ui::docker::inventory_table(kind, &raw)?;
        return Ok(table(&names, &rows));
    }
    if op == "sftp" {
        if input.chars().any(char::is_control)
            || !input.starts_with("get ") && !input.starts_with("put ")
        {
            return Err("只允许单条 get 或 put 指令".into());
        }
        return output(crate::remote::sftp(&p, input, 90));
    }
    output(crate::remote::run_remote(
        &p,
        &remote_command(op, input)?,
        90,
        stop,
    ))
}
impl GxboardApp {
    pub(super) fn target_stamp(&self, a: &Action) -> String {
        let id = &a.target.id;
        let source = match a.target.kind.as_str() {
            "server" => format!("{:?}", self.state.ssh_profiles.iter().find(|p| p.id == *id)),
            "site" => format!("{:?}", self.state.sites.iter().find(|p| p.id == *id)),
            "monitor" => format!(
                "{:?}",
                self.state
                    .monitors
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| (&p.url, &p.name))
            ),
            "notes" => format!("{:?}", self.state.notes.iter().find(|p| p.id == *id)),
            _ if a.spec.name == "theme" => self.state.settings.theme.clone(),
            _ if a.spec.name == "motion" => self.state.settings.reduced_motion.to_string(),
            _ if a.spec.name == "layout" => self.state.settings.layout.clone(),
            _ if a.spec.name == "window" => {
                let app = self.desktop.page();
                format!("{}|{}", app as usize, self.desktop.maximized(app))
            }
            _ if a.spec.name == "upload_image" => format!("{:?}", self.state.webdav),
            _ if matches!(a.spec.name, "page_action" | "search") => self.page_stamp(),
            _ => id.to_string(),
        };
        digest(&source)
    }
    pub(super) fn work(
        &mut self,
        a: &Action,
        request: &str,
        stop: Stop,
        cx: &mut Context<Self>,
    ) -> Result<Work, String> {
        if self.target_stamp(a) != a.stamp || (a.navigation && !self.is_page_command(&a.input)) {
            return Err("目标或草稿在等待期间已更改，本次未执行".into());
        }
        let op = a.spec.name;
        let id = &a.target.id;
        let input = a.input.clone();
        let text = match op {
            "live_status" => {
                let check = self
                    .features
                    .toolbox
                    .live
                    .broadcast_check(request, &self.features.forms.live_room);
                return Ok(Box::new(move || Ok(check().into())));
            }
            "shell" => {
                return Ok(Box::new(move || {
                    output(crate::remote::powershell(&input, &stop))
                }));
            }
            "ssh" | "docker" | "inventory" | "logs" | "container" | "sftp" | "status" | "files"
            | "read_file" => {
                let p = self
                    .state
                    .ssh_profiles
                    .iter()
                    .find(|p| p.id == *id)
                    .cloned()
                    .ok_or("服务器已移除")?;
                return Ok(Box::new(move || remote_job(p, op, &input, &stop)));
            }
            "monitors" => self
                .state
                .monitors
                .iter()
                .map(|m| {
                    format!(
                        "{} · {} · {:?} · {:?} ms",
                        m.name,
                        if m.enabled { "已开启" } else { "已暂停" },
                        m.last_status,
                        m.last_latency_ms
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
            "monitor" => {
                self.state
                    .monitors
                    .iter_mut()
                    .find(|m| m.id == *id)
                    .ok_or("监控已移除")?
                    .enabled = toggle(&input)?;
                "监控设置已更新".into()
            }
            "sites" => self
                .state
                .sites
                .iter()
                .map(|s| format!("{} · {} · {:?}", s.name, s.domain, s.last_ok))
                .chain(
                    self.state
                        .tunnels
                        .iter()
                        .map(|t| format!("隧道 · {}", t.name)),
                )
                .collect::<Vec<_>>()
                .join("\n"),
            "deploy" | "preview" | "remove_site" => {
                match op {
                    "deploy" => self.site_deploy(id.clone(), cx),
                    "preview" => self.site_preview_toggle(id.clone(), cx),
                    _ => self.site_delete(id.clone(), cx),
                }
                "已提交站点操作，请在站点页核对".into()
            }
            "catalog" => self.workspace_catalog(&input)?,
            "resources" => {
                let (key, q) = input.split_once(' ').unwrap_or((&input, ""));
                let p = page(key).ok_or("请指定模块")?;
                let mut seen = HashSet::new();
                let rows = self
                    .assistant_resources(p)
                    .into_iter()
                    .filter(|r| {
                        r.label.to_lowercase().contains(&q.to_lowercase())
                            && seen.insert((r.kind.clone(), r.id.clone()))
                    })
                    .take(40)
                    .collect::<Vec<_>>();
                if a.call.is_empty() {
                    table(
                        &["名称".into(), "类型".into(), "ID".into()],
                        &rows
                            .into_iter()
                            .map(|r| vec![r.label, r.kind, r.id])
                            .collect::<Vec<_>>(),
                    )
                } else {
                    json!(rows).to_string()
                }
            }
            "connections" => self
                .connections()
                .iter()
                .map(|c| {
                    format!(
                        "{} [{}] · {} · {}",
                        c.name,
                        c.id,
                        c.label,
                        if c.connected {
                            "已连接"
                        } else {
                            "未连接"
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
            "pin" => {
                if toggle(&input)? {
                    self.state.pinned_connections.insert(id.clone());
                } else {
                    self.state.pinned_connections.remove(id);
                }
                "置顶状态已更新".into()
            }
            "bookmarks" => {
                let local = a.call.is_empty();
                return Ok(Box::new(move || {
                    crate::bookmarks::reference::lookup(&input, local)
                }));
            }
            "image_link" => return Ok(Box::new(move || toolbox_ui::image_link(&input, true))),
            "note" => self
                .state
                .notes
                .iter()
                .find(|n| n.id == *id)
                .ok_or("笔记已移除")?
                .body
                .clone(),
            "create_note" => {
                let key = self.new_note(&input)?;
                return Ok(Box::new(move || Ok(format!("笔记已保存 · {key}"))));
            }
            "delete_note" => {
                self.delete_saved_note(id)?;
                return Ok(Box::new(|| Ok("已删除笔记".into())));
            }
            "append_note" | "replace_note" => {
                let mut n = self
                    .state
                    .notes
                    .iter()
                    .find(|n| n.id == *id)
                    .cloned()
                    .ok_or("笔记已移除")?;
                if op == "replace_note" {
                    n.body = input
                } else {
                    n.body.push('\n');
                    n.body.push_str(&input)
                }
                n.quiet_xml = None;
                self.save_assistant_note(n)?;
                return Ok(Box::new(|| Ok("已保存 Markdown 正文".into())));
            }
            "preferences" => {
                let cfg = &self.state.settings;
                format!(
                    "主题 {} · 布局 {} · 减少动效 {}",
                    cfg.theme, cfg.layout, cfg.reduced_motion
                )
            }
            "theme" | "motion" => {
                if op == "theme" {
                    self.state.settings.theme = input;
                } else {
                    self.state.settings.reduced_motion = toggle(&input)?
                }
                self.apply_appearance(cx);
                format!("已{}", a.preview())
            }
            _ => return self.extra_work(a, cx),
        };
        if a.spec.risk != Risk::Read {
            self.persist();
            if let Some(e) = self.save_error.clone() {
                return Err(format!("本地保存失败 · {e}"));
            }
        }
        Ok(Box::new(move || {
            Ok(if text.is_empty() {
                "无匹配结果".into()
            } else {
                text
            })
        }))
    }
}
#[cfg(test)]
mod tests {
    use super::remote_command;
    #[test]
    fn remote_operands_are_literal() {
        assert!(remote_command("logs", "web; reboot").is_err());
        assert!(remote_command("files", "../../a").is_err());
        assert_eq!(
            remote_command("read_file", "/a'b").unwrap(),
            "head -c 16384 -- '/a'\\''b'"
        );
    }
}
