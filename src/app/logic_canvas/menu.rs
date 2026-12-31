use super::{
    Edit, LogicWindow, Menu,
    graph::Place,
    runtime::model_label,
    ui::{TOOLBAR_HEIGHT, action, blue, col, panel, row, subtle},
};
use super::paper::{ink_action, ink_mini};
use crate::{theme::*, ui::kit_icon};
use gpui::{prelude::*, *};

fn section(title: &'static str) -> Div {
    div()
        .px(px(9.))
        .py(px(5.))
        .text_color(fg_muted())
        .text_size(px(12.))
        .child(title)
}

pub(super) fn entry(
    id: impl Into<ElementId>,
    icon: &'static str,
    title: impl Into<SharedString>,
) -> Stateful<Div> {
    colored_entry(id, icon, title, fg_secondary())
}

pub(super) fn colored_entry(
    id: impl Into<ElementId>,
    icon: &'static str,
    title: impl Into<SharedString>,
    color: Rgba,
) -> Stateful<Div> {
    let title = title.into();
    row()
        .id(id)
        .aria_label(title.clone())
        .gap(px(9.))
        .w_full()
        .flex_none()
        .h(px(35.))
        .px(px(10.))
        .rounded(px(7.))
        .cursor_pointer()
        .hover(|s| s.bg(subtle()))
        .child(kit_icon(icon, 16., color).flex_none())
        .child(div().flex_1().truncate().child(title))
}

impl LogicWindow {
    fn add_menu(&self, cx: &mut Context<Self>) -> Div {
        let d = &self.current().doc;
        let graph = &d.graph;
        let id = &d.view.selected;
        let mut list = col().w(px(255.)).gap(px(2.));
        let mut places = Vec::new();
        if graph.edge(id).is_some() {
            places.push((
                "split",
                "在这条连线上插入".to_string(),
                Place::Split(id.clone()),
            ));
        }
        if let Some(n) = graph.node(id) {
            list = list.child(section("在所选节点添加"));
            for before in [true, false] {
                let links = graph
                    .edges
                    .iter()
                    .filter(|e| if before { e.to == *id } else { e.from == *id })
                    .collect::<Vec<_>>();
                let icon = if before { "arrow-left" } else { "arrow-right" };
                if links.len() > 1 {
                    for e in links {
                        let adjacent = graph.node(if before { &e.from } else { &e.to }).unwrap();
                        let condition = if e.label.is_empty() {
                            String::new()
                        } else {
                            format!("{} · ", e.label)
                        };
                        places.push((
                            icon,
                            format!("插入 · {condition}{}", adjacent.title),
                            Place::Split(e.id.clone()),
                        ));
                    }
                } else if before {
                    places.push((icon, "在前面插入".into(), Place::Before(id.clone())));
                } else {
                    places.push((icon, "在后面插入".into(), Place::After(id.clone())));
                }
            }
            places.push(("git-branch", "添加分支".into(), Place::Branch(id.clone())));
            if graph.can_add_inside(id) {
                places.push(("layers", "添加内部步骤".into(), Place::Child(n.id.clone())));
            }
        }
        let scope = graph.scope(id).unwrap_or(&d.view.focus).to_owned();
        if graph.can_add_inside(&scope) {
            places.push(("plus", "添加独立节点".into(), Place::Free(scope)));
        } else {
            list = list.child(section("已达到子流程的最大嵌套层数"));
        }
        for (i, (icon, text, place)) in places.into_iter().enumerate() {
            list = list.child(
                entry(("logic-place", i), icon, text)
                    .debug_selector(move || format!("logic-place-{i}"))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.begin_edit(Edit::New(place.clone()), w, cx)
                    })),
            );
        }
        if graph.node(id).is_some() {
            list = list.child(entry("logic-add-link", "link", "连接到已有节点").on_click(
                cx.listener(|this, _, w, cx| {
                    this.link_from = Some(this.current().doc.view.selected.clone());
                    this.menu = Menu::None;
                    w.focus(&this.focus, cx);
                    cx.notify();
                }),
            ));
        }
        list
    }

    fn model_menu(&self, cx: &mut Context<Self>) -> Div {
        let d = &self.current().doc;
        let Some(owner) = self.owner.upgrade() else {
            return col();
        };
        let owner = owner.read(cx);
        let busy = self.running.contains_key(&d.id);
        let mut list = col().w(px(304.)).gap(px(2.)).child(section(if busy {
            "请先停止当前任务再切换模型"
        } else {
            "本画布使用的模型"
        }));
        let mut models = vec![(
            String::new(),
            format!("跟随工作台 · {}", model_label(owner, "")),
        )];
        for profile in &owner.state.settings.ai_profiles {
            models.push((
                profile.id.clone(),
                format!("{} · {}", profile.name, profile.model),
            ));
        }
        for (i, (id, name)) in models.into_iter().enumerate() {
            let chosen = d.model == id;
            list = list.child(
                entry(("logic-model-option", i), "sparkles", name)
                    .when(chosen, |s| {
                        s.text_color(blue()).child(kit_icon("check", 15., blue()))
                    })
                    .when(busy, |s| s.opacity(0.5))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.running.contains_key(&this.current().doc.id) {
                            let s = this.current_mut();
                            if s.doc.model != id {
                                s.doc.model = id.clone();
                                s.new_conversation();
                            }
                            this.menu = Menu::None;
                            this.changed(cx);
                        }
                    })),
            );
        }
        list.child(
            div()
                .text_size(px(12.))
                .text_color(fg_muted())
                .p(px(9.))
                .child(if d.study.enabled {
                    "讲解时向模型提供画布名称、当前知识点、问题与相关讲解。检索服务仅接收提取的关键词。"
                } else {
                    "发送时提供当前图的结构和所选流程的内容。切换模型后从最新画布开始新对话。"
                }),
        )
        .child(
            entry("logic-model-settings", "settings", "管理模型")
                .on_click(cx.listener(|this, _, _, cx| this.open_model_settings(cx))),
        )
    }

    fn content_menu(&self, history: bool, cx: &mut Context<Self>) -> Div {
        let s = self.current();
        let graph = &s.doc.graph;
        let id = &s.doc.view.selected;
        let mut list =
            col().w(px(425.)).p(px(9.)).gap(px(9.)).child(
                row()
                    .justify_between()
                    .child(div().font_weight(WEIGHT_SEMIBOLD).text_size(px(15.)).child(
                        if history {
                            "当前对话"
                        } else {
                            "画布讲解"
                        },
                    ))
                    .child(
                        ink_mini("logic-close-content", "x", "关闭").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.menu = Menu::None;
                                cx.notify();
                            },
                        )),
                    ),
            );
        if history {
            list = list.child(
                ink_action("logic-new-chat", "plus", "新对话 · 保留画布")
                    .disabled(self.running.contains_key(&s.doc.id))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.current_mut().new_conversation();
                        this.menu = Menu::None;
                        this.next_focus = Some(super::FocusTarget::Composer);
                        cx.notify();
                    })),
            );
            if s.turns.is_empty() {
                list = list.child(
                    div()
                        .text_color(fg_secondary())
                        .child("暂无对话。重新打开窗口后，模型会从保存的图继续工作。"),
                );
            }
            for turn in s.turns.iter().rev() {
                list = list
                    .child(
                        div()
                            .rounded(px(9.))
                            .p(px(10.))
                            .bg(subtle())
                            .child(turn.question.clone()),
                    )
                    .child(
                        div()
                            .text_color(fg_secondary())
                            .line_height(px(21.))
                            .child(turn.answer.clone()),
                    );
            }
            return list;
        }
        for msg in [&self.save_error, &self.load_error, &s.error, &s.feedback] {
            if !msg.is_empty() {
                list = list.child(
                    div()
                        .text_color(fg_secondary())
                        .line_height(px(21.))
                        .child(msg.clone()),
                );
            }
        }
        if !self.load_error.is_empty() {
            list = list.child(action("logic-dismiss-warning", "check", "知道了").on_click(
                cx.listener(|this, _, _, cx| {
                    this.load_error.clear();
                    this.menu = Menu::None;
                    cx.notify();
                }),
            ));
        }
        if let Some(n) = graph.node(id) {
            list = list.child(div().font_weight(WEIGHT_SEMIBOLD).child(format!(
                "{} · {}",
                n.kind.label(),
                n.title
            )));
            for (name, value) in [("说明", &n.detail), ("输入", &n.input), ("输出", &n.output)]
            {
                if !value.is_empty() {
                    list = list
                        .child(div().text_size(px(12.)).text_color(fg_muted()).child(name))
                        .child(div().line_height(px(20.)).child(value.clone()));
                }
            }
            for edge in graph
                .edges
                .iter()
                .filter(|e| e.to == n.id || e.from == n.id)
            {
                let incoming = edge.to == n.id;
                let other = graph
                    .node(if incoming { &edge.from } else { &edge.to })
                    .unwrap();
                let label = if edge.label.is_empty() {
                    other.title.clone()
                } else {
                    format!("{} · {}", other.title, edge.label)
                };
                let target = other.id.clone();
                list = list.child(
                    entry(
                        format!("logic-related-{}", edge.id),
                        if incoming {
                            "arrow-left"
                        } else {
                            "arrow-right"
                        },
                        label,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select(&target, cx);
                        this.show_selected();
                    })),
                );
            }
        } else if let Some(e) = graph.edge(id) {
            let from = graph.node(&e.from).unwrap();
            let to = graph.node(&e.to).unwrap();
            list = list
                .child(format!("从「{}」到「{}」", from.title, to.title))
                .child(if e.label.is_empty() {
                    "无附加条件".into()
                } else {
                    e.label.clone()
                });
        }
        list
    }

    pub(super) fn popup(&self, cx: &mut Context<Self>) -> AnyElement {
        let menu = self.menu.clone();
        let content = match menu {
            Menu::Actions(_, selected) => self.action_menu(selected, cx),
            Menu::Add => self.add_menu(cx),
            Menu::Models => self.model_menu(cx),
            Menu::History | Menu::Detail => self.content_menu(menu == Menu::History, cx),
            Menu::Close => col()
                .w(px(395.))
                .p(px(12.))
                .gap(px(12.))
                .child("画布未保存，关闭会丢失更改")
                .child(self.save_error.clone())
                .child(
                    row()
                        .gap(px(8.))
                        .justify_end()
                        .child(
                            action("logic-discard", "x", "放弃更改并关闭")
                                .text_color(danger_text())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.discard_on_close = true;
                                    let owner = this.owner.clone();
                                    // 关闭时工作台要回访画布，先结束当前事件对画布的借用。
                                    cx.defer(move |cx| {
                                        let _ = owner.update(cx, |owner, cx| {
                                            owner.close_desktop_app(super::DesktopApp::Canvas, cx);
                                        });
                                    });
                                })),
                        )
                        .child(
                            ink_action("logic-keep", "check", "继续编辑")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.menu = Menu::None;
                                    cx.notify();
                                })),
                        ),
                ),
            Menu::None | Menu::Documents(_) | Menu::DeleteDocument { .. } => {
                return div().into_any_element();
            }
        };
        let centered = matches!(menu, Menu::History | Menu::Detail | Menu::Close);
        let area = self.size();
        let anchor = match menu {
            Menu::Actions(p, _) => Some(p),
            Menu::Add => Some(self.action_anchor()),
            _ => None,
        };
        let height = if matches!(menu, Menu::Actions(..)) {
            self.action_menu_height()
        } else if anchor.is_some() {
            (area.y - 16.).clamp(72., 370.)
        } else if centered {
            429.
        } else {
            344.
        };
        let popup = col()
            .id("logic-popover")
            .debug_selector(|| "logic-popover".into())
            .occlude()
            .p(px(7.))
            .rounded(px(13.))
            .bg(panel())
            .rounded(px(13.))
            .border_1()
            .border_color(border())
            .max_h(px(height))
            .overflow_y_scroll()
            .when(!centered, |s| {
                let s = s.absolute();
                if let Some(p) = anchor {
                    let width = if menu == Menu::Add { 271. } else { 212. };
                    let x = if p.x + width + 8. <= area.x {
                        p.x
                    } else {
                        p.x - width
                    };
                    let y = p.y.clamp(8., (area.y - height - 8.).max(8.));
                    s.left(px(x.clamp(8., (area.x - width - 8.).max(8.))))
                        .top(px(TOOLBAR_HEIGHT + y))
                } else {
                    s.left(px(((area.x - 856.) / 2.).max(20.))).bottom(px(106.))
                }
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(super::paper::outline(13, super::paper::ink().opacity(0.85), 2.2))
            .child(content.flex_none());
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .when(centered, |s| s.bg(black().opacity(0.30)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.menu = Menu::None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.menu = Menu::None;
                    cx.notify();
                }),
            )
            .child(popup)
            .into_any_element()
    }
}
