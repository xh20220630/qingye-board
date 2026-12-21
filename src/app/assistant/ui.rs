use super::*;
use composer::ICONS;
use gpui_component::dialog::Dialog;
use gpui_component::{Disableable, Sizable, spinner::Spinner};
use studio::mini;
pub(super) fn row() -> Div {
    div().flex().items_center().gap(px(6.)).min_w_0()
}
pub(super) fn col() -> Div {
    div().flex().flex_col().min_w_0().w_full()
}
pub(super) fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(fg_muted())
        .child(text.into())
}
pub(super) fn panel() -> Div {
    col()
        .gap(px(8.))
        .bg(surface_color())
        .border_1()
        .border_color(border())
        .rounded(px(12.))
        .p(px(12.))
}
pub(super) fn busy(reduce: bool) -> AnyElement {
    if reduce {
        kit_icon("clock", 14., fg_muted()).into_any_element()
    } else {
        Spinner::new().small().into_any_element()
    }
}
impl GxboardApp {
    pub(in crate::app) fn toggle_assistant(&mut self, cx: &mut Context<Self>) {
        self.features.home.panel = !self.features.home.panel;
        if self.features.home.panel {
            self.features.active_input = Some(InputId::ChatInput);
            self.features.home.scroll.scroll_to_bottom();
        } else {
            self.features.studio.refocus = true
        }
        cx.notify()
    }
    pub(super) fn assistant_menu(&mut self, key: &'static str, cx: &mut Context<Self>) {
        let a = &mut self.features.assistant;
        a.menu = if a.menu == key { "" } else { key };
        self.features.home.history = false;
        cx.notify()
    }
    fn auto_overlay(&self, w: &Window) -> bool {
        self.state.assistant.layout == Layout::Dock
            && w.viewport_size().width.as_f32() - self.rail_width(w) < 1000.
    }
    fn chat_size(&self, w: &Window) -> (f32, f32) {
        let side = if self.state.settings.layout == "side" {
            self.rail_width(w)
        } else {
            0.
        };
        let width = (w.viewport_size().width.as_f32() - side).max(340.);
        let height = (w.viewport_size().height.as_f32() - 95.).max(360.);
        let p = &self.state.assistant;
        match p.layout {
            Layout::Full => (width, height),
            Layout::Dock if self.auto_overlay(w) => {
                (p.width.clamp(356., (width - 24.).max(356.)), height)
            }
            Layout::Dock => (p.width.clamp(356., (width - 622.).max(356.)), height),
            Layout::Float => (
                p.width.clamp(356., (width - 32.).max(356.)),
                p.height.clamp(412., height.max(412.)),
            ),
        }
    }
    pub(in crate::app) fn dock_width(&self, w: &Window) -> f32 {
        if self.features.home.panel
            && self.state.assistant.layout == Layout::Dock
            && !self.auto_overlay(w)
        {
            self.chat_size(w).0
        } else {
            0.
        }
    }
    fn set_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        if layout == Layout::Full {
            self.features.assistant.previous = Some(self.state.assistant.layout)
        }
        self.state.assistant.layout = layout;
        self.features.assistant.menu = "";
        self.persist();
        cx.notify()
    }
    fn grab(&self, w: &Window, corner: bool, cx: &mut Context<Self>) -> AnyElement {
        let (width, height) = self.chat_size(w);
        div()
            .id(if corner { "chat-corner" } else { "chat-edge" })
            .absolute()
            .left_0()
            .top_0()
            .flex()
            .items_center()
            .justify_center()
            .when(corner, |s| {
                s.size(px(13.)).cursor(CursorStyle::ResizeUpDown)
            })
            .when(!corner, |s| {
                s.bottom_0().w(px(10.)).cursor(CursorStyle::ResizeLeftRight)
            })
            .hover(|s| s.bg(primary_soft()))
            .when(!corner, |s| {
                s.child(div().w(px(2.)).h(px(32.)).rounded_full().bg(border()))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    if e.click_count > 1 {
                        app.state.assistant.width = 502.;
                        app.state.assistant.height = 680.;
                        app.persist()
                    } else {
                        app.features.assistant.drag = Some((
                            e.position.x.as_f32(),
                            e.position.y.as_f32(),
                            width,
                            height,
                            corner,
                        ))
                    }
                    cx.stop_propagation();
                    cx.notify()
                }),
            )
            .into_any_element()
    }
    pub(in crate::app) fn assistant_drag(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (x, y, width, height, corner) = self.features.assistant.drag?;
        Some(
            div()
                .id("chat-drag")
                .absolute()
                .inset_0()
                .occlude()
                .cursor(if corner {
                    CursorStyle::ResizeUpDown
                } else {
                    CursorStyle::ResizeLeftRight
                })
                .on_mouse_move(cx.listener(move |a, e: &MouseMoveEvent, w, cx| {
                    if e.pressed_button != Some(MouseButton::Left) {
                        a.end_drag(cx);
                        return;
                    }
                    a.state.assistant.width = width + x - e.position.x.as_f32();
                    if corner {
                        a.state.assistant.height = height + y - e.position.y.as_f32()
                    }
                    let (v, h) = a.chat_size(w);
                    a.state.assistant.width = v;
                    if corner {
                        a.state.assistant.height = h
                    }
                    cx.notify()
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|a, _, _, cx| a.end_drag(cx)))
                .on_mouse_up_out(MouseButton::Left, cx.listener(|a, _, _, cx| a.end_drag(cx)))
                .into_any_element(),
        )
    }
    fn end_drag(&mut self, cx: &mut Context<Self>) {
        self.features.assistant.drag = None;
        self.persist();
        cx.notify()
    }
    fn change_chat(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        if self.features.assistant.task.is_some() {
            self.set_toast("请先完成或停止当前任务", cx);
            return;
        }
        let chosen = index
            .map(|i| self.state.conversations.remove(i))
            .unwrap_or_default();
        let old = std::mem::replace(&mut self.state.messages, chosen);
        if !old.is_empty() {
            self.state.conversations.insert(0, old);
            self.state.conversations.truncate(40)
        }
        let a = &mut self.features.assistant;
        a.refs.clear();
        a.detail.clear();
        a.expanded.clear();
        a.menu = "";
        a.error.clear();
        a.follow = false;
        self.features.home.history = false;
        self.features.home.scroll.scroll_to_bottom();
        self.features.forms.chat_input.clear();
        self.features.active_input = Some(InputId::ChatInput);
        self.persist();
        cx.notify()
    }
    fn chat_history(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut history =
            col()
                .id("chat-history")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(16.))
                .gap(px(6.))
                .child(
                    row()
                        .mb(px(6.))
                        .child(mini("back-to-chat", "arrow-left", "返回对话").on_click(
                            cx.listener(|a, _, _, cx| {
                                a.features.home.history = false;
                                cx.notify()
                            }),
                        ))
                        .child("历史对话"),
                );
        if self.state.conversations.is_empty() {
            history = history.child(muted("新建对话后，之前的记录会保存在这里。"))
        }
        for (i, chat) in self.state.conversations.iter().enumerate() {
            let title = chat
                .first()
                .map(|m| m.content.lines().next().unwrap_or_default())
                .unwrap_or_default();
            history = history.child(
                row()
                    .id(format!("load-thread-{i}"))
                    .flex_none()
                    .cursor_pointer()
                    .rounded(px(8.))
                    .p(px(10.))
                    .hover(|s| s.bg(inset_color()))
                    .child(kit_icon("message-square", 15., fg_muted()))
                    .child(div().flex_1().truncate().child(title.to_owned()))
                    .child(muted(format!("{} 条", chat.len())))
                    .on_click(cx.listener(move |a, _, _, cx| a.change_chat(Some(i), cx))),
            )
        }
        history.into_any_element()
    }
    fn header(&self, cx: &mut Context<Self>) -> Div {
        let layout = self.state.assistant.layout;
        let active = self.features.assistant.task.is_some();
        let full = layout == Layout::Full;
        let float = layout == Layout::Float;
        row()
            .w_full()
            .px(px(12.))
            .h(px(50.))
            .flex_none()
            .gap(px(1.))
            .border_b_1()
            .border_color(border_soft())
            .child(
                div()
                    .ml(px(5.))
                    .mr(px(7.))
                    .child(kit_icon("sparkles", 17., accent_color())),
            )
            .child(
                div()
                    .flex_1()
                    .font_weight(WEIGHT_SEMIBOLD)
                    .text_size(px(14.))
                    .truncate()
                    .child("AI 助手"),
            )
            .child(
                mini("ai-create", "square-pen", "新建对话")
                    .w(px(58.))
                    .gap_1()
                    .child("新建")
                    .disabled(active)
                    .on_click(cx.listener(|a, _, _, cx| a.change_chat(None, cx))),
            )
            .child(
                mini("ai-archive", "rotate-ccw-clock", "历史对话")
                    .w(px(58.))
                    .gap_1()
                    .child("历史")
                    .disabled(active)
                    .on_click(cx.listener(|a, _, _, cx| {
                        a.features.home.history = !a.features.home.history;
                        a.features.assistant.menu = "";
                        cx.notify()
                    })),
            )
            .child(
                mini("ai-preferences", "settings-2", "模型、指令与授权")
                    .on_click(cx.listener(|a, _, _, cx| a.assistant_menu("settings", cx))),
            )
            .child(div().h(px(14.)).w(px(1.)).bg(border()).mx(px(6.)))
            .child(
                mini(
                    "ai-dock",
                    if float || full {
                        "panel-right"
                    } else {
                        "picture-in-picture-2"
                    },
                    if float || full {
                        "并排显示"
                    } else {
                        "切换为悬浮"
                    },
                )
                .on_click(cx.listener(move |a, _, _, cx| {
                    a.set_layout(
                        if float || full {
                            Layout::Dock
                        } else {
                            Layout::Float
                        },
                        cx,
                    )
                })),
            )
            .child(
                mini(
                    "ai-full",
                    if full { "minimize-2" } else { "maximize-2" },
                    if full { "退出全屏" } else { "全屏显示" },
                )
                .on_click(cx.listener(move |a, _, _, cx| {
                    let next = if full {
                        a.features.assistant.previous.take().unwrap_or(Layout::Dock)
                    } else {
                        Layout::Full
                    };
                    a.set_layout(next, cx)
                })),
            )
            .child(
                mini("ai-close", "x", "收起助手 · 任务继续运行")
                    .on_click(cx.listener(|a, _, _, cx| a.toggle_assistant(cx))),
            )
    }
    pub(in crate::app) fn assistant_options(
        &self,
        dialog: Dialog,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let p = self.page_index();
        let r = self.current_resource();
        let ai = &self.features.assistant;
        let status = if ai.checking {
            "正在检测工具调用…"
        } else if !self.state.settings.ai_acp.is_empty() {
            "ACP · 由本地 CLI 处理对话"
        } else if self.granted() {
            "工具调用已验证"
        } else {
            "仅对话 · 验证 Function Calling 后可自动操作"
        };
        let mut options = col()
            .gap_2()
            .child(
                row()
                    .flex_wrap()
                    .child(self.dialog_action(
                        "model-settings",
                        "模型设置",
                        false,
                        cx,
                        |a, cx| a.open_ai_settings(cx),
                    ))
                    .child(
                        self.dialog_action("model-test", "检测能力", false, cx, |a, cx| {
                            a.probe_model(cx)
                        })
                        .disabled(
                            ai.checking
                                || ai.task.is_some()
                                || !self.state.settings.ai_configured
                                || !self.state.settings.ai_acp.is_empty(),
                        ),
                    ),
            )
            .child(div().h(px(1.)).bg(border_soft()).my(px(4.)))
            .child(muted("工作指令 · AGENTS.md"));
        let mut choices = vec![
            ("全局".to_string(), settings::global()),
            (
                format!("模块 · {}", PAGES[p]),
                Resource::new(p, "page", "", PAGES[p]),
            ),
        ];
        if !r.id.is_empty() {
            choices.push((format!("资源 · {}", clip(&r.label, 23)), r))
        }
        for (i, (label, scope)) in choices.into_iter().enumerate() {
            options = options.child(
                row()
                    .id(format!("rule-scope-{i}"))
                    .px(px(8.))
                    .h(px(30.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .hover(|s| s.bg(inset_color()))
                    .child(kit_icon("file-text", 14., fg_muted()))
                    .child(div().flex_1().truncate().child(label))
                    .child(kit_icon("chevron-right", 13., fg_muted()))
                    .on_click(cx.listener(move |app, _, _, cx| app.edit_rules(scope.clone(), cx))),
            )
        }
        dialog
            .title("模型与授权")
            .description(status)
            .child(options)
    }
    fn welcome(&self, short: bool, cx: &mut Context<Self>) -> Div {
        let p = self.page_index();
        let context = [
            ("查看连接状态", "/connections "),
            ("列出数据库中的表", "/tables "),
            ("检查主机运行状态", "/status "),
            (
                "查看本机运行时间",
                "/shell (Get-CimInstance Win32_OperatingSystem).LastBootUpTime",
            ),
            ("查看测试套件", "/resources api "),
            ("检查本机服务状态", "/services "),
            ("查找设计工具", "/tools 设计"),
            ("读取当前笔记", "/note "),
            ("查看当前外观配置", "/preferences "),
        ][p];
        let mut v = col()
            .gap(px(5.))
            .max_w(px(470.))
            .px(px(18.))
            .py(px(if short { 12. } else { 24. }))
            .when(!short, |s| {
                s.child(
                    div()
                        .mb(px(9.))
                        .size(px(42.))
                        .rounded(px(13.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(primary_soft())
                        .child(kit_icon("sparkles", 22., accent_color())),
                )
            })
            .child(
                div()
                    .font_weight(WEIGHT_SEMIBOLD)
                    .text_size(px(21.))
                    .child("想处理什么任务？"),
            )
            .child(
                muted(format!(
                    "当前在{}，也可以直接交代其他页面的任务。",
                    PAGES[p]
                ))
                .mb(px(14.)),
            );
        for (i, (icon, (label, prompt))) in [
            (ICONS[p], context),
            (
                "layers",
                (
                    "整理最近的工作笔记",
                    "帮我查找最近的工作笔记，总结待办并标注来源。",
                ),
            ),
            (
                "activity",
                (
                    "排查接口响应慢的原因",
                    "检查接口响应、服务器负载和数据库状态，帮我定位响应变慢的原因。先做只读检查。",
                ),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            v = v.child(
                row()
                    .id(format!("starter-{i}"))
                    .h(px(if short { 35. } else { 41. }))
                    .gap(px(10.))
                    .px(px(11.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .bg(inset_color())
                    .hover(|s| s.bg(picked_color()))
                    .active(|s| s.bg(primary_soft()))
                    .child(kit_icon(icon, 15., fg_secondary()))
                    .child(div().flex_1().truncate().child(label))
                    .child(kit_icon("arrow-up-right", 14., fg_muted()))
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.features.forms.chat_input = prompt.into();
                        a.composer_changed();
                        a.features.active_input = Some(InputId::ChatInput);
                        cx.notify()
                    })),
            )
        }
        if !self.state.settings.ai_acp.is_empty() {
            v = v.child(muted("ACP · 使用本地 CLI 的登录和默认模型"))
        } else if !self.state.settings.ai_configured {
            v = v.child(
                row().mt(px(8.)).child(muted("本地命令可直接使用")).child(
                    self.action("init-model", "连接模型", false, cx, |app, cx| {
                        app.open_ai_settings(cx)
                    })
                    .ghost()
                    .text_color(accent_color()),
                ),
            )
        } else if !self.granted() {
            v = v
                .child(
                    row()
                        .mt(px(8.))
                        .child(muted(if self.features.assistant.checking {
                            "验证中…"
                        } else {
                            "仅对话"
                        }))
                        .child(
                            self.action("init-probe", "检测工具调用", false, cx, |a, cx| {
                                a.probe_model(cx)
                            })
                            .ghost()
                            .text_color(accent_color()),
                        ),
                )
                .when(
                    self.features.assistant.probe.starts_with("验证未通过"),
                    |s| {
                        s.child(
                            div()
                                .mt_2()
                                .text_size(px(13.))
                                .text_color(danger_text())
                                .child(self.features.assistant.probe.clone()),
                        )
                    },
                )
        }
        v
    }
    pub(in crate::app) fn render_assistant(
        &self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let layout = self.state.assistant.layout;
        let full = layout == Layout::Full;
        let float = layout == Layout::Float;
        let (width, height) = self.chat_size(w);
        let motion = !self.state.settings.reduced_motion && !cx.reduce_motion();
        let mut pane = div()
            .id("assistant-side")
            .absolute()
            .bottom_0()
            .right_0()
            .flex()
            .flex_col()
            .occlude()
            .overflow_hidden()
            .when(!float, |s| s.top_0())
            .when(float, |s| {
                s.bottom(px(14.))
                    .h(px(height))
                    .rounded(px(16.))
                    .shadow_lg()
                    .border_1()
            })
            .when(full, |s| s.w_full())
            .when(!full, |s| s.w(px(width)).border_l_1())
            .bg(surface_color())
            .border_color(border())
            .text_color(fg_color())
            .text_size(px(13.))
            .child(self.header(cx))
            .when(self.auto_overlay(w), |s| {
                s.shadow_lg().child(
                    div()
                        .flex_none()
                        .bg(inset_color())
                        .text_size(px(12.))
                        .px_3()
                        .py_1()
                        .text_color(fg_secondary())
                        .child("窄窗已自动覆盖 · 拖动左边缘调宽，放大窗口恢复并排"),
                )
            });
        if self.features.home.history {
            pane = pane.child(self.chat_history(cx))
        } else {
            let empty = self.state.messages.is_empty();
            let mut scroller = col()
                .id("ai-messages")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.features.home.scroll)
                .items_center();
            if empty {
                scroller = scroller
                    .child(div().flex_1())
                    .child(self.welcome(height < 570., cx))
                    .child(div().flex_1())
            } else {
                scroller = scroller.child(self.transcript(cx))
            }
            pane = pane.child(scroller).child(
                col()
                    .flex_none()
                    .items_center()
                    .child(self.assistant_composer(w, cx)),
            )
        }
        if !full {
            pane = pane.child(self.grab(w, false, cx));
            if float {
                pane = pane.child(self.grab(w, true, cx))
            }
        }

        pane.with_animation("assistant-in", studio::ease(210, motion), move |s, v| {
            s.right(px(if float { 14. } else { 0. } + (v - 1.) * 18.))
                .opacity(0.68 + v * 0.32)
        })
        .into_any_element()
    }
}
