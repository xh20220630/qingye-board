use super::{GxboardApp, state::InputId, studio::mini};
use crate::{store::Note, theme::*};
use gpui::{prelude::*, *};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
    tab::TabBar,
};
use quiet_md_editor::{
    editor::{menus::SlashKind, view::Mark},
    embed::{EditorView, EditorViewEvent},
};
fn new_id(prefix: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|v| v.as_nanos())
        .unwrap_or_default();
    format!("{prefix}-{now}")
}

#[derive(IntoElement)]
pub(super) struct RichAnswer {
    pub index: usize,
    pub text: String,
}

impl RenderOnce for RichAnswer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        self.text.hash(&mut hash);
        let key = format!("quiet-answer-{}-{}", self.index, hash.finish());
        let view = window.use_keyed_state(key, cx, |window, cx| {
            let mut view = EditorView::open_note(&self.text, None, "", window, cx);
            view.set_read_only(true, cx);
            window.on_next_frame(|window, _| window.refresh());
            view
        });
        let measured = view.read(cx).content_height(cx);
        let height = if measured > 0. {
            measured + 6.
        } else {
            self.text.lines().count() as f32 * 30. + 32.
        };
        div()
            .relative()
            .overflow_hidden()
            .w_full()
            .h(px(height.clamp(68., 460.)))
            .child(view)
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
                        a.features.notes.status.clear();
                        a.features.notes.confirm_delete = false;
                    }
                    EditorViewEvent::Save => a.note_save(cx),
                    EditorViewEvent::SetReading(ro) => {
                        a.features.notes.view = if *ro { 2 } else { 0 }
                    }
                    EditorViewEvent::BackspaceAtStart => {
                        a.features.active_input = Some(InputId::NoteTitle)
                    }
                    EditorViewEvent::Duplicate => {
                        let title = format!("{} · 副本", a.features.forms.note_title);
                        let body = a.features.forms.note_body.clone();
                        let xml = a.features.notes.quiet_xml.clone();
                        a.insert_note(title, body, xml, cx);
                    }
                    EditorViewEvent::PickTime { .. } => {
                        view.update(cx, |v, cx| v.clear_reminder_pick(cx));
                        a.set_toast("笔记不提供系统日程提醒", cx)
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

    fn format_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .flex_wrap()
            .py(px(3.))
            .border_b_1()
            .border_color(border_soft())
            .flex_none();
        for (i, (icon, label, action)) in [
            (
                "heading-1",
                "一级标题",
                Format::Block(SlashKind::Heading(1)),
            ),
            (
                "heading-2",
                "二级标题",
                Format::Block(SlashKind::Heading(2)),
            ),
            ("type", "正文", Format::Block(SlashKind::Text)),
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
            if matches!(i, 3 | 8 | 12) {
                row = row.child(div().w(px(1.)).h(px(17.)).mx(px(4.)).bg(border()));
            }
            row = row.child(
                mini(("note-format", i), icon, label)
                    .size(px(29.))
                    .on_click(cx.listener(move |a, _, w, cx| {
                        let Some(s) = &a.features.notes.rich else {
                            return;
                        };
                        if s.reading {
                            return;
                        }
                        a.features.active_input = None;
                        let editor = s.view.read(cx).editor().clone();
                        editor.update(cx, |ed, cx| {
                            ed.focus(w, cx);
                            match action {
                                Format::Mark(m) => ed.toggle_mark(m, w, cx),
                                Format::Block(b) => ed.run_slash(b, w, cx),
                            }
                        })
                    })),
            );
        }
        row.into_any_element()
    }

    pub(super) fn render_notes_manager(&self, cx: &mut Context<Self>) -> AnyElement {
        let notes = &self.state.notes;
        let rows = notes
            .iter()
            .filter(|n| {
                format!("{} {}", n.title, n.body)
                    .to_lowercase()
                    .contains(&self.features.forms.note_search.trim().to_lowercase())
            })
            .map(|note| {
                let id = note.id.clone();
                let selected = self.features.notes.selected.as_deref() == Some(&note.id);
                let dirty = if selected {
                    self.note_dirty()
                } else {
                    self.features.notes.drafts.contains_key(&note.id)
                };
                div()
                    .id(format!("note-item-{}", note.id))
                    .w_full()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .when(selected, |s| s.bg(primary_soft()))
                    .cursor_pointer()
                    .hover(|s| s.bg(primary_soft()))
                    .on_click(cx.listener(move |this, _, _, cx| this.note_select(&id, cx)))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(WEIGHT_MEDIUM)
                            .text_color(fg_color())
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(if note.title.trim().is_empty() {
                                "未命名笔记".to_string()
                            } else {
                                if dirty {
                                    format!("●  {}", note.title)
                                } else {
                                    note.title.clone()
                                }
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(fg_muted())
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(note.body.lines().next().unwrap_or("").to_string()),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();

        let list = div()
            .w(px(234.0))
            .px(px(13.))
            .bg(rail_color())
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .border_r_1()
            .border_color(border_soft())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt(px(14.0))
                    .pb(px(8.0))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .child("笔记本"),
                    )
                    .child(
                        Button::new("note-new")
                            .primary()
                            .small()
                            .h(px(30.))
                            .label("＋ 新建")
                            .on_click(cx.listener(|app, _, _, cx| app.note_new(cx))),
                    ),
            )
            .child(self.action(
                "storage-config",
                "云端存储与同步",
                self.features.notes.storage_visible,
                cx,
                |app, cx| {
                    app.features.notes.storage_visible = !app.features.notes.storage_visible;
                    cx.notify()
                },
            ))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(self.action(
                        "note-import-file",
                        "导入笔记",
                        false,
                        cx,
                        Self::import_note,
                    ))
                    .child(self.action("notes-back", "工具箱", false, cx, |a, cx| {
                        a.pick_tool(0, cx)
                    })),
            )
            .child(self.input_box(InputId::NoteSearch, "搜索标题及正文", cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .flex_1()
                    .min_h(px(0.0))
                    .id("notes-list-scroll")
                    .overflow_y_scroll()
                    .when(rows.is_empty(), |s| {
                        s.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(8.))
                                .mt(px(20.))
                                .text_size(px(13.))
                                .text_color(fg_muted())
                                .child(super::studio::illustration(0).w(px(132.)).h(px(82.)))
                                .child(if notes.is_empty() {
                                    "新建第一篇笔记"
                                } else {
                                    "没有匹配的笔记"
                                }),
                        )
                    })
                    .children(rows),
            );

        let note = &self.features.notes;
        let mode = note.view;
        let dirty = self.note_dirty();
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
        let editor = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .gap(px(12.))
            .px(px(21.))
            .py(px(16.))
            .bg(surface_color())
            .when(note.storage_visible, |s| {
                s.child(self.storage_panel(true, cx))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .flex_none()
                    .child(div().flex_1().min_w_0().child(self.input_box(
                        InputId::NoteTitle,
                        "未命名笔记",
                        cx,
                    )))
                    .child(
                        div().w(px(253.)).child(
                            TabBar::new("note-modes")
                                .segmented()
                                .children(["撰写", "分栏", "阅读", "源码"])
                                .selected_index(mode)
                                .on_click(cx.listener(|app, i: &usize, _, cx| {
                                    app.features.notes.view = *i;
                                    app.features.notes.confirm_delete = false;
                                    app.features.active_input = None;
                                    cx.notify()
                                })),
                        ),
                    )
                    .child(
                        self.action("note-save", "保存", true, cx, Self::note_save)
                            .tooltip("保存笔记  Ctrl+S"),
                    ),
            )
            .when(mode == 0, |s| s.child(self.format_bar(cx)))
            .when(matches!(mode, 1 | 3) && note.quiet_xml.is_some(), |s| {
                s.child(
                    div()
                        .text_xs()
                        .text_color(fg_secondary())
                        .child("编辑源码会按 Markdown 重建正文，部分富文本样式可能丢失。"),
                )
            })
            .child(content)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .flex_none()
                    .border_t_1()
                    .border_color(border_soft())
                    .pt(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(fg_muted())
                            .child(format!(
                                "{} 字   ·   {}",
                                self.features.forms.note_body.chars().count(),
                                if note.status == "标题和内容不能都为空" {
                                    note.status.as_str()
                                } else if dirty {
                                    "未保存"
                                } else if !note.status.is_empty() {
                                    note.status.as_str()
                                } else if mode == 0 {
                                    "输入 / 插入内容"
                                } else {
                                    "Markdown"
                                }
                            )),
                    )
                    .when(note.selected.is_some(), |s| {
                        s.child(
                            self.action(
                                "note-delete",
                                if note.confirm_delete {
                                    "确认删除"
                                } else {
                                    "删除"
                                },
                                false,
                                cx,
                                Self::note_delete,
                            )
                            .when(note.confirm_delete, |b| b.danger()),
                        )
                    })
                    .when(note.confirm_delete, |s| {
                        s.child(
                            self.action("note-cancel-delete", "取消", false, cx, |a, cx| {
                                a.features.notes.confirm_delete = false;
                                cx.notify()
                            }),
                        )
                    })
                    .child(self.action("export-note", "导出 MD", false, cx, |app, cx| {
                        app.save_file(
                            "note.md",
                            app.features.forms.note_body.clone().into_bytes(),
                            cx,
                        )
                    })),
            );
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .bg(surface_color())
            .overflow_hidden()
            .child(list)
            .child(editor)
            .into_any_element()
    }
    pub(super) fn store_as_note(&mut self, title: String, body: String, cx: &mut Context<Self>) {
        self.insert_note(title, body, None, cx);
        self.features.notes.view = 2;
        self.go(super::Route::Tools, cx);
        self.pick_tool(1, cx);
        if self.save_error.is_none() {
            self.set_toast("已存为本地笔记", cx)
        }
    }
    fn insert_note(
        &mut self,
        title: String,
        body: String,
        quiet_xml: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let id = new_id("note");
        self.state.notes.insert(
            0,
            Note {
                id: id.clone(),
                title,
                body,
                quiet_xml,
            },
        );
        self.note_select(&id, cx);
        self.features.notes.view = 0;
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
        let key = n.selected.clone().unwrap_or_default();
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
                app.insert_note(title, body, None, cx);
                if app.save_error.is_none() {
                    app.set_toast("已将文档导入本地笔记", cx)
                }
            }
            Err(e) => app.set_toast(e, cx),
        })
    }

    pub(super) fn note_new(&mut self, cx: &mut Context<Self>) {
        if self.features.notes.selected.is_none() && self.note_dirty() {
            self.set_toast("请先保存正在撰写的新笔记", cx);
            return;
        }
        self.park_note();
        self.features.notes.selected = None;
        self.features.notes.status.clear();
        let (title, body, xml) = self.features.notes.drafts.remove("").unwrap_or_default();
        self.features.forms.note_title = title;
        self.features.forms.note_body = body;
        self.features.notes.quiet_xml = xml;
        if self.note_dirty() {
            self.set_toast("已恢复上次未保存的草稿", cx)
        }
        self.features.notes.view = 0;
        self.features.active_input = Some(InputId::NoteTitle);
        cx.notify();
    }

    pub(super) fn note_select(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(note) = self.state.notes.iter().find(|note| note.id == id).cloned() else {
            return;
        };
        self.park_note();
        self.features.notes.selected = Some(id.to_string());
        self.remember(format!("note:{id}"));
        let (title, body, xml) = self.features.notes.drafts.remove(id).unwrap_or((
            note.title,
            note.body,
            note.quiet_xml,
        ));
        self.features.forms.note_title = title;
        self.features.forms.note_body = body;
        self.features.notes.quiet_xml = xml;
        self.features.notes.status = "已选择笔记".to_string();
        self.features.active_input = None;
        cx.notify();
    }

    pub(super) fn note_save(&mut self, cx: &mut Context<Self>) {
        let title = self.features.forms.note_title.trim().to_string();
        let body = self.features.forms.note_body.clone();
        if title.is_empty() && body.trim().is_empty() {
            self.features.notes.status = "标题和内容不能都为空".to_string();
            cx.notify();
            return;
        }
        let title = if title.is_empty() {
            "未命名笔记".to_string()
        } else {
            title
        };
        self.features.notes.confirm_delete = false;
        self.features.forms.note_title = title.clone();
        let id = self
            .features
            .notes
            .selected
            .clone()
            .unwrap_or_else(|| new_id("note"));
        let note = Note {
            id: id.clone(),
            title,
            body,
            quiet_xml: self.features.notes.quiet_xml.clone(),
        };
        if let Some(existing) = self.state.notes.iter_mut().find(|n| n.id == id) {
            *existing = note
        } else {
            self.state.notes.insert(0, note)
        }
        self.features.notes.selected = Some(id);
        if let Some(id) = &self.features.notes.selected {
            self.remember(format!("note:{id}"));
        }
        self.persist();
        self.features.notes.status = if self.save_error.is_none() {
            "已保存到本地"
        } else {
            "未写入磁盘，请重试"
        }
        .to_owned();
        cx.notify();
    }

    fn note_delete(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.features.notes.selected.clone() {
            if !self.features.notes.confirm_delete {
                self.features.notes.confirm_delete = true;
                cx.notify();
                return;
            }
            self.features.notes.confirm_delete = false;
            self.features.notes.drafts.remove(&id);
            self.state.notes.retain(|note| note.id != id);
            self.features.notes.selected = None;
            self.features.forms.note_title.clear();
            self.features.forms.note_body.clear();
            self.features.notes.quiet_xml = None;
            self.features.notes.rich = None;
            self.features.notes.view = 0;
            self.features.notes.status = "笔记已删除".to_string();
            self.persist();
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
    use super::read_markdown;
    use quiet_md_editor::embed::{decode_note, encode_note};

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
