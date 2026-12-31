mod popup;

use super::{Document, Edit, LogicWindow, Menu, Pos, Session};
use gpui::{prelude::*, *};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

#[derive(Clone, PartialEq)]
pub(super) struct Popup {
    target: String,
    at: Pos,
    toolbar: bool,
    branch: Option<String>,
    selected: Option<usize>,
    submenu: bool,
    child: Option<usize>,
    pending_hover: Option<Instant>,
}

#[derive(Clone, PartialEq)]
enum Command {
    Pin,
    Rename,
    Copy,
    Duplicate,
    CopyTitle,
    CopyOutline,
    CopyMarkdown,
    Export,
    Unread,
    Move,
    NewGroup,
    Group(String),
    Study,
    Branch,
    New,
    Root,
    Save,
    Archive,
    Delete,
}

impl Popup {
    fn items(&self, doc: &Document) -> Vec<Command> {
        use Command::*;
        let mut items = Vec::new();
        if self.toolbar {
            items.extend([New, Save, Root]);
        }
        if !doc.archived {
            items.push(Pin);
        }
        items.extend([Rename, Copy, Export]);
        if !doc.archived {
            items.extend([Unread, Move, Study]);
        }
        if self.branch.is_some() {
            items.push(Branch);
        }
        items.extend([Archive, Delete]);
        items
    }

    fn children(&self, parent: &Command, docs: &[Session]) -> Vec<Command> {
        use Command::*;
        match parent {
            Copy => vec![Duplicate, CopyTitle, CopyOutline, CopyMarkdown],
            Move => {
                let groups = docs
                    .iter()
                    .map(|s| s.doc.group.as_str())
                    .filter(|g| !g.is_empty())
                    .collect::<BTreeSet<_>>();
                let mut items = vec![NewGroup, Group(String::new())];
                items.extend(groups.into_iter().map(|g| Group(g.to_owned())));
                items
            }
            _ => Vec::new(),
        }
    }
}

impl LogicWindow {
    pub(super) fn library_order(&self, archived: bool) -> Vec<usize> {
        let mut items: Vec<_> = (0..self.docs.len())
            .filter(|&i| self.docs[i].doc.archived == archived)
            .collect();
        if !archived {
            // 列表顺序独立于会话下标，置顶和分组不能把正在编辑的对象换掉。
            items.sort_by(|&a, &b| {
                let a = &self.docs[a].doc;
                let b = &self.docs[b].doc;
                b.pinned.cmp(&a.pinned).then_with(|| {
                    if a.pinned {
                        std::cmp::Ordering::Equal
                    } else {
                        a.group.cmp(&b.group)
                    }
                })
            });
        }
        items
    }

    pub(super) fn menu_target(&self) -> Option<&str> {
        match &self.menu {
            Menu::Documents(p) => Some(&p.target),
            Menu::DeleteDocument { id, .. } => Some(id),
            _ => None,
        }
    }

    pub(super) fn open_documents(
        &mut self,
        index: usize,
        point: Option<Point<Pixels>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doc = &self.docs[index].doc;
        let branch = [&doc.view.focus, &doc.view.selected]
            .into_iter()
            .find(|id| doc.graph.node(id).is_some())
            .cloned();
        let origin = self.area.get().origin;
        let anchor = point.unwrap_or_else(|| gpui::point(origin.x + px(16.), origin.y - px(3.)));
        let local = anchor - self.origin.get();
        let at = Pos::new(local.x.as_f32(), local.y.as_f32());
        self.menu = Menu::Documents(Popup {
            target: doc.id.clone(),
            at,
            toolbar: point.is_none(),
            branch,
            selected: None,
            submenu: false,
            child: None,
            pending_hover: None,
        });
        self.next_focus = None;
        self.link_from = None;
        self.action_scroll.scroll_to_item(0);
        w.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn library_message(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        let now = Instant::now();
        self.library_notice = Some((message.into(), now));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |this, cx| {
                if this.library_notice.as_ref().is_some_and(|(_, t)| *t == now) {
                    this.library_notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn run_document(&mut self, command: Command, w: &mut Window, cx: &mut Context<Self>) {
        let Menu::Documents(p) = self.menu.clone() else {
            return;
        };
        let Some(index) = self.docs.iter().position(|s| s.doc.id == p.target) else {
            self.menu = Menu::None;
            cx.notify();
            return;
        };
        if matches!(command, Command::Copy | Command::Move) {
            let items = p.items(&self.docs[index].doc);
            self.menu = Menu::Documents(Popup {
                selected: items.iter().position(|a| *a == command),
                submenu: true,
                child: Some(0),
                pending_hover: None,
                ..p
            });
            self.action_scroll.scroll_to_item(0);
            cx.notify();
            return;
        }
        self.menu = Menu::None;
        cx.notify();
        let s = &mut self.docs[index];
        use Command::*;
        match command {
            Pin | Unread | Group(_) => {
                match command {
                    Pin => s.doc.pinned = !s.doc.pinned,
                    Unread => s.doc.unread = !s.doc.unread,
                    Group(group) => s.doc.group = group,
                    _ => unreachable!(),
                }
                s.dirty = true;
                self.schedule(cx);
            }
            Rename => self.begin_edit(Edit::Title(p.target), w, cx),
            NewGroup => self.begin_edit(Edit::Group(p.target), w, cx),
            CopyTitle => {
                self.copy_document_text(self.docs[index].doc.title.clone(), "已复制画布名称", cx)
            }
            CopyOutline => {
                self.copy_document_text(self.docs[index].doc.outline(), "已复制流程大纲", cx)
            }
            CopyMarkdown => {
                self.copy_document_text(self.docs[index].doc.markdown(), "已复制完整笔记", cx)
            }
            Export => self.export_markdown(index, cx),
            Duplicate | Branch => {
                let root = if command == Branch {
                    p.branch.as_deref()
                } else {
                    None
                };
                match s.doc.duplicate(root) {
                    Ok(doc) => {
                        self.docs.insert(0, Session::new(doc));
                        self.select_doc(0, w, cx);
                    }
                    Err(e) => self.library_message(e, cx),
                }
            }
            Study => {
                let enabled = s.doc.study.enabled;
                if index != self.active {
                    self.select_doc(index, w, cx);
                }
                if !enabled {
                    self.set_study(true, w, cx);
                }
            }
            New => self.new_doc(w, cx),
            Root => {
                self.focus_scope("", cx);
                self.fit(cx);
            }
            Save => {
                s.dirty = true;
                self.save_now(cx);
            }
            Archive if s.doc.archived => self.select_doc(index, w, cx),
            Archive => {
                self.stop_at(index, cx);
                let s = &mut self.docs[index];
                s.doc.archived = true;
                s.doc.pinned = false;
                s.touch();
                if index == self.active {
                    self.open_remaining(w, cx);
                }
                self.library_message("已归档，可在文档库底部恢复", cx);
            }
            Delete => {
                self.menu = Menu::DeleteDocument {
                    id: p.target,
                    error: String::new(),
                    confirm: false,
                }
            }
            Copy | Move => unreachable!(),
        }
    }

    fn copy_document_text(&mut self, text: String, notice: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.library_message(notice, cx);
    }

    fn open_remaining(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.library_order(false).first().copied() {
            self.select_doc(index, w, cx);
        } else {
            self.new_doc(w, cx);
        }
    }

    fn delete_document(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Menu::DeleteDocument { id, .. } = self.menu.clone() else {
            return;
        };
        self.menu = Menu::None;
        cx.notify();
        let Some(index) = self.docs.iter().position(|s| s.doc.id == id) else {
            return;
        };
        if let Err(error) = self.docs[index].doc.delete_file(&self.directory) {
            self.menu = Menu::DeleteDocument {
                id,
                error,
                confirm: false,
            };
            return;
        }
        self.running.remove(&id);
        self.docs.remove(index);
        if self.active == index {
            self.open_remaining(w, cx);
        } else if self.active > index {
            self.active -= 1;
        }
        self.schedule(cx);
        self.library_message("画布已删除", cx);
    }
}
