use super::{
    Edit, LogicWindow, Menu,
    drawing::ink,
    followup::Followup,
    examples::{EXAMPLES, example},
    graph::{Kind, Place},
    layout::Scene,
    runtime::model_label,
};
use super::paper::ink_mini;
use crate::{theme::*, ui::{form, kit_icon}};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, input::Textarea, spinner::Spinner, tooltip::Tooltip};

pub(super) const TOOLBAR_HEIGHT: f32 = 52.;

pub(super) fn paper() -> Rgba {
    super::paper::paper()
}

pub(super) fn panel() -> Rgba {
    super::paper::paper().blend(super::paper::ink().opacity(if is_dark() { 0.07 } else { 0.02 }))
}

pub(super) fn subtle() -> Rgba {
    super::paper::ink().opacity(if is_dark() { 0.1 } else { 0.065 })
}

pub(super) fn blue() -> Rgba {
    super::paper::blue()
}

pub(super) fn row() -> Div {
    div().flex().items_center().min_w_0()
}

pub(super) fn col() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}

pub(super) fn action(
    id: impl Into<ElementId>,
    icon: &'static str,
    label: &'static str,
) -> Stateful<Div> {
    colored_action(id, icon, label, fg_secondary())
}

pub(super) fn colored_action(
    id: impl Into<ElementId>,
    icon: &'static str,
    label: &'static str,
    color: Rgba,
) -> Stateful<Div> {
    row()
        .id(id)
        .aria_label(label)
        .flex_none()
        .h(px(38.))
        .gap(px(7.))
        .px(px(11.))
        .text_size(px(16.))
        .font_family(super::paper::HAND)
        .text_color(color)
        .rounded(px(13.))
        .cursor_pointer()
        .hover(|s| s.bg(subtle()).text_color(super::paper::ink()))
        .active(|s| s.bg(picked_color()))
        .child(super::paper::outline(
            super::drawing::seed_of(label),
            color.opacity(0.9),
            1.9,
        ))
        .child(kit_icon(icon, 16., color).flex_none())
        .child(label)
}

fn divider() -> Div {
    div()
        .w(px(1.))
        .h(px(17.))
        .mx(px(6.))
        .flex_none()
        .bg(super::paper::ink_faint())
}

impl LogicWindow {
    fn save_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.save_error.is_empty() {
            let error = self.save_error.clone();
            return Some(
                action("logic-retry-save", "refresh-cw", "保存失败，重试")
                    .debug_selector(|| "logic-retry-save".into())
                    .text_color(danger_text())
                    .tooltip(move |w, cx| Tooltip::new(error.clone()).build(w, cx))
                    .on_click(cx.listener(|this, _, _, cx| this.save_now(cx)))
                    .into_any_element(),
            );
        }
        let (notice, _) = self.library_notice.as_ref()?;
        Some(
            div()
                .id("logic-notice")
                .debug_selector(|| "logic-notice".into())
                .px(px(6.))
                .max_w(px(245.))
                .truncate()
                .text_size(px(12.))
                .text_color(blue())
                .child(notice.clone())
                .into_any_element(),
        )
    }

    pub(super) fn save_now(&mut self, cx: &mut Context<Self>) {
        if self.flush() {
            self.library_message("已保存到本机", cx);
        } else {
            cx.notify();
        }
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let mut list = col()
            .id("logic-docs")
            .flex_1()
            .w_full()
            .gap(px(3.))
            .overflow_y_scroll();
        let indices = self.library_order(self.archived);
        let count = indices.len();
        let grouped = !self.archived
            && indices
                .iter()
                .any(|&i| self.docs[i].doc.pinned || !self.docs[i].doc.group.is_empty());
        let mut section = None;
        for index in indices {
            let s = &self.docs[index];
            let d = &s.doc;
            if grouped {
                let group = if d.pinned {
                    None
                } else {
                    Some(d.group.as_str())
                };
                if section != Some(group) {
                    section = Some(group);
                    let label = match group {
                        None => "已置顶",
                        Some("") => "未分组",
                        Some(name) => name,
                    };
                    list = list.child(
                        row()
                            .flex_none()
                            .gap(px(6.))
                            .h(px(28.))
                            .px(px(10.))
                            .text_size(px(12.))
                            .text_color(fg_muted())
                            .child(
                                kit_icon(if d.pinned { "pin" } else { "folder" }, 13., fg_muted())
                                    .flex_none(),
                            )
                            .child(div().truncate().child(label.to_owned())),
                    );
                }
            }
            let on = index == self.active;
            let targeted = self.menu_target() == Some(&d.id);
            let running = self.running.contains_key(&d.id);
            let color = if on || d.unread {
                fg_color()
            } else {
                fg_secondary()
            };
            let mut tip = if self.archived {
                format!("恢复并打开「{}」", d.title)
            } else {
                d.title.clone()
            };
            if !d.group.is_empty() {
                tip.push_str(&format!(" · {}", d.group));
            }
            if d.pinned {
                tip.push_str(" · 已置顶");
            }
            if d.unread {
                tip.push_str(" · 未读");
            }
            if running {
                tip.push_str(" · 正在生成");
            }
            if !s.error.is_empty() {
                tip.push_str(" · 有错误");
            }
            list = list.child(
                row()
                    .id(format!("logic-doc-{}", d.id))
                    .group("logic-doc-row")
                    .debug_selector(move || format!("logic-doc-{index}"))
                    .aria_label(tip.clone())
                    .w_full()
                    .h(px(40.))
                    .flex_none()
                    .gap(px(6.))
                    .pl(px(11.))
                    .pr(px(5.))
                    .rounded(px(9.))
                    .cursor_pointer()
                    .text_color(color)
                    .when(on || d.unread, |r| r.font_weight(WEIGHT_MEDIUM))
                    .when_else(
                        on || targeted,
                        |r| r.bg(fg_color().opacity(if on { 0.093 } else { 0.06 })),
                        |r| r.hover(|r| r.bg(subtle())),
                    )
                    .child(
                        kit_icon(
                            if d.archived {
                                "archive-restore"
                            } else if d.study.enabled {
                                "graduation-cap"
                            } else {
                                "workflow"
                            },
                            16.,
                            if on { blue() } else { fg_muted() },
                        )
                        .flex_none(),
                    )
                    .child(
                        div()
                            .id(("logic-doc-label", index))
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(d.title.clone())
                            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx)),
                    )
                    .when(running, |r| {
                        r.child(Spinner::new().small().color(blue().into()))
                    })
                    .when(!running && (!s.error.is_empty() || d.unread), |r| {
                        r.child(div().flex_none().size(px(7.)).rounded_full().bg(
                            if !s.error.is_empty() {
                                danger_text()
                            } else {
                                blue()
                            },
                        ))
                    })
                    .child(
                        row()
                            .id(("logic-doc-more", index))
                            .debug_selector(move || format!("logic-doc-more-{index}"))
                            .aria_label(format!("「{}」的更多操作", d.title))
                            .flex_none()
                            .size(px(27.))
                            .rounded(px(7.))
                            .justify_center()
                            .when(!on && !targeted, |r| {
                                r.opacity(0.)
                                    .group_hover("logic-doc-row", |r| r.opacity(1.))
                            })
                            .hover(|r| r.bg(subtle()))
                            .child(kit_icon("ellipsis", 16., fg_secondary()))
                            .tooltip(|w, cx| Tooltip::new("画布操作").build(w, cx))
                            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                                cx.stop_propagation();
                                this.open_documents(index, Some(e.position()), w, cx);
                            })),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            this.open_documents(index, Some(e.position), w, cx);
                        }),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| this.select_doc(index, w, cx))),
            );
        }
        if count == 0 {
            list = list.child(
                div()
                    .px(px(12.))
                    .py(px(10.))
                    .text_color(fg_muted())
                    .child("暂无归档画布"),
            );
        }
        col()
            .w(px(224.))
            .flex_none()
            .h_full()
            .px(px(11.))
            .pt(px(14.))
            .pb(px(12.))
            .gap(px(7.))
            .bg(paper().blend(super::paper::ink().opacity(0.04)))
            .border_r_1()
            .border_color(border_soft())
            .child(
                row()
                    .id("logic-new")
                    .debug_selector(|| "logic-new".into())
                    .aria_label("新建画布")
                    .h(px(40.))
                    .px(px(12.))
                    .gap(px(10.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .hover(|s| s.bg(subtle()))
                    .child(kit_icon("square-pen", 18., fg_color()))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(WEIGHT_MEDIUM)
                            .text_size(px(14.))
                            .child("新建画布"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(fg_muted())
                            .child("Ctrl N"),
                    )
                    .on_click(cx.listener(|this, _, w, cx| this.new_doc(w, cx))),
            )
            .child(
                row()
                    .mt(px(11.))
                    .mb(px(2.))
                    .px(px(12.))
                    .justify_between()
                    .text_size(px(12.))
                    .text_color(fg_muted())
                    .child(if self.archived {
                        "已归档 · 点击恢复"
                    } else {
                        "画布文档"
                    })
                    .child(count.to_string()),
            )
            .child(list)
            .child(div().h(px(1.)).mx(px(9.)).bg(border_soft()))
            .child(
                action(
                    "logic-archive-list",
                    if self.archived {
                        "arrow-left"
                    } else {
                        "archive"
                    },
                    if self.archived {
                        "返回文档库"
                    } else {
                        "已归档"
                    },
                )
                .debug_selector(|| "logic-archive-list".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.archived = !this.archived;
                    cx.notify();
                })),
            )
            .child(
                action("logic-settings", "settings", "模型设置")
                    .on_click(cx.listener(|this, _, _, cx| this.open_model_settings(cx))),
            )
    }

    fn toolbar(&self, compact: bool, sidebar: bool, cx: &mut Context<Self>) -> Div {
        let toggle = if sidebar {
            ("panel-left-close", "收起文档库")
        } else {
            ("panel-left-open", "展开文档库")
        };
        let s = self.current();
        let d = &s.doc;
        let view = &d.view;
        let mut bar = row()
            .relative()
            .w_full()
            .flex_none()
            .h(px(TOOLBAR_HEIGHT))
            .px(px(14.))
            .gap(px(2.))
            .bg(paper())
            .child(super::paper::rule(5, super::paper::ink().opacity(0.7)))
            .child(
                ink_mini("logic-sidebar", toggle.0, toggle.1).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.sidebar = Some(!sidebar);
                        cx.notify();
                    },
                )),
            );
        let focus = !d.study.enabled && !view.focus.is_empty();
        if focus {
            bar = bar.child(
                ink_mini("logic-back", "arrow-left", "返回上层 · Esc")
                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
            );
        }
        bar = bar.child(
            row()
                .id("logic-name")
                .debug_selector(|| "logic-name".into())
                .aria_label("画布菜单")
                .tooltip(|w, cx| Tooltip::new("画布菜单 · Alt+F").build(w, cx))
                .min_w_0()
                .max_w(px(if focus { 132. } else { 282. }))
                .h(px(34.))
                .px(px(7.))
                .rounded(px(7.))
                .gap(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(subtle()))
                .child(
                    div()
                        .truncate()
                        .font_weight(WEIGHT_SEMIBOLD)
                        .text_size(px(15.))
                        .child(d.title.clone()),
                )
                .child(kit_icon("chevron-down", 14., fg_muted()).flex_none())
                .on_click(
                    cx.listener(|this, _, w, cx| this.open_documents(this.active, None, w, cx)),
                ),
        );
        if focus {
            let mut path = d.graph.ancestors(&view.focus);
            path.push(view.focus.clone());
            let skip = path.len().saturating_sub(if compact { 1 } else { 2 });
            for id in path.into_iter().skip(skip) {
                if let Some(node) = d.graph.node(&id) {
                    bar = bar.child(kit_icon("chevron-right", 13., fg_muted())).child(
                        row()
                            .id(format!("logic-crumb-{id}"))
                            .max_w(px(115.))
                            .px(px(5.))
                            .h(px(30.))
                            .cursor_pointer()
                            .rounded(px(7.))
                            .hover(|s| s.bg(subtle()))
                            .child(
                                div()
                                    .truncate()
                                    .text_color(blue())
                                    .child(node.title.clone()),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| this.focus_scope(&id, cx))),
                    );
                }
            }
        }
        bar = bar
            .children(self.save_status(cx))
            .child(div().flex_1().min_w_0())
            .child(
                div()
                    .id("logic-annotate")
                    .debug_selector(|| "logic-annotate".into())
                    .rounded(px(8.))
                    .when(self.annotate.tool.is_some(), |s| s.bg(blue().opacity(0.16)))
                    .child(
                        ink_mini("logic-annotate-button", "pen-line", "标注 · 圈出没看懂的地方")
                            .on_click(cx.listener(|this, _, w, cx| this.toggle_annotate(w, cx))),
                    ),
            )
            .child(
                div()
                    .id("logic-followup-toggle")
                    .debug_selector(|| "logic-followup-toggle".into())
                    .rounded(px(8.))
                    .when(self.followup.open, |s| s.bg(blue().opacity(0.16)))
                    .child(
                        ink_mini("logic-followup-toggle-button", "panel-right", "侧边栏追问")
                            .on_click(cx.listener(|this, _, w, cx| this.toggle_followup(w, cx))),
                    ),
            )
            .when(d.study.enabled, |s| s.child(self.study_tools(compact, cx)))
            .child(
                action(
                    "logic-study",
                    "graduation-cap",
                    if d.study.enabled {
                        "退出学习"
                    } else {
                        "学习模式"
                    },
                )
                .debug_selector(|| "logic-study".into())
                .when(d.study.enabled, |s| {
                    s.bg(blue().opacity(0.14)).text_color(blue())
                })
                .when(self.running.contains_key(&d.id), |s| {
                    s.opacity(0.5)
                        .tooltip(|w, cx| Tooltip::new("停止当前任务后可切换学习模式").build(w, cx))
                })
                .on_click(cx.listener(|this, _, w, cx| {
                    this.set_study(!this.current().doc.study.enabled, w, cx);
                })),
            );
        if d.study.enabled {
            return bar;
        }
        let zoom = self.camera(&Scene::build(&d.graph, view)).zoom;
        let has_nodes = d.graph.has_children(&view.focus);
        bar = bar
            .child(divider())
            .child(
                ink_mini("logic-free-node", "plus", "在当前层添加节点")
                    .disabled(!d.graph.can_add_inside(&view.focus))
                    .on_click(cx.listener(|this, _, w, cx| {
                        let parent = this.current().doc.view.focus.clone();
                        this.begin_edit(Edit::New(Place::Free(parent)), w, cx);
                    })),
            )
            .child(
                ink_mini("logic-undo", "undo-2", "撤销 · Ctrl+Z")
                    .disabled(!s.can_step(false))
                    .on_click(cx.listener(|this, _, _, cx| this.step(false, cx))),
            )
            .child(
                ink_mini("logic-redo", "redo-2", "重做 · Ctrl+Y")
                    .disabled(!s.can_step(true))
                    .on_click(cx.listener(|this, _, _, cx| this.step(true, cx))),
            )
            .child(divider())
            .child(
                ink_mini("logic-minus", "minus", "缩小")
                    .disabled(!has_nodes)
                    .on_click(
                        cx.listener(|this, _, _, cx| this.zoom(0.8, this.size().scale(0.5), cx)),
                    ),
            )
            .child(
                row()
                    .id("logic-zoom-label")
                    .w(px(46.))
                    .h(px(30.))
                    .justify_center()
                    .cursor_pointer()
                    .text_color(fg_secondary())
                    .text_size(px(12.))
                    .aria_label("恢复到 100%")
                    .tooltip(|w, cx| Tooltip::new("恢复到 100%").build(w, cx))
                    .child(format!(
                        "{:.0}%",
                        if has_nodes { zoom * 100. } else { 100. }
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.zoom(1. / zoom, this.size().scale(0.5), cx)
                    })),
            )
            .child(
                ink_mini("logic-plus", "plus", "放大")
                    .disabled(!has_nodes)
                    .on_click(
                        cx.listener(|this, _, _, cx| this.zoom(1.25, this.size().scale(0.5), cx)),
                    ),
            )
            .child(
                ink_mini("logic-fit", "scan", "适应画布 · 0")
                    .disabled(!has_nodes)
                    .on_click(cx.listener(|this, _, _, cx| this.fit(cx))),
            )
            .child(divider());
        if compact {
            bar.child(
                ink_mini("logic-tidy", "layout-dashboard", "整理整图")
                    .disabled(!has_nodes)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.current_mut().tidy();
                        this.adapt_layout();
                        this.schedule(cx);
                    })),
            )
        } else {
            bar.child(
                action("logic-tidy", "layout-dashboard", "整理整图").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.current_mut().tidy();
                        this.adapt_layout();
                        this.schedule(cx);
                    },
                )),
            )
        }
    }

    pub(super) fn empty_board(&self, cx: &mut Context<Self>) -> Div {
        let d = &self.current().doc;
        if let Some(parent) = d.graph.node(&d.view.focus) {
            let can_add = d.graph.can_add_inside(&parent.id);
            let id = parent.id.clone();
            return col()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .child(kit_icon(parent.kind.icon(), 28., ink(parent.kind)))
                .child(
                    div()
                        .max_w(px(460.))
                        .truncate()
                        .text_size(px(21.))
                        .font_weight(WEIGHT_SEMIBOLD)
                        .child(parent.title.clone()),
                )
                .when(!parent.detail.is_empty(), |s| {
                    s.child(
                        div()
                            .max_w(px(440.))
                            .line_clamp(2)
                            .text_center()
                            .line_height(px(20.))
                            .text_color(fg_secondary())
                            .child(parent.detail.clone()),
                    )
                })
                .child(div().text_color(fg_secondary()).child(if can_add {
                    "还没有内部步骤，可以手动添加或让 AI 拆解"
                } else {
                    "已达到嵌套上限，请返回上层继续编辑"
                }))
                .when(can_add, |s| {
                    s.child(
                        row()
                            .gap(px(8.))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                action("logic-first-child", "plus", "添加内部步骤")
                                    .debug_selector(|| "logic-first-child".into())
                                    .bg(panel())
                                    .rounded(px(13.))
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.begin_edit(Edit::New(Place::Child(id.clone())), w, cx)
                                    })),
                            )
                            .when(!self.running.contains_key(&d.id), |s| {
                                s.child(
                                    action("logic-decompose", "sparkles", "AI 拆解")
                                        .debug_selector(|| "logic-decompose".into())
                                        .bg(blue().opacity(0.12))
                                        .text_color(blue())
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.send(true, cx)),
                                        ),
                                )
                            }),
                    )
                });
        }
        if d.study.enabled {
            return col()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .child(kit_icon("graduation-cap", 38., blue()))
                .child(
                    div()
                        .font_weight(WEIGHT_SEMIBOLD)
                        .text_size(px(30.))
                        .child("想弄懂哪个概念？"),
                )
                .child(
                    div()
                        .text_color(fg_secondary())
                        .text_size(px(16.))
                        .child("输入一个名词或问题，老师会边讲边画"),
                )
                .child(
                    action(
                        "logic-study-example",
                        "lightbulb",
                        "Transformer 为什么需要注意力？",
                    )
                    .debug_selector(|| "logic-study-example".into())
                    .bg(panel())
                    .rounded(px(13.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| {
                        let d = &mut this.current_mut().doc;
                        if d.draft.trim().is_empty() {
                            d.draft =
                                "Transformer 里的自注意力是什么？请用一句话里的词举例说明。".into();
                        }
                        this.next_focus = Some(super::FocusTarget::Composer);
                        this.changed(cx);
                    })),
                )
                .child(
                    action("study-example", "book-open", "看本机图例")
                        .debug_selector(|| "study-example".into())
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.study_example = true;
                            w.focus(&this.focus, cx);
                            cx.notify();
                        })),
                );
        }
        let mut diagram = row().gap(px(10.)).mb(px(9.));
        for k in [Kind::Input, Kind::Decision, Kind::Output] {
            if k != Kind::Input {
                diagram = diagram.child(kit_icon("arrow-right", 20., fg_muted()));
            }
            let color = ink(k);
            diagram = diagram.child(
                row()
                    .relative()
                    .justify_center()
                    .bg(paper().blend(color.opacity(0.125)))
                    .w(px(72.))
                    .h(px(52.))
                    .child(super::paper::outline(
                        super::drawing::seed_of(k.label()),
                        color.opacity(0.8),
                        1.8,
                    ))
                    .child(kit_icon(k.icon(), 23., color)),
            );
        }
        let mut examples = row().gap(px(8.));
        for (i, &(name, icon)) in EXAMPLES.iter().enumerate() {
            examples = examples.child(
                action(("logic-example", i), icon, name)
                    .debug_selector(move || format!("logic-example-{i}"))
                    .bg(panel())
                    .rounded(px(13.))
                    .h(px(36.))
                    .px(px(13.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        let graph = example(i);
                        let first = graph.nodes[1].id.clone();
                        let s = this.current_mut();
                        if !s.doc.graph.nodes.is_empty() {
                            return;
                        }
                        let title = (s.doc.title == "未命名画布").then(|| name.to_owned());
                        if let Err(e) = s.commit(graph, title, &first) {
                            s.error = e;
                        }
                        s.highlights.clear();
                        w.focus(&this.focus, cx);
                        this.menu = Menu::None;
                        this.schedule(cx);
                    })),
            );
        }
        col()
            .absolute()
            .inset_0()
            .items_center()
            .justify_center()
            .gap(px(13.))
            .child(diagram)
            .child(
                div()
                    .font_weight(WEIGHT_SEMIBOLD)
                    .text_size(px(30.))
                    .child("想梳理什么？"),
            )
            .child(
                div()
                    .text_color(fg_secondary())
                    .text_size(px(16.))
                    .child("在下方描述需求，或从可编辑的示例开始"),
            )
            .child(examples.mt(px(9.)))
            .child(
                action("logic-start", "plus", "手动添加第一个节点")
                    .debug_selector(|| "logic-start".into())
                    .text_color(blue())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.begin_edit(Edit::New(Place::Free(String::new())), w, cx)
                    })),
            )
    }
}

impl LogicWindow {
    fn composer_view(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let s = self.current();
        let busy = self.running.contains_key(&s.doc.id);
        let ready = !s.doc.draft.trim().is_empty();
        let model = self
            .owner
            .read_with(cx, |owner, _| model_label(owner, &s.doc.model))
            .unwrap_or_default();
        let focused = self.composer.state.focus_handle(cx);
        let send_hint = if busy {
            "停止生成"
        } else {
            "发送需求 · Enter，换行 · Shift+Enter"
        };
        let controls = row()
            .gap(px(4.))
            .w_full()
            .h(px(35.))
            .child(
                row()
                    .id("logic-model")
                    .aria_label("选择模型")
                    .max_w(px(268.))
                    .h(px(31.))
                    .gap(px(7.))
                    .px(px(8.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(subtle()))
                    .child(kit_icon("sparkles", 15., fg_secondary()).flex_none())
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(fg_secondary())
                            .child(model),
                    )
                    .child(kit_icon("chevron-down", 13., fg_muted()).flex_none())
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Models, cx))),
            )
            .child(div().flex_1())
            .when(!compact && !busy, |s| {
                s.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(fg_muted())
                        .mr(px(5.))
                        .when_else(
                            self.current().doc.study.enabled,
                            |s| s.child(self.study_search_info()),
                            |s| s.child("图上直接生效，可撤销"),
                        ),
                )
            })
            .child(
                ink_mini("logic-history", "messages-square", "当前对话与新对话")
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::History, cx))),
            )
            .child(
                row()
                    .id("logic-send")
                    .debug_selector(|| "logic-send".into())
                    .aria_label(send_hint)
                    .size(px(34.))
                    .ml(px(6.))
                    .flex_none()
                    .rounded_full()
                    .justify_center()
                    .bg(if busy || ready {
                        rgb(0x467ce8)
                    } else {
                        rgb(if is_dark() { 0x32446b } else { 0xcddcf8 })
                    })
                    .when(busy || ready, |s| {
                        s.cursor_pointer().hover(|s| s.bg(rgb(0x3569d5)))
                    })
                    .tooltip(move |w, cx| Tooltip::new(send_hint).build(w, cx))
                    .child(kit_icon(
                        if busy { "square" } else { "arrow-up" },
                        if busy { 15. } else { 19. },
                        if busy || ready || is_dark() {
                            rgb(0xffffff)
                        } else {
                            rgb(0x395683)
                        },
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.running.contains_key(&this.current().doc.id) {
                            this.stop(cx);
                        } else {
                            this.send(false, cx);
                        }
                    })),
            );
        let input = col()
            .relative()
            .w_full()
            .bg(panel())
            .rounded(px(13.))
            .px(px(14.))
            .py(px(11.))
            .gap(px(4.))
            .id("logic-composer")
            .debug_selector(|| "logic-composer".into())
            .track_focus(&focused)
            .child(super::paper::outline(
                9,
                super::paper::ink().opacity(0.85),
                2.3,
            ))
            .children(self.quote_chips(cx))
            .child(
                Textarea::new(&self.composer.state)
                    .aria_label("向逻辑画布提问")
                    .appearance(false)
                    .bordered(false),
            )
            .child(controls);
        col()
            .w_full()
            .flex_none()
            .items_center()
            .px(px(if compact { 18. } else { 26. }))
            .pt(px(5.))
            .pb(px(18.))
            .child(input.max_w(px(856.)))
    }

    pub(super) fn cycle_node(&mut self, reverse: bool, cx: &mut Context<Self>) {
        let doc = &self.current().doc;
        let scene = Scene::build(&doc.graph, &doc.view);
        let len = scene.order.len();
        if len == 0 {
            return;
        }
        let selected = if doc.study.enabled {
            doc.topic().map_or("", |n| n.id.as_str())
        } else {
            &doc.view.selected
        };
        let next = scene
            .order
            .iter()
            .position(|id| id == selected)
            .map_or(0, |i| {
                if reverse {
                    (i + len - 1) % len
                } else {
                    (i + 1) % len
                }
            });
        self.select(&scene.order[next], cx);
        self.show_selected();
    }

    fn keys(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !self.interactive {
            return;
        }
        let k = &e.keystroke;
        let ctrl = k.modifiers.control;
        let field = self.composer.state.focus_handle(cx).is_focused(w);
        if let Some((state, _, at)) = self.annotate.input.take_if(|_| {
            matches!(k.key.as_str(), "escape") || (k.key == "enter" && !k.modifiers.shift)
        }) {
            // 正在写文字标注：回车提交，Esc 取消，两种情况都把焦点交回画布。
            if k.key == "enter" {
                let text = state.read(cx).value().to_string();
                self.stamp_note(text, at);
            }
            w.focus(&self.focus, cx);
            w.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // 文字标注或侧边栏输入框在打字时，按键归输入框，窗口不拦截。
        if self.annotate.input.is_some() || self.followup.typing(w, cx) {
            return;
        }
        if self.annotate.tool.is_some()
            && !field
            && !self.typing()
            && !self.followup.typing(w, cx)
            && self.editor.is_none()
            && self.annotate_key(&k.key, ctrl, k.modifiers.shift, k.modifiers.alt, w, cx)
        {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.editor.is_some() {
            match k.key.as_str() {
                "escape" => self.end_edit(cx),
                "enter" if ctrl => self.apply_edit(cx),
                _ => return,
            }
        } else if self.menu_target().is_some() {
            self.document_key(k, w, cx);
        } else if k.key == "f" && k.modifiers.alt && !ctrl {
            self.open_documents(self.active, None, w, cx);
        } else if k.key == "escape" {
            if self.menu != Menu::None {
                self.menu = Menu::None;
            } else if self.link_from.take().is_some() {
            } else if field {
                w.focus(&self.focus, cx);
            } else if self.playback.take().is_some() || self.study_json.take().is_some() {
            } else if self.study_example {
                self.close_example(cx);
            } else if self.current().doc.study.enabled {
                self.set_study(false, w, cx);
            } else if !self.current().doc.view.focus.is_empty() {
                self.back(cx);
            } else {
                self.select("", cx);
            }
        } else if ctrl && k.key == "n" {
            self.new_doc(w, cx);
        } else if ctrl && k.key == "s" {
            self.current_mut().dirty = true;
            self.save_now(cx);
        } else if matches!(self.menu, Menu::Actions(..)) {
            self.action_key(&k.key, w, cx);
        } else if field || self.menu != Menu::None || k.modifiers.alt {
            return;
        } else if self.current().doc.study.enabled {
            return;
        } else {
            match k.key.as_str() {
                "z" if ctrl => self.step(k.modifiers.shift, cx),
                "y" if ctrl => self.step(true, cx),
                "0" => self.fit(cx),
                "+" | "=" => self.zoom(1.25, self.size().scale(0.5), cx),
                "-" => self.zoom(0.8, self.size().scale(0.5), cx),
                "delete" | "backspace" => self.delete_selected(cx),
                "enter" => {
                    let id = self.current().doc.view.selected.clone();
                    if self.current().doc.graph.node(&id).is_some() {
                        self.focus_scope(&id, cx);
                    } else {
                        self.edit_selected(w, cx);
                    }
                }
                "space" => {
                    let id = self.current().doc.view.selected.clone();
                    self.toggle(&id, cx);
                }
                "f2" => self.edit_selected(w, cx),
                "f10" if k.modifiers.shift => self.open_actions(None, w, cx),
                "insert" => self.toggle_menu(Menu::Add, cx),
                _ => return,
            }
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for LogicWindow {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.check_playback();
        self.sync_annotate();
        self.sync_followup(w, cx);
        let width = self
            .viewport
            .unwrap_or_else(|| w.viewport_size())
            .width
            .as_f32();
        let origin = self.origin.clone();
        let sidebar = self.sidebar.unwrap_or(width > 960.);
        let overlay = sidebar && width < 880.;
        let followup = self.followup.open;
        let available = width
            - if sidebar && !overlay { 224. } else { 0. }
            - if followup {
                Followup::width()
            } else {
                0.
            };
        let compact = available < 800.;
        let draft = &self.current().doc.draft;
        if form::needs_value_sync(self.composer.state.read(cx), draft) {
            self.composer.state.update(cx, |input, cx| {
                input.set_value(draft.clone(), w, cx);
                form::resume_draft(input, cx);
            });
        }
        if self.interactive {
            match self.next_focus.take() {
                Some(super::FocusTarget::Board) => w.focus(&self.focus, cx),
                Some(super::FocusTarget::Composer) => {
                    w.focus(&self.composer.state.focus_handle(cx), cx)
                }
                None if w.focused(cx).is_none() => w.focus(&self.focus, cx),
                None => (),
            }
        }
        let mut main = col()
            .flex_1()
            .h_full()
            .relative()
            .overflow_hidden()
            .child(self.toolbar(compact, sidebar, cx))
            .child(self.board(cx))
            .child(self.composer_view(compact, cx));
        if self.menu != Menu::None && self.menu_target().is_none() {
            main = main.child(self.popup(cx));
        }
        let mut body = row().relative().w_full().flex_1().min_h_0();
        if sidebar && !overlay {
            body = body.child(self.sidebar(cx));
        }
        body = body.child(main);
        if followup {
            body = body.child(self.followup_panel(cx));
        }
        if overlay {
            body = body
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .bg(black().opacity(0.2))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.sidebar = Some(false);
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    self.sidebar(cx)
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .occlude(),
                );
        }
        if self.editor.is_some() {
            body = body.child(self.edit_dialog(cx));
        }
        col()
            .id("logic-window")
            .debug_selector(|| "logic-window".into())
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::keys))
            .bg(paper())
            .text_color(super::paper::ink())
            .text_size(px(14.))
            .font_family(super::paper::HAND)
            .child(
                canvas(|_, _, _| (), |bounds, _, window, _| super::paper::grid(bounds, window))
                    .absolute()
                    .inset_0(),
            )
            .child(
                canvas(
                    move |bounds, _, _| origin.set(bounds.origin),
                    |_, _, _, _| (),
                )
                .absolute()
                .inset_0(),
            )
            .child(body)
            .when(self.menu_target().is_some(), |s| {
                s.child(self.document_overlay(w, cx))
            })
    }
}
