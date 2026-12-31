use super::*;

#[derive(Deserialize)]
pub(super) struct FileReport {
    source: String,
    status: String,
}

#[derive(Deserialize)]
pub(super) struct ServiceReport {
    old_pid: u32,
    old_start: String,
    new_pid: Option<u32>,
    checks: Option<BTreeMap<String, bool>>,
}

#[derive(Clone)]
pub(super) struct Service {
    pub(super) record: String,
    pub(super) source: String,
    pub(super) revision: String,
    pub(super) keys: Vec<String>,
    pub(super) pid: u32,
    start: String,
}

pub(super) fn unit_name(source: &str) -> Option<&str> {
    source
        .strip_prefix("/etc/systemd/system/")?
        .strip_suffix(".d/90-qingye-environment.conf")
}

// 日志类型没有值、脚本、文件版本或远端错误字段。失败详情仅在当前窗口显示。
#[derive(Serialize, Deserialize)]
pub(super) struct Record {
    pub(super) id: String,
    pub(super) profile: String,
    pub(super) host: String,
    pub(super) uid: u32,
    pub(super) time: String,
    pub(super) source: String,
    pub(super) summary: String,
    pub(super) result: String,
}

pub(super) enum Job {
    Read(bool),
    Apply(Vec<Edit>),
    Inspect(Service),
    Restart(Service),
}

pub(super) fn grouped(edits: &[Edit]) -> BTreeMap<&str, Vec<&Edit>> {
    let mut groups = BTreeMap::<&str, Vec<&Edit>>::new();
    for edit in edits {
        groups.entry(&edit.source).or_default().push(edit);
    }
    groups
}

fn summary(items: &[&Edit]) -> String {
    items
        .iter()
        .map(|e| {
            let verb = if e.after.is_none() {
                "删除"
            } else if e.before.is_none() {
                "新增"
            } else {
                "修改"
            };
            format!("{verb} {}", e.key)
        })
        .collect::<Vec<_>>()
        .join("、")
}

impl Job {
    fn request(&self, data: &Snapshot) -> Option<serde_json::Value> {
        if data.identity.is_empty() && !matches!(self, Self::Read(_)) {
            return None;
        }
        let mut req = match self {
            Self::Read(scan) => json!({"action":"read", "scan": scan}),
            Self::Apply(edits) => {
                if edits.is_empty() || edits.len() > 32 {
                    return None;
                }
                let mut groups = Vec::new();
                for (source, items) in grouped(edits) {
                    let revision = data.files.get(source)?;
                    if items.iter().any(|e| &e.revision != revision) {
                        return None;
                    }
                    let changes = items
                        .iter()
                        .map(|e| {
                            json!({
                                "key":e.key, "existing":e.before.is_some(), "value":e.after
                            })
                        })
                        .collect::<Vec<_>>();
                    groups.push(json!({"source":source, "revision":revision, "changes":changes}));
                }
                json!({"action":"apply","groups":groups})
            }
            Self::Inspect(s) | Self::Restart(s) => {
                if data.files.get(&s.source) != Some(&s.revision) {
                    return None;
                }
                let restart = matches!(self, Self::Restart(_));
                if restart && (s.pid <= 1 || s.start.is_empty()) {
                    return None;
                }
                json!({"action":if restart {"restart"} else {"inspect"},
                    "source":s.source, "revision":s.revision, "keys":s.keys,
                    "old_pid":s.pid, "old_start":s.start})
            }
        };
        req["identity"] = json!(data.identity);
        Some(req)
    }

    fn records(&self, id: &str, profile: &str, data: &Snapshot) -> Vec<Record> {
        let make = |source: &str, summary| Record {
            id: id.into(),
            profile: profile.into(),
            host: data.host.clone(),
            uid: data.user,
            time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            source: source.into(),
            summary,
            result: "结果待核对，请重新读取".into(),
        };
        match self {
            Self::Apply(edits) => grouped(edits)
                .into_iter()
                .map(|(source, items)| make(source, summary(&items)))
                .collect(),
            Self::Restart(s) => vec![make(
                &s.source,
                format!("重载配置并重启服务 · 原 PID {}", s.pid),
            )],
            _ => vec![],
        }
    }
}

impl Environment {
    fn saved(&mut self, data: &Snapshot, edits: &[Edit], record_id: &str, records: &mut [Record]) {
        self.undo.clear();
        self.failed.clear();
        self.services.clear();
        self.queue.clear();
        for (source, items) in grouped(edits) {
            let result = data
                .reports
                .iter()
                .find(|r| r.source == source)
                .map(|r| r.status.as_str());
            let matched = items.iter().all(|e| {
                let mut found = data
                    .entries
                    .iter()
                    .filter(|d| d.source == source && d.key == e.key);
                let value = found.next();
                found.next().is_none()
                    && match &e.after {
                        Some(v) => value.is_some_and(|d| d.value.as_ref() == Some(v)),
                        None => value.is_none(),
                    }
            });
            let status = if let Some(revision) = data.files.get(source)
                && result == Some("saved")
                && matched
            {
                for e in &items {
                    self.undo.push(Edit {
                        source: source.into(),
                        key: e.key.clone(),
                        revision: revision.clone(),
                        before: e.after.clone(),
                        after: e.before.clone(),
                    });
                }
                if unit_name(source).is_some() {
                    self.services.push(Service {
                        record: record_id.into(),
                        source: source.into(),
                        revision: revision.clone(),
                        keys: items.iter().map(|e| e.key.clone()).collect(),
                        pid: 0,
                        start: String::new(),
                    });
                }
                "配置已保存 · 运行进程未更新"
            } else {
                self.failed.extend(items.iter().map(|e| (**e).clone()));
                match result {
                    Some("denied") => "权限不足，未写入",
                    Some("conflict") => "版本、内容或权限冲突，未写入",
                    _ => "写入结果待核对，不自动重试",
                }
            };
            if let Some(row) = records.iter_mut().find(|r| r.source == source) {
                row.result = status.into();
            }
        }
        self.status = format!(
            "已核对 {} 项，未确认 {} 项 · 已有进程不会自动更新",
            self.undo.len(),
            self.failed.len()
        );
        self.panel = Panel::History;
    }

    fn receive(&mut self, data: Snapshot, job: Job, id: &str, records: &mut [Record]) {
        self.history.clear();
        self.selected = None;
        self.hide_values();
        self.time = chrono::Local::now().format("%H:%M:%S").to_string();
        self.status = data.warnings.join(" · ");
        self.stale = false;
        let reloading_history = matches!(self.panel, Panel::History);
        self.panel = Panel::Browse;
        if self.data.identity != data.identity {
            self.undo.clear();
            self.queue.clear();
            self.services.clear();
            self.failed.clear();
        }
        match job {
            Job::Read(_) => {
                if reloading_history {
                    self.panel = Panel::History;
                }
                self.services
                    .retain(|s| data.files.get(&s.source) == Some(&s.revision));
                if self
                    .undo
                    .iter()
                    .any(|e| data.files.get(&e.source) != Some(&e.revision))
                {
                    self.undo.clear();
                    self.status = "目标文件已变化，不能沿用之前的回退记录".into();
                }
            }
            Job::Apply(edits) => {
                self.saved(&data, &edits, id, records);
                self.processes = false;
            }
            Job::Inspect(mut service) => {
                if let Some(p) = &data.service
                    && data.files.get(&service.source) == Some(&service.revision)
                    && p.old_pid > 1
                    && !p.old_start.is_empty()
                {
                    service.pid = p.old_pid;
                    service.start = p.old_start.clone();
                    self.panel = Panel::Restart(service);
                } else {
                    self.status = "服务进程或配置已变化，请重新读取".into();
                }
            }
            Job::Restart(service) => {
                let mut result = "无法验证新进程，请核对服务状态".to_string();
                if let Some(p) = &data.service
                    && p.old_pid == service.pid
                    && p.old_start == service.start
                    && let Some(pid) = p.new_pid
                    && data.files.get(&service.source) == Some(&service.revision)
                {
                    let checks = service
                        .keys
                        .iter()
                        .map(|k| {
                            let state = match p.checks.as_ref().and_then(|c| c.get(k)) {
                                Some(true) => "已匹配",
                                Some(false) => "仍有差异",
                                None => "无法验证",
                            };
                            format!("{k} {state}")
                        })
                        .collect::<Vec<_>>()
                        .join(" · ");
                    result = format!("当前 PID {pid} · {checks}");
                }
                if let Some(r) = records.first_mut() {
                    r.result = result;
                }
                self.status = "已提交服务操作，核对的是启动环境，不能证明应用读取了变量".into();
                self.services.retain(|s| s.source != service.source);
                self.panel = Panel::History;
            }
        }
        self.data = data;
    }
}

impl GxboardApp {
    pub(super) fn env_records(&self) -> Vec<Record> {
        serde_json::from_str(&self.state.env_history).unwrap_or_default()
    }

    fn store_env_records(&mut self, records: Vec<Record>) {
        if records.is_empty() {
            return;
        }
        let mut all = self.env_records();
        all.retain(|r| r.id != records[0].id);
        all.splice(0..0, records);
        all.truncate(200);
        if let Ok(text) = serde_json::to_string(&all) {
            self.state.env_history = text;
            self.persist();
        }
    }

    pub(super) fn collect_env(&mut self, job: Job, cx: &mut Context<Self>) {
        let ops = &mut self.features.ops;
        let Some(profile) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| {
                Some(&p.id) == ops.selected_ssh.as_ref()
                    && ops.detail.sessions.contains(&p.id)
                    && (p.is_local_config() || matches!(p.kind.as_str(), "" | "ssh"))
            })
            .cloned()
        else {
            return;
        };
        let env = &mut ops.detail.environment;
        if env.running.is_some() {
            return;
        }
        let read = matches!(job, Job::Read(_));
        if !read && env.stale {
            return;
        }
        let Some(request) = job.request(&env.data) else {
            env.status = "目标或版本已变化，请重新读取".into();
            cx.notify();
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        env.running = Some(stop.clone());
        env.attempted = true;
        env.hide_values();
        env.status = match job {
            Job::Apply(_) => "正在按文件保存并重新采集…",
            Job::Inspect(_) => "正在核对服务配置与进程身份…",
            Job::Restart(_) => "正在重新加载配置、重启并验证新进程…",
            Job::Read(true) => "正在扫描可见进程…",
            Job::Read(false) => "正在读取新 SSH 会话…",
        }
        .into();
        let id = uuid::Uuid::new_v4().to_string();
        let identity = env.data.identity.clone();
        // 先记下待核对状态。即使写入中断开连接，历史也不会误报成功或静默丢失。
        self.store_env_records(job.records(
            &id,
            &profile.id,
            &self.features.ops.detail.environment.data,
        ));
        let worker = stop.clone();
        let profile_id = profile.id.clone();
        let task = cx.background_spawn(async move {
            let raw = crate::remote::environment(&profile, request, &worker)?;
            let mut data: Snapshot = serde_json::from_str(&raw).map_err(|_| {
                serde_json::from_str::<serde_json::Value>(&raw)
                    .ok()
                    .and_then(|v| v["error"].as_str().map(str::to_owned))
                    .unwrap_or_else(|| "采集结果不完整，请检查远端 Python 和登录输出".into())
            })?;
            if !read && data.identity != identity {
                return Err("主机或账户已变化".into());
            }
            data.rebuild();
            Ok::<_, String>(data)
        });
        cx.spawn(async move |owner, cx| {
            let result = task.await;
            let _ = owner.update(cx, |a, cx| {
                let mut records: Vec<_> =
                    a.env_records().into_iter().filter(|r| r.id == id).collect();
                let ops = &mut a.features.ops;
                let env = &mut ops.detail.environment;
                if ops.selected_ssh.as_ref() != Some(&profile_id)
                    || !env.running.as_ref().is_some_and(|x| Arc::ptr_eq(x, &stop))
                {
                    return;
                }
                env.running = None;
                if stop.load(Ordering::Relaxed) {
                    env.status = "扫描已取消，保留上次结果".into();
                } else {
                    match result {
                        Err(e) if read => {
                            env.stale = true;
                            env.status = format!("{e} · 快照已过期，请重新读取");
                        }
                        Err(e) => {
                            if let Job::Apply(edits) = job {
                                env.failed = edits;
                                env.queue.clear();
                                env.undo.clear();
                            }
                            env.stale = true;
                            env.panel = Panel::History;
                            env.status = format!("{e} · 请先重新读取，禁止盲目重试");
                        }
                        Ok(data) => env.receive(data, job, &id, &mut records),
                    }
                }
                a.store_env_records(records);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Definition, Edit, Environment, FileReport, Job, Snapshot};

    fn edit(source: &str, key: &str) -> Edit {
        Edit {
            source: source.into(),
            key: key.into(),
            before: Some("old-content".into()),
            after: Some("new-content".into()),
            revision: "rev1".into(),
        }
    }

    #[test]
    fn env_batch_binds_identity_and_versions_but_never_logs_values() {
        let mut snapshot = Snapshot::default();
        let changes = vec![edit("~/.profile", "LANG"), edit("~/.profile", "DEMO")];
        let job = Job::Apply(changes);
        assert!(job.request(&snapshot).is_none());
        snapshot.identity = "host".into();
        snapshot.files.insert("~/.profile".into(), "rev2".into());
        assert!(job.request(&snapshot).is_none());
        snapshot.files.insert("~/.profile".into(), "rev1".into());
        let req = job.request(&snapshot).unwrap();
        assert_eq!(req["identity"], "host");
        assert_eq!(req["groups"].as_array().unwrap().len(), 1);
        assert_eq!(req["groups"][0]["changes"].as_array().unwrap().len(), 2);
        assert!(!req.to_string().contains("old-content"));
        let records = serde_json::to_string(&job.records("id", "profile", &snapshot)).unwrap();
        assert!(records.contains("LANG"));
        assert!(!records.contains("content"));
        assert!(!records.contains("rev1"));
    }

    #[test]
    fn env_rollback_only_includes_successfully_verified_files() {
        let mut env = Environment::default();
        let mut data = Snapshot::default();
        let edits = [edit("~/.profile", "DEMO"), edit("~/.bashrc", "LANG")];
        for e in &edits {
            data.files.insert(e.source.clone(), "rev2".into());
            data.reports.push(FileReport {
                source: e.source.clone(),
                status: "saved".into(),
            });
        }
        data.entries.push(Definition {
            key: "DEMO".into(),
            source: "~/.profile".into(),
            value: Some("new-content".into()),
            line: 1,
        });
        env.saved(&data, &edits, "id", &mut []);
        assert_eq!(env.undo.len(), 1);
        assert_eq!(env.undo[0].revision, "rev2");
        assert_eq!(env.undo[0].after.as_deref(), Some("old-content"));
        assert_eq!(env.failed[0].key, "LANG");
    }
}
