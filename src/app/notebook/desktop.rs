use super::*;
use crate::app::DesktopApp;
use crate::ui::kit_icon;
use gpui_component::{
    WindowExt,
    dialog::{DialogEntrance, DialogId},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    Editor,
    Website,
    Settings,
}

#[derive(Default)]
pub(in crate::app) struct Desktop {
    root: Option<FocusHandle>,
    pub(in crate::app) focus: Option<InputId>,
    pub(super) section: Section,
    pub(super) compact: Option<bool>,
    notice: Option<String>,
    before_compact: bool,
    dialog: Option<DialogId>,
}

impl GxboardApp {
    pub(in crate::app) fn open_notebook_window(&mut self, cx: &mut Context<Self>) {
        self.open_desktop_app(DesktopApp::Notes, cx);
    }

    pub(in crate::app) fn close_notebook_app(&mut self, cx: &mut Context<Self>) -> bool {
        if self.features.notes.publishing.open {
            return false;
        }
        self.flush_drafts();
        if self.features.notes.draft_error && self.note_dirty() {
            self.note_notice("草稿暂存失败，请保存笔记后再关闭", cx);
            return false;
        }
        let notes = &mut self.features.notes;
        notes.rich = None;
        notes.desktop.root = None;
        notes.desktop.section = Section::Editor;
        notes.desktop.focus = None;
        notes.confirm_delete = false;
        true
    }

    pub(in crate::app) fn note_notice(
        &mut self,
        message: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        if self.desktop.active() == Some(DesktopApp::Notes) {
            self.features.notes.desktop.notice = Some(message.into());
            cx.notify();
        } else {
            self.set_toast(message, cx);
        }
    }

    pub(super) fn show_note_editor(&mut self, cx: &mut Context<Self>) {
        let notes = &mut self.features.notes;
        notes.desktop.section = Section::Editor;
        notes.publishing.open = false;
        notes.confirm_delete = false;
        notes.desktop.focus = None;
        cx.notify();
    }

    fn notebook_nav(&self, cx: &mut Context<Self>) -> Div {
        let notes = &self.features.notes;
        let active = notes.desktop.section;
        let mut nav = div().flex().items_center().gap(px(4.)).h_full().flex_none();
        for (i, (section, icon, label)) in [
            (Section::Editor, "square-pen", "本地笔记"),
            (Section::Website, "globe", "网站文章"),
            (Section::Settings, "settings-2", "发布设置"),
        ]
        .into_iter()
        .enumerate()
        {
            let selected = active == section;
            let color = if selected { fg_color() } else { fg_secondary() };
            nav = nav.child(
                div()
                    .id(("notebook-nav", i))
                    .debug_selector(move || format!("notebook-nav-{i}"))
                    .aria_label(label)
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(34.))
                    .gap(px(7.))
                    .px(px(13.))
                    .rounded(px(8.))
                    .text_color(color)
                    .cursor_pointer()
                    .when_else(
                        selected,
                        |s| s.bg(picked_color()).font_weight(WEIGHT_SEMIBOLD),
                        |s| s.hover(|s| s.bg(primary_soft())),
                    )
                    .child(kit_icon(icon, 16., color))
                    .child(label)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if selected {
                            return;
                        }
                        match section {
                            Section::Editor => app.show_note_editor(cx),
                            Section::Website => app.open_publications(cx),
                            Section::Settings => app.open_publish_settings(cx),
                        }
                    })),
            );
        }
        div()
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .h(px(46.))
            .bg(rail_color())
            .child(nav)
    }

    fn notebook_foreground(&self) -> bool {
        self.desktop.active() == Some(DesktopApp::Notes)
            && !self.features.assistant.visible
            && !self.features.studio.palette
            && self.dialog.is_none()
    }

    pub(in crate::app) fn render_notebook_app(
        &mut self,
        size: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let foreground = self.notebook_foreground();
        let can_focus = foreground && !self.nav_locked();
        let focus = self
            .features
            .notes
            .desktop
            .root
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        if can_focus && (self.focus_handle.is_focused(window) || window.focused(cx).is_none()) {
            window.focus(&focus, cx);
        }
        let width = size.width.as_f32();
        let compact = width < 790.;
        let notes = &mut self.features.notes;
        if notes.desktop.compact.replace(compact) != Some(compact) {
            if compact {
                notes.desktop.before_compact = notes.collapsed;
                notes.collapsed = true;
            } else {
                notes.collapsed = notes.desktop.before_compact;
            }
        }
        // 输入框在构建时记录聚焦请求。后台绘制保留请求，回到笔记后再交给输入框。
        let pending_focus = if can_focus {
            None
        } else {
            notes.desktop.focus.take()
        };
        let section = notes.desktop.section;
        let body = match section {
            Section::Editor => {
                if can_focus {
                    self.prepare_notebook(window, cx);
                }
                self.render_notes_manager(size, window, cx)
            }
            Section::Website => self.website_page(cx).into_any_element(),
            Section::Settings => self.publish_settings_page(cx).into_any_element(),
        };
        self.features.notes.desktop.focus = pending_focus;
        if foreground {
            self.sync_publication_dialog(window, cx);
            if let Some(message) = self.features.notes.desktop.notice.take() {
                window.push_notification(message, cx);
            }
        }
        let motion =
            can_focus && motion::enabled(window, cx) && !self.state.settings.reduced_motion;
        div()
            .id("notebook-window")
            .track_focus(&focus)
            .capture_key_down(cx.listener(Self::notebook_keys))
            .flex()
            .flex_col()
            .size_full()
            .bg(rail_color())
            .text_color(fg_color())
            .font_family(ui_font(cx))
            .text_size(px(typography().body))
            .child(self.notebook_nav(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(body)
                    .with_animation(
                        format!("notebook-page-{}", section as usize),
                        crate::app::studio::ease(motion::REVEAL, motion),
                        |s, v| s.opacity(0.72 + 0.28 * v),
                    ),
            )
            .into_any_element()
    }

    fn notebook_keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.notebook_foreground()
            || self.nav_locked()
            || event.keystroke.modifiers != Modifiers::control()
        {
            return;
        }
        let section = self.features.notes.desktop.section;
        match event.keystroke.key.as_str() {
            "1" => self.show_note_editor(cx),
            "2" if section != Section::Website => self.open_publications(cx),
            "3" if section != Section::Settings => self.open_publish_settings(cx),
            "n" => self.note_new(cx),
            "s" if section == Section::Editor => self.note_save(cx),
            "s" if section == Section::Settings => self.configure_site(false, cx),
            "f" if section == Section::Website => {
                self.features.notes.desktop.focus = Some(InputId::PublishSearch)
            }
            "f" if section == Section::Editor => {
                self.features.notes.collapsed = false;
                self.features.notes.desktop.focus = Some(InputId::NoteSearch);
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn sync_publication_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let notes = &mut self.features.notes;
        if !notes.publishing.open {
            if let Some(id) = notes.desktop.dialog.take() {
                window.close_dialog_by_id(id, cx);
            }
            return;
        }
        if notes.desktop.dialog.is_some() {
            return;
        }
        let owner = cx.entity();
        let entrance = if window.last_input_was_keyboard() {
            DialogEntrance::None
        } else {
            DialogEntrance::FadeSlide
        };
        notes.desktop.dialog = Some(window.open_dialog(cx, move |dialog, w, cx| {
            let close = owner.clone();
            let dialog = crate::theme::dialog_surface(dialog, entrance)
                .on_ok(|_, _, _| false)
                .on_close(move |_, _, cx| {
                    close.update(cx, |app, cx| {
                        app.features.notes.publishing.open = false;
                        app.features.notes.desktop.dialog = None;
                        cx.notify();
                    })
                });
            owner.update(cx, |app, cx| app.publishing_dialog(dialog, w, cx))
        }));
    }
}
