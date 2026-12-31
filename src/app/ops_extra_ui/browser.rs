use super::listing::{self, Entry, join, parent, safe};
use super::*;
use crate::app::menus::command;
use crate::app::{kit_icon, studio::mini};
use gpui_component::{Disableable, ElementExt, menu::ContextMenuExt, tooltip::Tooltip};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Instant;

const CACHE_LIMIT: usize = 32;
const FRESH_FOR: Duration = Duration::from_secs(10);

struct CachedDirectory {
    path: String,
    entries: Arc<[Entry]>,
    updated: Instant,
}

#[derive(Default)]
pub(in crate::app) struct Browser {
    pending_path: Option<String>,
    failed_path: Option<String>,
    path: String,
    home: Option<String>,
    entries: Arc<[Entry]>,
    cache: VecDeque<CachedDirectory>,
    session: Option<crate::remote::DirectorySession>,
    request: Option<Arc<str>>,
    filter: String,
    auto_refresh: Option<gpui::Task<()>>,
    folders: BTreeMap<String, Vec<String>>,
    expanded: BTreeSet<String>,
    selected: Option<usize>,
    hidden: bool,
    tree_visible: Option<bool>,
    width: f32,
    tree_width: Option<f32>,
    resizing: Option<(Pixels, f32)>,
    sort_size: bool,
    descending: bool,
    task: Option<Task>,
    editing_path: bool,
    error: Option<String>,
    scroll: UniformListScrollHandle,
}

#[derive(Clone, Copy, PartialEq)]
enum Task {
    Folder,
    Rename,
    Permissions,
    Upload,
    UploadFolder,
    Download,
    Delete,
}

impl Task {
    fn title(self) -> &'static str {
        match self {
            Self::Folder => "新建目录",
            Self::Rename => "重命名",
            Self::Permissions => "修改权限",
            Self::Upload => "上传文件",
            Self::UploadFolder => "上传目录",
            Self::Download => "下载",
            Self::Delete => "删除",
        }
    }
}

impl Browser {
    pub(in crate::app) fn reset_filter(&mut self) {
        self.selected = None;
        self.task = None;
        self.scroll = Default::default();
    }

    fn selected(&self) -> Option<&Entry> {
        self.entries.get(self.selected?)
    }
    pub(in crate::app) fn selected_path(&self) -> Option<String> {
        let name = &self.selected()?.name;
        safe(name).then(|| join(&self.path, name))
    }

    fn remember(&mut self, path: String, entries: Arc<[Entry]>) {
        self.cache.retain(|item| item.path != path);
        self.cache.push_front(CachedDirectory {
            path,
            entries,
            updated: Instant::now(),
        });
        if self.cache.len() > CACHE_LIMIT
            && let Some(old) = self.cache.pop_back()
        {
            self.folders.remove(&old.path);
            self.expanded.remove(&old.path);
        }
    }

    fn invalidate(&mut self, path: &str, subtree: &str) {
        let subtree = subtree.trim_end_matches('/');
        let affected = |p: &str| {
            p == subtree
                || p.strip_prefix(subtree)
                    .is_some_and(|rest| rest.starts_with('/'))
        };
        self.cache
            .retain(|item| item.path != path && !affected(&item.path));
        self.folders.retain(|p, _| !affected(p));
        self.expanded.retain(|p| !affected(p));
        if self.path == path || affected(&self.path) {
            self.pause_refresh();
        }
    }

    pub(super) fn pause_refresh(&mut self) {
        if self.pending_path.is_none() {
            self.request = None;
        }
    }

    fn display_cached(&mut self, path: &str) -> bool {
        let Some(index) = self.cache.iter().position(|item| item.path == path) else {
            return false;
        };
        let item = self.cache.remove(index).unwrap();
        let fresh = item.updated.elapsed() < FRESH_FOR;
        if self.path != path {
            self.load(item.path.clone(), item.entries.clone());
        }
        self.cache.push_front(item);
        fresh
    }

    fn load(&mut self, path: String, entries: Arc<[Entry]>) {
        self.folders.insert(
            path.clone(),
            entries
                .iter()
                .filter(|e| e.dir() && safe(&e.name))
                .map(|e| e.name.clone())
                .collect(),
        );
        let mut cursor = "/".to_string();
        if self.path != path {
            self.expanded.insert(cursor.clone());
        }
        for segment in path.split('/').filter(|s| !s.is_empty()) {
            let children = self.folders.entry(cursor.clone()).or_default();
            if !children.iter().any(|n| n == segment) {
                children.push(segment.into())
            }
            cursor = join(&cursor, segment);
            if self.path != path {
                self.expanded.insert(cursor.clone());
            }
        }
        if self.path == path {
            self.selected = self.selected().and_then(|old| {
                entries
                    .iter()
                    .position(|e| e.name == old.name && e.dir() == old.dir())
            });
            self.entries = entries;
            return;
        }
        self.entries = entries;
        self.path = path;
        self.selected = None;
        self.task = None;
        self.editing_path = false;
        self.scroll = Default::default();
    }

    fn tree(&self, path: &str, depth: usize, rows: &mut Vec<(String, usize)>) {
        rows.push((path.into(), depth));
        if depth >= 64 || !self.expanded.contains(path) {
            return;
        }
        if let Some(children) = self.folders.get(path) {
            for name in children {
                let child = join(path, name);
                if self.hidden
                    || !name.starts_with('.')
                    || self.path == child
                    || self.path.starts_with(&format!("{child}/"))
                {
                    self.tree(&child, depth + 1, rows)
                }
            }
        }
    }
}

impl crate::app::state::OpsUi {
    pub(super) fn invalidate_files(&mut self, id: &str, path: &str, subtree: &str) {
        if self.selected_ssh.as_deref() == Some(id) {
            self.browser.invalidate(path, subtree);
        } else if let Some(browser) = self.parked_browsers.get_mut(id) {
            browser.invalidate(path, subtree);
        }
    }
}

impl GxboardApp {
    pub(in crate::app) fn switch_file_browser(&mut self, id: &str) {
        let ops = &mut self.features.ops;
        if let Some(current) = &ops.selected_ssh
            && ops.detail.sessions.contains(current)
        {
            let mut browser = std::mem::take(&mut ops.browser);
            browser.task = None;
            browser.editing_path = false;
            browser.resizing = None;
            browser.filter = std::mem::take(&mut self.features.forms.sftp_filter);
            ops.parked_browsers.insert(current.clone(), browser);
        }
        self.reset_file_browser();
        let ops = &mut self.features.ops;
        if let Some(mut browser) = ops.parked_browsers.remove(id) {
            self.features.forms.sftp_remote = browser.path.clone();
            self.features.forms.sftp_filter = std::mem::take(&mut browser.filter);
            ops.browser = browser;
        }
    }

    pub(in crate::app) fn reset_file_browser(&mut self) {
        let ops = &mut self.features.ops;
        let forms = &mut self.features.forms;
        if let Some(key) = ops.editing_file.take()
            && forms.sftp_text != ops.edit_original
        {
            ops.file_drafts.insert(
                key,
                (
                    std::mem::take(&mut ops.edit_original),
                    std::mem::take(&mut forms.sftp_text),
                ),
            );
        }
        ops.detail.files = false;
        ops.file_generation = ops.file_generation.wrapping_add(1);
        ops.browser = Default::default();
        ops.transfer_confirmation = None;
        ops.sftp_status.clear();
        ops.edit_original.clear();
        forms.sftp_text.clear();
        forms.sftp_filter.clear();
        forms.sftp_remote.clear();
        forms.sftp_target.clear();
        forms.sftp_local.clear();
    }

    pub(in crate::app) fn preload_files(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| Some(&p.id) == self.features.ops.selected_ssh.as_ref())
        else {
            return;
        };
        if profile.kind != "ssh-tunnel" && !profile.options.get("sftp").is_some_and(|v| v == "0") {
            let path = profile
                .options
                .get("sftp_path")
                .cloned()
                .unwrap_or_default();
            self.read_directory(path.trim().into(), false, cx);
        }
    }

    pub(in crate::app) fn show_files(&mut self, cx: &mut Context<Self>) {
        let b = &self.features.ops.browser;
        if b.request.is_none() && b.task.is_none() && self.features.ops.editing_file.is_none() {
            if b.path.is_empty() {
                self.preload_files(cx);
            } else if b.failed_path.is_none() {
                self.browse(b.path.clone(), cx);
            }
        }
        cx.notify();
    }

    pub(in crate::app) fn visit_path(&mut self, cx: &mut Context<Self>) {
        let path = self.features.forms.sftp_remote.trim();
        let current = &self.features.ops.browser.path;
        let destination = if !current.is_empty() && !path.is_empty() && !path.starts_with('/') {
            join(current, path)
        } else {
            path.into()
        };
        self.browse(destination, cx);
    }

    fn browse(&mut self, path: String, cx: &mut Context<Self>) {
        if self.features.ops.sftp_running || self.features.ops.editing_file.is_some() {
            return;
        }
        self.read_directory(path, false, cx);
    }

    fn read_directory(&mut self, mut path: String, force: bool, cx: &mut Context<Self>) {
        if path.is_empty() {
            path.push('.');
        }
        if !safe(&path) {
            self.features.ops.browser.request = None;
            self.features.ops.browser.pending_path = None;
            self.features.ops.browser.failed_path = Some(path);
            self.features.ops.browser.error = Some("路径含有不支持的字符".into());
            cx.notify();
            return;
        }
        let ops = &mut self.features.ops;
        let Some(id) = ops
            .selected_ssh
            .clone()
            .filter(|id| ops.detail.sessions.contains(id))
        else {
            return;
        };
        let b = &mut ops.browser;
        if b.request.as_deref() == Some(&path) {
            return;
        }
        if b.session.is_none() {
            let Some(profile) = self.state.ssh_profiles.iter().find(|p| p.id == id) else {
                return;
            };
            match crate::remote::DirectorySession::new(profile.clone()) {
                Ok(session) => b.session = Some(session),
                Err(e) => {
                    b.failed_path = Some(path);
                    b.error = Some(e);
                    cx.notify();
                    return;
                }
            }
        }
        let previous = b.path.clone();
        if previous != path {
            b.task = None;
            ops.transfer_confirmation = None;
        }
        b.request = None;
        b.pending_path = None;
        b.failed_path = None;
        b.error = None;
        ops.sftp_status.clear();
        let fresh = b.display_cached(&path);
        if b.path != previous {
            self.features.forms.sftp_filter.clear();
            ops.transfer_confirmation = None;
        }
        if b.path == path {
            if !b.editing_path || previous != path {
                self.features.forms.sftp_remote = path.clone();
            }
        } else {
            b.pending_path = Some(path.clone());
        }
        cx.notify();
        if fresh && !force {
            return;
        }
        let initial =
            b.path.is_empty() && (path == "." || path == self.features.forms.ssh_path.trim());
        let request: Arc<str> = Arc::from(path.as_str());
        b.request = Some(request.clone());
        let read = b.session.as_ref().unwrap().read(path);
        let job = cx.background_spawn(async move {
            let (path, files) = read.await?;
            listing::entries(&path, files).map(|entries| (path, Arc::<[Entry]>::from(entries)))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |a, cx| {
                let ops = &mut a.features.ops;
                let active = ops.selected_ssh.as_ref() == Some(&id);
                let b = if active {
                    &mut ops.browser
                } else if let Some(b) = ops.parked_browsers.get_mut(&id) {
                    b
                } else {
                    return;
                };
                // A newer navigation or a reconnected server owns a different request.
                if !b.request.as_ref().is_some_and(|r| Arc::ptr_eq(r, &request)) {
                    return;
                }
                b.request = None;
                let pending = b.pending_path.take();
                match result {
                    Ok((path, entries)) => {
                        if initial {
                            b.home = Some(path.clone());
                        }
                        b.remember(path.clone(), entries.clone());
                        if b.path != path {
                            b.filter.clear();
                            if active {
                                a.features.forms.sftp_filter.clear();
                                a.features.forms.sftp_remote = path.clone();
                                ops.transfer_confirmation = None;
                            }
                        }
                        b.load(path, entries);
                    }
                    Err(e) => {
                        b.error = Some(if pending.is_none() {
                            format!("刷新失败，正在显示缓存 · {e}")
                        } else {
                            e
                        });
                        b.failed_path = pending;
                    }
                }
                if active {
                    cx.notify();
                }
            });
        })
        .detach()
    }

    fn toggle_directory_refresh(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let id = self.features.ops.selected_ssh.clone();
        self.features.ops.browser.auto_refresh = enabled.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(FRESH_FOR).await;
                    if this
                        .update(cx, |app, cx| {
                            let ops = &app.features.ops;
                            let b = &ops.browser;
                            if app.route == crate::app::Route::Ops
                                // 返回网格只暂停轮询，保留会话的刷新偏好和任务句柄。
                                && ops.detail.server_open
                                && ops.tab == 0
                                && ops.detail.files
                                && ops.selected_ssh == id
                                && ops.editing_file.is_none()
                                && !ops.sftp_running
                                && b.request.is_none()
                                && b.failed_path.is_none()
                                && b.task.is_none()
                                && !b.editing_path
                                && !b.path.is_empty()
                            {
                                app.read_directory(b.path.clone(), true, cx);
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
        });
        cx.notify();
    }

    fn begin_task(&mut self, task: Task, cx: &mut Context<Self>) {
        let ops = &mut self.features.ops;
        if ops.sftp_running || ops.browser.path.is_empty() {
            return;
        }
        ops.browser.pause_refresh();
        ops.browser.task = Some(task);
        ops.browser.error = None;
        ops.transfer_confirmation = None;
        ops.sftp_status.clear();
        self.features.forms.sftp_target = if task == Task::Rename {
            ops.browser
                .selected()
                .map(|e| e.name.clone())
                .unwrap_or_default()
        } else {
            String::new()
        };
        self.features.forms.sftp_local.clear();
        self.features.active_input = Some(
            if matches!(task, Task::Download | Task::Upload | Task::UploadFolder) {
                InputId::SftpLocal
            } else {
                InputId::SftpTarget
            },
        );
        cx.notify();
    }

    fn pick_transfer(&mut self, cx: &mut Context<Self>) {
        let b = &self.features.ops.browser;
        let Some(task) = b.task else { return };
        let id = self.features.ops.selected_ssh.clone();
        let path = b.path.clone();
        let selected = b.selected_path();
        let file = task == Task::Upload;
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: file,
            directories: !file,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = dialog.await
                && let Some(p) = paths.first()
            {
                let _ = this.update(cx, |a, cx| {
                    let b = &a.features.ops.browser;
                    if id == a.features.ops.selected_ssh
                        && b.task == Some(task)
                        && path == b.path
                        && selected == b.selected_path()
                    {
                        a.features.forms.sftp_local = p.display().to_string();
                        cx.notify();
                    }
                });
            }
        })
        .detach()
    }

    pub(in crate::app) fn run_task(&mut self, cx: &mut Context<Self>) {
        let ops = &self.features.ops;
        let b = &ops.browser;
        let Some(task) = b.task else { return };
        if ops.sftp_running {
            return;
        }
        let Some(profile) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| Some(&p.id) == ops.selected_ssh.as_ref())
            .cloned()
        else {
            return;
        };
        let id = profile.id.clone();
        let generation = ops.file_generation;
        let path = b.path.clone();
        let target = self.features.forms.sftp_target.trim();
        let local = PathBuf::from(self.features.forms.sftp_local.trim());
        let dest = |name: &str| safe(name) && !name.contains('/') && !matches!(name, "." | "..");
        let remote = b.selected_path().unwrap_or_default();
        let directory = b.selected().is_some_and(Entry::dir);
        let (command, subject) = match task {
            Task::Upload | Task::UploadFolder => {
                let folder = task == Task::UploadFolder;
                let src = quote_batch_path(&local.display().to_string());
                let name = local.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !safe(&src)
                    || !dest(name)
                    || !local.is_absolute()
                    || !(if folder {
                        local.is_dir()
                    } else {
                        local.is_file()
                    })
                {
                    self.set_toast("请选择有效的本地文件或目录", cx);
                    return;
                }
                let flag = if folder { "-r " } else { "" };
                (format!("put {flag}\"{src}\" \"{path}\""), join(&path, name))
            }
            Task::Folder if dest(target) => {
                let dir = join(&path, target);
                (format!("mkdir \"{dir}\""), dir)
            }
            Task::Folder => {
                self.set_toast("请输入有效的目录名称", cx);
                return;
            }
            _ if remote.is_empty() => {
                self.set_toast("请选择路径有效的文件或目录", cx);
                return;
            }
            Task::Download => {
                let name = &b.selected().unwrap().name;
                let dst = local.join(name);
                if dst.is_dir() {
                    self.set_toast("目标目录已存在，请选择其他下载位置", cx);
                    return;
                }
                let out = quote_batch_path(&dst.display().to_string());
                if !local.is_absolute()
                    || !local.is_dir()
                    || !safe(&out)
                    || name.contains([':', '<', '>', '|'])
                    || name.ends_with('.')
                {
                    self.set_toast("请选择本地目录并检查文件名", cx);
                    return;
                }
                let flag = if directory { "-r " } else { "" };
                (format!("get {flag}\"{remote}\" \"{out}\""), out)
            }
            Task::Rename if dest(target) => (
                format!("rename \"{remote}\" \"{}\"", join(&path, target)),
                remote,
            ),
            Task::Permissions
                if (3..=4).contains(&target.len())
                    && target.chars().all(|c| matches!(c, '0'..='7')) =>
            {
                (format!("chmod {target} \"{remote}\""), remote)
            }
            Task::Delete => {
                let op = if directory { "rmdir" } else { "rm" };
                (format!("{op} \"{remote}\""), remote)
            }
            _ => {
                self.set_toast("请检查名称或八进制权限值", cx);
                return;
            }
        };
        let label = task.title();
        let overwrite = match task {
            Task::Download => std::path::Path::new(&subject).exists(),
            Task::Upload | Task::UploadFolder => {
                b.entries.iter().any(|e| join(&path, &e.name) == subject)
            }
            _ => false,
        };
        let warning = if overwrite {
            "，可能覆盖同名内容"
        } else {
            ""
        };
        if (!matches!(task, Task::Folder | Task::Download) || overwrite)
            && !self.confirm_transfer(
                format!("{id}:{command}"),
                format!("{label} · {subject}{warning}"),
                cx,
            )
        {
            return;
        }
        let ops = &mut self.features.ops;
        ops.sftp_running = true;
        ops.browser.error = None;
        ops.sftp_status = format!("正在{label}…");
        cx.notify();
        let job = cx.background_spawn(async move {
            crate::remote::sftp(&profile, &format!("{command}\n"), 180)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |a, cx| {
                let ops = &mut a.features.ops;
                ops.sftp_running = false;
                if task != Task::Download {
                    ops.invalidate_files(&id, &path, &subject);
                }
                if ops.selected_ssh.as_ref() == Some(&id)
                    && ops.detail.sessions.contains(&id)
                    && ops.file_generation == generation
                    && ops.browser.path == path
                {
                    if result.code == Some(0) {
                        ops.browser.task = None;
                        ops.sftp_status = format!("{label}完成 · {} ms", result.elapsed_ms);
                        a.set_toast(format!("{label}完成 · {subject}"), cx);
                        if task != Task::Download {
                            a.read_directory(path, true, cx)
                        }
                    } else {
                        ops.sftp_status = format!("{label}失败");
                        ops.browser.error = Some(sftp_result_text(result));
                    }
                } else if ops.detail.files {
                    a.show_files(cx)
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_entry(&mut self, cx: &mut Context<Self>) {
        let b = &self.features.ops.browser;
        let Some(path) = b.selected_path() else {
            self.set_toast("不支持此文件名", cx);
            return;
        };
        let item = b.selected().unwrap();
        if item.dir() || item.link() {
            self.browse(path, cx)
        } else if item.mode.starts_with('-') && item.size <= 2 * 1024 * 1024 {
            self.edit_sftp(false, cx)
        } else {
            self.set_toast("仅支持打开 2 MiB 以内的普通文本文件", cx)
        }
    }

    fn file_row(&self, index: usize, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let b = &self.features.ops.browser;
        let Some(item) = b.entries.get(index) else {
            return div().into_any_element();
        };
        let selected = b.selected == Some(index);
        let (symbol, color) = if item.dir() {
            // 文件类型共用资源色，图标轮廓同时区分目录、压缩包和代码文件。
            ("folder", tone(3))
        } else if item.link() {
            ("file-symlink", accent_color())
        } else {
            match item
                .name
                .rsplit('.')
                .next()
                .unwrap_or("")
                .to_lowercase()
                .as_str()
            {
                "rs" | "js" | "ts" | "html" | "sh" | "py" | "css" => ("file-code", tone(0)),
                "zip" | "gz" | "tar" | "7z" => ("file-archive", tone(4)),
                "jpg" | "png" | "gif" | "svg" | "webp" => ("file-image", tone(1)),
                "json" | "toml" | "yaml" | "yml" | "conf" | "ini" => ("file-cog", tone(5)),
                _ => ("file-text", fg_secondary()),
            }
        };
        let owner = cx.weak_entity();
        let folder_shell = item
            .dir()
            .then(|| self.shell_target(Some(&item.name)))
            .flatten();
        let open_label = if item.dir() || item.link() {
            "打开目录"
        } else {
            "编辑文本"
        };
        let name = row()
            .flex_1()
            .gap_2()
            .child(kit_icon(symbol, 16., color).flex_none())
            .child(
                label(item.name.clone()).text_color(if item.name.starts_with('.') {
                    fg_secondary()
                } else {
                    fg_color()
                }),
            );
        let tip = item.name.clone();
        file_columns(
            width,
            name,
            item.bytes(),
            item.modified.clone(),
            div().font_family(MONO).child(item.mode.clone()),
        )
        .id(("file", index))
        .h(px(35.))
        .border_b_1()
        .border_color(border_soft())
        .cursor_pointer()
        .when(selected, |d| d.bg(primary_soft()))
        .when(!selected, |d| d.hover(|d| d.bg(hover_fill())))
        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
        .on_click(cx.listener(move |a, e: &ClickEvent, _, cx| {
            let ops = &mut a.features.ops;
            if ops.sftp_running {
                return;
            }
            ops.browser.selected = Some(index);
            ops.browser.task = None;
            ops.browser.error = None;
            ops.transfer_confirmation = None;
            ops.sftp_status.clear();
            if e.click_count() == 2 {
                a.open_entry(cx)
            }
            cx.notify()
        }))
        .context_menu(move |m, _, cx| {
            let _ = owner.update(cx, |a, cx| {
                let ops = &mut a.features.ops;
                if !ops.sftp_running {
                    ops.browser.selected = Some(index);
                    ops.browser.task = None;
                    ops.transfer_confirmation = None;
                    cx.notify();
                }
            });
            let mut m = m.item(command(&owner, "folder-open", open_label, |a, cx| {
                a.open_entry(cx)
            }));
            if let Some((host, path)) = folder_shell.clone() {
                m = m.item(command(
                    &owner,
                    "square-terminal",
                    "在此目录打开终端",
                    move |app, cx| app.open_folder_shell(&host, &path, cx),
                ));
            }
            for (icon, task) in [
                ("download", Task::Download),
                ("pencil", Task::Rename),
                ("shield", Task::Permissions),
                ("trash", Task::Delete),
            ] {
                m = m.item(command(&owner, icon, task.title(), move |a, cx| {
                    a.begin_task(task, cx)
                }));
            }
            m
        })
        .into_any_element()
    }

    fn directory_tree(&self, cx: &mut Context<Self>) -> AnyElement {
        let b = &self.features.ops.browser;
        let mut rows = Vec::new();
        b.tree("/", 0, &mut rows);
        uniform_list(
            "remote-tree",
            rows.len(),
            cx.processor(move |a, range: std::ops::Range<usize>, _, cx| {
                let b = &a.features.ops.browser;
                range
                    .map(|i| {
                        let (path, depth) = &rows[i];
                        let name = if *depth == 0 {
                            "/".into()
                        } else {
                            path.rsplit('/').next().unwrap().to_string()
                        };
                        let expanded = b.expanded.contains(path);
                        let selected = path == &b.path;
                        let dir = path.clone();
                        let toggle = dir.clone();
                        let tip = dir.clone();
                        // 路径深度仅影响行内缩进，选中标记始终在树的统一左缘。
                        crate::ui::workspace::item(("dir", i), selected)
                            .w_full()
                            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                            .h(px(31.))
                            .pl(px(6. + (*depth).min(6) as f32 * 10.))
                            .pr_2()
                            .gap_1()
                            .child(
                                div()
                                    .id(("dir-arrow", i))
                                    .flex_none()
                                    .size(px(18.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(kit_icon(
                                        if expanded {
                                            "chevron-down"
                                        } else {
                                            "chevron-right"
                                        },
                                        12.,
                                        fg_muted(),
                                    ))
                                    .on_click(cx.listener(move |a, _, _, cx| {
                                        cx.stop_propagation();
                                        let b = &mut a.features.ops.browser;
                                        if !b.expanded.remove(&toggle) {
                                            if b.folders.contains_key(&toggle) {
                                                b.expanded.insert(toggle.clone());
                                            } else {
                                                a.browse(toggle.clone(), cx)
                                            }
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                kit_icon(
                                    if selected { "folder-open" } else { "folder" },
                                    15.,
                                    if selected { tone(3) } else { fg_secondary() },
                                )
                                .flex_none(),
                            )
                            .child(label(name))
                            .on_click(cx.listener(move |a, _, _, cx| a.browse(dir.clone(), cx)))
                    })
                    .collect()
            }),
        )
        .w_full()
        .flex_1()
        .min_h_0()
        .into_any_element()
    }

    fn file_tasks(&self, cx: &mut Context<Self>) -> AnyElement {
        let ops = &self.features.ops;
        let b = &ops.browser;
        let Some(task) = b.task else {
            return div().into_any_element();
        };
        let confirm = ops
            .transfer_confirmation
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed().as_secs() < 12);
        row()
            .px_3()
            .gap_2()
            .h(px(46.))
            .bg(inset_color())
            .border_b_1()
            .border_color(border())
            .child(task.title())
            .map(|d| match task {
                Task::Download | Task::Upload | Task::UploadFolder => d
                    .child(div().flex_1().min_w_0().child(self.input_box_enabled(
                        InputId::SftpLocal,
                        if task == Task::Upload {
                            "本地文件"
                        } else {
                            "本地目录"
                        },
                        !ops.sftp_running,
                        cx,
                    )))
                    .child(
                        mini("pick-transfer", "folder-open", "选择本地路径")
                            .on_click(cx.listener(|a, _, _, cx| a.pick_transfer(cx))),
                    ),
                Task::Delete => d.child(label(format!(
                    "{}  ·  无法撤销",
                    b.selected_path().unwrap_or_default()
                ))),
                _ => d.child(div().flex_1().min_w_0().child(self.input_box_enabled(
                    InputId::SftpTarget,
                    match task {
                        Task::Folder => "目录名称",
                        Task::Rename => "新名称",
                        _ => "八进制权限，如 755",
                    },
                    !ops.sftp_running,
                    cx,
                ))),
            })
            .child(self.action(
                "run-sftp",
                if confirm { "再次确认" } else { "确定" },
                true,
                cx,
                Self::run_task,
            ))
            .child(
                mini("cancel-sftp", "x", "取消").on_click(cx.listener(|a, _, _, cx| {
                    if !a.features.ops.sftp_running {
                        a.features.ops.browser.task = None;
                        a.features.ops.transfer_confirmation = None;
                        a.features.ops.sftp_status.clear();
                        cx.notify()
                    }
                })),
            )
            .into_any_element()
    }

    fn file_toolbar(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let b = &self.features.ops.browser;
        let task = |id: &'static str, icon: &'static str, t: Task| {
            let show_label = width > 740. || (width > 510. && b.selected.is_none());
            mini(id, icon, t.title())
                .size(px(28.))
                .when(
                    show_label && matches!(t, Task::Folder | Task::Upload | Task::Download),
                    |button| button.w_auto().px_2().gap_1().child(t.title()),
                )
                .on_click(cx.listener(move |a, _, _, cx| a.begin_task(t, cx)))
        };
        let mut bar = row()
            .h(px(40.))
            .gap(px(3.))
            .px_2()
            .border_b_1()
            .border_color(border())
            .child(task("new-folder", "folder-plus", Task::Folder))
            .child(task("upload-file", "upload", Task::Upload))
            .child(task("upload-folder", "folder-up", Task::UploadFolder))
            .child(
                mini(
                    "dotfiles",
                    if b.hidden { "eye" } else { "eye-off" },
                    if b.hidden {
                        "隐藏点文件"
                    } else {
                        "显示隐藏文件"
                    },
                )
                .size(px(28.))
                .on_click(cx.listener(|a, _, _, cx| {
                    let b = &mut a.features.ops.browser;
                    b.hidden = !b.hidden;
                    b.reset_filter();
                    cx.notify()
                })),
            );
        if let Some(item) = b.selected() {
            bar = bar
                .child(div().h(px(16.)).w(px(1.)).bg(border()).mx_1())
                .child(task("download", "download", Task::Download))
                .when(!item.dir(), |d| {
                    d.child(
                        mini("edit-file", "file-pen", "编辑文本")
                            .size(px(28.))
                            .on_click(cx.listener(|a, _, _, cx| {
                                if a.features.ops.browser.selected().is_some_and(|e| {
                                    e.mode.starts_with('-') && e.size <= 2 * 1024 * 1024
                                }) {
                                    a.edit_sftp(false, cx)
                                } else {
                                    a.set_toast("只能编辑 2 MiB 内的普通文本文件", cx)
                                }
                            })),
                    )
                })
                .child(task("rename", "pencil", Task::Rename))
                .child(task("chmod", "shield", Task::Permissions))
                .child(task("delete", "trash", Task::Delete))
                .child(
                    mini("copy-path", "copy", "复制远程路径")
                        .size(px(28.))
                        .on_click(cx.listener(|a, _, _, cx| {
                            if let Some(path) = a.features.ops.browser.selected_path() {
                                cx.write_to_clipboard(ClipboardItem::new_string(path));
                                a.set_toast("已复制路径", cx)
                            }
                        })),
                );
        }
        bar.child(div().flex_1())
            .when(width > 490. || b.selected.is_none(), |d| {
                d.child(div().w(px(156.)).child(self.input_box(
                    InputId::SftpFilter,
                    "筛选当前目录",
                    cx,
                )))
            })
            .into_any_element()
    }

    fn shell_target(&self, folder: Option<&str>) -> Option<(String, String)> {
        let ops = &self.features.ops;
        let b = &ops.browser;
        let host = ops.selected_ssh.as_ref()?;
        let profile = self.state.ssh_profiles.iter().find(|p| &p.id == host)?;
        if !ops.detail.sessions.contains(host)
            || !(profile.is_local_config() || matches!(profile.kind.as_str(), "" | "ssh"))
            || b.pending_path.is_some()
            || b.failed_path.is_some()
            || b.editing_path
            || !b.path.starts_with('/')
        {
            return None;
        }
        let path = match folder {
            Some(name) if !name.contains('/') && !matches!(name, "." | "..") => join(&b.path, name),
            Some(_) => return None,
            None => b.path.clone(),
        };
        safe(&path).then(|| (host.clone(), path))
    }

    fn file_nav(&self, cx: &mut Context<Self>) -> AnyElement {
        let b = &self.features.ops.browser;
        let mut nav = row()
            .gap_1()
            .h(px(42.))
            .px_2()
            .border_b_1()
            .border_color(border())
            .when(b.width >= 410., |d| {
                d.child(
                    mini("tree", "panel-left", "切换目录树").on_click(cx.listener(
                        |a, _, _, cx| {
                            let b = &mut a.features.ops.browser;
                            b.tree_visible = Some(!b.tree_visible.unwrap_or(b.width >= 500.));
                            cx.notify()
                        },
                    )),
                )
            })
            .child(
                mini("home-dir", "house", "起始目录").on_click(cx.listener(|a, _, _, cx| {
                    let home = a
                        .features
                        .ops
                        .browser
                        .home
                        .clone()
                        .unwrap_or_else(|| a.features.forms.ssh_path.clone());
                    a.browse(home, cx)
                })),
            )
            .child(mini("up", "arrow-up", "上一级").on_click(
                cx.listener(|a, _, _, cx| a.browse(parent(&a.features.ops.browser.path), cx)),
            ));
        if b.editing_path {
            nav = nav
                .child(div().flex_1().min_w_0().child(self.input_box(
                    InputId::SftpRemote,
                    "远程路径，回车前往",
                    cx,
                )))
                .child(
                    mini("visit", "check", "前往")
                        .on_click(cx.listener(|a, _, _, cx| a.visit_path(cx))),
                );
        } else {
            let mut crumbs = row().flex_1().min_w_0().overflow_hidden().gap_1();
            let mut path = b.path.clone();
            let mut paths = vec![path.clone()];
            while path.len() > 1 && paths.len() < 4 {
                path = parent(&path);
                paths.push(path.clone())
            }
            for (i, path) in paths.into_iter().rev().enumerate() {
                let name = if path == "/" {
                    "/".into()
                } else {
                    path.rsplit('/').next().unwrap_or("").to_string()
                };
                crumbs = crumbs
                    .when(i > 0, |d| {
                        d.child(kit_icon("chevron-right", 12., fg_muted()))
                    })
                    .child(
                        div()
                            .id(("crumb", i))
                            .cursor_pointer()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .px_1()
                            .py_1()
                            .rounded(px(4.))
                            .hover(|d| d.bg(hover_fill()))
                            .child(name)
                            .on_click(cx.listener(move |a, _, _, cx| a.browse(path.clone(), cx))),
                    );
            }
            nav = nav.child(crumbs)
        }
        nav.child(
            mini(
                "edit-path",
                if b.editing_path { "x" } else { "pencil" },
                "编辑路径",
            )
            .on_click(cx.listener(|a, _, _, cx| {
                let b = &mut a.features.ops.browser;
                b.editing_path = !b.editing_path;
                a.features.forms.sftp_remote = b.path.clone();
                if b.editing_path {
                    a.features.active_input = Some(InputId::SftpRemote)
                }
                cx.notify()
            })),
        )
        .when_some(self.shell_target(None), |s, (host, path)| {
            s.child(
                mini("folder-terminal", "square-terminal", "在当前目录新建终端")
                    .when(b.width >= 620., |button| {
                        button.w_auto().px_2().gap_1().child("在此打开终端")
                    })
                    .on_click(cx.listener(move |a, _, _, cx| {
                        if a.shell_target(None)
                            .as_ref()
                            .is_some_and(|(id, dir)| *id == host && *dir == path)
                        {
                            a.open_folder_shell(&host, &path, cx);
                        } else {
                            a.set_toast("目录已变化，请再次确认当前位置", cx);
                        }
                    })),
            )
        })
        .child(
            mini("refresh-files", "refresh-cw", "刷新目录").on_click(cx.listener(|a, _, _, cx| {
                if a.features.ops.sftp_running || a.features.ops.browser.task.is_some() {
                    return;
                }
                let path = a.features.ops.browser.path.clone();
                if path.is_empty() {
                    a.show_files(cx)
                } else {
                    a.read_directory(path, true, cx)
                }
            })),
        )
        .into_any_element()
    }

    pub(in crate::app) fn render_ops_sftp(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ops = &self.features.ops;
        let b = &ops.browser;
        let width = if b.width > 0. {
            b.width
        } else {
            window.viewport_size().width.as_f32()
                - self.rail_width(window)
                // 首帧尚未测量内容，预留工作区两侧间距即可。
                - 2. * crate::ui::workspace::GUTTER
        };
        let tree = b.tree_visible.unwrap_or(width >= 500.) && width >= 410.;
        let limit = (width - 310.).clamp(184., 440.);
        let default_width = (width * 0.28).round().clamp(204., 292.);
        let tree_width = if tree {
            b.tree_width.unwrap_or(default_width).clamp(184., limit)
        } else {
            0.
        };
        let panel = width - tree_width;
        let owner = cx.weak_entity();
        let previous = b.width;
        let mut root = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .text_size(px(12.))
            .text_color(fg_secondary())
            .bg(surface_color())
            .on_prepaint(move |bounds, _, cx| {
                let actual = bounds.size.width.as_f32().round();
                if actual > 0. && actual != previous {
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |a, cx| {
                            a.features.ops.browser.width = actual;
                            cx.notify();
                        });
                    });
                }
            });
        if let Some((_, file)) = &ops.editing_file {
            let dirty = self.features.forms.sftp_text != ops.edit_original;
            let (folder, name) = file.rsplit_once('/').unwrap_or(("", file));
            let tip = file.clone();
            return root
                .child(
                    row()
                        .px_3()
                        .gap_2()
                        .h(px(44.))
                        .border_b_1()
                        .border_color(border())
                        .child(
                            mini("close-edit", "arrow-left", "返回文件列表")
                                .size(px(30.))
                                .disabled(ops.sftp_running)
                                .on_click(cx.listener(|a, _, _, cx| {
                                    if a.features.ops.sftp_running {
                                        return;
                                    }
                                    if a.features.forms.sftp_text != a.features.ops.edit_original
                                        && !a.confirm_transfer(
                                            "discard-text".into(),
                                            "放弃未保存的修改".into(),
                                            cx,
                                        )
                                    {
                                        return;
                                    }
                                    a.features.ops.editing_file = None;
                                    a.features.forms.sftp_text.clear();
                                    a.read_directory(a.features.ops.browser.path.clone(), true, cx)
                                })),
                        )
                        .child(div().w(px(1.)).h(px(16.)).bg(border()).flex_none())
                        .child(kit_icon("file-code", 16., fg_secondary()).flex_none())
                        .child(
                            div()
                                .id("editor-path")
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .overflow_hidden()
                                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                                .child(
                                    div()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .text_color(fg_color())
                                        .text_size(px(13.))
                                        .font_weight(WEIGHT_MEDIUM)
                                        .child(name.to_owned()),
                                )
                                .when(dirty, |d| {
                                    d.child(
                                        div().size(px(6.)).flex_none().rounded_full().bg(tone(3)),
                                    )
                                })
                                .when(width > 500., |d| {
                                    d.child(label(format!("{folder}/")).text_color(fg_muted()))
                                }),
                        )
                        .child(
                            mini(
                                "save-remote",
                                if ops.sftp_running {
                                    "loader-circle"
                                } else {
                                    "save"
                                },
                                if ops.sftp_running {
                                    "正在保存"
                                } else if dirty {
                                    "保存到服务器"
                                } else {
                                    "没有未保存的修改"
                                },
                            )
                            .size(px(30.))
                            .rounded(px(5.))
                            .disabled(!dirty || ops.sftp_running)
                            .when(dirty, |button| button.bg(primary_soft()))
                            .on_click(cx.listener(|a, _, _, cx| a.edit_sftp(true, cx))),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .w_full()
                        .min_h_0()
                        .overflow_hidden()
                        .child(div().absolute().inset_0().child(self.input_box(
                            InputId::SftpText,
                            "远程文件内容",
                            cx,
                        ))),
                )
                .child(
                    row()
                        .px_3()
                        .gap_2()
                        .h(px(30.))
                        .bg(inset_color())
                        .border_t_1()
                        .border_color(border())
                        .child(label(ops.sftp_status.clone()))
                        .when(dirty, |d| d.child("未保存"))
                        .child("UTF-8"),
                )
                .into_any_element();
        }
        if let Some(path) = &b.pending_path {
            return root
                .child(self.file_nav(cx))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(gpui_component::spinner::Spinner::new())
                        .child(
                            div()
                                .text_color(fg_color())
                                .font_weight(WEIGHT_SEMIBOLD)
                                .text_size(px(15.))
                                .child("正在读取远程目录…"),
                        )
                        .child(
                            div()
                                .font_family(MONO)
                                .text_size(px(14.))
                                .child(path.clone()),
                        ),
                )
                .into_any_element();
        }
        if let Some(path) = &b.failed_path {
            let target = path.clone();
            let previous = b.path.clone();
            return root
                .child(self.file_nav(cx))
                .child(
                    crate::app::feedback::notice(true, "目录加载失败", path.clone())
                        .child(self.action("retry-remote", "重试", true, cx, move |a, cx| {
                            a.browse(target.clone(), cx)
                        }))
                        .when(!previous.is_empty(), |d| {
                            d.child(self.action(
                                "back-remote",
                                "返回原目录",
                                false,
                                cx,
                                move |a, cx| a.browse(previous.clone(), cx),
                            ))
                        }),
                )
                .child(
                    div()
                        .id("browse-error")
                        .overflow_y_scroll()
                        .p_3()
                        .text_color(danger_text())
                        .child(b.error.clone().unwrap_or_default()),
                )
                .into_any_element();
        }
        let query = self.features.forms.sftp_filter.to_lowercase();
        let mut indices = b
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                (b.hidden || !e.name.starts_with('.'))
                    && (query.is_empty() || e.name.to_lowercase().contains(&query))
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if b.sort_size || b.descending {
            indices.sort_by(|&i, &j| {
                let (x, y) = (&b.entries[i], &b.entries[j]);
                let order = if b.sort_size {
                    x.size.cmp(&y.size)
                } else {
                    i.cmp(&j)
                };
                y.dir()
                    .cmp(&x.dir())
                    .then(if b.descending { order.reverse() } else { order })
            })
        }
        let count = indices.len();
        let folders = indices.iter().filter(|&&i| b.entries[i].dir()).count();
        let header = |size: bool, title: &str| {
            div()
                .id(if size { "sort-size" } else { "sort-name" })
                .cursor_pointer()
                .when(!size, |d| d.flex_1().min_w_0())
                .when(size, |d| d.w_full().text_right())
                .child(format!(
                    "{title}{}",
                    if b.sort_size != size {
                        ""
                    } else if b.descending {
                        " ↓"
                    } else {
                        " ↑"
                    }
                ))
                .on_click(cx.listener(move |a, _, _, cx| {
                    let b = &mut a.features.ops.browser;
                    b.descending = b.sort_size == size && !b.descending;
                    b.sort_size = size;
                    cx.notify()
                }))
        };
        let mut list = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(
                file_columns(
                    panel,
                    header(false, "名称"),
                    header(true, "大小"),
                    "修改时间",
                    "权限",
                )
                .h(px(32.))
                .bg(inset_color())
                .border_b_1()
                .border_color(border()),
            );
        if count == 0 {
            let message = if ops.sftp_running {
                "正在读取目录…"
            } else if b.error.is_some() {
                "读取失败"
            } else if !query.is_empty() {
                "没有匹配的文件"
            } else if !b.entries.is_empty() {
                "仅有隐藏文件"
            } else {
                "空目录"
            };
            list = list.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(kit_icon("folder-open", 28., fg_muted()))
                    .child(message),
            );
        } else {
            list = list.child(
                uniform_list(
                    "remote-entries",
                    count,
                    cx.processor(move |a, range: std::ops::Range<usize>, _, cx| {
                        range.map(|i| a.file_row(indices[i], panel, cx)).collect()
                    }),
                )
                .track_scroll(&b.scroll)
                .w_full()
                .flex_1()
                .min_h_0(),
            )
        }
        root = root
            .child(self.file_nav(cx))
            .child(self.file_toolbar(width, cx))
            .when(b.task.is_some(), |d| d.child(self.file_tasks(cx)))
            .when_some(b.error.as_ref(), |d, e| {
                d.child(
                    div()
                        .id("file-error")
                        .p_2()
                        .max_h(px(100.))
                        .overflow_y_scroll()
                        .text_color(danger_text())
                        .child(e.clone()),
                )
            });
        root.child(
            div()
                .relative()
                .w_full()
                .on_mouse_move(cx.listener(move |a, e: &MouseMoveEvent, _, cx| {
                    let b = &mut a.features.ops.browser;
                    if let Some((start, initial)) = b.resizing {
                        if e.pressed_button == Some(MouseButton::Left) {
                            b.tree_width = Some(
                                (initial + (e.position.x - start).as_f32()).clamp(184., limit),
                            );
                        } else {
                            b.resizing = None;
                        }
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|a, _, _, _| a.features.ops.browser.resizing = None),
                )
                .flex()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .when(tree, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(tree_width))
                            .overflow_hidden()
                            .flex_none()
                            .bg(inset_color())
                            .border_r_1()
                            .border_color(border())
                            .child(
                                row()
                                    .h(px(32.))
                                    .px_3()
                                    .border_b_1()
                                    .border_color(border())
                                    .child("远程目录"),
                            )
                            .child(self.directory_tree(cx)),
                    )
                })
                .child(list)
                .when(tree, |d| {
                    d.child(
                        div()
                            .id("directory-divider")
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(tree_width - 4.))
                            .w(px(8.))
                            .cursor_col_resize()
                            .hover(|d| d.bg(primary_soft()))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |a, e: &MouseDownEvent, _, cx| {
                                    a.features.ops.browser.resizing =
                                        Some((e.position.x, tree_width));
                                    cx.stop_propagation();
                                }),
                            ),
                    )
                }),
        )
        .child(
            row()
                .px_3()
                .gap_2()
                .h(px(30.))
                .border_t_1()
                .border_color(border())
                .bg(inset_color())
                .child(format!("{folders} 个目录  ·  {} 个文件", count - folders))
                .child(label(if !ops.sftp_status.is_empty() {
                    ops.sftp_status.clone()
                } else {
                    b.selected()
                        .map(|e| format!("{}    {}", e.name, e.mode))
                        .unwrap_or_default()
                }))
                .child(
                    crate::ui::form::checkbox("auto-refresh-files")
                        .label(format!("每 {} 秒刷新", FRESH_FOR.as_secs()))
                        .checked(b.auto_refresh.is_some())
                        .on_click(cx.listener(|a, enabled: &bool, _, cx| {
                            a.toggle_directory_refresh(*enabled, cx)
                        })),
                )
                .child(if b.request.is_some() {
                    "刷新中 · SFTP"
                } else {
                    "SFTP"
                }),
        )
        .into_any_element()
    }
}

fn file_columns(
    width: f32,
    name: impl IntoElement,
    size: impl IntoElement,
    modified: impl IntoElement,
    mode: impl IntoElement,
) -> Div {
    row()
        .w_full()
        .px_3()
        .gap(px(16.))
        .child(name)
        .child(div().flex_none().w(px(76.)).text_right().child(size))
        .when(width >= 400., |d| {
            d.child(div().flex_none().w(px(114.)).child(modified))
        })
        .when(width >= 556., |d| {
            d.child(div().flex_none().w(px(94.)).child(mode))
        })
}

fn row() -> Div {
    div()
        .flex()
        .items_center()
        .flex_none()
        .min_w_0()
        .overflow_hidden()
}
fn label(value: String) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(value)
}

#[cfg(test)]
mod tests {
    use super::{Arc, Browser, CACHE_LIMIT, Entry, FRESH_FOR};

    fn files(names: &[&str]) -> Arc<[Entry]> {
        names
            .iter()
            .map(|name| Entry {
                name: name.to_string(),
                mode: "-rw-r-----".into(),
                size: 0,
                modified: String::new(),
            })
            .collect()
    }

    #[test]
    fn stale_directory_is_visible_before_refresh_and_selection_follows_name() {
        let mut browser = Browser::default();
        browser.remember("/home".into(), files(&["b"]));
        assert!(browser.display_cached("/home"));
        browser.load("/".into(), files(&[]));
        browser.cache[0].updated -= FRESH_FOR;
        assert!(!browser.display_cached("/home"));
        assert_eq!(browser.entries[0].name, "b");
        browser.selected = Some(0);
        browser.load("/home".into(), files(&["a", "b"]));
        assert_eq!(browser.selected_path().as_deref(), Some("/home/b"));
        browser.load("/home".into(), files(&["a"]));
        assert!(browser.selected.is_none());
    }

    #[test]
    fn a_write_on_a_parked_server_leaves_the_active_cache_intact() {
        let mut ops = crate::app::state::OpsUi::default();
        ops.selected_ssh = Some("active".into());
        ops.browser.remember("/".into(), files(&["a"]));
        ops.parked_browsers
            .entry("parked".into())
            .or_default()
            .remember("/".into(), files(&["b"]));
        ops.invalidate_files("parked", "/", "/b");
        assert!(ops.browser.display_cached("/"));
        assert_eq!(ops.browser.entries[0].name, "a");
        assert!(ops.parked_browsers["parked"].cache.is_empty());
    }

    #[test]
    fn cache_is_bounded_and_mutations_invalidate_only_the_affected_tree() {
        let mut browser = Browser::default();
        for i in 0..CACHE_LIMIT {
            browser.remember(format!("/{i}"), files(&[]));
        }
        assert!(browser.display_cached("/0"));
        browser.remember("/0/sub".into(), files(&[]));
        assert!(!browser.display_cached("/1"));
        assert_eq!(browser.cache.len(), CACHE_LIMIT);
        browser.invalidate("/", "/0");
        assert!(!browser.display_cached("/0/sub"));
        assert!(!browser.display_cached("/0"));
        assert!(browser.display_cached("/2"));
    }
}
