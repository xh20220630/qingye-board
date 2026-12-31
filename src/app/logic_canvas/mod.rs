mod annotate;
mod board;
mod controls;
mod document;
mod drawing;
mod editor;
mod examples;
mod followup;
mod graph;
mod layout;
mod library;
mod menu;
mod paper;
#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
mod probe;
mod progress;
mod protocol;
mod runtime;
mod study;
#[cfg(test)]
mod tests;
mod ui;
#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
mod window_tests;

use super::{DesktopApp, GxboardApp};
use crate::store::PersistentState;
use document::{Document, Session};
use editor::{Edit, Editor};
use gpui::{prelude::*, *};
use gpui_component::input::{InputEvent, TextareaState};
use layout::{Camera, Locations, Pos, Scene};
use std::{cell::Cell, collections::HashMap, path::PathBuf, rc::Rc, time::Duration};

pub(super) const TOOL: usize = 5;

#[derive(Default)]
pub(super) struct Desktop {
    view: Option<Entity<LogicWindow>>,
}

impl Desktop {
    pub(super) fn flush(&self, cx: &mut App) -> bool {
        self.view
            .as_ref()
            .is_none_or(|w| w.update(cx, |w, _| w.flush() && w.editor.is_none()))
    }

    pub(super) fn close(&mut self, cx: &mut App) -> bool {
        if let Some(view) = &self.view {
            let can_close = view.update(cx, |canvas, cx| {
                if let Some(editor) = &mut canvas.editor {
                    editor.error = "请先保存或取消编辑，再关闭画布".into();
                    cx.notify();
                    return false;
                }
                // 中断中的请求会恢复输入草稿，必须先恢复再落盘。
                canvas.cancel_all();
                if !canvas.discard_on_close && !canvas.flush() {
                    canvas.menu = Menu::Close;
                    cx.notify();
                    return false;
                }
                true
            });
            if !can_close {
                return false;
            }
        }
        self.view = None;
        true
    }
}

impl GxboardApp {
    pub(crate) fn open_logic_canvas(&mut self, cx: &mut Context<Self>) {
        self.open_desktop_app(DesktopApp::Canvas, cx);
        self.remember("tool:logic-canvas".into());
    }

    pub(super) fn render_canvas_app(
        &mut self,
        size: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let can_focus = self.desktop.active() == Some(DesktopApp::Canvas)
            && !self.features.assistant.visible
            && !self.features.studio.palette
            && self.dialog.is_none()
            && !self.nav_locked();
        let view = self.features.logic.view.get_or_insert_with(|| {
            let owner = cx.entity();
            cx.new(|cx| LogicWindow::new(owner, window, cx))
        });
        view.update(cx, |canvas, cx| {
            canvas.viewport = Some(size);
            canvas.interactive = can_focus;
            if can_focus && self.focus_handle.is_focused(window) && canvas.next_focus.is_none() {
                window.focus(&canvas.focus, cx);
            }
        });
        view.clone().into_any_element()
    }
}

#[derive(Clone, PartialEq, Default)]
enum Menu {
    #[default]
    None,
    Actions(Pos, Option<usize>),
    Add,
    Models,
    Documents(library::Popup),
    DeleteDocument {
        id: String,
        error: String,
        confirm: bool,
    },
    History,
    Close,
    Detail,
}

struct Drag {
    start: Pos,
    camera: Camera,
    origin: Pos,
    node: Option<String>,
    before: Locations,
    moving: bool,
}

struct Composer {
    state: Entity<TextareaState>,
    _events: Subscription,
}

enum FocusTarget {
    Board,
    Composer,
}

struct LogicWindow {
    owner: WeakEntity<GxboardApp>,
    interactive: bool,
    viewport: Option<Size<Pixels>>,
    origin: Rc<Cell<Point<Pixels>>>,
    focus: FocusHandle,
    _node_navigation: Subscription,
    docs: Vec<Session>,
    active: usize,
    directory: PathBuf,
    save_epoch: u64,
    save_error: String,
    load_error: String,
    discard_on_close: bool,
    running: HashMap<String, runtime::Running>,
    drawing: Option<progress::Drawing>,
    playback: Option<study::Playback>,
    study_example: bool,
    study_json: Option<(String, String, usize, usize)>,
    sidebar: Option<bool>,
    archived: bool,
    menu: Menu,
    library_notice: Option<(String, std::time::Instant)>,
    action_scroll: ScrollHandle,
    editor: Option<Editor>,
    drag: Option<Drag>,
    link_from: Option<String>,
    area: Rc<Cell<Bounds<Pixels>>>,
    composer: Composer,
    next_focus: Option<FocusTarget>,
    annotate: annotate::Annotate,
    followup: followup::Followup,
    study_scroll: ScrollHandle,
    study_replay: u64,
    #[cfg(all(test, feature = "workspace-tests", debug_assertions))]
    legacy_example: bool,
}

impl LogicWindow {
    fn new(owner: Entity<GxboardApp>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let directory = PersistentState::store_dir().join("logic-canvas");
        let (mut docs, load_error) = Document::load_all(&directory);
        if docs.first().is_none_or(|d| d.archived) {
            docs.insert(0, Document::default());
        }
        let composer = Self::composer(&docs[0], window, cx);
        let focus = cx.focus_handle();
        let board = focus.clone();
        let view = cx.weak_entity();
        // Kit 会在普通按键事件前处理 Tab，只在画布本身有焦点时接管节点导航。
        let node_navigation = cx.intercept_keystrokes(move |event, window, cx| {
            let key = &event.keystroke;
            if key.key != "tab"
                || key.modifiers.control
                || key.modifiers.alt
                || !board.is_focused(window)
            {
                return;
            }
            let _ = view.update(cx, |view, cx| {
                if view.interactive
                    && view.editor.is_none()
                    && view.menu == Menu::None
                    && !view.current().doc.graph.nodes.is_empty()
                {
                    view.cycle_node(key.modifiers.shift, cx);
                    cx.stop_propagation();
                }
            });
        });
        cx.observe(&owner, |_, _, cx| cx.notify()).detach();
        cx.on_app_quit(|view, _| {
            view.cancel_all();
            if !view.discard_on_close {
                view.flush();
            }
            async {}
        })
        .detach();
        cx.on_release(|view: &mut Self, _| {
            view.cancel_all();
            if !view.discard_on_close {
                view.flush();
            }
        })
        .detach();
        Self {
            owner: owner.downgrade(),
            interactive: true,
            viewport: None,
            origin: Rc::new(Cell::new(Point::default())),
            focus,
            _node_navigation: node_navigation,
            docs: docs.into_iter().map(Session::new).collect(),
            active: 0,
            directory,
            save_epoch: 0,
            save_error: String::new(),
            load_error: load_error.unwrap_or_default(),
            discard_on_close: false,
            running: HashMap::new(),
            drawing: None,
            playback: None,
            study_example: false,
            study_json: None,
            sidebar: None,
            archived: false,
            menu: Menu::None,
            library_notice: None,
            action_scroll: ScrollHandle::new(),
            editor: None,
            drag: None,
            link_from: None,
            area: Rc::new(Cell::new(Bounds::default())),
            composer,
            next_focus: Some(FocusTarget::Composer),
            annotate: Default::default(),
            followup: Default::default(),
            study_scroll: ScrollHandle::new(),
            study_replay: 0,
            #[cfg(all(test, feature = "workspace-tests", debug_assertions))]
            legacy_example: false,
        }
    }

    fn composer(doc: &Document, window: &mut Window, cx: &mut Context<Self>) -> Composer {
        let state = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 5)
                .submit_on_enter(true)
                .placeholder(if doc.study.enabled {
                    "输入想了解的概念，或继续追问…"
                } else {
                    "描述要画的流程，或继续提问…"
                })
                .default_value(doc.draft.clone())
        });
        if !doc.draft.is_empty() {
            state.update(cx, crate::ui::form::resume_draft);
        }
        let id = doc.id.clone();
        let events = cx.subscribe(&state, move |this, input, event: &InputEvent, cx| {
            if this.current().doc.id != id || this.editor.is_some() {
                return;
            }
            match event {
                InputEvent::Change => {
                    let value = input.read(cx).value().to_string();
                    if this.current().doc.draft != value {
                        let s = this.current_mut();
                        s.doc.draft = value;
                        s.touch();
                        this.schedule(cx);
                    }
                }
                InputEvent::PressEnter { shift: false, .. } if this.interactive => {
                    this.send(false, cx)
                }
                _ => {}
            }
        });
        Composer {
            state,
            _events: events,
        }
    }

    fn current(&self) -> &Session {
        &self.docs[self.active]
    }

    fn current_mut(&mut self) -> &mut Session {
        &mut self.docs[self.active]
    }

    fn flush(&mut self) -> bool {
        self.save_error.clear();
        for s in &mut self.docs {
            if s.dirty {
                match s.doc.save(&self.directory) {
                    Ok(()) => s.dirty = false,
                    Err(e) => self.save_error = format!("「{}」未保存 · {e}", s.doc.title),
                }
            }
        }
        self.save_error.is_empty()
    }

    fn schedule(&mut self, cx: &mut Context<Self>) {
        self.save_epoch += 1;
        let epoch = self.save_epoch;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(420))
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.save_epoch == epoch {
                    view.flush();
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.current_mut().touch();
        self.schedule(cx);
    }

    fn select_doc(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = index;
        self.drawing = None;
        self.playback = None;
        self.study_example = false;
        self.study_json = None;
        self.drag = None;
        self.editor = None;
        self.link_from = None;
        self.menu = Menu::None;
        self.archived = false;
        // 侧边栏追问只属于当前画布，换画布时一并收起。
        self.stop_followup();
        self.followup = Default::default();
        let session = self.current_mut();
        session.doc.archived = false;
        session.doc.unread = false;
        self.adapt_layout();
        self.composer = Self::composer(&self.current().doc, window, cx);
        window.focus(&self.focus, cx);
        self.next_focus = self
            .current()
            .doc
            .graph
            .nodes
            .is_empty()
            .then_some(FocusTarget::Composer);
        self.changed(cx);
    }

    fn new_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.docs.insert(0, Session::new(Document::default()));
        self.select_doc(0, window, cx);
    }

    fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = if self.menu == menu { Menu::None } else { menu };
        self.link_from = None;
        cx.notify();
    }

    fn open_model_settings(&mut self, cx: &mut Context<Self>) {
        self.menu = Menu::None;
        let _ = self.owner.update(cx, |app, cx| {
            if !app.nav_locked() {
                app.open_ai_settings(cx);
            }
        });
        cx.notify();
    }

    fn size(&self) -> Pos {
        let area = self.area.get().size;
        Pos::new(area.width.as_f32().max(1.), area.height.as_f32().max(1.))
    }

    fn adapt_layout(&mut self) {
        if self.drag.is_none() {
            let width = self.size().x;
            let doc = &mut self.current_mut().doc;
            doc.view.adapt_width(&doc.graph, width);
        }
    }

    fn camera(&self, scene: &Scene) -> Camera {
        let view = &self.current().doc.view;
        view.cameras
            .get(&view.focus)
            .copied()
            .unwrap_or_else(|| Camera::fit(scene.bounds, self.size()))
    }

    fn set_camera(&mut self, camera: Camera) {
        let view = &mut self.current_mut().doc.view;
        view.cameras.insert(view.focus.clone(), camera);
    }

    fn fit(&mut self, cx: &mut Context<Self>) {
        let view = &mut self.current_mut().doc.view;
        view.cameras.remove(&view.focus);
        self.adapt_layout();
        self.changed(cx);
    }

    fn zoom(&mut self, factor: f32, pivot: Pos, cx: &mut Context<Self>) {
        let d = &self.current().doc;
        let mut camera = self.camera(&Scene::build(&d.graph, &d.view));
        camera.zoom_at(pivot, factor);
        self.set_camera(camera);
        self.changed(cx);
    }

    fn select(&mut self, id: &str, cx: &mut Context<Self>) {
        self.drawing = None;
        let s = self.current_mut();
        let changed = s.doc.view.selected != id;
        s.doc.view.selected = id.into();
        s.feedback.clear();
        s.highlights.clear();
        s.error.clear();
        self.menu = Menu::None;
        if changed {
            self.changed(cx);
        } else {
            cx.notify();
        }
    }

    fn step(&mut self, redo: bool, cx: &mut Context<Self>) {
        self.drawing = None;
        self.link_from = None;
        self.menu = Menu::None;
        self.current_mut().step(redo);
        self.show_selected();
        self.schedule(cx);
    }

    fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.current().doc.graph.node(id).is_none() {
            return;
        }
        self.drawing = None;
        let d = &mut self.current_mut().doc;
        d.view.toggle(&d.graph, id);
        self.show_selected();
        self.menu = Menu::None;
        self.changed(cx);
    }

    fn focus_scope(&mut self, id: &str, cx: &mut Context<Self>) {
        let d = &mut self.current_mut().doc;
        d.view.enter(&d.graph, id);
        self.scope_changed(cx);
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        let d = &mut self.current_mut().doc;
        d.view.back(&d.graph);
        self.scope_changed(cx);
    }

    fn scope_changed(&mut self, cx: &mut Context<Self>) {
        self.drawing = None;
        self.current_mut().feedback.clear();
        self.link_from = None;
        self.menu = Menu::None;
        self.next_focus = Some(FocusTarget::Board);
        self.show_selected();
        self.changed(cx);
    }

    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        self.drawing = None;
        let s = self.current_mut();
        let id = s.doc.view.selected.clone();
        if id.is_empty() {
            return;
        }
        let mut next = s.doc.graph.clone();
        next.remove(&id);
        match s.commit(next, None, "") {
            Ok(()) => s.feedback = "已删除，可撤销恢复".into(),
            Err(e) => s.error = e,
        }
        self.menu = Menu::None;
        self.link_from = None;
        self.schedule(cx);
    }
}
