pub(super) mod desktop;
mod drafts;
pub(super) mod publish;
use super::{
    GxboardApp,
    state::{FormFields, InputId, NotesUi},
    studio::mini,
};
use crate::ui::{motion, workspace as ws};
use crate::{
    store::{Note, PersistentState},
    theme::*,
};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, button::ButtonVariants, tab::Tab, tooltip::Tooltip};
use quiet_md_editor::{
    editor::{menus::SlashKind, view::Mark},
    embed::{EditorView, EditorViewEvent},
};

enum NoteChange<'a> {
    Save(Note),
    Delete(&'a str),
}

fn commit_note(
    state: &mut PersistentState,
    mut snapshot: PersistentState,
    change: NoteChange<'_>,
    write: impl FnOnce(&PersistentState) -> Result<(), String>,
) -> Result<(), String> {
    match change {
        NoteChange::Save(note) => {
            GxboardApp::record_recent(&mut snapshot.recent_items, format!("note:{}", note.id));
            if let Some(old) = snapshot.notes.iter_mut().find(|old| old.id == note.id) {
                *old = note;
            } else {
                snapshot.notes.insert(0, note);
            }
        }
        NoteChange::Delete(id) => {
            let key = format!("note:{id}");
            snapshot.notes.retain(|note| note.id != id);
            snapshot.publishing.links.retain(|link| link.local != id);
            snapshot.recent_items.retain(|(k, _)| k != &key);
            snapshot.pinned_connections.remove(&key);
            if snapshot.home_selected.as_ref() == Some(&key) {
                snapshot.home_selected = None;
            }
        }
    }
    // 已保存列表也是草稿比较的基准，写入成功前不能替换。
    write(&snapshot)?;
    state.notes = snapshot.notes;
    state.publishing = snapshot.publishing;
    state.recent_items = snapshot.recent_items;
    state.pinned_connections = snapshot.pinned_connections;
    state.home_selected = snapshot.home_selected;
    Ok(())
}

impl NotesUi {
    fn reset_editor(&mut self, fields: &mut FormFields, saved: Option<Note>) {
        self.confirm_delete = false;
        self.rich = None;
        self.focus_body = false;
        self.status.clear();
        self.selected = saved.as_ref().map(|note| note.id.clone());
        if saved.is_none() {
            self.view = 0;
            self.draft_id = uuid::Uuid::new_v4().to_string();
        }
        let note = saved.unwrap_or_default();
        fields.note_title = note.title;
        fields.note_body = note.body;
        self.quiet_xml = note.quiet_xml;
    }

    fn editor_status(&self, dirty: bool) -> &str {
        if !self.status.is_empty() {
            &self.status
        } else if self.draft_error {
            if !dirty && self.selected.is_some() {
                "笔记已保存，草稿缓存不可用"
            } else {
                "草稿缓存不可用，请手动保存"
            }
        } else if dirty {
            if self.written == self.revision {
                "草稿已暂存 · 未保存为文档"
            } else {
                "正在暂存草稿…"
            }
        } else if self.selected.is_some() {
            "已保存到本地"
        } else {
            ""
        }
    }
}

pub(super) struct Session {
    view: Entity<EditorView>,
    _subscription: Subscription,
    reading: bool,
}

#[derive(Clone, Copy)]
enum Format {
    Mark(Mark),
    Block(SlashKind),
}

const FORMAT_BUTTON: f32 = 30.;
const FORMAT_PADDING: f32 = 4.;
const DIVIDER_WIDTH: f32 = 11.;
const FORMAT_WIDTH: f32 = 16. * FORMAT_BUTTON + 3. * DIVIDER_WIDTH + 12.;

fn reveal(id: &'static str, open: bool, window: &mut Window, cx: &mut App) -> f32 {
    gpui_base::transition(
        id,
        if open { 1. } else { 0. },
        motion::transition(motion::REVEAL, motion::enabled(window, cx)),
        window,
        cx,
    )
}

// 内容保持展开时的尺寸，只裁切外层，避免收起时按钮和输入框被挤到下一行。
fn reveal_rows(progress: f32, height: f32, content: impl IntoElement) -> Div {
    div()
        .flex_none()
        .h(px(height * progress))
        .overflow_hidden()
        .opacity(progress)
        .child(div().h(px(height)).child(content))
}

fn divider() -> Div {
    div()
        .flex_none()
        .w(px(1.))
        .h(px(16.))
        .mx(px((DIVIDER_WIDTH - 1.) / 2.))
        .bg(border())
}

impl GxboardApp {
    pub(super) fn prepare_notebook(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.features.notes.view;
        if mode == 3 {
            return;
        }
        let reading = mode != 0;
        if self.features.notes.rich.is_none() {
            let f = &self.features.forms;
            let xml = self.features.notes.quiet_xml.as_deref();
            let view =
                cx.new(|cx| EditorView::open_note(&f.note_body, xml, &f.note_title, window, cx));
            let sub = cx.subscribe(&view, |a, view, event, cx| {
                if !a
                    .features
                    .notes
                    .rich
                    .as_ref()
                    .is_some_and(|s| s.view == view)
                {
                    return;
                }
                match event {
                    EditorViewEvent::Changed if a.features.notes.view == 0 => {
                        let f = &mut a.features.forms;
                        let (body, xml) = view.read(cx).snapshot(&f.note_body, cx);
                        f.note_body = body;
                        a.features.notes.quiet_xml = Some(xml);
                        a.schedule_drafts(cx);
                        a.features.notes.status.clear();
                        a.features.notes.confirm_delete = false;
                    }
                    EditorViewEvent::Save => a.note_save(cx),
                    EditorViewEvent::SetReading(ro) => {
                        a.features.notes.view = if *ro { 2 } else { 0 }
                    }
                    EditorViewEvent::BackspaceAtStart => {
                        a.features.notes.desktop.focus = Some(InputId::NoteTitle)
                    }
                    EditorViewEvent::Duplicate => {
                        let title = format!("{} · 副本", a.features.forms.note_title);
                        let body = a.features.forms.note_body.clone();
                        let xml = a.features.notes.quiet_xml.clone();
                        a.insert_note(title, body, xml, cx);
                    }
                    EditorViewEvent::PickTime { .. } => {
                        view.update(cx, |v, cx| v.clear_reminder_pick(cx));
                        a.note_notice("笔记不提供系统日程提醒", cx)
                    }
                    _ => return,
                }
                cx.notify()
            });
            self.features.notes.rich = Some(Session {
                view,
                _subscription: sub,
                reading: false,
            });
        }
        let session = self.features.notes.rich.as_mut().unwrap();
        if session.reading != reading {
            session
                .view
                .update(cx, |view, cx| view.set_read_only(reading, cx));
            session.reading = reading;
        }
        if std::mem::take(&mut self.features.notes.focus_body) {
            let h = session.view.focus_handle(cx);
            window.focus(&h, cx);
        }
    }

    fn format_bar(&self, narrow: bool, cx: &mut Context<Self>) -> Div {
        let mut first = div().flex().items_center().flex_none();
        let mut second = div().flex().items_center().flex_none();
        for (i, (icon, label, action)) in [
            (
                "heading-1",
                "转换为一级标题",
                Format::Block(SlashKind::Heading(1)),
            ),
            (
                "heading-2",
                "转换为二级标题",
                Format::Block(SlashKind::Heading(2)),
            ),
            ("type", "转换为正文", Format::Block(SlashKind::Text)),
            ("bold", "加粗  Ctrl+B", Format::Mark(Mark::Bold)),
            ("italic", "斜体  Ctrl+I", Format::Mark(Mark::Italic)),
            ("underline", "下划线  Ctrl+U", Format::Mark(Mark::Underline)),
            ("strikethrough", "删除线", Format::Mark(Mark::Strike)),
            ("code", "行内代码", Format::Mark(Mark::Code)),
            ("list", "无序列表", Format::Block(SlashKind::Bullet)),
            (
                "list-ordered",
                "有序列表",
                Format::Block(SlashKind::Ordered),
            ),
            ("list-checks", "待办事项", Format::Block(SlashKind::Todo)),
            ("quote", "引用", Format::Block(SlashKind::Quote)),
            ("square-code", "代码块", Format::Block(SlashKind::Code)),
            ("table-2", "插入表格", Format::Block(SlashKind::Table)),
            ("image", "插入图片", Format::Block(SlashKind::Image)),
            ("link", "插入链接", Format::Block(SlashKind::Link)),
        ]
        .into_iter()
        .enumerate()
        {
            let row = if i < 8 { &mut first } else { &mut second };
            if matches!(i, 3 | 13) {
                row.extend([divider().into_any_element()]);
            }
            row.extend([mini(("note-format", i), icon, label)
                .size(px(FORMAT_BUTTON))
                .on_click(cx.listener(move |a, _, w, cx| {
                    let Some(s) = &a.features.notes.rich else {
                        return;
                    };
                    if s.reading {
                        return;
                    }
                    a.features.notes.desktop.focus = None;
                    let editor = s.view.read(cx).editor().clone();
                    editor.update(cx, |ed, cx| {
                        ed.focus(w, cx);
                        match action {
                            Format::Mark(m) => ed.toggle_mark(m, w, cx),
                            Format::Block(b) => {
                                use quiet_md_editor::{editor::menus, embed::BlockKind as Kind};
                                let kind = match b {
                                    SlashKind::Heading(n) => menus::heading(n),
                                    SlashKind::Text => Kind::Text,
                                    SlashKind::Bullet => Kind::Bullet,
                                    SlashKind::Ordered => Kind::Ordered { seq: None },
                                    SlashKind::Todo => Kind::Todo { done: false },
                                    SlashKind::Quote => Kind::Quote,
                                    SlashKind::Code => menus::code_block(""),
                                    _ => return ed.run_slash(b, w, cx),
                                };
                                ed.turn(kind, false, w, cx)
                            }
                        }
                    })
                }))
                .into_any_element()]);
        }
        div()
            .debug_selector(|| "note-format-bar".into())
            .flex()
            .items_center()
            .flex_none()
            .px(px(6.))
            .py(px(FORMAT_PADDING))
            .rounded(px(10.))
            .bg(fg_color().opacity(if is_dark() { 0.047 } else { 0.038 }))
            .when(narrow, |s| s.flex_col())
            .child(first)
            .when(!narrow, |s| s.child(divider()))
            .child(second)
    }

    fn note_library(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let note = &self.features.notes;
        let query = self.features.forms.note_search.trim();
        let mut tree = div()
            .id("doc-tree")
            .flex()
            .flex_col()
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .gap_1();
        let docs = self.documents(query);
        for drafts in [true, false] {
            let count = docs.iter().filter(|d| d.draft == drafts).count();
            if count == 0 {
                continue;
            }
            let hidden = query.is_empty()
                && if drafts {
                    note.drafts_hidden
                } else {
                    note.library_hidden
                };
            let progress = reveal(
                if drafts { "note-drafts" } else { "note-saved" },
                !hidden,
                window,
                cx,
            );
            tree = tree.child(
                div()
                    .id(format!("doc-folder-{drafts}"))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .rounded_md()
                    .px_1()
                    .py_2()
                    .when(query.is_empty(), |s| {
                        s.cursor_pointer().hover(|s| s.bg(hover_fill()))
                    })
                    .text_size(px(13.))
                    .text_color(fg_secondary())
                    .font_weight(WEIGHT_SEMIBOLD)
                    .when(query.is_empty(), |s| {
                        s.child(super::kit_icon(
                            if hidden {
                                "chevron-right"
                            } else {
                                "chevron-down"
                            },
                            14.,
                            fg_muted(),
                        ))
                    })
                    .child(if drafts { "草稿" } else { "本地文档" })
                    .child(div().flex_1())
                    .child(count.to_string())
                    .on_click(cx.listener(move |a, _, _, cx| {
                        if !a.features.forms.note_search.trim().is_empty() {
                            return;
                        }
                        let n = &mut a.features.notes;
                        if drafts {
                            n.drafts_hidden ^= true
                        } else {
                            n.library_hidden ^= true
                        }
                        cx.notify()
                    })),
            );
            if progress <= 0. {
                continue;
            }
            const ROW: f32 = 62.;
            const GAP: f32 = 4.;
            let mut group = div().flex().flex_col().gap(px(GAP));
            for d in docs.iter().filter(|d| d.draft == drafts) {
                let selected = d.id == note.key();
                let id = d.id.clone();
                group = group.child(
                    // 选中条不占文字宽度，标题与预览在切换文档时保持对齐。
                    ws::item(format!("doc-{id}"), selected)
                        .flex_col()
                        .items_stretch()
                        .gap(px(4.))
                        .h(px(ROW))
                        .justify_center()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(super::kit_icon(
                                    if drafts { "pencil" } else { "file-text" },
                                    15.,
                                    if selected {
                                        accent_color()
                                    } else {
                                        fg_secondary()
                                    },
                                ))
                                .child(
                                    div()
                                        .truncate()
                                        .min_w_0()
                                        .flex_1()
                                        .text_size(px(14.))
                                        .font_weight(WEIGHT_SEMIBOLD)
                                        .text_color(if selected {
                                            accent_color()
                                        } else {
                                            fg_color()
                                        })
                                        .child(d.title.clone()),
                                ),
                        )
                        .child(
                            div()
                                .pl(px(23.))
                                .truncate()
                                .text_size(px(12.))
                                .text_color(fg_secondary())
                                .child(d.snippet.clone()),
                        )
                        .on_click(cx.listener(move |a, _, _, cx| a.note_select(&id, cx))),
                )
            }
            tree = tree.child(reveal_rows(
                progress,
                (ROW + GAP) * count as f32 - GAP,
                group,
            ));
        }
        if docs.is_empty() {
            let empty = query.is_empty();
            tree =
                tree.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .pt(px(32.))
                        .gap_2()
                        .when_else(
                            empty,
                            |s| s.child(crate::ui::art::FOLDER.image().w(px(104.)).h(px(70.))),
                            |s| s.child(super::kit_icon("file-search", 26., fg_muted())),
                        )
                        .child(div().text_size(px(14.)).font_weight(WEIGHT_SEMIBOLD).child(
                            if empty {
                                "还没有笔记"
                            } else {
                                "没有匹配的笔记"
                            },
                        ))
                        .child(
                            div()
                                .text_center()
                                .text_size(px(12.))
                                .line_height(px(20.))
                                .text_color(fg_muted())
                                .child(if empty {
                                    "在右侧开始写，草稿会自动暂存"
                                } else {
                                    "换个关键词试试"
                                }),
                        ),
                )
        }
        ws::rail(width)
            .debug_selector(|| "notes-library".into())
            .h_full()
            .child(
                ws::heading("notebook-pen", "文档库").child(
                    mini("note-new", "plus", "新建笔记  Ctrl+N")
                        .on_click(cx.listener(|a, _, _, cx| a.note_new(cx))),
                ),
            )
            .child(self.input_box(InputId::NoteSearch, "搜索标题、正文和草稿", cx))
            .child(tree)
            .child(
                div()
                    .border_t_1()
                    .border_color(border_soft())
                    .pt_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        self.icon_action(
                            "note-import-file",
                            "file-input",
                            "导入 MD",
                            false,
                            cx,
                            Self::import_note,
                        )
                        .tooltip("导入 Markdown 文件")
                        .flex_1(),
                    ),
            )
    }

    fn note_header(&self, width: f32, show_new: bool, cx: &mut Context<Self>) -> Div {
        let compact = width < 680.;
        let note = &self.features.notes;
        let modes = [
            ("pencil-line", "撰写"),
            ("columns-2", "分栏"),
            ("book-open", "阅读"),
            ("code-xml", "源码"),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (icon, label))| {
            Tab::new()
                .aria_label(label)
                .when(compact, |tab| {
                    tab.tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .whitespace_nowrap()
                        .child(super::kit_icon(
                            icon,
                            16.,
                            if i == note.view {
                                fg_color()
                            } else {
                                fg_secondary()
                            },
                        ))
                        .when(!compact, |s| s.child(label)),
                )
        });
        div()
            .debug_selector(|| "notes-header".into())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(if width < 400. {
                2.
            } else if compact {
                4.
            } else {
                6.
            }))
            .pb(px(10.))
            .border_b_1()
            .border_color(border_soft())
            .child(
                mini(
                    "doc-toggle",
                    if note.collapsed {
                        "panel-left-open"
                    } else {
                        "panel-left-close"
                    },
                    if note.collapsed {
                        "展开文档库"
                    } else {
                        "收起文档库"
                    },
                )
                .on_click(cx.listener(|app, _, _, cx| {
                    app.features.notes.collapsed ^= true;
                    cx.notify()
                })),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(if compact { 154. } else { 312. }))
                    .child(super::section_tabs(
                        "note-modes",
                        note.view,
                        modes,
                        cx,
                        |app, i, _| {
                            app.features.notes.view = i;
                            app.features.notes.confirm_delete = false;
                            app.features.notes.desktop.focus = None;
                        },
                    )),
            )
            .when(show_new, |s| {
                s.child(
                    mini("note-create", "file-plus", "新建笔记  Ctrl+N")
                        .on_click(cx.listener(|app, _, _, cx| app.note_new(cx))),
                )
            })
            .child(div().flex_1())
            .when(note.view == 0, |s| {
                s.child(
                    mini(
                        "note-format-toggle",
                        "case-sensitive",
                        if note.format_hidden {
                            "展开格式栏"
                        } else {
                            "收起格式栏"
                        },
                    )
                    .when(!note.format_hidden, |b| b.bg(primary_soft()))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.features.notes.format_hidden ^= true;
                        cx.notify()
                    })),
                )
            })
            .when(width >= 480., |s| s.child(divider()))
            .when(width < 480., |s| {
                s.child(
                    mini("note-save", "save", "保存笔记  Ctrl+S")
                        .on_click(cx.listener(|a, _, _, cx| a.note_save(cx))),
                )
                .child(
                    mini("note-publish", "send", "发布笔记")
                        .disabled(note.publishing.busy.is_some())
                        .on_click(cx.listener(|a, _, _, cx| a.open_publish(cx))),
                )
            })
            .when(width >= 480., |s| {
                s.child(
                    self.icon_action("note-save", "save", "保存", false, cx, Self::note_save)
                        .tooltip("保存笔记  Ctrl+S"),
                )
                .child(
                    self.icon_action(
                        "note-publish",
                        "send",
                        if note.publishing.busy.is_some() {
                            "进行中"
                        } else {
                            "发布"
                        },
                        true,
                        cx,
                        Self::open_publish,
                    )
                    .disabled(note.publishing.busy.is_some()),
                )
            })
    }

    pub(super) fn render_notes_manager(
        &self,
        size: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = size.width.as_f32();
        let note = &self.features.notes;
        let mode = note.view;
        let dirty = self.note_dirty();
        let sidebar = reveal("notes-sidebar", !note.collapsed, window, cx);
        let format = reveal("notes-format", mode == 0 && !note.format_hidden, window, cx);
        let compact = note.desktop.compact == Some(true);
        let rail = if compact { 202. } else { 228. };
        let inset = if compact { 14. } else { 22. };
        let library_width = (rail + ws::GUTTER) * sidebar;
        let inner = width - library_width - 2. * (ws::GUTTER + inset + 1.);
        let narrow = inner < FORMAT_WIDTH;
        let mut status = format!("{} 字", self.features.forms.note_body.chars().count());
        for part in [
            note.editor_status(dirty),
            note.publishing.busy.unwrap_or(""),
        ] {
            if !part.is_empty() {
                status.push_str("   ·   ");
                status.push_str(part);
            }
        }
        let mut content = div().flex().flex_1().min_h_0().min_w_0().gap(px(14.));
        if matches!(mode, 1 | 3) {
            content = content.child(div().flex_1().min_w_0().h_full().child(self.input_box(
                InputId::NoteBody,
                "输入 Markdown…",
                cx,
            )))
        }
        if mode != 3
            && let Some(s) = &note.rich
        {
            content = content.child(
                div()
                    .h_full()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(s.view.clone()),
            )
        }
        let page = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .when(matches!(mode, 0 | 2), |s| s.max_w(px(960.)))
            .child(self.input_box(InputId::NoteTitle, "未命名笔记", cx))
            .when(format > 0., |s| {
                let rows = if narrow { 2. } else { 1. };
                let height = rows * FORMAT_BUTTON + 2. * FORMAT_PADDING + 8.;
                s.child(reveal_rows(
                    format,
                    height,
                    div().flex().child(self.format_bar(narrow, cx)),
                ))
            })
            .when(matches!(mode, 1 | 3), |s| {
                s.child(
                    div()
                        .text_size(px(13.))
                        .text_color(warning_text())
                        .child("源码编辑将按 Markdown 重建正文，部分富文本样式可能丢失。"),
                )
            })
            // 仅在空白页展示品牌折面，输入、选区、分栏和真实文档都使用编辑器的完整区域。
            .child(
                content
                    .debug_selector(|| "note-body".into())
                    .relative()
                    .when(
                        mode == 0
                            && self.features.forms.note_body.is_empty()
                            && is_dark()
                            && size.height >= px(638.)
                            && !compact,
                        |s| {
                            s.child(
                                super::studio::folded_mark()
                                    .absolute()
                                    .right_0()
                                    .bottom_0()
                                    .w(px(300.))
                                    .h(px(184.))
                                    .opacity(0.62),
                            )
                        },
                    ),
            );
        let editor = ws::document()
            .debug_selector(|| "notes-editor".into())
            .px(px(inset))
            .py(px(12.))
            .child(self.note_header(inner, sidebar == 0., cx))
            .child(
                div()
                    .flex()
                    .justify_center()
                    .flex_1()
                    .min_h_0()
                    .py(px(8.))
                    .child(page),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_none()
                    .pt_2()
                    .border_t_1()
                    .border_color(border_soft())
                    .child(super::kit_icon("text-align-start", 15., fg_muted()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(if note.draft_error || !note.status.is_empty() {
                                danger_text()
                            } else if dirty {
                                warning_text()
                            } else {
                                fg_secondary()
                            })
                            .child(status.clone())
                            .id("notes-status")
                            .tooltip(move |w, cx| Tooltip::new(status.clone()).build(w, cx)),
                    )
                    .when(dirty || note.selected.is_some(), |s| {
                        s.child(
                            self.icon_action(
                                "note-delete",
                                if dirty { "undo-2" } else { "trash" },
                                match (dirty, note.confirm_delete) {
                                    (true, false) => "放弃草稿",
                                    (true, true) => "确认放弃",
                                    (false, false) => "删除笔记",
                                    (false, true) => "确认删除",
                                },
                                false,
                                cx,
                                Self::note_delete,
                            )
                            .when(note.confirm_delete, |b| b.danger()),
                        )
                    })
                    .when(note.confirm_delete, |s| {
                        s.child(self.icon_action(
                            "note-cancel-delete",
                            if dirty { "pencil-line" } else { "x" },
                            if dirty { "继续编辑" } else { "取消" },
                            false,
                            cx,
                            |a, cx| {
                                a.features.notes.confirm_delete = false;
                                cx.notify()
                            },
                        ))
                    })
                    .child(
                        mini("export-note", "file-output", "导出 Markdown 文件").on_click(
                            cx.listener(|a, _, _, cx| {
                                a.save_file(
                                    "note.md",
                                    a.features.forms.note_body.clone().into_bytes(),
                                    cx,
                                )
                            }),
                        ),
                    ),
            );
        ws::split(false)
            .gap_0()
            .when(sidebar > 0., |s| {
                s.child(
                    div()
                        .relative()
                        .flex_none()
                        .w(px(library_width))
                        .overflow_hidden()
                        .opacity(sidebar)
                        .child(
                            self.note_library(rail, window, cx)
                                .absolute()
                                .top_0()
                                .right(px(ws::GUTTER)),
                        ),
                )
            })
            .child(editor)
            .into_any_element()
    }
    fn insert_note(
        &mut self,
        title: String,
        body: String,
        quiet_xml: Option<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.note_new(cx);
        self.features.forms.note_title = title;
        self.features.forms.note_body = body;
        self.features.notes.quiet_xml = quiet_xml;
        self.features.notes.desktop.focus = None;
        self.try_save_note(cx)
    }
    pub(super) fn note_dirty(&self) -> bool {
        let f = &self.features.forms;
        match self
            .features
            .notes
            .selected
            .as_ref()
            .and_then(|id| self.state.notes.iter().find(|n| &n.id == id))
        {
            Some(n) => {
                n.title != f.note_title
                    || n.body != f.note_body
                    || n.quiet_xml != self.features.notes.quiet_xml
            }
            None => !f.note_title.is_empty() || !f.note_body.is_empty(),
        }
    }
    fn park_note(&mut self) {
        let dirty = self.note_dirty();
        let n = &mut self.features.notes;
        let key = n.key().to_owned();
        n.confirm_delete = false;
        n.rich = None;
        n.focus_body = false;
        if dirty {
            let f = &self.features.forms;
            n.drafts.insert(
                key,
                (
                    f.note_title.clone(),
                    f.note_body.clone(),
                    n.quiet_xml.take(),
                ),
            );
        } else {
            n.drafts.remove(&key);
        }
    }
    pub(super) fn import_note(&mut self, cx: &mut Context<Self>) {
        self.open_file(cx, |app, path, cx| match read_markdown(&path) {
            Ok((title, body)) => {
                if app.insert_note(title, body, None, cx) {
                    app.note_notice("已将文档导入本地笔记", cx)
                }
            }
            Err(e) => app.note_notice(e, cx),
        })
    }

    pub(super) fn note_new(&mut self, cx: &mut Context<Self>) {
        self.show_note_editor(cx);
        self.park_note();
        self.features
            .notes
            .reset_editor(&mut self.features.forms, None);
        self.schedule_drafts(cx);
        self.features.notes.desktop.focus = Some(InputId::NoteTitle);
        cx.notify();
    }

    pub(super) fn note_select(&mut self, id: &str, cx: &mut Context<Self>) {
        self.show_note_editor(cx);
        if id == self.features.notes.key() {
            return;
        }
        let note = self.state.notes.iter().find(|note| note.id == id).cloned();
        if note.is_none() && !self.features.notes.drafts.contains_key(id) {
            return;
        }
        self.park_note();
        self.features.notes.selected = note.as_ref().map(|n| n.id.clone());
        if note.is_some() {
            self.remember(format!("note:{id}"))
        } else {
            self.features.notes.draft_id = id.into()
        }
        let draft = self.features.notes.drafts.remove(id);
        if draft.is_some() {
            self.features.notes.view = 0;
            self.note_notice("已恢复本地草稿", cx)
        }
        let Some((title, body, xml)) =
            draft.or_else(|| note.map(|n| (n.title, n.body, n.quiet_xml)))
        else {
            return;
        };
        self.features.forms.note_title = title;
        self.features.forms.note_body = body;
        self.features.notes.quiet_xml = xml;
        self.features.notes.status.clear();
        self.features.notes.desktop.focus = None;
        cx.notify();
    }

    fn write_note(&mut self, change: NoteChange<'_>) -> Result<(), String> {
        let snapshot = self.snapshot_for_save();
        let result = commit_note(&mut self.state, snapshot, change, PersistentState::save);
        self.save_error = result.as_ref().err().cloned();
        result
    }

    pub(super) fn note_save(&mut self, cx: &mut Context<Self>) {
        self.try_save_note(cx);
    }

    fn try_save_note(&mut self, cx: &mut Context<Self>) -> bool {
        self.features.notes.confirm_delete = false;
        let title = self.features.forms.note_title.trim().to_string();
        let body = self.features.forms.note_body.clone();
        if title.is_empty() && body.trim().is_empty() {
            self.features.notes.status = "标题和内容不能都为空".to_string();
            cx.notify();
            return false;
        }
        let title = if title.is_empty() {
            "未命名笔记".to_string()
        } else {
            title
        };
        let id = self.features.notes.save_id(&self.state.notes);
        let note = Note {
            id: id.clone(),
            title: title.clone(),
            body,
            quiet_xml: self.features.notes.quiet_xml.clone(),
        };
        let saved = self.write_note(NoteChange::Save(note)).is_ok();
        if saved {
            self.features.forms.note_title = title;
            self.features.notes.selected = Some(id);
            self.features.notes.status.clear();
        } else {
            self.features.notes.status = "未写入磁盘，请重试".into();
        }
        self.features.notes.revision += 1;
        self.flush_drafts();
        cx.notify();
        saved
    }

    fn check_note_change(&self, id: &str) -> Result<bool, String> {
        let current = self.features.notes.selected.as_deref() == Some(id);
        if self.features.notes.drafts.contains_key(id) || (current && self.note_dirty()) {
            return Err("笔记有尚未保存的内容，请先处理草稿".into());
        }
        Ok(current)
    }

    pub(super) fn save_assistant_note(&mut self, note: Note) -> Result<(), String> {
        let current = self.check_note_change(&note.id)?;
        let editor = current.then(|| note.clone());
        self.write_note(NoteChange::Save(note))
            .map_err(|_| "笔记保存失败，请重试".to_owned())?;
        if let Some(saved) = editor {
            self.features
                .notes
                .reset_editor(&mut self.features.forms, Some(saved));
        }
        Ok(())
    }

    pub(super) fn delete_saved_note(&mut self, id: &str) -> Result<(), String> {
        let current = self.check_note_change(id)?;
        if !self.state.notes.iter().any(|note| note.id == id) {
            return Err("笔记已移除".into());
        }
        self.flush_drafts();
        if self.features.notes.draft_error {
            return Err("草稿缓存不可用，未删除笔记".into());
        }
        self.write_note(NoteChange::Delete(id))
            .map_err(|_| "删除失败，已保留原笔记".to_string())?;
        if current {
            self.features
                .notes
                .reset_editor(&mut self.features.forms, None);
            self.features.notes.desktop.focus = None;
        }
        Ok(())
    }

    fn note_delete(&mut self, cx: &mut Context<Self>) {
        if !self.features.notes.confirm_delete {
            self.features.notes.confirm_delete = true;
            cx.notify();
            return;
        }
        self.features.notes.confirm_delete = false;
        if self.note_dirty() {
            if self.features.notes.discard_draft() {
                let saved = self
                    .features
                    .notes
                    .selected
                    .as_ref()
                    .and_then(|id| self.state.notes.iter().find(|note| &note.id == id))
                    .cloned();
                self.features
                    .notes
                    .reset_editor(&mut self.features.forms, saved);
                self.features.notes.desktop.focus = None;
            } else {
                self.features.notes.status = "未能清除草稿，已保留编辑内容".into();
            }
        } else if let Some(id) = self.features.notes.selected.clone()
            && let Err(error) = self.delete_saved_note(&id)
        {
            self.features.notes.status = error;
        }
        cx.notify();
    }
}

pub(super) fn read_markdown(path: &std::path::Path) -> Result<(String, String), String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "md" | "markdown" | "txt") {
        return Err("请选择 .md、.markdown 或 .txt 文件".into());
    }
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 2 * 1024 * 1024 {
        return Err("笔记文件不能超过 2 MB".into());
    }
    let text = std::fs::read_to_string(path).map_err(|_| "请使用 UTF-8 编码的文本文件")?;
    let title = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    Ok((title, text.trim_start_matches('\u{feff}').to_owned()))
}

#[cfg(test)]
mod note_tests {
    use super::{
        FormFields, Note, NoteChange, NotesUi, PersistentState, commit_note, read_markdown,
    };
    use quiet_md_editor::embed::{decode_note, encode_note};

    fn saved_note() -> Note {
        Note {
            id: "n".into(),
            title: "原题".into(),
            body: "原文".into(),
            quiet_xml: Some("<original/>".into()),
        }
    }

    #[test]
    fn failed_note_writes_preserve_the_saved_version_and_recent_items() {
        let mut state = PersistentState::default();
        state.notes.push(saved_note());
        state.recent_items.push(("note:n".into(), 1));
        state.pinned_connections.insert("note:n".into());
        state.home_selected = Some("note:n".into());
        for change in [
            NoteChange::Save(Note {
                body: "修改后".into(),
                ..saved_note()
            }),
            NoteChange::Save(Note {
                id: "new".into(),
                ..saved_note()
            }),
            NoteChange::Delete("n"),
        ] {
            let snapshot = state.clone();
            let result = commit_note(&mut state, snapshot, change, |staged| {
                assert_ne!(staged.notes, [saved_note()]);
                Err("磁盘已满".into())
            });
            assert_eq!(result, Err("磁盘已满".into()));
            assert_eq!(state.notes, [saved_note()]);
            assert_eq!(state.recent_items, [("note:n".into(), 1)]);
            assert!(state.pinned_connections.contains("note:n"));
            assert_eq!(state.home_selected.as_deref(), Some("note:n"));
        }
    }

    #[test]
    fn successful_delete_clears_only_that_notes_shortcuts() {
        let mut state = PersistentState::default();
        state.notes.push(saved_note());
        state.home_selected = Some("note:n".into());
        for key in ["note:n", "note:next"] {
            state.pinned_connections.insert(key.into());
            state.recent_items.push((key.into(), 1));
        }
        let snapshot = state.clone();
        commit_note(&mut state, snapshot, NoteChange::Delete("n"), |staged| {
            assert!(staged.notes.is_empty());
            assert_eq!(staged.recent_items, [("note:next".into(), 1)]);
            Ok(())
        })
        .unwrap();
        assert!(state.notes.is_empty());
        assert!(state.home_selected.is_none());
        assert_eq!(state.recent_items, [("note:next".into(), 1)]);
        assert!(state.pinned_connections.contains("note:next"));
        assert!(!state.pinned_connections.contains("note:n"));
    }

    #[test]
    fn discarding_a_draft_restores_text_and_rich_content_or_a_blank_editor() {
        let mut ui = NotesUi {
            draft_id: "old".into(),
            confirm_delete: true,
            focus_body: true,
            quiet_xml: Some("<draft/>".into()),
            ..Default::default()
        };
        let mut fields = FormFields::default();
        fields.note_title = "未保存".into();
        fields.note_body = "草稿".into();
        ui.reset_editor(&mut fields, Some(saved_note()));
        assert_eq!(ui.selected.as_deref(), Some("n"));
        assert_eq!(fields.note_title, "原题");
        assert_eq!(fields.note_body, "原文");
        assert_eq!(ui.quiet_xml.as_deref(), Some("<original/>"));
        assert!(!ui.confirm_delete && !ui.focus_body);
        ui.reset_editor(&mut fields, None);
        assert!(ui.selected.is_none());
        assert_ne!(ui.draft_id, "old");
        assert!(fields.note_title.is_empty() && fields.note_body.is_empty());
        assert!(ui.quiet_xml.is_none());
    }

    #[test]
    fn quiet_round_trip_restores_old_notes_and_keeps_the_heading() {
        let md = "---\nkind: test\n---\n\n# 项目\n\n第一行 **粗体**\n\n- [x] 验证\n\n|名称|数量|\n|---|---|\n|示例|1|\n\n```sql\nSELECT 1;\n```\n";
        let doc = decode_note(md, None, "宿主标题");
        let (body, xml) = encode_note(doc, md);
        assert!(body.starts_with("---\nkind: test\n---\n\n# 项目"), "{body}");
        assert!(!body.contains("宿主标题"));
        for term in ["**粗体**", "验证", "示例", "SELECT 1;"] {
            assert!(body.contains(term), "{body}");
        }
        let restored = decode_note("fallback", Some(&xml), "已改名");
        assert_eq!(restored.title.text, "已改名");
        assert_eq!(encode_note(restored, &body).0, body);
        let fallback = decode_note("原文", Some("<incomplete"), "");
        assert_eq!(fallback.blocks[0].text.text, "原文");
    }
    #[test]
    fn markdown_import_strips_bom_and_checks_file_type() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("案例.MD");
        std::fs::write(&path, "\u{feff}# 标题\n\n正文").unwrap();
        assert_eq!(
            read_markdown(&path).unwrap(),
            ("案例".into(), "# 标题\n\n正文".into())
        );
        assert!(read_markdown(&d.path().join("app.exe")).is_err());
    }
}
