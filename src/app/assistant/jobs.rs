use super::*;
use crate::net::CommandResult;
use crate::store::{ApiStep, ApiSuite, SshProfile};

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
        return Ok(database::table(&names, &rows));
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
fn parse_request(text: &str) -> Result<ApiStep, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        method: String,
        url: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        headers: String,
        #[serde(default)]
        body: String,
    }
    let r: Request = serde_json::from_str(text).map_err(|_| "请检查请求 JSON")?;
    if !url::Url::parse(&r.url).is_ok_and(|u| {
        matches!(u.scheme(), "https" | "http") && u.username().is_empty() && u.password().is_none()
    }) || !matches!(
        r.method.as_str(),
        "GET" | "HEAD" | "POST" | "PUT" | "DELETE" | "PATCH" | "OPTIONS"
    ) {
        return Err("请使用有效的 HTTP 地址和大写方法".into());
    }
    Ok(ApiStep {
        id: uuid::Uuid::new_v4().to_string(),
        name: if r.name.is_empty() {
            r.method.clone()
        } else {
            r.name
        },
        url: r.url,
        method: r.method,
        headers: r.headers,
        body: r.body,
        scripts_disabled: true,
        ..Default::default()
    })
}
impl GxboardApp {
    pub(super) fn saved_request(&self, id: &str) -> Result<ApiStep, String> {
        let (s, k) = id.split_once('/').ok_or("无效用例 ID")?;
        self.state
            .api_suites
            .iter()
            .find(|a| a.id == s)
            .and_then(|a| a.steps.iter().find(|item| item.id == k))
            .cloned()
            .ok_or("未找到接口用例".into())
    }
    pub(super) fn target_stamp(&self, a: &Action) -> String {
        let id = &a.target.id;
        let source = match a.target.kind.as_str() {
            "database" if a.spec.name == "export_csv" => format!(
                "{:?}{:?}{:?}",
                self.features.db.selected,
                self.features.db.result_columns,
                self.features.db.result_rows
            ),
            "database" => format!("{:?}", self.state.databases.iter().find(|p| p.id == *id)),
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
            "request" => format!(
                "{:?}{}",
                self.saved_request(id),
                self.features.api.workbench.env
            ),
            "suite" => format!(
                "{:?}{}",
                self.state
                    .api_suites
                    .iter()
                    .find(|s| s.id == *id)
                    .map(|s| &s.steps),
                self.features.api.workbench.env
            ),
            "notes" => format!("{:?}", self.state.notes.iter().find(|p| p.id == *id)),
            "software" => format!(
                "{:?}",
                self.catalog
                    .iter()
                    .find(|s| s.id == *id)
                    .map(|s| (&s.active_version, &s.config_path))
            ),
            _ if a.spec.name == "upload_image" => format!("{:?}", self.state.webdav),
            _ if matches!(a.spec.name, "page_action" | "search") => self.page_stamp(),
            _ => id.to_string(),
        };
        digest(&source)
    }
    pub(super) fn work(
        &mut self,
        a: &Action,
        stop: Stop,
        cx: &mut Context<Self>,
    ) -> Result<Work, String> {
        if self.target_stamp(a) != a.stamp {
            return Err("目标或草稿在等待期间已更改，本次未执行".into());
        }
        let op = a.spec.name;
        let id = &a.target.id;
        let input = a.input.clone();
        let text = match op {
            "query" | "sql" | "tables" | "schema" | "redis_keys" | "redis_get" | "redis_delete"
            | "redis_set" => {
                let p = self
                    .state
                    .databases
                    .iter()
                    .find(|p| p.id == *id)
                    .cloned()
                    .ok_or("连接已移除")?;
                return Ok(Box::new(move || database::run(p, op, &input, stop)));
            }
            "result" => {
                let db = &self.features.db;
                if self.stale_rows() {
                    return Err("结果已过期，请重新运行查询".into());
                }
                if db.selected.as_ref() != Some(id) || db.busy {
                    return Err("所选数据库的结果不可用".into());
                }
                database::table(&db.result_columns, &db.result_rows)
            }
            "shell" => {
                return Ok(Box::new(move || {
                    output(crate::remote::powershell(&input, &stop))
                }));
            }
            "screen" | "terminal" => self
                .features
                .studio
                .terminal
                .session_action(id, (op == "terminal").then_some(input.as_str()))?,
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
            "request" | "http" => {
                let step = if op == "http" {
                    parse_request(&input)?
                } else {
                    self.saved_request(id)?
                };
                let mut env = if op == "http" {
                    String::new()
                } else {
                    self.features.api.workbench.env.clone()
                };
                return Ok(Box::new(move || {
                    let run = api_ui::runtime::execute(&step, &mut env, false, None, true);
                    let text = format!(
                        "{}\n{}\n{}",
                        run.summary(),
                        run.problems.join("\n"),
                        run.response.body
                    );
                    if run.ok() { Ok(text) } else { Err(text) }
                }));
            }
            "suite" => {
                let steps = self
                    .state
                    .api_suites
                    .iter()
                    .find(|s| s.id == *id)
                    .ok_or("测试套件已移除")?
                    .steps
                    .clone();
                if steps.is_empty() {
                    return Err("测试套件为空".into());
                }
                let env = self.features.api.workbench.env.clone();
                return Ok(Box::new(move || {
                    let (ok, log) =
                        api_ui::runtime::run_suite(&steps, &env, |_| stop.load(Ordering::Relaxed));
                    if ok { Ok(log) } else { Err(log) }
                }));
            }
            "save_request" => {
                let step = parse_request(&input)?;
                self.state
                    .api_suites
                    .iter_mut()
                    .find(|s| s.id == *id)
                    .ok_or("套件已移除")?
                    .steps
                    .push(step);
                "已添加用例".into()
            }
            "new_suite" => {
                let key = uuid::Uuid::new_v4().to_string();
                self.state.api_suites.push(ApiSuite {
                    id: key.clone(),
                    name: input,
                    ..Default::default()
                });
                format!("套件已创建 · {key}")
            }
            "remove_case" => {
                let (s, k) = id.split_once('/').ok_or("无效用例 ID")?;
                self.state
                    .api_suites
                    .iter_mut()
                    .find(|t| t.id == s)
                    .ok_or("套件已移除")?
                    .steps
                    .retain(|t| t.id != k);
                "用例已删除".into()
            }
            "response" => format!(
                "HTTP {:?}\n{}",
                self.features.api.status, self.features.api.response_body
            ),
            "refresh" => {
                self.refresh_software(cx);
                "已刷新软件状态".into()
            }
            "services" => self
                .catalog
                .iter()
                .map(|s| {
                    format!(
                        "{} [{}] · {} · {}",
                        s.name,
                        s.id,
                        s.version_label(),
                        if s.running { "运行中" } else { "未运行" }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
            "versions" | "service" | "install" | "service_logs" | "service_config" => {
                let sw = self
                    .catalog
                    .iter()
                    .find(|s| s.id == *id)
                    .cloned()
                    .ok_or("软件已移除")?;
                match op {
                    "versions" => sw
                        .versions
                        .iter()
                        .map(|v| {
                            format!("{} {}", v.version, if v.installed { "已安装" } else { "" })
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                    "install" => {
                        if !sw
                            .versions
                            .iter()
                            .any(|v| v.version == input && !v.installed)
                        {
                            return Err("版本不存在或已经安装".into());
                        }
                        self.start_install(id.clone(), input, cx);
                        "已提交安装任务，请在软件页查看进度".into()
                    }
                    "service" => {
                        if !sw.is_service
                            || !matches!(input.as_str(), "start" | "stop")
                            || !sw.versions.iter().any(|v| v.installed && v.active)
                        {
                            return Err("请指定已安装的活动服务以及 start 或 stop".into());
                        }
                        if sw.running == (input == "start") {
                            "已处于指定状态".into()
                        } else {
                            self.toggle_service_running(id, cx);
                            "已提交服务操作，请刷新状态核对结果".into()
                        }
                    }
                    "service_logs" => {
                        return Ok(Box::new(move || {
                            services::tail(
                                &software_runtime::runtime_dir(&sw.id).join("logs/stdout.log"),
                            )
                            .map_err(|e| e.to_string())
                        }));
                    }
                    _ => {
                        return Ok(Box::new(move || {
                            std::fs::read_to_string(software_runtime::config_path(&sw, false)?)
                                .map_err(|e| e.to_string())
                        }));
                    }
                }
            }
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
                    database::table(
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
            "tools" => ai_catalog_ui::tool_links()
                .filter(|(t, _)| input == "*" || t.to_lowercase().contains(&input.to_lowercase()))
                .take(40)
                .map(|(n, url)| format!("{n} · {url}"))
                .collect::<Vec<_>>()
                .join("\n"),
            "favorite" => {
                if toggle(&input)? {
                    self.state.favorite_tools.insert(id.clone());
                } else {
                    self.state.favorite_tools.remove(id);
                }
                "收藏已更新".into()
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
                let key = self.new_note(&input);
                format!("笔记已保存 · {key}")
            }
            "append_note" | "replace_note" | "delete_note" => {
                let current = self.features.notes.selected.as_ref() == Some(id);
                if self.features.notes.syncing
                    || self.features.notes.drafts.contains_key(id)
                    || (current && self.note_dirty())
                {
                    return Err("有尚未保存或同步的内容，请先处理草稿".into());
                }
                if op == "delete_note" {
                    self.state.notes.retain(|v| v.id != *id);
                    if current {
                        self.note_new(cx)
                    }
                    "已删除笔记".into()
                } else {
                    let n = self
                        .state
                        .notes
                        .iter_mut()
                        .find(|n| n.id == *id)
                        .ok_or("笔记已移除")?;
                    if op == "replace_note" {
                        n.body = input
                    } else {
                        n.body.push('\n');
                        n.body.push_str(&input)
                    }
                    n.quiet_xml = None;
                    if current {
                        self.features.forms.note_body = n.body.clone();
                        self.features.notes.rich = None;
                        self.features.notes.quiet_xml = None
                    }
                    "已保存 Markdown 正文".into()
                }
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
                    if !matches!(input.as_str(), "light" | "dark") {
                        return Err("请选择 light 或 dark".into());
                    }
                    self.state.settings.theme = input;
                } else {
                    self.state.settings.reduced_motion = toggle(&input)?
                }
                self.apply_appearance(cx);
                "外观设置已应用".into()
            }
            _ => return self.extra_work(a, stop, cx),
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
    use super::{parse_request, remote_command};
    #[test]
    fn remote_operands_are_literal() {
        assert!(remote_command("logs", "web; reboot").is_err());
        assert!(remote_command("files", "../../a").is_err());
        assert_eq!(
            remote_command("read_file", "/a'b").unwrap(),
            "head -c 16384 -- '/a'\\''b'"
        );
    }
    #[test]
    fn no_scripts_in_ad_hoc_request() {
        assert!(
            parse_request(r#"{"method":"GET","url":"https://example.com","pre_script":"ok"}"#)
                .is_err()
        );
        assert!(parse_request(r#"{"method":"GET","url":"file:///path"}"#).is_err())
    }
}
