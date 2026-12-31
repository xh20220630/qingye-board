use super::*;
use gpui_component::{
    button::ButtonVariants,
    input::{Enter, Textarea, TextareaState},
};
use qingye_cast::{Device, DeviceId, FileState, Message};
use std::{collections::HashMap, fs::File, path::PathBuf};

#[cfg(all(test, feature = "workspace-tests"))]
mod tests;

#[derive(Default)]
pub(super) struct Inbox {
    selected: Option<DeviceId>,
    drafts: HashMap<DeviceId, Entity<TextareaState>>,
    seen: HashMap<DeviceId, u64>,
    scroll: ScrollHandle,
    last: Option<u64>,
    pub(super) revealed: bool,
    pub(super) open_in_cast: bool,
    pub(super) remove: Option<DeviceId>,
}

impl Inbox {
    pub(super) fn reconcile(&mut self, devices: &[Device], previous: Option<&[Device]>) {
        let paired = |id: &DeviceId| devices.iter().any(|d| d.id == *id);
        self.drafts.retain(|id, _| paired(id));
        self.seen.retain(|id, _| paired(id));
        self.remove = None;
        if let Some(previous) = previous
            && let Some(added) = devices
                .iter()
                .find(|d| !previous.iter().any(|old| old.id == d.id))
        {
            self.selected = Some(added.id.clone());
            self.revealed = false;
            self.last = None;
        }
        if !self.selected.as_ref().is_some_and(paired) {
            self.selected = None;
            self.revealed = false;
            self.last = None;
        }
    }
}

impl Panel {
    fn send_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(receiver), Some(id)) = (&self.receiver, &self.inbox.selected) else {
            return;
        };
        let Some(draft) = self.inbox.drafts.get(id) else {
            return;
        };
        let text = draft.read(cx).value();
        self.error = receiver.send_text(id, &text).err().map(|e| e.to_string());
        if self.error.is_none() {
            draft.update(cx, |state, cx| state.set_value("", window, cx));
        }
        cx.notify();
    }

    fn choose_file(&self, cx: &mut Context<Self>) {
        let Some(id) = self.inbox.selected.clone() else {
            return;
        };
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("发送到手机".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = dialog.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let file = cx
                .background_spawn(async move {
                    let name = path.file_name()?.to_str()?.to_owned();
                    // 保留选中时的文件句柄，传输时不再按路径打开可能被替换的文件。
                    let file = File::open(path).ok()?;
                    Some((name, file))
                })
                .await;
            let _ = this.update(cx, |panel, cx| {
                if panel.inbox.selected.as_ref() != Some(&id) {
                    return;
                }
                let Some(receiver) = &panel.receiver else {
                    return;
                };
                panel.error = match file {
                    Some((name, file)) => receiver
                        .send_file(&id, &name, file)
                        .err()
                        .map(|e| e.to_string()),
                    None => Some("无法打开文件，请检查读取权限".into()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn save_incoming(&self, message: u64, name: &str, cx: &mut Context<Self>) {
        let Some(device) = self.inbox.selected.clone() else {
            return;
        };
        let folder = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dialog = cx.prompt_for_new_path(&folder, Some(name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = dialog.await else {
                return;
            };
            let exists = cx
                .background_spawn(async move { (path.try_exists(), path) })
                .await;
            let _ = this.update(cx, |panel, cx| {
                if panel.inbox.selected.as_ref() != Some(&device) {
                    return;
                }
                let Some(receiver) = &panel.receiver else {
                    return;
                };
                panel.error = match exists {
                    (Ok(false), path) => receiver
                        .accept_file(&device, message, path)
                        .err()
                        .map(|e| e.to_string()),
                    (Ok(true), _) => Some("同名文件已存在，请换一个文件名".into()),
                    _ => Some("无法访问保存位置，请重新选择".into()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn device_list(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div()
            .id("paired-devices")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(8.));
        for (index, device) in self.view.devices.iter().enumerate() {
            let selected = self.inbox.selected.as_ref() == Some(&device.id);
            let id = device.id.clone();
            let status = if device.pending {
                "待接收"
            } else if device.latest_incoming.as_ref() != self.inbox.seen.get(&id) {
                "新消息"
            } else if device.online {
                "在线"
            } else {
                "已配对"
            };
            list = list.child(
                ui::command_button(("device", index), false)
                    .ghost()
                    .w_full()
                    .h(px(58.))
                    .justify_start()
                    .gap(px(9.))
                    .when(selected, |b| b.bg(picked_color()))
                    .child(ui::kit_icon(
                        "smartphone",
                        18.,
                        if selected { fg_color() } else { fg_secondary() },
                    ))
                    .child(
                        div()
                            .debug_selector(move || format!("device-{index}"))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .items_start()
                            .child(
                                label(device.name.clone(), 14., fg_color())
                                    .w_full()
                                    .truncate(),
                            )
                            .child(label(
                                format!("{}  ·  {status}", id.code()),
                                12.,
                                if device.pending {
                                    warning_text()
                                } else if device.online {
                                    success_text_color()
                                } else {
                                    fg_secondary()
                                },
                            )),
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        if panel.inbox.selected.as_ref() != Some(&id) {
                            panel.inbox.selected = Some(id.clone());
                            panel.inbox.last = None;
                            panel.inbox.revealed = false;
                            panel.inbox.remove = None;
                            panel.confirm = false;
                            panel.error = None;
                            cx.notify();
                        }
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .h_full()
            .flex_none()
            .w(px(if self.viewport.width < px(780.) {
                176.
            } else {
                214.
            }))
            .bg(rail_color())
            .border_r_1()
            .border_color(border_soft())
            .child(row().h(px(54.)).flex_none().px(px(16.)).child(label(
                format!("我的手机  {}", self.view.devices.len()),
                14.,
                fg_secondary(),
            )))
            .child(list)
            .when(self.view.phase == Phase::Idle, |d| {
                d.child(div().p(px(12.)).child(if self.view.addresses.is_empty() {
                    self.refresh(true, cx).into_any_element()
                } else {
                    ui::action_button("add-device", "qr-code", "配对新手机", false)
                        .w_full()
                        .on_click(cx.listener(|panel, _, _, cx| {
                            panel.show_code = true;
                            panel.confirm = false;
                            panel.inbox.remove = None;
                            panel.inbox.revealed = false;
                            panel.error = None;
                            if let Some(r) = &panel.receiver {
                                panel.view = r.snapshot();
                            }
                            cx.notify();
                        }))
                        .into_any_element()
                }))
            })
    }

    fn conversation_bar(&self, device: &Device, cx: &mut Context<Self>) -> Div {
        let title = format!("{} · {}", device.name, device.id.code());
        let bar = row()
            .px(px(15.))
            .h(px(54.))
            .flex_none()
            .border_b_1()
            .border_color(border_soft());
        if let Some(id) = self.inbox.remove.clone() {
            return bar
                .child(
                    label(format!("解除 {title} 的配对？"), 14., warning_text())
                        .flex_1()
                        .truncate(),
                )
                .child(
                    ui::mini("cancel-remove-phone", "x", "取消解除配对").on_click(cx.listener(
                        |panel, _, _, cx| {
                            panel.inbox.remove = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    ui::action_button("remove-phone", "unlink", "确认解除", true)
                        .h(px(32.))
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            if let Some(receiver) = &panel.receiver {
                                panel.error =
                                    receiver.forget_device(&id).err().map(|e| e.to_string());
                            }
                            panel.inbox.remove = None;
                            cx.notify();
                        })),
                );
        }
        let shown = self.inbox.revealed;
        bar.child(
            label(title, 15., fg_color())
                .font_weight(FontWeight::SEMIBOLD)
                .flex_1()
                .truncate(),
        )
        .when(device.online, |d| {
            d.child(indicator("互传在线", success_text_color()))
        })
        .child(
            ui::action_button(
                "reveal-chat",
                if shown { "eye-off" } else { "eye" },
                if shown {
                    "隐藏内容"
                } else {
                    "显示内容"
                },
                false,
            )
            .h(px(32.))
            .px(px(8.))
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.inbox.revealed = !panel.inbox.revealed;
                panel.inbox.scroll.scroll_to_bottom();
                cx.notify();
            })),
        )
        .child(
            ui::mini("forget-phone", "unlink", "解除这台手机的配对").on_click(cx.listener(
                |panel, _, _, cx| {
                    panel.inbox.remove = panel.inbox.selected.clone();
                    panel.confirm = false;
                    cx.notify();
                },
            )),
        )
    }

    fn message_row(&self, message: Message, cx: &mut Context<Self>) -> Div {
        let id = message.id;
        let key = id as usize;
        let body = message.body;
        let title = if self.inbox.revealed {
            body.to_string()
        } else if message.file.is_some() {
            "文件名已隐藏".into()
        } else {
            "文字内容已隐藏".into()
        };
        let mut line = row().w_full().py(px(6.)).gap(px(10.)).child(ui::kit_icon(
            if message.from_phone {
                "smartphone"
            } else {
                "monitor"
            },
            16.,
            fg_secondary(),
        ));
        let mut info = div().flex_1().min_w_0().overflow_hidden().child(
            label(
                title,
                14.,
                if self.inbox.revealed {
                    fg_color()
                } else {
                    fg_secondary()
                },
            )
            .whitespace_normal(),
        );
        if let Some(state) = message.file {
            let status = match state {
                FileState::Waiting if message.from_phone => "等待接收 · 2 分钟内确认".into(),
                FileState::Waiting => "等待手机保存 · 10 分钟有效".into(),
                FileState::Moving(n) => format!("传输中 {}%", 100 * n / message.size.max(1)),
                FileState::Saved => if message.from_phone {
                    "已保存到电脑"
                } else {
                    "已保存到手机"
                }
                .into(),
                FileState::Failed => "传输未确认，请检查文件后重试".into(),
                FileState::Expired => "已过期，请重新发送".into(),
                FileState::Cancelled => "已取消".into(),
            };
            info = info.child(label(
                format!("{}  ·  {status}", byte_size(message.size)),
                12.,
                fg_secondary(),
            ));
        }
        line = line.child(info);
        if message.from_phone && message.file == Some(FileState::Waiting) {
            let name = body.clone();
            line = line.child(
                ui::action_button(("receive", key), "file-down", "另存为", false)
                    .h(px(32.))
                    .on_click(
                        cx.listener(move |panel, _, _, cx| panel.save_incoming(id, &name, cx)),
                    ),
            );
        }
        if matches!(
            message.file,
            Some(FileState::Waiting | FileState::Moving(_))
        ) {
            line = line.child(
                ui::mini(("cancel-file", key), "x", "取消文件传输").on_click(cx.listener(
                    move |panel, _, _, cx| {
                        if let (Some(device), Some(receiver)) =
                            (&panel.inbox.selected, &panel.receiver)
                        {
                            panel.error = receiver
                                .cancel_file(device, id)
                                .err()
                                .map(|e| e.to_string());
                            cx.notify();
                        }
                    },
                )),
            );
        } else if message.file.is_none() && self.inbox.revealed {
            line = line.child(ui::mini(("copy-text", key), "copy", "复制文字").on_click(
                cx.listener(move |_, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(body.to_string()));
                }),
            ));
        }
        div()
            .py(px(3.))
            .child(line.px(px(12.)).rounded(px(10.)).bg(if message.from_phone {
                surface_color()
            } else {
                primary_soft()
            }))
    }

    pub(super) fn device_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let device = self
            .view
            .devices
            .iter()
            .find(|d| self.inbox.selected.as_ref() == Some(&d.id))
            .or_else(|| self.view.devices.iter().find(|d| d.pending || d.online))
            .unwrap_or(&self.view.devices[0]);
        let id = device.id.clone();
        self.inbox.selected = Some(id.clone());
        if let Some(incoming) = device.latest_incoming {
            self.inbox.seen.insert(id.clone(), incoming);
        }
        let draft = self
            .inbox
            .drafts
            .entry(id.clone())
            .or_insert_with(|| {
                cx.new(|cx| {
                    TextareaState::new(window, cx)
                        .auto_grow(1, 4)
                        .submit_on_enter(true)
                        .placeholder("发送文字，Shift + Enter 换行")
                })
            })
            .clone();
        let messages = self.receiver.as_ref().unwrap().messages(&id);
        let last = messages.last().map(|m| m.id);
        if last != self.inbox.last {
            self.inbox.last = last;
            self.inbox.scroll.scroll_to_bottom();
        }
        let mut list = div()
            .id("device-messages")
            .debug_selector(|| "device-messages".into())
            .flex_1()
            .min_h_0()
            .track_scroll(&self.inbox.scroll)
            .overflow_y_scroll()
            .px(px(16.))
            .py(px(10.));
        if messages.is_empty() {
            list = list.flex().flex_col().items_center().justify_center().gap(px(8.))
                .child(ui::kit_icon("message-square", 29., fg_muted()))
                .child(label("文件与消息", 18., fg_color()).font_weight(FontWeight::SEMIBOLD))
                .child(label("在手机上选择这台电脑，打开「文件与消息」。\n需要共享画面时，点「开始投屏」。", 14., fg_secondary()).text_center());
        } else {
            list = list.children(messages.into_iter().map(|m| self.message_row(m, cx)));
        }
        let hint = if self.view.addresses.is_empty() {
            "请连接局域网，在设备列表下方重试"
        } else if !device.online {
            "手机打开「文件与消息」后同步，关闭电脑端窗口将清空会话"
        } else {
            "局域网加密传输 · 关闭电脑端窗口将清空会话"
        };
        let problem = self
            .error
            .as_ref()
            .or_else(|| self.view.error.then_some(&self.view.notice));
        let compose = div()
            .debug_selector(|| "device-compose".into())
            .flex_none()
            .border_t_1()
            .border_color(border_soft())
            .px(px(14.))
            .py(px(10.))
            .child(
                row()
                    .child(
                        ui::mini("device-file", "file-up", "发送文件到手机")
                            .on_click(cx.listener(|panel, _, _, cx| panel.choose_file(cx))),
                    )
                    .child(
                        div()
                            .debug_selector(|| "device-entry".into())
                            .on_action(cx.listener(|panel, event: &Enter, window, cx| {
                                if panel.visible && !event.shift {
                                    panel.send_message(window, cx);
                                }
                            }))
                            .min_w_0()
                            .flex_1()
                            .child(Textarea::new(&draft).aria_label("发送到当前手机的文字")),
                    )
                    .child(
                        ui::action_button("device-send", "send", "发送", true).on_click(
                            cx.listener(|panel, _, window, cx| panel.send_message(window, cx)),
                        ),
                    ),
            )
            .child(
                label(
                    problem.cloned().unwrap_or_else(|| hint.into()),
                    12.,
                    if problem.is_some() {
                        warning_text()
                    } else {
                        fg_secondary()
                    },
                )
                .mt(px(6.)),
            );
        row()
            .gap_0()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(self.device_list(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .h_full()
                    .min_w_0()
                    .flex_1()
                    .child(self.conversation_bar(device, cx))
                    .child(list)
                    .child(compose),
            )
    }
}

fn byte_size(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.)
    } else {
        format!("{:.1} MB", n as f64 / (1024. * 1024.))
    }
}
