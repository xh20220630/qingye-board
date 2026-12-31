use super::{
    LogicWindow, Menu,
    graph::{Edge, Kind, Node, Place},
    ui::{action, blue, col, panel, row, subtle},
};
use super::paper::{ink_action, ink_mini};
use crate::{theme::*, ui::kit_icon};
use gpui::{prelude::*, *};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};

#[derive(Clone)]
pub(super) enum Edit {
    Title(String),
    Group(String),
    Node(String),
    New(Place),
    Edge(Edge),
}

impl Edit {
    fn document_id(&self) -> Option<&str> {
        match self {
            Self::Title(id) | Self::Group(id) => Some(id),
            _ => None,
        }
    }

    fn heading(&self, new_edge: bool) -> &'static str {
        match self {
            Self::Title(_) => "重命名画布",
            Self::Group(_) => "新建分组并移入",
            Self::Node(_) => "编辑节点",
            Self::New(Place::Free(_)) => "添加节点",
            Self::New(Place::Before(_)) => "在前面插入",
            Self::New(Place::After(_)) => "在后面插入",
            Self::New(Place::Child(_)) => "添加内部步骤",
            Self::New(Place::Branch(_)) => "添加分支",
            Self::New(Place::Split(_)) => "在连线上插入",
            Self::Edge(_) if new_edge => "连接节点",
            Self::Edge(_) => "编辑连线",
        }
    }
}

pub(super) struct Editor {
    mode: Edit,
    pub(super) error: String,
    kind: Kind,
    title: Entity<InputState>,
    detail: Entity<TextareaState>,
    input: Entity<InputState>,
    output: Entity<InputState>,
    condition: Entity<InputState>,
    endpoints: Option<bool>,
    _events: Vec<Subscription>,
}

impl LogicWindow {
    pub(super) fn editing_document(&self, id: &str) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|e| e.mode.document_id().unwrap_or(&self.current().doc.id) == id)
    }

    pub(super) fn edit_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = &self.current().doc;
        let selected = &d.view.selected;
        if let Some(e) = d.graph.edge(selected) {
            self.begin_edit(Edit::Edge(e.clone()), window, cx);
        } else if d.graph.node(selected).is_some() {
            self.begin_edit(Edit::Node(selected.clone()), window, cx);
        }
    }

    pub(super) fn begin_edit(&mut self, mode: Edit, window: &mut Window, cx: &mut Context<Self>) {
        if mode.document_id().is_none() {
            self.drawing = None;
        }
        let d = &self.current().doc;
        let mut node = Node::new(Kind::Process, "");
        let mut label = String::new();
        match &mode {
            Edit::Title(id) => {
                let Some(s) = self.docs.iter().find(|s| &s.doc.id == id) else {
                    return;
                };
                node.title = s.doc.title.clone();
            }
            Edit::Node(id) => {
                let Some(n) = d.graph.node(id) else { return };
                node = n.clone();
            }
            Edit::New(Place::Free(parent)) if !d.graph.has_children(parent) => {
                node.kind = Kind::Input
            }
            Edit::New(Place::Child(id)) if !d.graph.has_children(id) => node.kind = Kind::Input,
            Edit::Edge(e) => label = e.label.clone(),
            _ => {}
        }
        let mut events = Vec::new();
        let mut field = |text: String, hint: &'static str| {
            let state = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(text)
            });
            events.push(cx.subscribe(&state, |this, _, event: &InputEvent, cx| {
                if this.interactive && matches!(event, InputEvent::PressEnter { shift: false, .. })
                {
                    this.apply_edit(cx);
                }
            }));
            state
        };
        let title = field(
            node.title,
            match mode {
                Edit::Title(_) => "画布名称",
                Edit::Group(_) => "例如，深度学习",
                _ => "例如，核对收货地址",
            },
        );
        let input = field(node.input, "这一步接收什么？");
        let output = field(node.output, "这一步产生什么？");
        let condition = field(label, "条件或关系，例如 高风险、调用、写入");
        let detail = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .placeholder("简要说明这一步怎样工作")
                .default_value(node.detail)
        });
        let first = if matches!(mode, Edit::Edge(_)) {
            &condition
        } else {
            &title
        };
        window.focus(&first.focus_handle(cx), cx);
        first.update(cx, |state, cx| {
            state.set_selections(vec![(0..state.value().len(), false)], cx);
        });
        self.editor = Some(Editor {
            mode,
            error: String::new(),
            kind: node.kind,
            title,
            detail,
            input,
            output,
            condition,
            endpoints: None,
            _events: events,
        });
        self.link_from = None;
        self.drag = None;
        self.menu = Menu::None;
        cx.notify();
    }

    fn try_apply(&mut self, cx: &App) -> Result<(), String> {
        let Some(form) = &self.editor else {
            return Ok(());
        };
        let text = form.title.read(cx).value().trim().to_owned();
        if let Some(id) = form.mode.document_id() {
            let s = self
                .docs
                .iter_mut()
                .find(|s| s.doc.id == id)
                .ok_or("该画布已移除")?;
            if matches!(form.mode, Edit::Group(_)) {
                if text.is_empty()
                    || text.chars().count() > 32
                    || text.chars().any(char::is_control)
                {
                    return Err("分组名称需要 1 至 32 个字符".into());
                }
                s.doc.group = text;
                s.dirty = true;
                return Ok(());
            }
            return s.commit(s.doc.graph.clone(), Some(text), "");
        }
        let session = &self.docs[self.active];
        let mut graph = session.doc.graph.clone();
        let mut selected = session.doc.view.selected.clone();
        let condition = form.condition.read(cx).value().trim().to_owned();
        match &form.mode {
            Edit::Title(_) | Edit::Group(_) => unreachable!(),
            Edit::Edge(edge) => {
                selected = edge.id.clone();
                let mut edge = edge.clone();
                edge.label = condition;
                if let Some(e) = graph.edges.iter_mut().find(|e| e.id == edge.id) {
                    *e = edge;
                } else {
                    graph.edges.push(edge);
                }
            }
            Edit::Node(_) | Edit::New(_) => {
                let mut node = Node::new(form.kind, &text);
                node.input = form.input.read(cx).value().trim().into();
                node.output = form.output.read(cx).value().trim().into();
                node.detail = form.detail.read(cx).value().trim().into();
                if let Edit::Node(id) = &form.mode {
                    let old = graph
                        .nodes
                        .iter_mut()
                        .find(|n| n.id == *id)
                        .ok_or("编辑目标已移除")?;
                    node.id = old.id.clone();
                    node.parent = old.parent.clone();
                    *old = node;
                } else if let Edit::New(place) = &form.mode {
                    selected = node.id.clone();
                    graph.insert(node, place, &condition)?;
                }
            }
        }
        self.current_mut().commit(graph, None, &selected)?;
        self.current_mut().error.clear();
        self.show_selected();
        Ok(())
    }

    pub(super) fn end_edit(&mut self, cx: &mut Context<Self>) {
        let form = self.editor.take();
        self.next_focus = Some(super::FocusTarget::Board);
        let id = form
            .as_ref()
            .and_then(|e| e.mode.document_id())
            .unwrap_or(&self.current().doc.id)
            .to_owned();
        self.finish_pending(&id, cx);
        self.schedule(cx);
    }

    pub(super) fn apply_edit(&mut self, cx: &mut Context<Self>) {
        match self.try_apply(cx) {
            Ok(()) => self.end_edit(cx),
            Err(e) => {
                if let Some(form) = self.editor.as_mut() {
                    form.error = e;
                }
                cx.notify();
            }
        }
    }

    fn endpoint(&self, edge: &Edge, source: bool, cx: &mut Context<Self>) -> Div {
        let id = if source { &edge.from } else { &edge.to };
        let graph = &self.current().doc.graph;
        let node = graph.node(id);
        let open = self
            .editor
            .as_ref()
            .is_some_and(|e| e.endpoints == Some(source));
        let caption = if source { "起点" } else { "终点" };
        let mut field = col().gap(px(6.)).child(caption).child(
            row()
                .id(("logic-endpoint", usize::from(source)))
                .h(px(34.))
                .w_full()
                .rounded(px(7.))
                .bg(subtle())
                .px(px(10.))
                .cursor_pointer()
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .child(node.map(|n| n.title.clone()).unwrap_or_default()),
                )
                .child(kit_icon("chevron-down", 15., fg_secondary()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(edit) = &mut this.editor {
                        edit.endpoints = (!open).then_some(source);
                    }
                    cx.notify();
                })),
        );
        if open {
            let parent = node.map_or("", |n| &n.parent);
            let mut list = col()
                .id("logic-endpoints")
                .max_h(px(124.))
                .overflow_y_scroll();
            for n in graph.nodes.iter().filter(|n| n.parent == parent) {
                let target = n.id.clone();
                list = list.child(
                    row()
                        .id(format!("logic-end-{}", n.id))
                        .h(px(30.))
                        .flex_none()
                        .rounded(px(6.))
                        .px(px(8.))
                        .cursor_pointer()
                        .hover(|s| s.bg(subtle()))
                        .child(div().truncate().child(n.title.clone()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(edit) = &mut this.editor
                                && let Edit::Edge(e) = &mut edit.mode
                            {
                                if source {
                                    e.from = target.clone();
                                } else {
                                    e.to = target.clone();
                                }
                                edit.endpoints = None;
                            }
                            cx.notify();
                        })),
                );
            }
            field = field.child(list);
        }
        field
    }

    pub(super) fn edit_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let editor = self.editor.as_ref().unwrap();
        let new_edge =
            matches!(&editor.mode, Edit::Edge(e) if self.current().doc.graph.edge(&e.id).is_none());
        let mut body = col().flex_none().w_full().gap(px(14.)).child(
            row()
                .justify_between()
                .child(
                    div()
                        .font_weight(WEIGHT_SEMIBOLD)
                        .text_size(px(17.))
                        .child(editor.mode.heading(new_edge)),
                )
                .child(
                    ink_mini("logic-cancel", "x", "取消编辑")
                        .on_click(cx.listener(|this, _, _, cx| this.end_edit(cx))),
                ),
        );
        let field = |title: &'static str, state: &Entity<InputState>| {
            col()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .child(div().text_color(fg_secondary()).child(title))
                .child(Input::new(state).aria_label(title).w_full())
        };
        if let Edit::Edge(edge) = &editor.mode {
            body = body
                .child(self.endpoint(edge, true, cx))
                .child(self.endpoint(edge, false, cx))
                .child(field("连线条件或关系", &editor.condition));
        } else if let Some(id) = editor.mode.document_id() {
            if matches!(editor.mode, Edit::Group(_)) {
                if let Some(s) = self.docs.iter().find(|s| s.doc.id == id) {
                    body = body.child(
                        div()
                            .truncate()
                            .text_color(fg_secondary())
                            .child(format!("移动「{}」", s.doc.title)),
                    );
                }
                body = body.child(field("分组名称", &editor.title));
            } else {
                body = body.child(field("画布名称", &editor.title));
            }
        } else {
            let mut kinds = row().gap(px(4.));
            for kind in Kind::ALL {
                let chosen = editor.kind == kind;
                kinds = kinds.child(
                    row()
                        .id(("logic-kind", kind as usize))
                        .aria_label(kind.label())
                        .flex_1()
                        .justify_center()
                        .gap(px(4.))
                        .h(px(32.))
                        .rounded(px(7.))
                        .text_size(px(12.))
                        .cursor_pointer()
                        .text_color(if chosen { blue() } else { fg_secondary() })
                        .when_else(
                            chosen,
                            |s| s.bg(blue().opacity(0.15)),
                            |s| s.hover(|s| s.bg(subtle())),
                        )
                        .child(kit_icon(
                            kind.icon(),
                            14.,
                            if chosen { blue() } else { fg_secondary() },
                        ))
                        .child(kind.label())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(edit) = &mut this.editor {
                                edit.kind = kind;
                            }
                            cx.notify();
                        })),
                );
            }
            body = body
                .child(kinds)
                .child(field("节点标题", &editor.title))
                .child(
                    row()
                        .w_full()
                        .gap(px(12.))
                        .child(field("输入", &editor.input))
                        .child(field("输出", &editor.output)),
                )
                .child(
                    col()
                        .gap(px(6.))
                        .child(div().text_color(fg_secondary()).child("说明"))
                        .child(Textarea::new(&editor.detail).aria_label("说明").h(px(76.))),
                );
            if matches!(editor.mode, Edit::New(Place::Branch(_))) {
                body = body.child(field("分支条件", &editor.condition));
            }
        }
        let mut body = col()
            .relative()
            .w(px(472.))
            .max_w(relative(0.96))
            .max_h(relative(0.95))
            .p(px(20.))
            .gap(px(14.))
            .bg(panel())
            .rounded(px(13.))
            .child(super::paper::outline(23, super::paper::ink().opacity(0.85), 2.3))
            .child(
                col()
                    .id("logic-edit-fields")
                    .overflow_y_scroll()
                    .child(body),
            );
        let error = &editor.error;
        if !error.is_empty() {
            body = body.child(
                div()
                    .text_color(danger_text())
                    .text_size(px(12.))
                    .child(error.clone()),
            );
        }
        body = body.child(
            row()
                .flex_none()
                .justify_end()
                .gap(px(12.))
                .child(
                    action("logic-edit-cancel", "x", "取消")
                        .on_click(cx.listener(|this, _, _, cx| this.end_edit(cx))),
                )
                .child(
                    ink_action("logic-edit-save", "check", "保存")
                        .on_click(cx.listener(|this, _, _, cx| this.apply_edit(cx))),
                ),
        );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(black().opacity(0.42))
            .child(body)
            .into_any_element()
    }
}
