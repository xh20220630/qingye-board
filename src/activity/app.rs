use super::{
    model::{Action, Session, clock},
    storage::{History, Preferences, Vault},
    worker::{Update, Worker},
};
use crate::{overlay, theme::*};
use gpui::{prelude::*, *};
use gpui_component::{
    Root, TitleBar,
    input::{InputEvent, InputState},
};
use qingye_activity_core::files;
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
    ptr::null,
    sync::{Arc, mpsc},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, SetEvent, WaitForSingleObject},
};

fn instance() -> io::Result<Option<OwnedHandle>> {
    let name = if cfg!(all(debug_assertions, feature = "dev-tools")) {
        "Local\\Qingye.Activity.Dev"
    } else {
        "Local\\Qingye.Activity"
    };
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let event = CreateEventW(null(), 0, 0, name.as_ptr());
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        let existing = GetLastError() == ERROR_ALREADY_EXISTS;
        let handle = OwnedHandle::from_raw_handle(event);
        if existing {
            if SetEvent(event) == 0 {
                return Err(io::Error::last_os_error());
            }
            return Ok(None);
        }
        Ok(Some(handle))
    }
}

pub(super) fn launch() -> anyhow::Result<()> {
    open(Vault::local()?, Worker::start, size(px(1080.), px(740.)))
}

type StartWorker = fn(Vault) -> std::io::Result<Worker>;

pub(super) fn open(
    vault: Vault,
    start: StartWorker,
    initial_size: Size<Pixels>,
) -> anyhow::Result<()> {
    let Some(event) = instance()? else {
        return Ok(());
    };
    let settings = vault.preferences();
    let invalid_settings = settings.is_err();
    let prefs = settings.unwrap_or_default();
    #[cfg(all(debug_assertions, feature = "dev-tools"))]
    crate::theme::reload([
        include_str!("../../assets/themes/light.json"),
        include_str!("../../assets/themes/dark.json"),
        include_str!("../../assets/themes/spacing.json"),
        include_str!("../../assets/themes/typography.json"),
    ])?;
    apply_theme(
        match prefs.dark {
            Some(true) => "dark",
            Some(false) => "light",
            None => "system",
        },
        "ink",
    );
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            gpui_component::set_locale("zh-CN");
            sync_components(cx);
            cx.set_reduce_motion(prefs.reduced_motion || cx.reduce_motion());
            let mut size = initial_size;
            if let Some(display) = cx.primary_display() {
                let visible = display.visible_bounds().size;
                size.width = size.width.min(visible.width - px(38.));
                size.height = size.height.min(visible.height - px(38.));
            }
            let bounds = Bounds::centered(None, size, cx);
            cx.open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some("青野足迹 · 行为记录".into()),
                        ..TitleBar::title_bar_options()
                    }),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(gpui::size(px(720.), px(520.))),
                    ..TitleBar::window_options()
                },
                move |window, cx| {
                    let journal = cx
                        .new(|cx| Journal::new(vault, prefs, invalid_settings, start, window, cx));
                    let weak = journal.downgrade();
                    window.on_window_should_close(cx, move |_, cx| {
                        let _ = weak.update(cx, |journal, cx| journal.close(cx));
                        false
                    });
                    let main = Window::window_handle(window);
                    window
                        .spawn(cx, async move |cx| {
                            loop {
                                cx.background_executor()
                                    .timer(Duration::from_millis(320))
                                    .await;
                                if unsafe { WaitForSingleObject(event.as_raw_handle(), 0) }
                                    == WAIT_OBJECT_0
                                {
                                    let _ = cx.update(|_, cx| {
                                        cx.defer(move |cx| overlay::show_main(main, cx))
                                    });
                                }
                            }
                        })
                        .detach();
                    cx.new(|cx| Root::new(journal, window, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Track,
    Profile,
    Review,
    Prediction,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadMode {
    Import,
    Compress,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    Json,
    Markdown,
    Profile,
}

pub(super) struct Journal {
    pub vault: Vault,
    start: StartWorker,
    pub prefs: Preferences,
    pub date: Option<chrono::NaiveDate>,
    pub information: bool,
    pub search: Entity<InputState>,
    pub history: History,
    pub load_error: bool,
    pub page: Page,
    pub selected: Option<String>,
    pub selected_node: Option<usize>,
    pub tag_group: usize,
    pub tag: Option<String>,
    pub session_list: bool,
    pub summary: bool,
    pub deleting: bool,
    pub quitting: bool,
    pub unsaved: Option<Arc<Session>>,
    pub live: Option<Worker>,
    pub bar: Option<AnyWindowHandle>,
    pub opening: bool,
    pub busy: Option<&'static str>,
    pub indexing: bool,
    pub message: Option<(String, bool)>,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    pub clock_text: String,
    pub marked: bool,
    pub completed: Option<usize>,
    notice_version: usize,
}

impl Journal {
    pub fn new(
        vault: Vault,
        prefs: Preferences,
        invalid_settings: bool,
        start: StartWorker,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("筛选当前标签"));
        cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let mut app = Self {
            vault,
            start,
            prefs,
            date: None,
            information: false,
            search,
            history: History::default(),
            load_error: false,
            page: Page::Track,
            selected: None,
            selected_node: None,
            tag_group: 0,
            tag: None,
            session_list: false,
            summary: false,
            deleting: false,
            quitting: false,
            unsaved: None,
            live: None,
            bar: None,
            opening: false,
            busy: None,
            indexing: false,
            message: None,
            focus,
            scroll: UniformListScrollHandle::default(),
            clock_text: clock(0),
            marked: false,
            completed: None,
            notice_version: 0,
        };
        if invalid_settings {
            app.notify("外观偏好无法读取，已使用系统主题", true, cx);
        }
        app.load(cx);
        app
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        if self.indexing || self.busy.is_some() || self.live.is_some() || self.unsaved.is_some() {
            return;
        }
        self.busy = Some("正在载入记录");
        let vault = self.vault.clone();
        let task = cx.background_spawn(async move { vault.load() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                app.busy = None;
                app.load_error = result.is_err();
                if let Ok(history) = result {
                    app.history = history;
                    app.selected = app.history.sessions.first().map(|s| s.id.clone());
                    app.reset_selection();
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn reindex(&mut self, cx: &mut Context<Self>) {
        if self.quitting {
            return;
        }
        self.indexing = true;
        let rebuild = self.history.take_rebuild();
        let task = cx.background_spawn(async move { rebuild() });
        cx.spawn(async move |this, cx| {
            let history = task.await;
            let _ = this.update(cx, |app, cx| {
                app.history = history;
                app.indexing = false;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn notify(&mut self, message: impl Into<String>, error: bool, cx: &mut Context<Self>) {
        self.message = Some((message.into(), error));
        self.notice_version += 1;
        let version = self.notice_version;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(3400))
                .await;
            let _ = this.update(cx, |app, cx| {
                if version == app.notice_version {
                    app.message = None;
                    app.marked = false;
                    app.completed = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn current(&self) -> Option<&Arc<Session>> {
        match self.selected.as_deref() {
            Some(id) => self.history.sessions.iter().find(|s| s.id == id),
            None => self
                .live
                .as_ref()
                .map(|live| &live.snapshot)
                .or(self.unsaved.as_ref()),
        }
    }

    pub fn reset_selection(&mut self) {
        self.selected_node = None;
        self.session_list = false;
        self.summary = false;
        self.deleting = false;
        self.tag = None;
        self.scroll = UniformListScrollHandle::default();
    }

    pub fn select(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.selected = id;
        self.page = Page::Track;
        self.reset_selection();
        cx.notify();
    }

    pub fn change_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.deleting = false;
        self.session_list = false;
        self.tag = None;
        cx.notify();
    }

    pub fn can_start(&self) -> bool {
        self.live.is_none()
            && self.unsaved.is_none()
            && !self.quitting
            && !self.indexing
            && self.busy.is_none()
            && !self.opening
            && !self.load_error
    }

    pub fn configure(&mut self, prefs: Preferences, cx: &mut Context<Self>) -> bool {
        if self.vault.configure(&prefs).is_err() {
            self.notify("设置未保存，请检查记录目录的写入权限", true, cx);
            return false;
        }
        self.prefs = prefs;
        cx.notify();
        true
    }

    pub fn begin(&mut self, cx: &mut Context<Self>) {
        if !self.can_start() || self.bar.is_none() {
            return;
        }
        match (self.start)(self.vault.clone()) {
            Ok(worker) => {
                self.history
                    .model
                    .update_live(&self.history.sessions, &worker.snapshot);
                self.live = Some(worker);
            }
            Err(_) => {
                self.notify("未能启动，请稍后重试", true, cx);
                return;
            }
        }
        self.clock_text = clock(0);
        self.message = None;
        self.marked = false;
        self.completed = None;
        self.select(None, cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(160))
                    .await;
                if this.update(cx, |app, cx| app.receive(cx)).ok() != Some(true) {
                    return;
                }
            }
        })
        .detach();
    }

    fn receive(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(live) = self.live.as_mut() else {
            return false;
        };
        let time = clock(live.elapsed_ms());
        let mut redraw = self.clock_text != time;
        self.clock_text = time;
        let mut marked = false;
        let mut done = None;
        loop {
            match live.updates.try_recv() {
                Ok(Update::Nodes(delta)) => {
                    let count = live.snapshot.nodes.len();
                    let session = Arc::make_mut(&mut live.snapshot);
                    if delta.apply(session).is_err() {
                        live.stop();
                        continue;
                    }
                    marked |= session
                        .nodes
                        .last()
                        .is_some_and(|n| n.activity.action == Action::Mark && n.seq > count);
                    let following = self.page == Page::Track
                        && self.selected.is_none()
                        && self.selected_node.is_none()
                        && self.scroll.is_scrolled_to_end() != Some(false);
                    if following && session.nodes.len() > count {
                        self.scroll.scroll_to_bottom();
                    }
                    self.history
                        .model
                        .update_live(&self.history.sessions, session);
                    live.progress = None;
                    redraw = true;
                }
                Ok(Update::Progress(progress)) => {
                    live.progress = Some(progress);
                    redraw |= self.page == Page::Track && self.selected.is_none();
                }
                Ok(Update::Signal(signal)) => {
                    live.signal = signal;
                    redraw = true;
                }
                Ok(Update::Finished { session, saved }) => {
                    done = Some((session, saved));
                    break;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    done = Some((live.snapshot.clone(), false));
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        if let Some((session, saved)) = done {
            self.live = None;
            self.marked = false;
            self.clock_text = clock(0);
            self.completed = saved.then_some(session.nodes.len());
            if !saved {
                self.unsaved = Some(session);
                self.select(None, cx);
                self.notify("保存失败，记录已停止。可重试或导出副本", true, cx);
            } else if session.nodes.is_empty() {
                self.reindex(cx);
                self.select(self.history.sessions.first().map(|s| s.id.clone()), cx);
                self.notify("已结束，本次没有形成关键节点", false, cx);
            } else {
                self.select(Some(session.id.clone()), cx);
                let count = session.nodes.len();
                self.history.insert(session);
                self.reindex(cx);
                self.notify(format!("已保存 {count} 个节点"), false, cx);
            }
            if saved && self.quitting {
                cx.quit();
            }
            return false;
        }
        if marked {
            self.marked = true;
            self.notify("已标记当前位置", false, cx);
        } else if redraw {
            cx.notify();
        }
        true
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = &mut self.live {
            live.stop();
            cx.notify();
        }
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = &mut self.live {
            live.toggle_pause();
            cx.notify();
        }
    }

    pub fn mark(&mut self, _: &mut Context<Self>) {
        if let Some(live) = &self.live {
            live.mark();
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.live.is_some() {
            self.quitting = true;
            self.stop(cx);
        } else if self.unsaved.is_some() {
            self.quitting = true;
            self.select(None, cx);
        } else {
            cx.quit();
        }
    }

    pub fn retry_save(&mut self, cx: &mut Context<Self>) {
        let Some(session) = &self.unsaved else { return };
        if self.vault.save(session).is_err() {
            self.notify("保存失败，请检查磁盘空间和权限", true, cx);
            return;
        }
        let saved = self.unsaved.take().unwrap();
        self.select(Some(saved.id.clone()), cx);
        self.history.insert(saved);
        self.reindex(cx);
        self.notify("记录已保存", false, cx);
        if self.quitting {
            cx.quit();
        }
    }

    pub fn delete(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        if !self.deleting || !self.can_start() {
            return;
        }
        self.deleting = false;
        if self.vault.delete(&id).is_err() {
            self.notify("删除失败，原记录和画像已保留", true, cx);
            return;
        }
        self.history.sessions.retain(|s| s.id != id);
        self.reindex(cx);
        self.select(self.history.sessions.first().map(|s| s.id.clone()), cx);
        self.notify("已删除记录", false, cx);
    }

    pub fn visit_node(
        &mut self,
        reference: super::report::NodeRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.history.sessions.get(reference.session_index) else {
            return;
        };
        let index = reference.seq - 1;
        self.select(Some(session.id.clone()), cx);
        self.selected_node = Some(index);
        self.scroll.scroll_to_item(index, ScrollStrategy::Center);
        window.focus(&self.focus, cx);
    }

    pub fn read_json(&mut self, mode: ReadMode, cx: &mut Context<Self>) {
        if !self.can_start() {
            return;
        }
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                if mode == ReadMode::Import {
                    "导入记录"
                } else {
                    "选择记录 JSON"
                }
                .into(),
            ),
        });
        let vault = self.vault.clone();
        self.busy = Some("正在读取记录 JSON");
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = match dialog.await {
                Ok(Ok(Some(paths))) => {
                    if let Some(input) = paths.into_iter().next() {
                        Some(
                            cx.background_spawn(async move {
                                let session = files::read_session(&input)?;
                                if mode == ReadMode::Import {
                                    vault.import(&session)?;
                                }
                                Ok::<_, anyhow::Error>((input, session))
                            })
                            .await,
                        )
                    } else {
                        None
                    }
                }
                Ok(Ok(None)) => None,
                _ => Some(Err(anyhow::anyhow!("无法选择记录文件"))),
            };
            let _ = this.update(cx, |app, cx| {
                app.busy = None;
                match result {
                    Some(Ok((_, session))) if mode == ReadMode::Import => {
                        let count = session.nodes.len();
                        let id = session.id.clone();
                        app.history.insert(Arc::new(session));
                        app.reindex(cx);
                        app.select(Some(id), cx);
                        app.notify(format!("已导入 {count} 个节点"), false, cx);
                    }
                    Some(Ok((input, session))) => {
                        let output = input.with_extension("md");
                        let Some(name) = output.file_name() else {
                            return;
                        };
                        app.export_to(
                            output.parent().map(PathBuf::from),
                            &name.to_string_lossy(),
                            move |path| {
                                files::export(path, super::report::markdown(&session).as_bytes())
                            },
                            cx,
                        );
                    }
                    Some(Err(error)) => app.notify(format!("无法读取记录 · {error}"), true, cx),
                    None => cx.notify(),
                }
            });
        })
        .detach();
    }

    pub fn export_training(&mut self, cx: &mut Context<Self>) {
        if !self.can_start() || self.history.model.metrics().observations == 0 {
            return;
        }
        let sessions = self.history.sessions.clone();
        self.export_to(
            None,
            "青野足迹-训练集.jsonl",
            move |path| files::export_dataset(path, &sessions).map(|_| ()),
            cx,
        );
    }

    pub fn export(&mut self, format: Format, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        if format == Format::Profile {
            if self.indexing {
                return;
            }
            let profile = self.history.profile.clone();
            self.export_to(
                None,
                "青野足迹-画像.json",
                move |path| files::export(path, &serde_json::to_vec_pretty(profile.as_ref())?),
                cx,
            );
            return;
        }
        let Some(session) = self.current().cloned() else {
            return;
        };
        let ext = if format == Format::Json { "json" } else { "md" };
        let name = format!("青野足迹-{}.{ext}", session.start().format("%Y%m%d-%H%M%S"));
        self.export_to(
            None,
            &name,
            move |path| {
                let bytes = if format == Format::Json {
                    serde_json::to_vec_pretty(session.as_ref())?
                } else {
                    super::report::markdown(&session).into_bytes()
                };
                files::export(path, &bytes)
            },
            cx,
        );
    }

    pub(super) fn export_to(
        &mut self,
        dir: Option<PathBuf>,
        name: &str,
        write: impl FnOnce(&std::path::Path) -> anyhow::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some("正在导出明文文件");
        let dir = dir
            .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
            .unwrap_or_else(std::env::temp_dir);
        let picker = cx.prompt_for_new_path(&dir, Some(name));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = match picker.await {
                Ok(Ok(Some(path))) => Some(
                    cx.background_spawn(async move { write(&path).map(|_| path) })
                        .await,
                ),
                Ok(Ok(None)) => None,
                _ => Some(Err(anyhow::anyhow!("无法选择保存位置"))),
            };
            let _ = this.update(cx, |app, cx| {
                app.busy = None;
                match result {
                    Some(Ok(path)) => app.notify(format!("已导出到 {}", path.display()), false, cx),
                    Some(Err(e)) => app.notify(format!("导出失败 · {e}"), true, cx),
                    None => cx.notify(),
                }
            });
        })
        .detach();
    }
}
