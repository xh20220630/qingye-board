use super::super::{
    menu::colored_entry,
    ui::{action, blue, col, colored_action, panel, row, subtle},
};
use super::{Command, Document, LogicWindow, Menu, Popup, Pos};
use crate::{theme::*, ui::kit_icon};
use gpui::{prelude::*, *};
use gpui_component::tooltip::Tooltip;
use std::time::{Duration, Instant};

const WIDTH: f32 = 220.;
const ROW: f32 = 33.;
const RULE: f32 = 9.;
const PAD: f32 = 7.;
const DELETE_ICON: &str = "trash";

impl Command {
    fn info(&self, doc: &Document, busy: bool) -> (&'static str, &'static str, &str, &'static str) {
        use Command::*;
        match self {
            Pin if doc.pinned => ("logic-pin", "pin-off", "取消置顶", "P"),
            Pin => ("logic-pin", "pin", "置顶", "P"),
            Rename => ("logic-rename", "pencil", "重命名", "R"),
            Copy => ("logic-copy", "copy", "复制", ""),
            Duplicate => ("logic-duplicate", "copy-plus", "创建副本", "D"),
            CopyTitle => ("logic-copy-title", "type", "复制画布名称", "T"),
            CopyOutline => ("logic-copy-outline", "workflow", "复制流程大纲", "O"),
            CopyMarkdown => ("logic-copy-md", "file-text", "复制完整笔记", "M"),
            Export => ("logic-export-md", "file-down", "导出 Markdown", "E"),
            Unread if doc.unread => ("logic-unread", "eye", "标为已读", "U"),
            Unread => ("logic-unread", "eye-off", "标为未读", "U"),
            Move => ("logic-move", "folder-input", "移至分组", ""),
            NewGroup => ("logic-group-new", "folder-plus", "新建分组", "N"),
            Group(group) if group.is_empty() => ("logic-group-none", "folder", "未分组", ""),
            Group(group) => ("logic-group-option", "folder", group, ""),
            Study if doc.study.enabled => ("logic-learn-doc", "book-open", "查看画布图解", "L"),
            Study => ("logic-learn-doc", "graduation-cap", "进入学习模式", "L"),
            Branch => ("logic-branch-doc", "git-fork", "创建分支画布", "B"),
            New => ("logic-file-new", "square-pen", "新建画布", "N"),
            Root => ("logic-file-root", "workflow", "查看主流程", ""),
            Save => ("logic-file-save", "save", "立即保存", "S"),
            Archive if doc.archived => ("logic-restore", "archive-restore", "恢复并打开", "A"),
            Archive if busy => ("logic-archive", "archive", "停止生成并归档", "A"),
            Archive => ("logic-archive", "archive", "归档", "A"),
            Delete => ("logic-delete-doc", DELETE_ICON, "删除", "Del"),
        }
    }

    fn separator(&self) -> bool {
        matches!(self, Self::Pin | Self::Unread | Self::Study | Self::Archive)
    }

    fn expandable(&self) -> bool {
        matches!(self, Self::Copy | Self::Move)
    }

    fn disabled(&self, doc: &Document, busy: bool) -> bool {
        match self {
            Self::CopyOutline | Self::CopyMarkdown | Self::Export => doc.graph.nodes.is_empty(),
            Self::Study => busy && !doc.study.enabled,
            _ => false,
        }
    }
}

impl LogicWindow {
    pub(in crate::app::logic_canvas) fn document_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = k.key.as_str();
        if let Menu::DeleteDocument { confirm, .. } = &mut self.menu {
            match key {
                "escape" => self.menu = Menu::None,
                "tab" | "left" | "right" => *confirm = !*confirm,
                "enter" if *confirm => self.delete_document(w, cx),
                "enter" => self.menu = Menu::None,
                _ => return,
            }
            cx.notify();
            return;
        }
        let Menu::Documents(mut p) = self.menu.clone() else {
            return;
        };
        p.pending_hover = None;
        let Some(s) = self.docs.iter().find(|s| s.doc.id == p.target) else {
            return;
        };
        let d = &s.doc;
        let busy = self.running.contains_key(&p.target);
        let items = p.items(d);
        let parent = p.selected.and_then(|i| items.get(i));
        let children = parent
            .filter(|_| p.submenu)
            .map(|a| p.children(a, &self.docs))
            .unwrap_or_default();
        let inside = p.child.is_some() && !children.is_empty();
        let choices = if inside { &children } else { &items };
        let selected = if inside { p.child } else { p.selected };
        let current = selected.and_then(|i| choices.get(i));
        let invoke = match key {
            "escape" | "left" if p.submenu => {
                p.submenu = false;
                p.child = None;
                None
            }
            "escape" => {
                self.menu = Menu::None;
                cx.notify();
                return;
            }
            "up" | "down" | "home" | "end" => {
                let count = choices.len();
                let dir = if matches!(key, "up" | "end") {
                    count - 1
                } else {
                    1
                };
                let mut next = match key {
                    "home" => 0,
                    "end" => count - 1,
                    _ => selected.map_or(if key == "up" { count - 1 } else { 0 }, |i| {
                        (i + dir) % count
                    }),
                };
                for _ in 0..count {
                    if !choices[next].disabled(d, busy) {
                        break;
                    }
                    next = (next + dir) % count;
                }
                if inside {
                    self.action_scroll.scroll_to_item(next);
                    p.child = Some(next);
                } else {
                    p.selected = Some(next);
                    p.submenu = false;
                    p.child = None;
                }
                None
            }
            "right" if !inside => current.filter(|a| a.expandable()),
            "enter" | "space" => current,
            _ if !k.modifiers.control && !k.modifiers.alt => {
                let shortcut = if key == "delete" { "Del" } else { key };
                children.iter().chain(items.iter()).find(|a| {
                    let letter = a.info(d, busy).3;
                    !letter.is_empty() && letter.eq_ignore_ascii_case(shortcut)
                })
            }
            _ => None,
        };
        if let Some(command) = invoke.filter(|a| !a.disabled(d, busy)) {
            self.run_document(command.clone(), w, cx);
        } else {
            self.menu = Menu::Documents(p);
            cx.notify();
        }
    }

    fn select_document_row(&mut self, i: usize, expandable: bool, cx: &mut Context<Self>) {
        let Menu::Documents(p) = &mut self.menu else {
            return;
        };
        p.pending_hover = None;
        p.selected = Some(i);
        p.child = None;
        p.submenu = expandable;
        if expandable {
            self.action_scroll.scroll_to_item(0);
        }
        cx.notify();
    }

    fn hover_document_row(
        &mut self,
        i: usize,
        child: bool,
        expandable: bool,
        cx: &mut Context<Self>,
    ) {
        let Menu::Documents(p) = &mut self.menu else {
            return;
        };
        if child {
            p.pending_hover = None;
            p.child = Some(i);
            cx.notify();
        } else if p.submenu && p.selected != Some(i) {
            // 斜移到子菜单时会短暂穿过相邻行，停留后才切换。
            let pending = Instant::now();
            p.pending_hover = Some(pending);
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(180))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if matches!(&this.menu, Menu::Documents(p) if p.pending_hover == Some(pending))
                    {
                        this.select_document_row(i, expandable, cx);
                    }
                });
            })
            .detach();
        } else {
            self.select_document_row(i, expandable, cx);
        }
    }

    fn document_row(
        &self,
        command: &Command,
        i: usize,
        child: bool,
        popup: &Popup,
        doc: &Document,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let busy = self.running.contains_key(&doc.id);
        let (id, icon, label, key) = command.info(doc, busy);
        let color = if *command == Command::Delete {
            danger_text()
        } else {
            fg_secondary()
        };
        let selected = if child { popup.child } else { popup.selected };
        let selector = if id == "logic-group-option" {
            format!("{id}-{i}")
        } else {
            id.to_owned()
        };
        let mut entry = colored_entry(selector.clone(), icon, label.to_owned(), color)
            .debug_selector(move || selector.clone().into())
            .h(px(ROW))
            .when(*command == Command::Delete, |r| r.text_color(color))
            .when(selected == Some(i), |r| r.bg(subtle()));
        if command.expandable() {
            entry = entry.child(kit_icon("chevron-right", 15., fg_muted()).flex_none());
        } else if !key.is_empty() {
            entry = entry.child(div().text_color(fg_muted()).text_size(px(12.)).child(key));
        } else if matches!(command,Command::Group(name) if name == &doc.group) {
            entry = entry.child(kit_icon("check", 15., blue()).flex_none());
        }
        if *command == Command::Branch
            && let Some(node) = popup.branch.as_ref().and_then(|id| doc.graph.node(id))
        {
            let hint = format!("将「{}」及其内部步骤复制到独立画布", node.title);
            entry = entry.tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx));
        }
        let expandable = command.expandable();
        entry = entry.on_hover(cx.listener(move |this, hover: &bool, _, cx| {
            if *hover {
                this.hover_document_row(i, child, expandable, cx);
            }
        }));
        if command.disabled(doc, busy) {
            let tip = if *command == Command::Study {
                "请先停止当前任务"
            } else {
                "请先添加节点"
            };
            return entry
                .opacity(0.45)
                .cursor(CursorStyle::Arrow)
                .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx));
        }
        if matches!(command, Command::CopyMarkdown | Command::Export) {
            entry = entry.tooltip(|w, cx| {
                Tooltip::new("Markdown 格式，包含流程、图解说明、问答和出处").build(w, cx)
            });
        } else if *command == Command::CopyOutline {
            entry = entry
                .tooltip(|w, cx| Tooltip::new("只复制节点、层级与连线，省略学习记录").build(w, cx));
        }
        let action = command.clone();
        entry.on_click(cx.listener(move |this, _, w, cx| this.run_document(action.clone(), w, cx)))
    }

    pub(in crate::app::logic_canvas) fn document_overlay(
        &self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(doc) = self
            .docs
            .iter()
            .find(|s| Some(s.doc.id.as_str()) == self.menu_target())
            .map(|s| &s.doc)
        else {
            return div().into_any_element();
        };
        if let Menu::DeleteDocument { confirm, error, .. } = &self.menu {
            return self
                .delete_dialog(doc, *confirm, error, cx)
                .into_any_element();
        }
        let Menu::Documents(p) = &self.menu else {
            return div().into_any_element();
        };
        let size = self.viewport.unwrap_or_else(|| w.viewport_size());
        let area = Pos::new(size.width.as_f32(), size.height.as_f32());
        let mut root = col().w_full().flex_none();
        let mut height = 2. * PAD + 2.;
        let mut sub_y = 0.;
        let items = p.items(doc);
        for (i, item) in items.iter().enumerate() {
            if i > 0 && item.separator() {
                height += RULE;
                root = root.child(
                    div()
                        .h(px(1.))
                        .my(px((RULE - 1.) / 2.))
                        .mx(px(5.))
                        .bg(border_soft())
                        .flex_none(),
                );
            }
            if p.selected == Some(i) {
                sub_y = height - 2. * PAD - 2.;
            }
            height += ROW;
            root = root.child(self.document_row(item, i, false, p, doc, cx));
        }
        let left = p.at.x.clamp(8., (area.x - WIDTH - 8.).max(8.));
        let max_h = (area.y - 60.).max(96.);
        let top = p.at.y.clamp(50., (area.y - height - 8.).max(50.));
        let surface = |id: &'static str, x: f32, y: f32| {
            col()
                .id(id)
                .debug_selector(move || id.into())
                .absolute()
                .occlude()
                .left(px(x))
                .top(px(y))
                .w(px(WIDTH))
                .p(px(PAD))
                .max_h(px(max_h))
                .overflow_y_scroll()
                .bg(panel())
                .rounded(px(13.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(super::super::paper::outline(
                    super::super::drawing::seed_of(id),
                    super::super::paper::ink().opacity(0.85),
                    2.2,
                ))
        };
        let mut overlay = div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.menu = Menu::None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.menu = Menu::None;
                    cx.notify();
                }),
            )
            .child(surface("logic-doc-menu", left, top).child(root));
        if p.submenu
            && let Some(parent) = p.selected.and_then(|i| items.get(i))
        {
            let items = p.children(parent, &self.docs);
            let x = if left + WIDTH * 2. + 6. < area.x {
                left + WIDTH - 2.
            } else {
                (left - WIDTH + 2.).max(8.)
            };
            let h = ROW * items.len() as f32 + 2. * PAD + 2.;
            let y = (top + sub_y).min(area.y - h - 8.).max(50.);
            let mut sub = surface("logic-doc-submenu", x, y).track_scroll(&self.action_scroll);
            for (i, command) in items.iter().enumerate() {
                sub = sub.child(self.document_row(command, i, true, p, doc, cx));
            }
            overlay = overlay.child(sub);
        }
        overlay.into_any_element()
    }

    fn delete_dialog(
        &self,
        doc: &Document,
        confirm: bool,
        error: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let busy = self.running.contains_key(&doc.id);
        let message = if busy {
            "当前任务会停止，节点、草稿和学习记录将从本机永久删除。此操作无法撤销。"
        } else {
            "节点、草稿和学习记录将从本机永久删除。此操作无法撤销。"
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(black().opacity(0.42))
            .flex()
            .items_center()
            .justify_center()
            .child(
                col()
                    .id("logic-doc-delete-dialog")
                    .debug_selector(|| "logic-doc-delete-dialog".into())
                    .w(px(408.))
                    .p(px(22.))
                    .relative()
                    .gap(px(13.))
                    .bg(panel())
                    .rounded(px(13.))
                    .child(super::super::paper::outline(29, super::super::paper::ink().opacity(0.85), 2.3))
                    .child(
                        row()
                            .gap(px(8.))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .text_size(px(16.))
                            .child(kit_icon(DELETE_ICON, 18., danger_text()).flex_none())
                            .child("删除画布？"),
                    )
                    .child(
                        div()
                            .font_weight(WEIGHT_MEDIUM)
                            .child(format!("「{}」", doc.title)),
                    )
                    .child(
                        div()
                            .text_color(fg_secondary())
                            .line_height(px(21.))
                            .child(message),
                    )
                    .when(!error.is_empty(), |v| {
                        v.child(div().text_color(danger_text()).child(error.to_owned()))
                    })
                    .child(
                        row()
                            .justify_end()
                            .gap(px(10.))
                            .mt(px(4.))
                            .child(
                                action("logic-doc-delete-cancel", "x", "取消")
                                    .debug_selector(|| "logic-doc-delete-cancel".into())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.menu = Menu::None;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                colored_action(
                                    "logic-doc-delete-confirm",
                                    DELETE_ICON,
                                    "永久删除",
                                    danger_text(),
                                )
                                .debug_selector(|| "logic-doc-delete-confirm".into())
                                .text_color(danger_text())
                                .bg(danger_text().opacity(0.10))
                                .when(!confirm, |b| b.opacity(0.55))
                                .on_click(
                                    cx.listener(|this, _, w, cx| this.delete_document(w, cx)),
                                ),
                            ),
                    ),
            )
    }
}

#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
mod tests {
    use super::{Command, Document};
    use gpui::AssetSource;

    #[test]
    fn document_commands_use_bundled_icons() {
        let mut doc = Document::default();
        for active in [false, true] {
            doc.unread = active;
            doc.pinned = active;
            doc.study.enabled = active;
            doc.archived = active;
            for command in [
                Command::Pin,
                Command::Rename,
                Command::Copy,
                Command::CopyTitle,
                Command::CopyOutline,
                Command::CopyMarkdown,
                Command::Duplicate,
                Command::Export,
                Command::Unread,
                Command::Move,
                Command::Group(String::new()),
                Command::NewGroup,
                Command::Study,
                Command::Branch,
                Command::New,
                Command::Root,
                Command::Save,
                Command::Archive,
                Command::Delete,
            ] {
                let (_, icon, label, _) = command.info(&doc, false);
                let path = format!("icons/{icon}.svg");
                let asset = crate::DesktopAssets.load(&path).unwrap();
                assert!(
                    asset.is_some_and(|bytes| !bytes.is_empty()),
                    "{label}: {path}"
                );
            }
        }
    }
}
