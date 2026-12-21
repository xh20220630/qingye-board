use super::super::notebook::RichAnswer;
use super::*;
use gpui_component::dialog::DialogFooter;
use gpui_component::{
    bubble::{Bubble, BubbleContent},
    message::{Message, MessageAlignment, MessageContent},
};
use studio::mini;
use ui::{busy, col, muted, panel, row};
fn preview_text(id: String, text: String) -> AnyElement {
    div()
        .id(id)
        .max_h(px(186.))
        .w_full()
        .overflow_y_scroll()
        .p(px(9.))
        .rounded(px(7.))
        .bg(inset_color())
        .text_size(px(12.))
        .line_height(px(19.))
        .child(text)
        .into_any_element()
}
impl GxboardApp {
    pub(in crate::app) fn needs_approval(&self) -> bool {
        self.features.home.panel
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
                .child(app.review_body(&queue, remember, cx))
                .footer(DialogFooter::new().child(app.review_actions(cx)))
        })
    }
    fn review_body(
        &self,
        queue: &std::collections::VecDeque<Action>,
        remember: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut list = col()
            .id("approval-scroll")
            .overflow_y_scroll()
            .max_h(px(274.))
            .gap(px(8.));
        for (i, a) in queue.iter().enumerate() {
            let mut line = a.preview();
            if a.spec.name == "page_action" {
                line.push_str(&format!(
                    "\n当前页面 · {}",
                    self.current_resource().display()
                ))
            }
            if a.spec.name == "request"
                && let Ok(step) = self.saved_request(&a.target.id)
            {
                line.push_str(&format!(
                    "\n{} {}",
                    step.method,
                    step.url.split('?').next().unwrap_or_default()
                ))
            }
            if a.spec.name == "suite"
                && let Some(s) = self.state.api_suites.iter().find(|s| s.id == a.target.id)
            {
                for step in &s.steps {
                    line.push_str(&format!(
                        "\n{} {}",
                        step.method,
                        step.url.split('?').next().unwrap_or_default()
                    ))
                }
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
            .gap_3()
            .child(muted(
                "请核对目标和参数。只授权下列操作，后续变更会留在对话中等待。",
            ))
            .child(list)
            .when(queue.iter().any(|a| a.rule().is_some()), |s| {
                s.child(
                    row()
                        .id("remember-op")
                        .cursor_pointer()
                        .child(kit_icon(
                            if remember { "square-check" } else { "square" },
                            16.,
                            accent_color(),
                        ))
                        .child(muted(
                            "同时记住可授权项的目标和参数，仅自动模式下明确要求时生效",
                        ))
                        .on_click(cx.listener(|a, _, _, cx| {
                            if let Some(t) = &mut a.features.assistant.task {
                                t.remember = !t.remember;
                                cx.notify()
                            }
                        })),
                )
            })
    }
    fn review_actions(&self, cx: &mut Context<Self>) -> Div {
        row()
            .justify_end()
            .child(
                self.dialog_action("deny-steps", "不执行", false, cx, |a, cx| {
                    a.approve_batch(false, cx)
                }),
            )
            .child(
                self.dialog_action("accept-steps", "确认执行", true, cx, |a, cx| {
                    a.approve_batch(true, cx)
                }),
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
        let mut card = panel()
            .gap(px(10.))
            .child(
                row()
                    .child(kit_icon("shield-check", 16., accent_color()))
                    .child("允许将这些内容发送给模型？"),
            )
            .child(muted(format!(
                "接收方 {host} · {}。请先检查预览中的敏感信息。",
                crate::app::acp::agent(&self.state.settings.ai_acp)
                    .map(|a| a.name)
                    .unwrap_or(&self.state.settings.ai_model)
            )));
        for (i, s) in t.sharing.iter().enumerate() {
            card = card
                .child(
                    row()
                        .id(format!("choose-data-{i}"))
                        .cursor_pointer()
                        .child(kit_icon(
                            if s.checked { "square-check" } else { "square" },
                            15.,
                            accent_color(),
                        ))
                        .child(div().flex_1().truncate().child(s.title.clone()))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(x) = app
                                .features
                                .assistant
                                .task
                                .as_mut()
                                .and_then(|t| t.sharing.get_mut(i))
                            {
                                x.checked = !x.checked;
                                cx.notify()
                            }
                        })),
                )
                .child(preview_text(format!("share-{i}"), s.data.clone()))
        }
        let persistent = t.sharing.iter().all(|s| !s.checked || !s.grant.is_empty())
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
                    self.action("local-only", "仅本地", false, cx, |a, cx| {
                        a.send_results(false, false, cx)
                    })
                    .ghost(),
                )
                .when(persistent, |s| {
                    s.child(self.action("always-send", "始终允许", false, cx, |a, cx| {
                        a.send_results(true, true, cx)
                    }))
                })
                .child(self.action("once-send", "发送所选", true, cx, |a, cx| {
                    a.send_results(true, false, cx)
                })),
        )
    }
    fn timeline(&self, idx: usize, steps: &[Step], live: bool, cx: &mut Context<Self>) -> Div {
        let expanded = live || self.features.assistant.expanded.contains(&idx);
        let passed = steps.iter().filter(|s| s.ok).count();
        let mut v = col().gap(px(4.));
        if !live {
            let title = if passed == steps.len() {
                format!("已完成 {passed} 步")
            } else {
                format!("共 {} 步 · {} 步失败", steps.len(), steps.len() - passed)
            };
            v = v.child(
                row()
                    .id(format!("steps-{idx}"))
                    .cursor_pointer()
                    .py(px(5.))
                    .rounded(px(6.))
                    .hover(|s| s.bg(inset_color()))
                    .child(kit_icon(
                        if passed == steps.len() {
                            "circle-check"
                        } else {
                            "circle-alert"
                        },
                        14.,
                        if passed == steps.len() {
                            success_text_color()
                        } else {
                            rgb(0xd97706)
                        },
                    ))
                    .child(muted(title))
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
                v = v.child(
                    row()
                        .id(format!("step-{idx}-{i}"))
                        .cursor_pointer()
                        .rounded(px(6.))
                        .hover(|s| s.bg(inset_color()))
                        .child(kit_icon(
                            if step.ok { "check" } else { "circle-alert" },
                            14.,
                            if step.ok {
                                success_text_color()
                            } else {
                                rgb(0xd97706)
                            },
                        ))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_size(px(12.))
                                .child(step.title.clone()),
                        )
                        .child(muted(format!("{} · {} ms", step.time, step.ms)))
                        .child(
                            mini(format!("jump-{idx}-{i}"), "arrow-up-right", "打开工作区")
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    cx.stop_propagation();
                                    app.focus_resource(&target, cx)
                                })),
                        )
                        .on_click(cx.listener(move |a, _, _, cx| {
                            let list = &mut a.features.assistant.detail;
                            if !list.remove(&key) {
                                list.insert(key);
                            }
                            cx.notify()
                        })),
                );
                if self.features.assistant.detail.contains(&key) || !step.ok && live {
                    let text = step.detail.clone();
                    v = v
                        .child(preview_text(format!("step-log-{idx}-{i}"), text.clone()))
                        .child(
                            self.action(
                                format!("copy-log-{idx}-{i}"),
                                "复制结果",
                                false,
                                cx,
                                move |a, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                                    a.set_toast("结果已复制", cx)
                                },
                            )
                            .ghost()
                            .text_size(px(11.)),
                        )
                }
            }
        }
        v
    }
    pub(super) fn transcript(&self, cx: &mut Context<Self>) -> Div {
        let mut body = col()
            .gap(px(15.))
            .px(px(19.))
            .py(px(18.))
            .max_w(px(824.))
            .flex_none();
        for (i, m) in self.state.messages.iter().enumerate() {
            if m.from_user {
                let bubble = Bubble::new().content(
                    BubbleContent::new()
                        .rounded(px(14.))
                        .bg(primary_soft())
                        .text_color(fg_color())
                        .child(
                            div()
                                .text_size(px(14.))
                                .line_height(px(22.))
                                .child(m.content.clone()),
                        ),
                );
                body = body.child(
                    Message::new()
                        .id(format!("user-{i}"))
                        .alignment(MessageAlignment::End)
                        .content(MessageContent::new().bubble(bubble)),
                );
                continue;
            }
            let steps = serde_json::from_str::<Vec<Step>>(&m.trace).unwrap_or_default();
            let mut answer = col().gap(px(6.)).child(
                row()
                    .child(kit_icon("sparkles", 15., accent_color()))
                    .child(div().font_weight(WEIGHT_MEDIUM).child("GXboard")),
            );
            if !steps.is_empty() {
                answer = answer.child(self.timeline(i, &steps, false, cx))
            }
            let plain = m.content.chars().count() < 180
                && !m.content.contains(['\n', '*', '`', '[', '#', '|']);
            answer = answer
                .when(plain, |s| {
                    s.child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(23.))
                            .child(m.content.clone()),
                    )
                })
                .when(!plain, |s| {
                    s.child(RichAnswer {
                        index: i,
                        text: m.content.clone(),
                    })
                })
                .child(
                    row()
                        .gap(px(1.))
                        .child(mini(format!("copy-msg-{i}"), "copy", "复制回答").on_click(
                            cx.listener(move |app, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    app.state.messages[i].content.clone(),
                                ));
                                app.set_toast("回答已复制", cx)
                            }),
                        ))
                        .child(
                            mini(format!("note-msg-{i}"), "notebook-pen", "保存为笔记").on_click(
                                cx.listener(move |app, _, _, cx| {
                                    let title = app
                                        .state
                                        .messages
                                        .get(i.saturating_sub(1))
                                        .map(|m| {
                                            clip(m.content.lines().next().unwrap_or_default(), 48)
                                        })
                                        .unwrap_or_default();
                                    app.new_note(&format!(
                                        "{}\n{}",
                                        title, app.state.messages[i].content
                                    ));
                                    app.persist();
                                    app.set_toast("已保存至笔记", cx)
                                }),
                            ),
                        )
                        .when(i > 0, |s| {
                            s.child(
                                mini(format!("reuse-msg-{i}"), "pencil", "将问题放回输入框")
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.features.forms.chat_input =
                                            app.state.messages[i - 1].content.clone();
                                        app.features.active_input = Some(InputId::ChatInput);
                                        app.composer_changed();
                                        cx.notify()
                                    })),
                            )
                        }),
                );
            body = body.child(answer)
        }
        if let Some(t) = &self.features.assistant.task {
            let follow = self.features.assistant.follow;
            let title = if t.review {
                "等待确认"
            } else if t.waiting {
                "等待数据授权"
            } else if let Some(a) = &t.running {
                a.spec.title
            } else if t.partial.is_empty() {
                "正在处理"
            } else {
                "正在回答"
            };
            body = body.child(
                row()
                    .child(busy(self.state.settings.reduced_motion))
                    .child(div().flex_1().child(title))
                    .child(
                        self.action(
                            "chat-follow",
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
                                    && let Some(target) =
                                        a.features.assistant.task.as_ref().and_then(|t| {
                                            t.running.as_ref().map(|x| x.target.clone()).or_else(
                                                || t.steps.last().map(|s| s.target.clone()),
                                            )
                                        })
                                {
                                    a.focus_resource(&target, cx)
                                }
                                cx.notify()
                            },
                        )
                        .ghost()
                        .text_size(px(12.)),
                    ),
            );
            if !t.partial.is_empty() {
                body = body.child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(23.))
                        .child(t.partial.clone()),
                )
            }
            if !t.steps.is_empty() {
                body = body.child(self.timeline(usize::MAX, &t.steps, true, cx))
            }
            if t.review && !t.modal {
                body = body.child(
                    panel()
                        .gap_3()
                        .child(
                            row()
                                .child(kit_icon("shield-alert", 18., rgb(0xd97706)))
                                .child("发现计划外操作"),
                        )
                        .child(self.review_body(&t.queue, t.remember, cx))
                        .child(self.review_actions(cx)),
                )
            }
            if t.waiting {
                body = body.child(self.share_card(t, cx))
            }
        }
        body
    }
}
