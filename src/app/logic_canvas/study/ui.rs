use super::super::{
    FocusTarget, LogicWindow, Menu,
    graph::Node,
    layout::Scene,
    ui::{action, blue, col, row},
};
use super::{
    script::Script,
    visuals::LessonUi,
};
use super::super::paper::ink_mini;
use crate::theme::*;
use gpui::{prelude::*, *};
use gpui_component::tooltip::Tooltip;

fn note(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .text_size(px(12.))
        .text_color(fg_secondary())
        .line_height(px(20.))
        .child(text.into())
}

impl LogicWindow {
    // 本机图例。测试里可以换成旧版图解，用来验证旧笔记的阅读和分步动画。
    fn legend(&self) -> &'static LessonUi {
        #[cfg(all(test, feature = "workspace-tests", debug_assertions))]
        if self.legacy_example {
            return LessonUi::legacy();
        }
        LessonUi::example()
    }

    pub(in crate::app::logic_canvas) fn study_search_info(&self) -> impl IntoElement {
        div()
            .id("study-source-info")
            .child("直接开讲 · 边讲边画")
            .tooltip(|w, cx| {
                Tooltip::new("发送后立即开始讲解，不先检索。请勿输入私人信息").build(w, cx)
            })
    }

    pub(in crate::app::logic_canvas) fn set_study(
        &mut self,
        enabled: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = Menu::None;
        let current = self.current();
        let switching = current.doc.study.enabled != enabled;
        if switching && self.running.contains_key(&current.doc.id) {
            self.current_mut().error = "请先停止当前任务，再切换学习模式".into();
            cx.notify();
            return;
        }
        self.drawing = None;
        self.study_example = false;
        self.playback = None;
        self.study_json = None;
        self.link_from = None;
        let s = self.current_mut();
        s.study_review = None;
        s.doc.study.enabled = enabled;
        s.feedback.clear();
        s.error.clear();
        if switching {
            self.composer = Self::composer(&self.current().doc, w, cx);
        }
        self.next_focus = Some(if enabled && self.current().doc.graph.nodes.is_empty() {
            FocusTarget::Composer
        } else {
            FocusTarget::Board
        });
        self.changed(cx);
    }

    pub(in crate::app::logic_canvas) fn study_tools(
        &self,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let doc = &self.current().doc;
        let busy = self.running.contains_key(&doc.id);
        let mut bar = row().gap(px(5.)).mr(px(6.));
        if let Some(node) = doc.topic() {
            let scene = Scene::build(&doc.graph, &doc.view);
            if scene.order.len() > 1 {
                bar = bar
                    .child(
                        ink_mini("study-prev-node", "chevron-left", "上一个节点 · Shift+Tab")
                            .on_click(cx.listener(|this, _, _, cx| this.cycle_node(true, cx))),
                    )
                    .child(
                        div()
                            .max_w(px(if compact { 90. } else { 160. }))
                            .truncate()
                            .text_color(fg_secondary())
                            .child(node.title.clone()),
                    )
                    .child(
                        ink_mini("study-next-node", "chevron-right", "下一个节点 · Tab")
                            .on_click(cx.listener(|this, _, _, cx| this.cycle_node(false, cx))),
                    );
            }
            if !busy
                && self
                    .current()
                    .reading(node)
                    .is_some_and(|(_, l)| l.ui.is_some() || l.script.is_some())
            {
                bar = bar.child(self.study_teach("重新讲解", cx));
            }
        }
        bar.child(
            ink_mini("logic-study-export", "file-down", "导出笔记为 Markdown")
                .disabled(doc.graph.nodes.is_empty() || busy)
                .on_click(cx.listener(|this, _, _, cx| this.export_study(cx))),
        )
    }

    pub(in crate::app::logic_canvas) fn study_canvas(
        &self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let doc = &self.current().doc;
        let topic = doc.topic();
        let live = self
            .live_request(cx)
            .and_then(|task| task.lesson_preview(self.current(), topic.map_or("", |n| &n.id)));
        let reading = topic.and_then(|n| self.current().reading(n));
        let script = live
            .clone()
            .map(|lines| Script { lines })
            .or_else(|| reading.and_then(|(_, lesson)| lesson.script()));
        let empty = topic.is_none() && script.is_none();
        let status = self.board_status(empty, cx);
        self.annotate.anchors.borrow_mut().clear();
        let mut stage = col()
            .id("logic-study-canvas")
            .debug_selector(|| "logic-study-canvas".into())
            .relative()
            .size_full()
            .child(
                canvas(|_, _, _| (), |bounds, _, w, _| super::super::paper::grid(bounds, w))
                    .absolute()
                    .inset_0(),
            );
        let busy = self.running.contains_key(&doc.id);
        if empty && (busy || !self.study_example) {
            if !busy {
                stage = stage.child(self.empty_board(cx));
            }
            return stage
                .children(status)
                .children(self.annotate.tool.map(|_| self.annotate_bar(cx)));
        }

        let record = topic.and_then(|n| doc.study.record(n));
        let count = record.map_or(0, |r| r.lessons.len());
        let reading = topic.and_then(|n| self.current().reading(n));
        let page = if live.is_some() {
            count
        } else {
            reading.map_or(0, |(i, _)| i)
        };
        // 空画布首轮生成后会新建主题节点，沿用预览的滚动位置。
        let key = topic
            .filter(|n| doc.graph.nodes.first() != Some(*n))
            .map_or("", |n| &n.id);
        let top = ((self.size().y - 360.) * 0.4).clamp(12., 148.);
        let reader = col()
            .id(format!("study-reader-{}-{key}-{page}", doc.id))
            .debug_selector(|| "study-reader".into())
            .flex_1()
            .w_full()
            .items_center()
            .overflow_y_scroll()
            .track_scroll(&self.study_scroll)
            .px(px(24.))
            .pt(px(if status.is_some() { top.max(56.) } else { top }))
            .pb(px(24.));
        let origin = self.annotate.origin.clone();
        let mut sheet = col()
            .id("study-sheet")
            .debug_selector(|| "study-sheet".into())
            .relative()
            .w_full()
            .max_w(px(904.))
            .flex_none()
            .gap(px(12.))
            .child(
                canvas(
                    move |bounds, _, _| origin.set(bounds.origin),
                    |_, _, _, _| (),
                )
                .absolute()
                .inset_0(),
            );
        if let Some(script) = script {
            // 新式讲解：板书按行出现，写完后可以整份重播。
            let streaming = live.is_some();
            sheet = sheet.child(super::board::render(
                &script.lines,
                self.study_replay,
                streaming,
                Some(&self.annotate.anchors),
                cx,
            ));
            if streaming {
                self.study_scroll.scroll_to_bottom();
            } else {
                sheet = sheet.child(
                    row()
                        .justify_center()
                        .mt(px(6.))
                        .child(
                            action("study-replay", "rotate-ccw", "重播板书")
                                .debug_selector(|| "study-replay".into())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.study_replay += 1;
                                    cx.notify();
                                })),
                        ),
                );
            }
        } else if let Some(node) = topic {
            sheet = sheet.child(self.study_reader(node, page, count, cx));
        } else {
            sheet = sheet
                .child(
                    row()
                        .gap(px(5.))
                        .child(note("本机图例 · 分辨猫和狗"))
                        .child(
                            ink_mini("study-hide-example", "x", "收起图例")
                                .on_click(cx.listener(|this, _, _, cx| this.close_example(cx))),
                        ),
                )
                .child(self.legend().render(LessonUi::example_sources(), self, cx));
        }
        stage
            .child(reader.child(sheet))
            .children(self.study_overlay(cx))
            .children(status)
            .children(self.annotate.tool.map(|_| self.annotate_bar(cx)))
    }

    pub(in crate::app::logic_canvas) fn close_example(&mut self, cx: &mut Context<Self>) {
        self.study_example = false;
        self.playback = None;
        self.study_json = None;
        cx.notify();
    }

    fn study_reader(&self, node: &Node, page: usize, count: usize, cx: &mut Context<Self>) -> Div {
        let reading = self.current().reading(node);
        let illustrated = reading.and_then(|(_, l)| l.ui.as_ref().map(|ui| (ui, &l.sources)));
        let mut reader = col().w_full().flex_none().gap(px(12.));
        if count > 1 {
            let mut pages = row()
                .flex_none()
                .gap(px(5.))
                .child(note(format!("第 {} / {count} 次讲解", page + 1)))
                .child(div().flex_1());
            for (key, icon, text, to) in [
                (
                    "study-previous",
                    "chevron-left",
                    "上一次讲解",
                    page.checked_sub(1),
                ),
                (
                    "study-later",
                    "chevron-right",
                    "下一次讲解",
                    (page + 1 < count).then_some(page + 1),
                ),
            ] {
                let id = node.id.clone();
                pages = pages.child(ink_mini(key, icon, text).disabled(to.is_none()).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.playback = None;
                        this.study_json = None;
                        let s = this.current_mut();
                        s.study_review = to.map(|i| (id.clone(), i));
                        cx.notify();
                    }),
                ));
            }
            reader = reader.child(pages);
        }

        if let Some((ui, sources)) = illustrated {
            return reader.child(ui.render(sources, self, cx));
        }
        let topic = format!(
            "{} {} {} {}",
            node.title, node.detail, node.input, node.output
        );
        let legend = self.legend();
        let example = LessonUi::local_from(legend, &topic)
            .or_else(|| reading.and_then(|(_, l)| LessonUi::local_from(legend, &l.explanation)));
        if let Some(ui) = example {
            reader = reader.child(note("本机图例")).child(ui.render(
                LessonUi::example_sources(),
                self,
                cx,
            ));
        } else {
            reader = reader
                .items_center()
                .pt(px(36.))
                .child(
                    div()
                        .text_size(px(24.))
                        .font_weight(WEIGHT_SEMIBOLD)
                        .child(node.title.clone()),
                )
                .when(!node.detail.is_empty(), |s| {
                    s.child(
                        div()
                            .text_size(px(15.))
                            .line_height(px(24.))
                            .line_clamp(2)
                            .text_center()
                            .text_color(fg_secondary())
                            .child(node.detail.clone()),
                    )
                });
        }
        if self.running.contains_key(&self.current().doc.id) {
            return reader;
        }
        let label = if reading.is_some() {
            "生成图解"
        } else {
            "联网讲解"
        };
        reader.child(
            row()
                .justify_center()
                .child(self.study_teach(label, cx).bg(blue().opacity(0.12))),
        )
    }

    fn study_teach(&self, label: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        action("study-teach", "sparkles", label)
            .debug_selector(|| "study-teach".into())
            .tooltip(|w, cx| Tooltip::new("联网查资料，为当前节点画图讲解").build(w, cx))
            .on_click(cx.listener(|this, _, _, cx| this.teach(cx)))
    }
}
