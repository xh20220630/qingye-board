//! 本机和 SSH 主机共用的 TCP 项目面板。
use super::*;
use crate::{
    app::DesktopApp,
    projects::{self as tcp, Category, Change, PortSettings, Row, Snapshot, Target},
    ui::{kit_icon, mini},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

mod view;

enum Confirm {
    Change(Change),
    Discard,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Filter {
    #[default]
    Business,
    Frontend,
    Backend,
    Other,
    Configured,
    Unbound,
    Hidden,
    All,
}

impl Filter {
    const PRIMARY: [Self; 3] = [Self::Business, Self::Frontend, Self::Backend];
    const MORE: [Self; 5] = [
        Self::Other,
        Self::Configured,
        Self::Unbound,
        Self::Hidden,
        Self::All,
    ];

    fn accepts(self, row: &Row) -> bool {
        match self {
            Self::Business => row.category != Category::Hidden,
            Self::Frontend => row.category == Category::Frontend,
            Self::Backend => row.category == Category::Backend,
            Self::Other => row.category == Category::Other,
            Self::Configured => row.project.is_some(),
            Self::Unbound => row.project.is_none(),
            Self::Hidden => row.category == Category::Hidden,
            Self::All => true,
        }
    }

    fn title(self) -> (&'static str, &'static str) {
        match self {
            Self::Business => ("layers", "业务项目"),
            Self::Frontend => ("globe", "前端"),
            Self::Backend => ("server", "后端"),
            Self::Other => ("box", "其他项目"),
            Self::Configured => ("bookmark", "已配置"),
            Self::Unbound => ("link", "未关联"),
            Self::Hidden => ("radio", "其他端口"),
            Self::All => ("list", "全部端口"),
        }
    }
}

#[derive(Default)]
pub(super) struct Projects {
    target: Option<Target>,
    visible: bool,
    data: Snapshot,
    time: String,
    status: String,
    stale: bool,
    running: Option<Arc<AtomicBool>>,
    filter: Filter,
    selected: Option<u16>,
    scroll: UniformListScrollHandle,
    draft: Option<PortSettings>,
    confirm: Option<Confirm>,
}

impl Drop for Projects {
    fn drop(&mut self) {
        if let Some(stop) = &self.running {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

impl Projects {
    fn rows(&self, projects: &[PortSettings], search: &str) -> Vec<Row> {
        self.matches(projects, search)
            .into_iter()
            .filter(|r| self.filter.accepts(r))
            .collect()
    }

    fn matches(&self, projects: &[PortSettings], search: &str) -> Vec<Row> {
        let Some(target) = &self.target else {
            return vec![];
        };
        let query = search.trim().to_lowercase();
        let matches: std::collections::BTreeSet<_> = self
            .data
            .listeners
            .iter()
            .filter(|l| {
                !query.is_empty()
                    && format!(
                        "{} {} {} {} {} {}",
                        l.project_name(),
                        l.name,
                        l.pid,
                        l.ip,
                        l.cwd,
                        l.framework().unwrap_or_default()
                    )
                    .to_lowercase()
                    .contains(&query)
            })
            .map(|l| l.port)
            .collect();
        let mut rows: Vec<_> = self
            .data
            .rows(target, projects)
            .into_iter()
            .filter(|r| {
                let project = r.config(projects);
                let ports = r.ports(projects);
                query.is_empty()
                    || r.category.label().contains(&query)
                    || project.is_some_and(|p| {
                        [&p.name, &p.directory, &p.url]
                            .iter()
                            .any(|s| s.to_lowercase().contains(&query))
                    })
                    || ports
                        .iter()
                        .any(|port| matches.contains(port) || port.to_string().contains(&query))
            })
            .collect();
        rows.sort_by_key(|r| (r.category, r.project.is_none(), r.port));
        rows
    }

    fn selected_row(&self, projects: &[PortSettings]) -> Option<Row> {
        let port = self.selected?;
        self.data
            .rows(self.target.as_ref()?, projects)
            .into_iter()
            .find(|r| r.port == port)
    }

    fn finish(&mut self, mut data: Snapshot, action: Option<&Change>) {
        self.time = chrono::Local::now().format("%H:%M:%S").to_string();
        self.stale = false;
        self.status = std::mem::take(&mut data.message);
        if self.status.is_empty()
            && let Some(action) = action
        {
            let listening = action
                .ports
                .iter()
                .filter(|p| data.listeners.iter().any(|l| l.port == **p))
                .count();
            self.status = match (action.starting(), listening) {
                (true, n) if n == action.ports.len() => "已提交启动命令，配置端口均已监听",
                (true, 0) => "已提交启动命令，尚未检测到监听，稍后请刷新",
                (true, _) => "仅部分端口开始监听，请检查项目配置",
                (false, 0) => "已核对，相关端口已释放",
                (false, _) => "已提交停止请求，仍有端口在监听，请刷新核对",
            }
            .into();
        }
        self.data = data;
    }
}

impl GxboardApp {
    #[cfg(all(test, feature = "workspace-tests"))]
    pub(in crate::app) fn use_empty_project_snapshot(&mut self) {
        let ui = &mut self.features.ops.detail.projects;
        ui.target = Some(Target::Local);
        ui.visible = true;
    }

    fn project_target_for(&self, page: DesktopApp) -> Option<Target> {
        if page == DesktopApp::Projects {
            return Some(Target::Local);
        }
        if page != DesktopApp::Servers {
            return None;
        }
        let ops = &self.features.ops;
        match ops.tab {
            PROJECTS if ops.detail.server_open => self
                .state
                .ssh_profiles
                .iter()
                .find(|p| {
                    ops.selected_ssh.as_ref() == Some(&p.id)
                        && ops.detail.sessions.contains(&p.id)
                        && (p.is_local_config() || matches!(p.kind.as_str(), "" | "ssh"))
                })
                .map(Target::ssh),
            _ => None,
        }
    }

    fn project_target(&self) -> Option<Target> {
        self.project_target_for(self.desktop.page())
            .filter(|target| self.features.ops.detail.projects.target.as_ref() == Some(target))
    }

    pub(super) fn reset_projects(&mut self) {
        // SSH 会话变更不能清空另一个窗口中的本机设置。
        if self.features.ops.detail.projects.target != Some(Target::Local) {
            self.clear_projects();
        }
    }

    fn clear_projects(&mut self) {
        self.features.ops.detail.projects = Projects::default();
        self.features.forms.project_search.clear();
        self.clear_project_fields();
    }

    pub(super) fn prepare_projects(&mut self, cx: &mut Context<Self>) {
        let target = self.project_target_for(self.desktop.page());
        let ui = &mut self.features.ops.detail.projects;
        let Some(target) = target else {
            ui.visible = false;
            ui.confirm = None;
            return;
        };
        if ui.target.as_ref() != Some(&target) {
            // 两个窗口共用编辑字段，切换前台时保留草稿，禁止另一台主机接管表单。
            if ui.draft.is_some() && (ui.target == Some(Target::Local) || target == Target::Local) {
                ui.visible = false;
                ui.confirm = None;
                return;
            }
            self.clear_projects();
            self.features.ops.detail.projects.target = Some(target);
        }
        let ui = &mut self.features.ops.detail.projects;
        if !ui.visible {
            ui.visible = true;
            if ui.draft.is_none() {
                self.load_projects(None, cx);
            }
        }
    }

    fn load_projects(&mut self, action: Option<Change>, cx: &mut Context<Self>) {
        let Some(target) = self.project_target() else {
            return;
        };
        let profile = match &target {
            Target::Local => None,
            Target::Ssh { id, .. } => {
                let Some(profile) = self.state.ssh_profiles.iter().find(|p| p.id == *id) else {
                    return;
                };
                Some(profile.clone())
            }
        };
        let ui = &mut self.features.ops.detail.projects;
        if ui.running.is_some()
            || ui.draft.is_some()
            || ui.target.as_ref() != Some(&target)
            || (ui.stale && action.is_some())
        {
            return;
        }
        // 未设置启动命令的端口在停止后也应可找到，用户可以稍后补充设置。
        let remember = ui
            .selected_row(&self.state.tcp_settings)
            .filter(|r| r.project.is_none() && action.as_ref().is_some_and(|a| a.pid.is_some()))
            .map(|row| {
                let mut record = row.settings(&target, &self.state.tcp_settings, &ui.data);
                if record.name.is_empty()
                    && let Some(l) = ui.data.at(&[row.port]).first()
                {
                    record.name.clone_from(&l.name);
                }
                if record.start.is_empty() {
                    record.directory.clear();
                }
                record
            });
        ui.confirm = None;
        ui.status = match &action {
            None => "正在读取 TCP 监听端口…",
            Some(change) if change.starting() => "正在启动并核对端口…",
            Some(_) => "正在停止并核对端口…",
        }
        .into();
        let token = Arc::new(AtomicBool::new(false));
        ui.running = Some(token.clone());
        let worker = token.clone();
        let task = cx.background_spawn(async move {
            let result = tcp::run(profile.as_ref(), action.as_ref(), &worker);
            (result, action)
        });
        cx.spawn(async move |owner, cx| {
            let (result, action) = task.await;
            let _ = owner.update(cx, |a, cx| {
                let ui = &mut a.features.ops.detail.projects;
                // 同一主机断开再重连也视为新请求，旧连接不能回写结果。
                if !ui.running.as_ref().is_some_and(|t| Arc::ptr_eq(t, &token)) {
                    return;
                }
                ui.running = None;
                if token.load(Ordering::Relaxed) {
                    ui.stale = true;
                    ui.status = if action.is_some() {
                        "已停止等待，操作可能已生效，请刷新核对".into()
                    } else {
                        "已取消刷新，旧数据仅供参考".into()
                    };
                } else {
                    match result {
                        Ok(data) => {
                            let settings = &mut a.state.tcp_settings;
                            let keep = remember.filter(|p| {
                                data.at(&p.ports).is_empty()
                                    && !settings.iter().any(|old| {
                                        old.target == p.target && old.ports.contains(&p.ports[0])
                                    })
                            });
                            let retained = keep.is_some();
                            settings.extend(keep);
                            let changed = data.remember(&target, settings) || retained;
                            ui.finish(data, action.as_ref());
                            if let Some(row) = ui.selected_row(&a.state.tcp_settings) {
                                if !ui.filter.accepts(&row) {
                                    if changed && row.project.is_some() {
                                        ui.filter = Filter::Configured;
                                    } else {
                                        ui.selected = None;
                                    }
                                }
                            } else {
                                ui.selected = None;
                            }
                            if changed {
                                a.persist();
                            }
                        }
                        Err(message) => {
                            ui.stale = true;
                            ui.status = if action.is_some() {
                                format!("{message} · 请刷新核对后再操作")
                            } else {
                                message
                            };
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn filter_projects(&mut self, filter: Filter, cx: &mut Context<Self>) {
        if self.project_input_locked() {
            return;
        }
        self.features.ops.detail.projects.filter = filter;
        self.project_search_changed();
        cx.notify();
    }

    pub(in crate::app) fn project_input_locked(&self) -> bool {
        let ui = &self.features.ops.detail.projects;
        ui.draft.is_some() || ui.confirm.is_some() || self.project_target().is_none()
    }

    pub(in crate::app) fn project_search_changed(&mut self) {
        if self.project_input_locked() {
            return;
        }
        let ui = &mut self.features.ops.detail.projects;
        ui.scroll = Default::default();
        ui.selected = None;
        ui.confirm = None;
    }

    fn clear_project_fields(&mut self) {
        let f = &mut self.features.forms;
        f.project_name.clear();
        f.project_directory.clear();
        f.project_url.clear();
        f.project_start.clear();
        f.project_stop.clear();
        self.features.issues.retain(|(id, _)| {
            !matches!(
                id,
                InputId::ProjectName
                    | InputId::ProjectDirectory
                    | InputId::ProjectUrl
                    | InputId::ProjectStart
                    | InputId::ProjectStop
            )
        });
    }

    fn edit_project(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.project_target() else {
            return;
        };
        let ui = &mut self.features.ops.detail.projects;
        if ui.draft.is_some()
            || ui.confirm.is_some()
            || ui.running.is_some()
            || ui.target.as_ref() != Some(&target)
        {
            return;
        }
        let Some(row) = ui.selected_row(&self.state.tcp_settings) else {
            return;
        };
        let draft = row.settings(&target, &self.state.tcp_settings, &ui.data);
        let f = &mut self.features.forms;
        f.project_name.clone_from(&draft.name);
        f.project_url.clone_from(&draft.url);
        f.project_directory.clone_from(&draft.directory);
        f.project_start.clone_from(&draft.start);
        f.project_stop.clone_from(&draft.stop);
        ui.draft = Some(draft);
        self.features.active_input = Some(InputId::ProjectName);
        cx.notify();
    }

    fn save_project(&mut self, cx: &mut Context<Self>) {
        let Some(mut project) = self.features.ops.detail.projects.draft.clone() else {
            return;
        };
        if self.project_target().as_ref() != Some(&project.target) {
            return;
        }
        let f = &self.features.forms;
        let mut issues = vec![];
        project.name = f.project_name.trim().into();
        let ui = &self.features.ops.detail.projects;
        let settings = &self.state.tcp_settings;
        let Some(row) = ui.selected_row(settings) else {
            return;
        };
        if project.ports.first() != Some(&row.port) {
            return;
        }
        project.directory = match project.target {
            Target::Local => tcp::shell_path(f.project_directory.trim()).into(),
            Target::Ssh { .. } => f.project_directory.trim().into(),
        };
        if !project.directory.is_empty()
            && (project.directory.chars().any(char::is_control)
                || match project.target {
                    Target::Local => !std::path::Path::new(&project.directory).is_absolute(),
                    Target::Ssh { .. } => !project.directory.starts_with('/'),
                })
        {
            issues.push((InputId::ProjectDirectory, "请填写当前主机上的绝对路径"));
        }
        project.url = f.project_url.trim().into();
        if !project.url.is_empty() && !tcp::valid_url(&project.url) {
            issues.push((
                InputId::ProjectUrl,
                "请输入不含账号密码的 HTTP、HTTPS 或 TCP 地址",
            ));
        }
        project.start = f.project_start.trim().into();
        project.stop = f.project_stop.trim().into();
        for (id, command) in [
            (InputId::ProjectStart, &project.start),
            (InputId::ProjectStop, &project.stop),
        ] {
            if command.chars().any(char::is_control) || command.len() > 8000 {
                issues.push((id, "仅支持 8000 字节以内的单行命令"));
            }
        }
        if !self.validate_fields(issues, cx) {
            return;
        }
        let port = project.ports[0];
        let projects = &mut self.state.tcp_settings;
        project.automatic = false;
        let claimed = project.ports.clone();
        let target = project.target.clone();
        if let Some(index) = row.project {
            projects[index] = project;
        } else {
            projects.push(project);
        }
        projects.retain(|p| {
            !p.automatic || p.target != target || !p.ports.iter().any(|port| claimed.contains(port))
        });
        self.persist();
        self.clear_project_fields();
        self.features.forms.project_search.clear();
        let ui = &mut self.features.ops.detail.projects;
        ui.draft = None;
        ui.selected = Some(port);
        ui.scroll = Default::default();
        if let Some(row) = ui.selected_row(&self.state.tcp_settings) {
            ui.filter = if row.category == Category::Hidden {
                Filter::Hidden
            } else if ui.filter.accepts(&row) && ui.filter != Filter::All {
                ui.filter
            } else {
                Filter::Business
            };
            if let Some(index) = ui
                .rows(&self.state.tcp_settings, "")
                .iter()
                .position(|r| r.port == port)
            {
                ui.scroll.scroll_to_item(index, ScrollStrategy::Center);
            }
        }
        if self.save_error.is_none() {
            self.set_toast("端口设置已保存到本机，未执行命令", cx);
        }
        self.load_projects(None, cx);
    }

    fn close_project_detail(&mut self, cx: &mut Context<Self>) {
        if self.project_target().is_none() {
            return;
        }
        let ui = &mut self.features.ops.detail.projects;
        if ui.confirm.take().is_none() {
            if let Some(original) = &ui.draft {
                let f = &self.features.forms;
                if f.project_name != original.name
                    || ui
                        .selected_row(&self.state.tcp_settings)
                        .is_some_and(|row| {
                            row.ports(&self.state.tcp_settings) != original.ports
                                || row
                                    .config(&self.state.tcp_settings)
                                    .and_then(|p| p.category)
                                    != original.category
                        })
                    || f.project_url != original.url
                    || f.project_directory != original.directory
                    || f.project_start != original.start
                    || f.project_stop != original.stop
                {
                    ui.confirm = Some(Confirm::Discard);
                } else {
                    ui.draft = None;
                    self.clear_project_fields();
                }
            } else {
                ui.selected = None;
            }
        }
        self.features.studio.refocus = true;
        cx.notify();
    }

    fn confirm_project(&mut self, cx: &mut Context<Self>) {
        let target = self.project_target();
        let ui = &mut self.features.ops.detail.projects;
        if target.is_none() || target != ui.target {
            return;
        }
        match ui.confirm.take() {
            Some(Confirm::Change(action)) => self.load_projects(Some(action), cx),
            Some(Confirm::Discard) => {
                ui.draft = None;
                self.clear_project_fields();
            }
            None => {}
        }
        cx.notify();
    }

    pub(in crate::app) fn open_project_match(&mut self, cx: &mut Context<Self>) {
        if self.project_input_locked() {
            return;
        }
        let ui = &mut self.features.ops.detail.projects;
        let rows = ui.rows(
            &self.state.tcp_settings,
            &self.features.forms.project_search,
        );
        if let Some(first) = rows.first() {
            ui.selected = Some(first.port);
            ui.scroll.scroll_to_item(0, ScrollStrategy::Top);
            self.features.studio.refocus = true;
            cx.notify();
        }
    }

    pub(in crate::app) fn project_keys(
        &mut self,
        event: &KeyDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.project_target().is_none() {
            return false;
        }
        let key = &event.keystroke;
        let ui = &mut self.features.ops.detail.projects;
        if key.key == "escape" && (ui.selected.is_some() || ui.draft.is_some()) {
            self.close_project_detail(cx);
        } else if ui.confirm.is_some() {
            return false;
        } else if ui.draft.is_some() {
            if !key.modifiers.control || key.key != "s" {
                return false;
            }
            self.save_project(cx);
        } else if key.key == "f5" {
            self.load_projects(None, cx);
        } else if self.focus_handle.is_focused(window)
            && matches!(key.key.as_str(), "up" | "down" | "enter")
            && key.modifiers == Modifiers::default()
        {
            if key.key == "enter" && ui.selected.is_some() {
                return false;
            }
            let rows = ui.rows(
                &self.state.tcp_settings,
                &self.features.forms.project_search,
            );
            if rows.is_empty() {
                return false;
            }
            let index = rows
                .iter()
                .position(|r| Some(r.port) == ui.selected)
                .map_or(0, |i| {
                    if key.key == "up" {
                        i.saturating_sub(1)
                    } else {
                        (i + 1).min(rows.len() - 1)
                    }
                });
            ui.selected = Some(rows[index].port);
            ui.scroll.scroll_to_item(index, ScrollStrategy::Center);
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Category, Change, Filter, Projects, Snapshot, Target};

    fn sample() -> Snapshot {
        serde_json::from_value(serde_json::json!({
            "identity": "demo",
            "listeners": [
                {"ip":"127.0.0.1","port":8080,"pid":1234,"birth":20,"name":"node","hint":"Vite","can_stop":true},
                {"ip":"::","port":3000,"pid":2345,"birth":22,"name":"api","can_stop":true}
            ]
        }))
        .unwrap()
    }

    #[cfg(feature = "workspace-tests")]
    #[gpui::test]
    fn overlapping_project_windows_cannot_take_over_each_others_drafts(
        cx: &mut gpui::TestAppContext,
    ) {
        use super::{DesktopApp, GxboardApp, PROJECTS, SshProfile};
        use gpui::AppContext;
        for (owner, other) in [
            (DesktopApp::Projects, DesktopApp::Servers),
            (DesktopApp::Servers, DesktopApp::Projects),
        ] {
            let _board = cx.new(|cx| {
                let mut app =
                    GxboardApp::from_workspace(Default::default(), Default::default(), cx);
                let profile = SshProfile {
                    id: "demo".into(),
                    host: "example.invalid".into(),
                    ..Default::default()
                };
                let ops = &mut app.features.ops;
                ops.selected_ssh = Some(profile.id.clone());
                ops.detail.sessions.push(profile.id.clone());
                ops.tab = PROJECTS;
                ops.detail.server_open = true;
                app.state.ssh_profiles.push(profile);
                app.desktop.activate(owner);
                let target = app.project_target_for(owner).unwrap();
                let ui = &mut app.features.ops.detail.projects;
                ui.target = Some(target.clone());
                ui.data = sample();
                ui.selected = Some(8080);
                ui.visible = true;
                app.edit_project(cx);
                app.features.forms.project_name = "尚未保存".into();

                app.desktop.activate(other);
                if owner == DesktopApp::Projects {
                    app.reset_projects();
                }
                app.prepare_projects(cx);
                assert!(app.project_target().is_none() && app.project_input_locked());
                app.close_project_detail(cx);
                app.open_project_match(cx);
                let ui = &app.features.ops.detail.projects;
                assert!(ui.draft.is_some() && ui.confirm.is_none() && ui.running.is_none());
                assert_eq!(ui.selected, Some(8080));

                app.desktop.activate(owner);
                app.prepare_projects(cx);
                assert_eq!(app.project_target(), Some(target));
                assert_eq!(app.features.forms.project_name, "尚未保存");
                app
            });
        }
    }

    #[test]
    fn filters_use_process_metadata_and_settings_but_skip_commands() {
        let mut ui = Projects::default();
        ui.target = Some(Target::Local);
        ui.finish(sample(), None);
        let row = ui.rows(&[], "8080")[0];
        let mut settings = row.settings(&Target::Local, &[], &ui.data);
        settings.directory = "D:\\sample ui".into();
        settings.start = "private-command".into();
        let settings = vec![settings];
        assert_eq!(ui.rows(&settings, "1234")[0].port, 8080);
        assert_eq!(ui.rows(&settings, "SAMPLE UI")[0].port, 8080);
        assert!(ui.rows(&settings, "private-command").is_empty());
        ui.filter = Filter::Unbound;
        assert_eq!(ui.rows(&settings, "")[0].port, 3000);
        ui.filter = Filter::Configured;
        assert_eq!(ui.rows(&settings, "")[0].port, 8080);
        assert!(ui.rows(&settings, "api").is_empty());
    }

    #[test]
    fn default_panel_hides_applications_and_shows_configured_services() {
        let mut ui = Projects::default();
        ui.target = Some(Target::Local);
        let mut data = sample();
        data.listeners[1].name = "QQ.exe".into();
        let mut backend = data.listeners[1].clone();
        backend.port = 5001;
        backend.name = "python.exe".into();
        data.listeners.push(backend);
        ui.finish(data, None);
        let ports = |ui: &Projects| ui.rows(&[], "").iter().map(|r| r.port).collect::<Vec<_>>();
        assert_eq!(ports(&ui), [8080, 5001]);
        assert_eq!(ui.rows(&[], "vite")[0].port, 8080);
        assert!(ui.rows(&[], "qq").is_empty());
        ui.filter = Filter::Frontend;
        assert_eq!(ports(&ui), [8080]);
        ui.filter = Filter::Backend;
        assert_eq!(ports(&ui), [5001]);
        ui.filter = Filter::All;
        assert_eq!(ports(&ui), [8080, 5001, 3000]);
        ui.filter = Filter::Hidden;
        assert_eq!(ports(&ui), [3000]);
        let mut project = ui.rows(&[], "qq")[0].settings(&Target::Local, &[], &ui.data);
        ui.filter = Filter::Business;
        assert_eq!(
            ui.rows(std::slice::from_ref(&project), "")[2].category,
            Category::Other
        );
        project.category = Some(Category::Backend);
        ui.filter = Filter::Backend;
        assert_eq!(ui.rows(&[project], "qq")[0].port, 3000);
    }

    #[test]
    fn an_accepted_command_is_not_a_listening_service() {
        let mut ui = Projects::default();
        let data = sample();
        let row = data.rows(&Target::Local, &[])[0];
        let mut binding = row.settings(&Target::Local, &[], &data);
        binding.start = "start".into();
        binding.ports.push(8080);
        let start = Change::new(&Snapshot::default(), &binding.ports, Some(&binding)).unwrap();
        ui.finish(Snapshot::default(), Some(&start));
        assert!(ui.status.contains("尚未"));
        let mut incoming = sample();
        incoming.listeners.pop();
        ui.finish(incoming, Some(&start));
        assert!(ui.status.contains("部分"));
        ui.finish(sample(), Some(&start));
        assert!(ui.status.contains("均已监听"));
    }
}
