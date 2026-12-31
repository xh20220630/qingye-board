use super::*;
use gpui_component::Disableable;
use gpui_component::dialog::DialogFooter;
use gpui_component::text::TextView;
use gpui_component::{
    bubble::{Bubble, BubbleContent},
    message::{Message, MessageAlignment, MessageContent},
};
use studio::mini;
use ui::{col, muted, panel, row};

fn message_text(text: &str) -> Div {
    div()
        .min_w_0()
        .text_size(px(14.))
        .line_height(px(23.))
        .text_color(fg_color())
        .child(text.to_owned())
}

fn question(index: usize, text: &str) -> Message {
    let bubble = Bubble::new()
        .alignment(MessageAlignment::End)
        .max_w(relative(0.84))
        .content(
            BubbleContent::new()
                .border_0()
                .rounded(px(17.))
                .rounded_br(px(6.))
                .px(px(14.))
                .py(px(7.))
                .bg(primary_soft())
                .child(
                    message_text(text)
                        .debug_selector(move || format!("assistant-question-{index}")),
                ),
        );
    Message::new()
        .id(format!("user-{index}"))
        .alignment(MessageAlignment::End)
        .content(MessageContent::new().bubble(bubble))
}

fn response(index: usize, content: Div) -> Div {
    row()
        .debug_selector(move || format!("assistant-answer-{index}"))
        .w_full()
        .flex_none()
        .items_start()
        .gap(px(10.))
        .child(
            div()
                .flex_none()
                .pt(px(3.))
                .child(kit_icon("sparkles", 17., tone(0))),
        )
        .child(content.flex_1())
}

// 中断原因和正文共用一个存储字段。只区分显示样式，复制和保存时仍用原文。
fn split_interruption(text: &str) -> (&str, Option<&str>) {
    if let Some((body, reason)) = text.rsplit_once("\n\n请求中断 · ") {
        (body, Some(reason))
    } else if let Some(reason) = text.strip_prefix("请求中断 · ") {
        ("", Some(reason))
    } else {
        (text, None)
    }
}

fn preview_text(id: String, text: String) -> AnyElement {
    div()
        .id(id)
        .max_h(px(148.))
        .flex_none()
        .min_w_0()
        .w_full()
        .overflow_y_scroll()
        .px(px(11.))
        .py(px(8.))
        .rounded(px(10.))
        .bg(hover_fill())
        .text_size(px(12.))
        .line_height(px(19.))
        .text_color(fg_secondary())
        .child(text)
        .into_any_element()
}

fn permission_panel() -> Div {
    panel()
        .flex_none()
        .border_0()
        .rounded(px(14.))
        .bg(hover_fill())
        .gap(px(9.))
}

impl GxboardApp {
    pub(in crate::app) fn needs_approval(&self) -> bool {
        self.features.assistant.visible
            && self
                .features
                .assistant
                .task
                .as_ref()
                .is_some_and(|t| t.review && t.modal)
    }
    pub(in crate::app) fn approval_dialog_body(&self) -> crate::app::dialogs::DialogBody {
        let queue = self.features.assistant.task.as_ref().unwrap().queue.clone();
        Box::new(move |app, d, _, cx| {
            let remember = app
                .features
                .assistant
                .task
                .as_ref()
                .is_some_and(|t| t.remember);
            d.title(format!("确认本次任务 · {} 项", queue.len()))
                .overlay_closable(false)
                .child(app.review_body(&queue, remember, true, cx))
                .footer(DialogFooter::new().child(app.review_actions(cx)))
        })
    }
    fn review_body(
        &self,
        queue: &std::collections::VecDeque<Action>,
        remember: bool,
        modal: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut list = col()
            .id("approval-scroll")
            .when(modal, |s| s.overflow_y_scroll().max_h(px(274.)))
            .gap(px(8.));
        for (i, a) in queue.iter().enumerate() {
            let mut line = a.preview();
            if a.spec.name == "page_action" {
                line.push_str(&format!(
                    "\n当前页面 · {}",
                    self.current_resource().display()
                ))
            }
            list = list.child(
                col()
                    .flex_none()
                    .gap(px(4.))
                    .child(muted(format!(
                        "{}  ·  {}",
                        i + 1,
                        match a.spec.risk {
                            Risk::Read => "只读",
                            Risk::Write => "修改",
                            Risk::Critical => "高风险",
                            Risk::Interactive => "工作区操作",
                        }
                    )))
                    .child(preview_text(format!("preview-batch-{i}"), redact(&line))),
            )
        }
        col()
            .gap(px(8.))
            .child(muted(
                "请核对目标和参数。本次仅授权以下操作，后续变更会另行确认。",
            ))
            .child(list)
            .when(
                !self
                    .features
                    .assistant
                    .task
                    .as_ref()
                    .is_some_and(|t| t.voice)
                    && queue.iter().any(|a| a.rule().is_some()),
                |s| {
                    s.child(
                        crate::ui::form::checkbox("remember-op")
                            .checked(remember)
                            .label("记住可授权项的目标和参数，仅在自动模式下明确要求时生效")
                            .on_click(cx.listener(|a, next: &bool, _, cx| {
                                if let Some(t) = &mut a.features.assistant.task {
                                    t.remember = *next;
                                    cx.notify()
                                }
                            })),
                    )
                },
            )
    }
    fn review_actions(&self, cx: &mut Context<Self>) -> Div {
        row()
            .flex_wrap()
            .justify_end()
            .child(
                self.dialog_action("deny-steps", "不执行", false, cx, |a, cx| {
                    a.approve_batch(false, cx)
                })
                .icon(gpui_component::Icon::default().path("icons/x.svg")),
            )
            .child(
                self.dialog_action("accept-steps", "确认执行", true, cx, |a, cx| {
                    a.approve_batch(true, cx)
                })
                .icon(gpui_component::Icon::default().path("icons/check.svg")),
            )
    }
    fn share_card(&self, t: &Run, cx: &mut Context<Self>) -> Div {
        let host = if !self.state.settings.ai_acp.is_empty() {
            "本地 ACP".to_string()
        } else {
            url::Url::parse(&self.chat_url())
                .ok()
                .map(|u| u.origin().ascii_serialization())
                .unwrap_or_default()
        };
        let mut card = permission_panel()
            .child(
                row().child(kit_icon("shield-check", 16., tone(0))).child(
                    div()
                        .font_weight(WEIGHT_MEDIUM)
                        .child("允许将这些内容发送给模型？"),
                ),
            )
            .child(muted(format!(
                "接收方为 {host} · {}。请先检查预览中的敏感信息。",
                crate::app::acp::agent(&self.state.settings.ai_acp)
                    .map(|a| a.name)
                    .unwrap_or(&self.state.settings.ai_model)
            )));
        for (i, s) in t.sharing.iter().enumerate() {
            card = card
                .child(
                    crate::ui::form::checkbox(format!("choose-data-{i}"))
                        .checked(s.checked)
                        .accessibility_label(s.title.clone())
                        .child(div().min_w_0().truncate().child(s.title.clone()))
                        .on_click(cx.listener(move |app, next: &bool, _, cx| {
                            if let Some(x) = app
                                .features
                                .assistant
                                .task
                                .as_mut()
                                .and_then(|t| t.sharing.get_mut(i))
                            {
                                x.checked = *next;
                                cx.notify()
                            }
                        })),
                )
                .child(preview_text(format!("share-{i}"), s.data.clone()))
        }
        let persistent = !t.voice
            && t.sharing.iter().all(|s| !s.checked || !s.grant.is_empty())
            && t.sharing.iter().any(|s| s.checked);
        card.when(persistent, |s| {
            s.child(muted(
                "始终允许仅限所选资源、操作与当前模型，可在设置中撤销。",
            ))
        })
        .child(
            row()
                .flex_wrap()
                .justify_end()
                .child(
                    self.icon_action("local-only", "monitor", "仅本地", false, cx, |a, cx| {
                        a.send_results(false, false, cx)
                    })
                    .ghost(),
                )
                .when(persistent, |s| {
                    s.child(self.icon_action(
                        "always-send",
                        "shield-check",
                        "始终允许",
                        false,
                        cx,
                        |a, cx| a.send_results(true, true, cx),
                    ))
                })
                .child(
                    self.icon_action("once-send", "send", "发送所选", true, cx, |a, cx| {
                        a.send_results(true, false, cx)
                    }),
                ),
        )
    }
    fn timeline(&self, idx: usize, steps: &[Step], live: bool, cx: &mut Context<Self>) -> Div {
        let expanded = live || self.features.assistant.expanded.contains(&idx);
        let failed = steps.iter().filter(|s| !s.ok).count();
        let mut v = col().gap(px(4.)).flex_none();
        if !live {
            let title = if failed == 0 {
                format!("已完成 {} 步", steps.len())
            } else {
                format!("共 {} 步 · {failed} 步失败", steps.len())
            };
            v = v.child(
                row()
                    .id(format!("steps-{idx}"))
                    .aria_label(format!(
                        "{title}，{}详情",
                        if expanded { "收起" } else { "展开" }
                    ))
                    .cursor_pointer()
                    .self_start()
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(9.))
                    .bg(if failed > 0 {
                        danger_text().opacity(0.08)
                    } else {
                        hover_fill()
                    })
                    .hover(|s| s.bg(fg_color().opacity(0.11)))
                    .child(kit_icon(
                        if failed == 0 {
                            "circle-check"
                        } else {
                            "circle-alert"
                        },
                        14.,
                        if failed == 0 {
                            success_text_color()
                        } else {
                            danger_text()
                        },
                    ))
                    .child(muted(title).text_color(if failed > 0 {
                        danger_text()
                    } else {
                        fg_secondary()
                    }))
                    .child(kit_icon(
                        if expanded {
                            "chevron-up"
                        } else {
                            "chevron-down"
                        },
                        13.,
                        fg_muted(),
                    ))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let list = &mut app.features.assistant.expanded;
                        if !list.remove(&idx) {
                            list.insert(idx);
                        }
                        cx.notify()
                    })),
            )
        }
        if expanded {
            for (i, step) in steps.iter().enumerate() {
                let key = (idx, i);
                let target = step.target.clone();
                let open = self.features.assistant.detail.contains(&key) != (!step.ok && live);
                v = v.child(
                    row()
                        .id(format!("step-{idx}-{i}"))
                        .aria_label(format!(
                            "{}，{}详情",
                            step.title,
                            if open { "收起" } else { "展开" }
                        ))
                        .cursor_pointer()
                        .min_h(px(28.))
                        .px(px(6.))
                        .rounded(px(8.))
                        .hover(|s| s.bg(hover_fill()))
                        .child(kit_icon(
                            if step.ok { "check" } else { "circle-alert" },
                            14.,
                            if step.ok {
                                success_text_color()
                            } else {
                                danger_text()
                            },
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(if step.ok {
                                    fg_secondary()
                                } else {
                                    danger_text()
                                })
                                .child(step.title.clone()),
                        )
                        .child(
                            muted(if step.time.is_empty() {
                                format!("{} ms", step.ms)
                            } else {
                                format!("{} · {} ms", step.time, step.ms)
                            })
                            .flex_none(),
                        )
                        .when(target.can_open(), |row| {
                            row.child(
                                mini(format!("jump-{idx}-{i}"), "arrow-up-right", "打开工作区")
                                    .size(px(28.))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        cx.stop_propagation();
                                        app.focus_resource(&target, cx)
                                    })),
                            )
                        })
                        .child(kit_icon(
                            if open { "chevron-up" } else { "chevron-down" },
                            13.,
                            fg_muted(),
                        ))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            let list = &mut a.features.assistant.detail;
                            if !list.remove(&key) {
                                list.insert(key);
                            }
                            cx.notify()
                        })),
                );
                if open {
                    let text = step.detail.clone();
                    v = v
                        .child(preview_text(format!("step-log-{idx}-{i}"), text.clone()))
                        .child(
                            self.icon_action(
                                format!("copy-log-{idx}-{i}"),
                                "copy",
                                "复制结果",
                                false,
                                cx,
                                move |a, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                                    a.set_toast("结果已复制", cx)
                                },
                            )
                            .ghost()
                            .self_start()
                            .text_size(px(12.)),
                        )
                }
            }
        }
        v
    }
    fn answer_actions(&self, i: usize, retry: bool, cx: &mut Context<Self>) -> Div {
        let question = i
            .checked_sub(1)
            .filter(|&prev| self.state.messages[prev].from_user);
        row()
            .gap(px(2.))
            .child(
                mini(format!("read-msg-{i}"), "volume-2", "用回复音色朗读")
                    .size(px(28.))
                    .disabled(
                        self.features.assistant.voice.is_some()
                            || self.features.assistant.task.is_some(),
                    )
                    .on_click(cx.listener(move |app, _, w, cx| app.read_message(i, w, cx))),
            )
            .child(
                mini(format!("copy-msg-{i}"), "copy", "复制回答")
                    .size(px(28.))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            app.state.messages[i].content.clone(),
                        ));
                        app.set_toast("回答已复制", cx)
                    })),
            )
            .child(
                mini(format!("note-msg-{i}"), "notebook-pen", "保存为笔记")
                    .size(px(28.))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let title = question
                            .and_then(|prev| app.state.messages[prev].content.lines().next())
                            .map(|text| clip(text, 48))
                            .unwrap_or_default();
                        match app.new_note(&format!("{}\n{}", title, app.state.messages[i].content))
                        {
                            Ok(_) => app.set_toast("已保存至笔记", cx),
                            Err(error) => app.set_toast(error, cx),
                        }
                    })),
            )
            .when_some(question, |row, prev| {
                let (icon, label) = if retry {
                    ("rotate-ccw", "重试前将原问题放回输入框")
                } else {
                    ("pencil", "将问题放回输入框")
                };
                row.child(
                    mini(format!("reuse-msg-{i}"), icon, label)
                        .size(px(28.))
                        .disabled(self.features.assistant.voice.is_some())
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.features.forms.chat_input =
                                app.state.messages[prev].content.clone();
                            app.features.active_input = Some(InputId::ChatInput);
                            app.composer_changed();
                            cx.notify()
                        })),
                )
            })
    }

    fn completed_answer(&self, i: usize, message: &ChatMessage, cx: &mut Context<Self>) -> Div {
        let steps = serde_json::from_str::<Vec<Step>>(&message.trace).unwrap_or_default();
        let (text, interruption) = split_interruption(&message.content);
        let retry = interruption.is_some() || steps.iter().any(|step| !step.ok);
        let mut answer = col().gap(px(6.));
        if !steps.is_empty() {
            answer = answer.child(self.timeline(i, &steps, false, cx));
        }
        if !text.is_empty() {
            let plain =
                !text.contains(['\n', '*', '`', '[', '#', '|']) && text.chars().count() < 180;
            answer = if plain {
                answer.child(message_text(text))
            } else {
                // 回复图片可能含跟踪链接。仅渲染本地图标，外链只在用户点击时打开。
                answer.child(
                    TextView::markdown(format!("agent-markdown-{i}"), text.to_owned())
                        .selectable(true)
                        .scrollable(false)
                        .image_source(|_| "icons/image-off.svg".into())
                        .on_link_click(|href, _, _, cx| {
                            if let Ok(url) = url::Url::parse(href.as_str())
                                && matches!(url.scheme(), "https" | "http")
                            {
                                cx.open_url(url.as_str());
                            }
                        })
                        .text_size(px(14.))
                        .line_height(px(23.)),
                )
            };
        }
        if let Some(reason) = interruption {
            answer = answer.child(
                row()
                    .items_start()
                    .child(
                        div()
                            .pt(px(3.))
                            .child(kit_icon("circle-alert", 15., danger_text())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .line_height(px(21.))
                            .text_color(danger_text())
                            .child(format!("请求中断 · {reason}")),
                    ),
            );
        }
        response(i, answer.child(self.answer_actions(i, retry, cx)))
    }

    fn active_answer(&self, task: &Run, cx: &mut Context<Self>) -> Div {
        if task.review
            && !task.modal
            && task.manual
            && let Some(action) = task.queue.front()
            && task.queue.len() == 1
            && action.desktop_control()
        {
            let starts_service = action.spec.name == "open"
                && matches!(
                    DesktopApp::ALL.get(action.target.page),
                    Some(DesktopApp::Cast | DesktopApp::Voice)
                );
            return row()
                .flex_none()
                .debug_selector(|| "assistant-progress".into())
                .px(px(4.))
                .gap(px(10.))
                .child(kit_icon("shield-check", 18., tone(0)))
                .child(
                    col()
                        .flex_1()
                        .gap(px(4.))
                        .child(
                            div()
                                .font_weight(WEIGHT_MEDIUM)
                                .text_size(px(14.))
                                .child(format!("{}？", action.preview())),
                        )
                        .child(muted(if starts_service {
                            "将启动本机服务"
                        } else {
                            "仅执行本次操作"
                        })),
                )
                .child(self.review_actions(cx));
        }
        let follow = self.features.assistant.follow;
        let status = if task.waiting || task.review {
            row()
                .text_color(warning_text())
                .child(kit_icon("shield-check", 16., warning_text()))
                .child(if task.review {
                    "等待确认"
                } else {
                    "等待数据授权"
                })
                .into_any_element()
        } else {
            let title = if let Some(action) = &task.running {
                action.spec.title
            } else if task.partial.is_empty() {
                "正在处理"
            } else {
                "正在回答"
            };
            crate::ui::Loading::inline(title).into_any_element()
        };
        let toggle = self
            .icon_action(
                "chat-follow",
                if follow { "eye-off" } else { "eye" },
                if follow {
                    "停止跟随"
                } else {
                    "跟随操作"
                },
                false,
                cx,
                |a, cx| {
                    a.features.assistant.follow = !a.features.assistant.follow;
                    if a.features.assistant.follow
                        && let Some(target) = a
                            .features
                            .assistant
                            .task
                            .as_ref()
                            .and_then(|t| t.running.as_ref())
                            .filter(|a| a.follows_page())
                            .map(|a| a.target.clone())
                    {
                        a.focus_resource(&target, cx)
                    }
                    cx.notify()
                },
            )
            .ghost()
            .flex_none()
            .text_size(px(12.))
            .when(follow, |s| s.bg(primary_soft()));
        let progress = row()
            .debug_selector(|| "assistant-progress".into())
            .child(div().min_w_0().flex_1().child(status))
            .child(toggle);
        let mut answer = col().flex_none().gap(px(8.)).child(progress);
        if !task.partial.is_empty() {
            answer = answer.child(message_text(&task.partial).pl(px(27.)));
        }
        if !task.steps.is_empty() {
            answer = answer.child(self.timeline(usize::MAX, &task.steps, true, cx));
        }
        if task.review && !task.modal {
            answer =
                answer.child(
                    permission_panel()
                        .child(
                            row()
                                .child(kit_icon("shield-alert", 17., warning_text()))
                                .child(div().font_weight(WEIGHT_MEDIUM).child(
                                    if task.dialog_shown {
                                        "发现计划外操作"
                                    } else {
                                        "确认工作台操作"
                                    },
                                )),
                        )
                        .child(self.review_body(&task.queue, task.remember, false, cx))
                        .child(self.review_actions(cx)),
                );
        }
        if task.waiting {
            answer = answer.child(self.share_card(task, cx));
        }
        answer
    }

    pub(super) fn transcript(&self, cx: &mut Context<Self>) -> Div {
        let mut body = col()
            .debug_selector(|| "assistant-transcript".into())
            .max_w(px(680.))
            .flex_none()
            .gap(px(14.))
            .px(px(18.))
            .py(px(14.))
            .text_color(fg_color());
        for (i, message) in self.state.messages.iter().enumerate() {
            body = if message.from_user {
                body.child(question(i, &message.content))
            } else {
                body.child(self.completed_answer(i, message, cx))
            };
        }
        if let Some(task) = &self.features.assistant.task {
            body = body.child(self.active_answer(task, cx));
        }
        body
    }
}
