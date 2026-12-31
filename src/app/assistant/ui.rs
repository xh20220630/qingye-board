use super::*;
use gpui_component::Disableable;
use gpui_component::dialog::Dialog;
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
    // 授权、历史操作和输入建议沿用面板的中性灰阶，只在警告内容上使用状态色。
    ws::panel().w_full().gap(px(9.)).p(px(13.))
}
pub(in crate::app) fn orb(size: f32) -> Img {
    static MARK: std::sync::OnceLock<Arc<Image>> = std::sync::OnceLock::new();
    let icon = MARK.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            include_bytes!("../../../assets/studio/agent.svg").to_vec(),
        ))
    });
    img(icon.clone()).size(px(size)).flex_none()
}

pub(super) fn floating_surface() -> Div {
    col()
        .bg(surface_color().opacity(0.98))
        .border_1()
        .border_color(if is_dark() {
            rgba(0xffffff32)
        } else {
            rgba(0xffffffde)
        })
        .rounded(px(20.))
        .shadow(vec![
            BoxShadow::new(px(0.), px(2.), black().opacity(0.1)).blur_radius(px(6.)),
            BoxShadow::new(
                px(0.),
                px(12.),
                black().opacity(if is_dark() { 0.30 } else { 0.15 }),
            )
            .blur_radius(px(32.)),
        ])
}

impl GxboardApp {
    pub(in crate::app) fn show_assistant(&mut self, cx: &mut Context<Self>) {
        let a = &mut self.features.assistant;
        if !a.visible {
            a.conversation_visible = a.task.is_some() || a.unread;
            a.unread = false;
            a.history = false;
            a.visible = true;
        }
        self.features.active_input = Some(InputId::ChatInput);
        a.scroll.scroll_to_bottom();
        cx.notify()
    }

    pub(in crate::app) fn dismiss_assistant(&mut self) {
        if !self.features.assistant.visible {
            return;
        }
        self.release_voice(true);
        self.features.assistant.pending_reading = None;
        self.features.assistant.visible = false;
        self.features.assistant.history = false;
        self.features.assistant.menu = "";
        if self.features.active_input == Some(InputId::ChatInput) {
            self.features.active_input = None;
        }
    }

    pub(in crate::app) fn toggle_assistant(&mut self, cx: &mut Context<Self>) {
        if self.features.assistant.visible {
            self.dismiss_assistant();
            cx.notify();
        } else {
            self.show_assistant(cx);
        }
    }

    pub(in crate::app) fn sync_assistant_focus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.play_pending_reply(w, cx);
        let page = self.desktop.page();
        let a = &mut self.features.assistant;
        if a.visible {
            a.return_focus.get_or_insert_with(|| {
                (
                    page,
                    w.focused(cx)
                        .unwrap_or_else(|| self.focus_handle.clone())
                        .downgrade(),
                )
            });
            if self.dialog.is_none() && self.features.studio.refocus && a.voice.is_none() {
                self.features.active_input = Some(InputId::ChatInput);
            }
        } else if let Some((origin, handle)) = a.return_focus.take()
            && self.dialog.is_none()
            && self.features.active_input.is_none()
            && !self.features.studio.refocus
        {
            // 执行任务可能已经换页，不能把输入发回后台的编辑器。
            if origin == page
                && let Some(focus) = handle.upgrade()
            {
                w.focus(&focus, cx);
            } else {
                w.focus(&self.focus_handle, cx);
            }
        }
    }

    pub(super) fn assistant_menu(&mut self, key: &'static str, cx: &mut Context<Self>) {
        if key == "voice" {
            self.features.assistant.sounds.refresh();
        }
        let a = &mut self.features.assistant;
        a.menu = if a.menu == key { "" } else { key };
        self.features.assistant.history = false;
        cx.notify()
    }

    pub(super) fn reveal_conversation(&mut self, cx: &mut Context<Self>) {
        self.features.assistant.history = false;
        self.features.assistant.conversation_visible = !self.state.messages.is_empty();
        self.features.assistant.menu = "";
        self.features.active_input = Some(InputId::ChatInput);
        self.features.assistant.scroll.scroll_to_bottom();
        cx.notify()
    }

    pub(super) fn change_chat(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        if self.features.assistant.task.is_some() {
            self.set_toast("请先完成或停止当前任务", cx);
            return;
        }
        let chosen = match index {
            Some(i) if i < self.state.conversations.len() => self.state.conversations.remove(i),
            Some(_) => return,
            None => Vec::new(),
        };
        let old = std::mem::replace(&mut self.state.messages, chosen);
        if !old.is_empty() {
            self.state.conversations.insert(0, old);
            self.state.conversations.truncate(40)
        }
        let a = &mut self.features.assistant;
        a.detail.clear();
        a.expanded.clear();
        a.error.clear();
        a.follow = false;
        self.reveal_conversation(cx);
        self.persist();
    }

    fn assistant_header(&self, cx: &mut Context<Self>) -> Div {
        let history = self.features.assistant.history;
        let voice = self.features.assistant.voice.is_some();
        let active = self.features.assistant.task.is_some() || voice;
        let title = if history { "历史对话" } else { "青野 AI" };
        row()
            .flex_none()
            .w_full()
            .px(px(13.))
            .py(px(7.))
            .gap(px(2.))
            .child(
                div()
                    .pl(px(6.))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(
                        div()
                            .font_weight(WEIGHT_SEMIBOLD)
                            .text_size(px(14.))
                            .child(title),
                    )
                    .when(!history, |s| s.child(muted(self.desktop.page().name()))),
            )
            .when(!history && !voice, |s| s.child(self.auto_read_switch(cx)))
            .child(
                mini("ai-create", "square-pen", "新建对话，保留待发送内容")
                    .disabled(active)
                    .on_click(cx.listener(|a, _, _, cx| a.change_chat(None, cx))),
            )
            .child(
                mini(
                    "ai-archive",
                    if history {
                        "arrow-left"
                    } else {
                        "rotate-ccw-clock"
                    },
                    if history {
                        "返回对话"
                    } else {
                        "历史对话"
                    },
                )
                .disabled(active)
                .on_click(cx.listener(|a, _, _, cx| {
                    a.features.assistant.history = !a.features.assistant.history;
                    a.features.assistant.menu = "";
                    a.features.active_input = Some(InputId::ChatInput);
                    cx.notify()
                })),
            )
            .child(
                mini("ai-preferences", "settings-2", "模型、指令与授权")
                    .disabled(voice)
                    .on_click(cx.listener(|a, _, _, cx| a.assistant_menu("settings", cx))),
            )
            .child(
                mini("ai-close", "x", "收起助手 · 任务继续运行")
                    .on_click(cx.listener(|a, _, _, cx| a.toggle_assistant(cx))),
            )
    }

    fn chat_history(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut history = col()
            .id("chat-history")
            .debug_selector(|| "chat-history".into())
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.))
            .pb(px(10.))
            .gap(px(3.));
        if self.state.conversations.is_empty() && self.state.messages.is_empty() {
            history = history.child(muted("还没有对话记录").p(px(12.)))
        }
        for (i, chat) in std::iter::once(&self.state.messages)
            .chain(&self.state.conversations)
            .enumerate()
        {
            let Some(first) = chat.first() else {
                continue;
            };
            let title = first
                .content
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(96)
                .collect::<String>();
            history = history.child(
                ws::item(format!("load-thread-{i}"), i == 0)
                    .h(px(40.))
                    .flex_none()
                    .child(kit_icon("message-square", 15., fg_muted()))
                    .child(div().flex_1().truncate().child(title))
                    .child(muted(if i == 0 {
                        "当前对话".into()
                    } else {
                        format!("{} 条", chat.len())
                    }))
                    .on_click(cx.listener(move |a, _, _, cx| {
                        if i == 0 {
                            a.reveal_conversation(cx)
                        } else {
                            a.change_chat(Some(i - 1), cx)
                        }
                    })),
            )
        }
        history.into_any_element()
    }

    pub(in crate::app) fn assistant_options(
        &self,
        dialog: Dialog,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let p = self.desktop.page() as usize;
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
                format!("模块 · {}", page_name(p)),
                Resource::new(p, "page", "", page_name(p)),
            ),
        ];
        if !r.id.is_empty() {
            choices.push((format!("资源 · {}", clip(&r.label, 23)), r))
        }
        for (i, (label, scope)) in choices.into_iter().enumerate() {
            options = options.child(
                ws::item(format!("rule-scope-{i}"), false)
                    .h(px(34.))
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
    pub(in crate::app) fn render_assistant(
        &self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let motion = crate::ui::motion::enabled(w, cx);
        let stage = self.frame(w);
        let ai = &self.features.assistant;
        let history = self.features.assistant.history;
        let conversation = ai.conversation_visible && !self.state.messages.is_empty();
        let gap = if stage.stage_height < 575. { 12. } else { 24. };
        let mut stack = col()
            .id("agent-stack")
            .debug_selector(|| "agent-stack".into())
            .absolute()
            .bottom(px(gap))
            .w(px((stage.stage_width - 42.).min(680.)))
            .max_h(px(stage.stage_height - 2. * gap))
            .gap(px(10.))
            .text_size(px(13.))
            .text_color(fg_color())
            .occlude();
        if let Some(sheet) = self.composer_sheet(cx) {
            stack = stack.child(sheet)
        } else if history || conversation || ai.task.is_some() {
            let messages = if history {
                self.chat_history(cx)
            } else {
                // 贴底阅读时跟随流式回答和窗口变化，用户向上翻阅后保留阅读位置。
                let scroll = &ai.scroll;
                if scroll.max_offset().y + scroll.offset().y <= px(1.) {
                    scroll.scroll_to_bottom();
                }
                col()
                    .id("ai-messages")
                    .debug_selector(|| "ai-messages".into())
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .child(self.transcript(cx))
                    .into_any_element()
            };
            let pane = floating_surface()
                .id("agent-reply")
                .debug_selector(|| "agent-reply".into())
                .min_h_0()
                .max_h(px(460.))
                .pb(px(6.))
                .overflow_hidden()
                .child(self.assistant_header(cx))
                .child(div().flex_none().h(px(1.)).mx(px(16.)).bg(border_soft()))
                .child(messages);
            stack = stack.child(pane.with_animation(
                "agent-reply-in",
                studio::ease(crate::ui::motion::FEEDBACK, motion),
                |s, v| s.opacity(0.65 + 0.35 * v),
            ));
        }
        let shade = div()
            .absolute()
            .inset_0()
            .occlude()
            .id("agent-dismiss")
            .debug_selector(|| "agent-dismiss".into())
            .bg(linear_gradient(
                180.,
                linear_color_stop(rgba(0x0815250b), 0.),
                linear_color_stop(rgba(if is_dark() { 0x060e1e80 } else { 0x122e4642 }), 1.),
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    app.dismiss_assistant();
                    cx.notify();
                }),
            );
        let stack = stack.child(self.assistant_composer(w, cx));
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .child(shade)
            .child(stack.with_animation(
                "agent-in",
                studio::ease(crate::ui::motion::REVEAL, motion),
                move |s, v| s.bottom(px(gap - (1. - v) * 10.)).opacity(0.72 + 0.28 * v),
            ))
            .into_any_element()
    }
}
