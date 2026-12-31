use super::{
    LogicWindow, Menu, Pos, Scene,
    graph::Place,
    layout::Rect,
    menu::entry,
    ui::{blue, col, panel, row, subtle},
};
use crate::{theme::*, ui::kit_icon};
use gpui::{prelude::*, *};
use gpui_component::tooltip::Tooltip;

fn bar_position(target: Rect, width: f32, area: Pos, obstacles: &[Rect]) -> Pos {
    const HEIGHT: f32 = 42.;
    let x = target.center().x - width / 2.;
    let y = target.p.y + target.h.min(60.) / 2. - HEIGHT / 2.;
    let candidates = [
        Pos::new(x, target.p.y - HEIGHT - 8.),
        Pos::new(x, target.bottom() + 8.),
        Pos::new(target.right() + 8., y),
        Pos::new(target.p.x - width - 8., y),
    ];
    let overlap = |p: &Pos| {
        obstacles
            .iter()
            .map(|r| {
                let w = (p.x + width).min(r.right()) - p.x.max(r.p.x);
                let h = (p.y + HEIGHT).min(r.bottom()) - p.y.max(r.p.y);
                w.max(0.) * h.max(0.)
            })
            .sum::<f32>()
    };
    candidates
        .into_iter()
        .map(|p| {
            Pos::new(
                p.x.clamp(6., (area.x - width - 6.).max(6.)),
                p.y.clamp(6., (area.y - HEIGHT - 6.).max(6.)),
            )
        })
        .min_by(|a, b| overlap(a).total_cmp(&overlap(b)))
        .unwrap()
}

#[derive(Clone, Copy, PartialEq)]
enum Command {
    Drill,
    Expand,
    Collapse,
    Decompose,
    Learn,
    Add,
    Connect,
    Insert,
    Edit,
    Details,
    Parent,
    Delete,
    Deselect,
    More,
    Free,
    Fit,
    Back,
}

impl Command {
    fn label(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Drill => ("logic-focus", "focus", "下钻"),
            Self::Expand => ("logic-expand", "chevron-down", "展开"),
            Self::Collapse => ("logic-expand", "chevron-up", "折叠"),
            Self::Decompose => ("logic-decompose", "sparkles", "AI 拆解"),
            Self::Learn => ("logic-learn", "graduation-cap", "学习此节点"),
            Self::Add => ("logic-add-step", "plus", "添加步骤或分支"),
            Self::Connect => ("logic-connect", "link", "连接到已有节点"),
            Self::Insert => ("logic-insert", "plus", "插入节点"),
            Self::Edit => ("logic-edit", "pencil", "编辑"),
            Self::Details => ("logic-selection", "info", "查看讲解"),
            Self::Parent => ("logic-parent-focus", "layers", "查看所在子流程"),
            Self::Delete => ("logic-delete", "trash", "删除"),
            Self::Deselect => ("logic-clear", "x", "取消选择"),
            Self::More => ("logic-more", "ellipsis", "更多操作"),
            Self::Free => ("logic-add-free", "plus", "在当前层添加节点"),
            Self::Fit => ("logic-fit-here", "scan", "适应画布"),
            Self::Back => ("logic-back-here", "arrow-left", "返回上层"),
        }
    }

    fn width(self) -> f32 {
        match self {
            Self::Drill | Self::Expand | Self::Collapse => 64.,
            Self::Decompose => 82.,
            Self::Insert => 94.,
            _ => 32.,
        }
    }
}

impl LogicWindow {
    pub(super) fn action_anchor(&self) -> Pos {
        let d = &self.current().doc;
        let scene = Scene::build(&d.graph, &d.view);
        let camera = self.camera(&scene);
        let area = self.size();
        if let Some(r) = scene.rects.get(&d.view.selected) {
            let r = camera.project(*r);
            if r.in_view(area.x, area.y) {
                let x = if r.right() + 290. < area.x {
                    r.right() + 16.
                } else {
                    r.p.x - 16.
                };
                return Pos::new(x, r.p.y.max(8.));
            }
        }
        if let Some(e) = d.graph.edge(&d.view.selected)
            && let (Some(a), Some(b)) = (scene.rects.get(&e.from), scene.rects.get(&e.to))
        {
            return camera.screen(a.center().plus(b.center()).scale(0.5));
        }
        area.scale(0.5)
    }

    pub(super) fn open_actions(&mut self, at: Option<Pos>, w: &mut Window, cx: &mut Context<Self>) {
        w.focus(&self.focus, cx);
        self.link_from = None;
        self.action_scroll.scroll_to_item(0);
        self.menu = Menu::Actions(
            at.unwrap_or_else(|| self.action_anchor()),
            at.is_none().then_some(0),
        );
        cx.notify();
    }

    pub(super) fn action_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Menu::Actions(at, selected) = self.menu else {
            return;
        };
        let items = self.commands(true);
        let count = items.len();
        let next = match key {
            "up" => selected.map_or(count - 1, |i| (i + count - 1) % count),
            "down" => selected.map_or(0, |i| (i + 1) % count),
            "enter" => {
                if let Some(cmd) = selected.and_then(|i| items.get(i)) {
                    self.invoke(*cmd, w, cx);
                }
                return;
            }
            _ => return,
        };
        self.action_scroll.scroll_to_item(next);
        self.menu = Menu::Actions(at, Some(next));
    }

    fn commands(&self, full: bool) -> Vec<Command> {
        use Command::*;
        let d = &self.current().doc;
        let id = &d.view.selected;
        let mut items = Vec::new();
        if d.graph.node(id).is_some() {
            items.push(Drill);
            let leaf = !d.graph.has_children(id);
            let ai = leaf && d.graph.can_add_inside(id) && !self.running.contains_key(&d.id);
            if full || !ai {
                items.push(if d.view.expanded.contains(id) {
                    Collapse
                } else {
                    Expand
                });
            }
            if ai {
                items.push(Decompose);
            }
            if full {
                items.push(Learn);
            }
            items.push(Add);
            if full {
                items.push(Connect);
            }
        } else if d.graph.edge(id).is_some() {
            items.push(Insert);
        } else {
            if d.graph.can_add_inside(&d.view.focus) {
                items.push(Free);
            }
            items.push(Fit);
            if !d.view.focus.is_empty() {
                items.push(Back);
            }
            return items;
        }
        items.extend([Edit, Details]);
        if full {
            if d.graph
                .scope(id)
                .is_some_and(|p| !p.is_empty() && p != d.view.focus)
            {
                items.push(Parent);
            }
            items.extend([Deselect, Delete]);
        } else {
            items.push(More);
        }
        items
    }

    fn invoke(&mut self, cmd: Command, w: &mut Window, cx: &mut Context<Self>) {
        use Command::*;
        let id = self.current().doc.view.selected.clone();
        self.menu = Menu::None;
        w.focus(&self.focus, cx);
        match cmd {
            Drill => self.focus_scope(&id, cx),
            Expand | Collapse => self.toggle(&id, cx),
            Decompose => self.send(true, cx),
            Learn => self.set_study(true, w, cx),
            Add => self.toggle_menu(Menu::Add, cx),
            Connect => {
                self.link_from = Some(id);
                cx.notify();
            }
            Insert => self.begin_edit(super::Edit::New(Place::Split(id)), w, cx),
            Edit => self.edit_selected(w, cx),
            Details => self.toggle_menu(Menu::Detail, cx),
            Parent => {
                let scope = self
                    .current()
                    .doc
                    .graph
                    .scope(&id)
                    .unwrap_or_default()
                    .to_owned();
                self.focus_scope(&scope, cx);
            }
            Delete => self.delete_selected(cx),
            Deselect => self.select("", cx),
            More => self.open_actions(None, w, cx),
            Free => {
                let parent = self.current().doc.view.focus.clone();
                self.begin_edit(super::Edit::New(Place::Free(parent)), w, cx);
            }
            Fit => self.fit(cx),
            Back => self.back(cx),
        }
    }

    pub(super) fn action_menu_height(&self) -> f32 {
        let natural = 16. + self.commands(true).len() as f32 * 33.;
        natural.min((self.size().y - 16.).max(72.))
    }

    pub(super) fn action_menu(&self, selected: Option<usize>, cx: &mut Context<Self>) -> Div {
        let mut menu = col()
            .id("logic-actions")
            .w(px(196.))
            .gap(px(1.))
            .max_h(px(self.action_menu_height() - 16.))
            .overflow_y_scroll()
            .track_scroll(&self.action_scroll);
        for (i, command) in self.commands(true).into_iter().enumerate() {
            let (id, icon, label) = command.label();
            let key = match command {
                Command::Drill => "Enter",
                Command::Expand | Command::Collapse => "空格",
                Command::Edit => "F2",
                Command::Add => "Insert",
                Command::Delete => "Delete",
                Command::Back => "Esc",
                Command::Fit => "0",
                _ => "",
            };
            menu = menu.child(
                entry(id, icon, label)
                    .h(px(32.))
                    .debug_selector(move || id.into())
                    .when(selected == Some(i), |s| s.bg(blue().opacity(0.13)))
                    .when(command == Command::Delete, |s| s.text_color(danger_text()))
                    .when(command == Command::Decompose, |s| s.text_color(blue()))
                    .when(!key.is_empty(), |s| {
                        s.child(div().text_size(px(11.)).text_color(fg_muted()).child(key))
                    })
                    .on_click(cx.listener(move |this, _, w, cx| this.invoke(command, w, cx))),
            );
        }
        div().child(menu)
    }

    pub(super) fn selection_bar(
        &self,
        target: Rect,
        obstacles: &[Rect],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let commands = self.commands(false);
        let width = 10. + commands.iter().map(|c| c.width()).sum::<f32>();
        let p = bar_position(target, width, self.size(), obstacles);
        let mut bar = row()
            .id("logic-selection-bar")
            .debug_selector(|| "logic-selection-bar".into())
            .absolute()
            .left(px(p.x))
            .top(px(p.y))
            .occlude()
            .h(px(42.))
            .w(px(width))
            .px(px(4.))
            .bg(panel())
            .rounded(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(super::paper::outline(11, super::paper::ink().opacity(0.85), 2.1));
        for command in commands {
            let (id, icon, label) = command.label();
            let color = if command == Command::Decompose {
                blue()
            } else {
                fg_secondary()
            };
            let tip = match command {
                Command::Drill => "下钻到节点内部 · 双击或 Enter",
                Command::Expand => "原地展开 · 空格",
                Command::Collapse => "折叠内部步骤 · 空格",
                Command::More => "更多操作 · 右键或 Shift+F10",
                Command::Edit => "编辑 · F2",
                _ => label,
            };
            bar = bar.child(
                row()
                    .id(id)
                    .debug_selector(move || id.into())
                    .aria_label(tip)
                    .h(px(32.))
                    .w(px(command.width()))
                    .flex_none()
                    .justify_center()
                    .gap(px(5.))
                    .text_size(px(13.))
                    .text_color(color)
                    .cursor_pointer()
                    .rounded(px(7.))
                    .hover(|s| s.bg(subtle()))
                    .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                    .child(kit_icon(icon, 16., color))
                    .when(command.width() > 32., |s| s.child(label))
                    .on_click(cx.listener(move |this, _, w, cx| this.invoke(command, w, cx))),
            );
        }
        bar.into_any_element()
    }
}
