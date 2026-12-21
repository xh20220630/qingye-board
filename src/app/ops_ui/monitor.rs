use super::*;
use crate::store::{ServiceLogin, TunnelProfile};
use gpui_component::dialog::{Dialog, DialogFooter};

fn cell(value: impl Into<SharedString>, width: f32) -> Div {
    div()
        .when(width > 0., |s| s.w(px(width)).flex_none())
        .when(width == 0., |s| s.flex_1())
        .min_w(px(0.))
        .whitespace_nowrap()
        .text_ellipsis()
        .overflow_hidden()
        .child(value.into())
}

impl GxboardApp {
    pub(super) fn monitor_workspace(&self, cx: &mut Context<Self>) -> AnyElement {
        let list = &self.state.monitors;
        let detail = &self.features.ops.detail;
        let count = |ok| list.iter().filter(|p| p.last_ok == Some(ok)).count();
        let table = if list.is_empty() {
            empty(
                4,
                "暂无监控任务",
                "添加网页地址后，可查看可用性、响应时间和最近检查记录",
            )
            .into_any_element()
        } else {
            let rows = list
                .iter()
                .map(|p| {
                    let id = p.id.clone();
                    let edit = id.clone();
                    let del = id.clone();
                    let check = id.clone();
                    let export = id.clone();
                    let selected = detail.expanded.as_ref() == Some(&p.id);
                    let checking = self.features.ops.monitor_running.as_ref() == Some(&p.id);
                    let confirm = detail.deleting.as_ref() == Some(&p.id);
                    let (status, color) = if !p.enabled {
                        ("已暂停", fg_muted())
                    } else {
                        match p.last_ok {
                            Some(true) => ("正常", success_text_color()),
                            // 异常和正常状态使用主题语义色，确保暗色背景上仍能看清监测结果。
                            Some(false) => ("异常", danger_text()),
                            None => ("等待", fg_muted()),
                        }
                    };
                    let samples = &p.samples;
                    let up = samples.iter().filter(|v| v.ok).count();
                    let summary = if samples.is_empty() {
                        "还没有检查结果".to_string()
                    } else {
                        format!(
                            "可用率 {:.1}% · 最近 {} 次",
                            up as f32 * 100. / samples.len() as f32,
                            samples.len()
                        )
                    };
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .border_t_1()
                        .border_color(border_soft())
                        .when(selected, |s| s.bg(primary_soft()))
                        .child(
                            div()
                                .id(format!("monitor-{id}"))
                                .flex()
                                .gap(px(8.))
                                .items_center()
                                .px(px(12.))
                                .py(px(8.))
                                .text_size(px(13.))
                                .cursor_pointer()
                                .when(!selected, |s| s.hover(|s| s.bg(hover_fill())))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.features.ops.detail.expanded =
                                        (!selected).then(|| id.clone());
                                    cx.notify()
                                }))
                                .child(cell(status, 72.).text_color(color))
                                .child(cell(p.name.clone(), 0.))
                                .child(cell(p.url.clone(), 0.))
                                .child(cell(
                                    p.last_latency_ms.map_or("-".into(), |n| format!("{n} ms")),
                                    82.,
                                ))
                                .child(cell(
                                    if p.interval_sec % 60 == 0 {
                                        format!("{} 分钟", p.interval_sec / 60)
                                    } else {
                                        format!("{} 秒", p.interval_sec)
                                    },
                                    72.,
                                ))
                                .child(cell(
                                    if p.last_checked.is_empty() {
                                        "-"
                                    } else {
                                        p.last_checked.get(5..).unwrap_or(&p.last_checked)
                                    }
                                    .to_string(),
                                    138.,
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .w(px(160.))
                                        .gap(px(3.))
                                        .child(self.action(
                                            format!("check-{check}"),
                                            if checking { "探测中" } else { "检查" },
                                            false,
                                            cx,
                                            move |app, cx| app.monitor_check(check.clone(), cx),
                                        ))
                                        .child(self.action(
                                            format!("edit-{edit}"),
                                            "编辑",
                                            false,
                                            cx,
                                            move |app, cx| app.open_monitor(Some(&edit), cx),
                                        ))
                                        .child(self.action(
                                            format!("remove-{del}"),
                                            if confirm { "确认" } else { "删除" },
                                            false,
                                            cx,
                                            move |app, cx| {
                                                if !confirm {
                                                    app.features.ops.detail.deleting =
                                                        Some(del.clone());
                                                    cx.notify();
                                                    return;
                                                }
                                                app.state.monitors.retain(|m| m.id != del);
                                                app.services.next_checks.remove(&del);
                                                app.features.ops.detail.deleting = None;
                                                app.persist();
                                                cx.notify()
                                            },
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .items_center()
                                .px(px(12.))
                                .pb(px(10.))
                                .text_size(px(11.))
                                .text_color(fg_secondary())
                                .child(summary)
                                .child(div().flex_1().flex().gap(px(2.)).items_end().children(
                                    samples.iter().skip(samples.len().saturating_sub(80)).map(
                                        |m| {
                                            div()
                                                .flex_1()
                                                .max_w(px(7.))
                                                .rounded(px(2.))
                                                .h(px(7. + (m.latency_ms.min(900) as f32 / 80.)))
                                                .bg(if m.ok {
                                                    success_color()
                                                } else {
                                                    danger_text()
                                                })
                                        },
                                    ),
                                )),
                        )
                        .when(selected, |s| {
                            s.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px(px(12.))
                                    .pb(px(10.))
                                    .text_size(px(12.))
                                    .child(p.last_message.clone())
                                    .child(self.action(
                                        format!("history-{export}"),
                                        "导出记录",
                                        false,
                                        cx,
                                        move |app, cx| {
                                            if let Some(m) =
                                                app.state.monitors.iter().find(|m| m.id == export)
                                                && let Ok(bytes) =
                                                    serde_json::to_vec_pretty(&m.samples)
                                            {
                                                app.save_file("uptime.json", bytes, cx)
                                            }
                                        },
                                    )),
                            )
                        })
                })
                .collect::<Vec<_>>();
            // 探测结果沿用参数表格的背景与细边，交互反馈只在可展开行生效。
            ws::grid()
                .id("uptime-table")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .items_center()
                        .px(px(12.))
                        .py(px(8.))
                        .text_size(px(13.))
                        .flex_none()
                        .font_weight(WEIGHT_MEDIUM)
                        .text_color(fg_secondary())
                        .bg(surface_color().blend(hover_fill()))
                        .child(cell("状态", 72.))
                        .child(cell("名称", 0.))
                        .child(cell("地址", 0.))
                        .child(cell("耗时", 82.))
                        .child(cell("间隔", 72.))
                        .child(cell("最近检查", 138.))
                        .child(cell("操作", 160.)),
                )
                .children(rows)
                .into_any_element()
        };
        ws::document()
            .relative()
            .py(px(12.))
            .px(px(16.))
            .gap(px(12.))
            .text_size(px(13.))
            .text_color(fg_secondary())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .flex_none()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .font_weight(WEIGHT_SEMIBOLD)
                            .text_size(px(16.))
                            .text_color(fg_color())
                            .child("网页监控"),
                    )
                    .child(
                        div()
                            .text_color(success_text_color())
                            .child(format!("正常 {}", count(true))),
                    )
                    .child(
                        div()
                            .text_color(danger_text())
                            .child(format!("异常 {}", count(false))),
                    )
                    .when(list.iter().any(|p| p.enabled), |s| s.child("实时探测中"))
                    .child(div().flex_1().child(format!("共 {} 项", list.len())))
                    .child(self.action("uptime-refresh", "刷新", false, cx, |app, cx| {
                        app.services.next_checks.clear();
                        app.monitor_tick(cx);
                        cx.notify()
                    }))
                    .child(
                        self.action("uptime-alert", "通知设置", false, cx, |app, cx| {
                            let channel = app.state.monitor_channel.clone().unwrap_or_default();
                            app.features.forms.alert_name = channel.username;
                            app.features.forms.alert_url = channel.password;
                            app.features.ops.detail.alert_feishu = app.state.monitor_feishu;
                            app.features.issues.clear();
                            app.features.ops.detail.alert_form = true;
                            cx.notify()
                        }),
                    )
                    .child(
                        self.action("uptime-create", "添加监控", true, cx, |app, cx| {
                            app.open_monitor(None, cx)
                        }),
                    ),
            )
            .child("从本机定时检查，连续失败达到阈值或恢复时通过 Webhook 或飞书通知。")
            .child(table)
            .into_any_element()
    }

    pub(in crate::app) fn open_monitor(&mut self, id: Option<&str>, cx: &mut Context<Self>) {
        self.features.issues.clear();
        let monitor = id.and_then(|key| self.state.monitors.iter().find(|m| m.id == key));
        let ui = &mut self.features.ops.detail;
        ui.monitor_form = true;
        ui.monitor_edit = id.map(str::to_owned);
        ui.monitor_enabled = monitor.is_none_or(|m| m.enabled);
        ui.monitor_notify =
            monitor.is_some_and(|m| m.notify) && self.state.monitor_channel.is_some();
        let f = &mut self.features.forms;
        f.monitor_name = monitor.map(|m| m.name.clone()).unwrap_or_default();
        f.monitor_url = monitor
            .map(|m| m.url.clone())
            .unwrap_or_else(|| "https://".into());
        f.monitor_keyword = monitor.map(|m| m.keyword.clone()).unwrap_or_default();
        f.monitor_interval = monitor.map_or(60, |m| m.interval_sec).to_string();
        f.monitor_timeout = monitor
            .map(|m| m.timeout_sec)
            .filter(|t| *t > 0)
            .unwrap_or(10)
            .to_string();
        f.monitor_retries = monitor
            .map(|m| m.retries)
            .filter(|t| *t > 0)
            .unwrap_or(2)
            .to_string();
        cx.notify();
    }
    pub(in crate::app) fn monitor_form(&self, dialog: Dialog, cx: &mut Context<Self>) -> Dialog {
        let ui = &self.features.ops.detail;
        dialog
            .w(px(560.))
            .title(if ui.monitor_edit.is_some() {
                "编辑监控"
            } else {
                "添加监控"
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(if self.features.panes.short { 8. } else { 12. }))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .when(!self.features.panes.short, |s| s.flex_col())
                            .child(
                                div()
                                    .when(self.features.panes.short, |s| s.w(px(146.)).flex_none())
                                    .child(self.ops_field(
                                        "名称",
                                        InputId::MonitorName,
                                        "官网",
                                        cx,
                                    )),
                            )
                            .child(
                                div()
                                    .when(self.features.panes.short, |s| s.flex_1().min_w_0())
                                    .child(self.ops_field(
                                        "监控地址 *",
                                        InputId::MonitorUrl,
                                        "https://example.com/health",
                                        cx,
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .child(div().flex_1().child(self.ops_field(
                                "间隔（秒）",
                                InputId::MonitorInterval,
                                "60",
                                cx,
                            )))
                            .child(div().flex_1().child(self.ops_field(
                                "超时（秒）",
                                InputId::MonitorTimeout,
                                "10",
                                cx,
                            )))
                            .child(div().flex_1().child(self.ops_field(
                                "连续失败几次后告警",
                                InputId::MonitorRetries,
                                "2",
                                cx,
                            ))),
                    )
                    .child(self.ops_field(
                        "关键字（可选，页面里必须包含）",
                        InputId::MonitorKeyword,
                        "留空则只看能否打开，HTTP 2xx/3xx 视为正常",
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .items_center()
                            .child(crate::ui::form::label("通知"))
                            .when_some(self.state.monitor_channel.as_ref(), |s, c| {
                                s.child(
                                    crate::ui::form::checkbox("notify")
                                        .label(c.username.clone())
                                        .checked(ui.monitor_notify)
                                        .on_click(cx.listener(|app, on: &bool, _, cx| {
                                            app.features.ops.detail.monitor_notify = *on;
                                            cx.notify()
                                        })),
                                )
                            })
                            .when(self.state.monitor_channel.is_none(), |s| {
                                s.child("先在「通知」里添加飞书或 Webhook")
                            }),
                    ),
            )
            .footer(
                DialogFooter::new()
                    // 启用状态只修改草稿，保留右侧唯一的主提交动作。
                    .child(
                        crate::ui::form::switch("monitor-active")
                            .label("启用监控")
                            .checked(ui.monitor_enabled)
                            .on_click(cx.listener(|app, on: &bool, _, cx| {
                                app.features.ops.detail.monitor_enabled = *on;
                                cx.notify()
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        self.dialog_action("monitor-cancel", "取消", false, cx, |app, cx| {
                            app.features.ops.detail.monitor_form = false;
                            cx.notify()
                        }),
                    )
                    .child(self.dialog_action(
                        "monitor-save",
                        "保存",
                        true,
                        cx,
                        Self::save_monitor,
                    )),
            )
    }
    fn save_monitor(&mut self, cx: &mut Context<Self>) {
        let f = &self.features.forms;
        let mut issues = vec![];
        if !url::Url::parse(f.monitor_url.trim())
            .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host().is_some())
        {
            issues.push((
                InputId::MonitorUrl,
                "请输入完整地址，例如 https://example.com/health",
            ))
        }
        let mut number = |id, s: &str, lo, hi, hint| match s.trim().parse::<u32>() {
            Ok(v) if (lo..=hi).contains(&v) => v,
            _ => {
                issues.push((id, hint));
                0
            }
        };
        let interval = number(
            InputId::MonitorInterval,
            &f.monitor_interval,
            10,
            86400,
            "请输入 10–86400 秒",
        );
        let timeout = number(
            InputId::MonitorTimeout,
            &f.monitor_timeout,
            1,
            300,
            "请输入 1–300 秒",
        );
        let retries = number(
            InputId::MonitorRetries,
            &f.monitor_retries,
            1,
            100,
            "请输入 1–100 次",
        );
        if !self.validate_fields(issues, cx) {
            return;
        }
        let f = &self.features.forms;
        let url = f.monitor_url.trim();
        let ui = &self.features.ops.detail;
        let id = ui.monitor_edit.clone().unwrap_or_else(|| new_id("monitor"));
        let mut monitor = Monitor {
            id: id.clone(),
            name: if f.monitor_name.trim().is_empty() {
                url.into()
            } else {
                f.monitor_name.trim().into()
            },
            url: url.into(),
            keyword: f.monitor_keyword.trim().into(),
            interval_sec: interval.clamp(10, 86400),
            timeout_sec: timeout.clamp(1, 300),
            retries: retries.clamp(1, 100),
            notify: ui.monitor_notify,
            enabled: ui.monitor_enabled,
            ..Default::default()
        };
        if let Some(existing) = self.state.monitors.iter_mut().find(|m| m.id == id) {
            if existing.url == monitor.url {
                monitor.samples = std::mem::take(&mut existing.samples);
            }
            *existing = monitor
        } else {
            self.state.monitors.push(monitor)
        }
        self.features.ops.detail.monitor_form = false;
        self.services.next_checks.remove(&id);
        self.persist();
        self.monitor_tick(cx);
        cx.notify()
    }

    pub(in crate::app) fn alert_form(&self, dialog: Dialog, cx: &mut Context<Self>) -> Dialog {
        let feishu = self.features.ops.detail.alert_feishu;
        let form = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(self.ops_field("名称 *", InputId::AlertName, "运维群", cx))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .items_center()
                    .child(crate::ui::form::label("类型"))
                    .child(
                        crate::ui::form::radio("feishu")
                            .label("飞书机器人")
                            .checked(feishu)
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.features.ops.detail.alert_feishu = true;
                                cx.notify()
                            })),
                    )
                    .child(
                        crate::ui::form::radio("webhook")
                            .label("自定义 Webhook")
                            .checked(!feishu)
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.features.ops.detail.alert_feishu = false;
                                cx.notify()
                            })),
                    ),
            )
            .child(self.ops_field("Webhook 地址 *", InputId::AlertUrl, "https://", cx));
        let footer = DialogFooter::new()
            .when(self.state.monitor_channel.is_some(), |s| {
                s.child(
                    self.dialog_action("channel-delete", "删除", false, cx, |app, cx| {
                        app.state.monitor_channel = None;
                        for m in &mut app.state.monitors {
                            m.notify = false
                        }
                        app.features.ops.detail.alert_form = false;
                        app.features.forms.alert_url.clear();
                        app.persist();
                        cx.notify()
                    }),
                )
            })
            .child(div().flex_1())
            .child(
                self.dialog_action("channel-cancel", "取消", false, cx, |app, cx| {
                    app.features.ops.detail.alert_form = false;
                    app.features.forms.alert_url.clear();
                    cx.notify()
                }),
            )
            .child(
                self.dialog_action("channel-save", "保存", true, cx, |app, cx| {
                    let f = &app.features.forms;
                    let mut issues = Vec::new();
                    if f.alert_name.trim().is_empty() {
                        issues.push((InputId::AlertName, "请填写通知名称"));
                    }
                    if !url::Url::parse(f.alert_url.trim())
                        .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host().is_some())
                    {
                        issues.push((InputId::AlertUrl, "请输入完整的 HTTP 或 HTTPS 地址"));
                    }
                    if !app.validate_fields(issues, cx) {
                        return;
                    }
                    let f = &app.features.forms;
                    if app
                        .state
                        .monitor_channel
                        .as_ref()
                        .is_some_and(|c| c.password != f.alert_url.trim())
                    {
                        for m in &mut app.state.monitors {
                            m.notify = false
                        }
                    }
                    app.state.monitor_channel = Some(ServiceLogin {
                        username: f.alert_name.trim().into(),
                        password: f.alert_url.trim().into(),
                    });
                    app.state.monitor_feishu = app.features.ops.detail.alert_feishu;
                    app.features.ops.detail.alert_form = false;
                    app.features.forms.alert_url.clear();
                    app.persist();
                    app.set_toast("通知已保存，请在监控任务中选择通道", cx)
                }),
            );
        dialog
            .title("通知设置")
            .description(
                "飞书填机器人 Webhook。自定义 Webhook 会收到监控名称、地址、状态、消息和时间。",
            )
            .w(px(560.))
            .child(form)
            .footer(footer)
    }

    pub(super) fn deliver_alert(&self, monitor: &Monitor, cx: &mut Context<Self>) {
        if !monitor.notify {
            return;
        }
        let Some(channel) = &self.state.monitor_channel else {
            return;
        };
        let url = channel.password.clone();
        let monitor = monitor.clone();
        let feishu = self.state.monitor_feishu;
        let job = cx.background_spawn(async move { super::send_alert(&monitor, &url, feishu) });
        cx.spawn(async move |this, cx| {
            let response = job.await;
            if !matches!(response.status, Some(200..=299)) || response.error.is_some() {
                let _ = this.update(cx, |app, cx| {
                    app.set_toast("监控通知发送失败，请检查通道设置", cx)
                });
            }
        })
        .detach();
    }

    pub(super) fn tunnel_workspace(&self, cx: &mut Context<Self>) -> AnyElement {
        let ops = &self.features.ops;
        let detail = &ops.detail;
        let running = ops.tunnel_running || ops.tunnel_starting;
        let rows = self
            .state
            .tunnels
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let active = detail.active_tunnel.as_ref() == Some(&t.name);
                let live = active && running;
                let url = ops.tunnel_public_url.clone();
                ws::panel()
                    .flex_row()
                    .flex_none()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(14.))
                    .child(ws::well(36.).child(symbol("GitNetwork", 18., accent_ink())))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap(px(4.))
                            .min_w(px(0.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(WEIGHT_SEMIBOLD)
                                    .child(t.name.clone()),
                            )
                            .child(
                                cell(
                                    if live && !url.is_empty() {
                                        url.clone()
                                    } else {
                                        t.url.clone()
                                    },
                                    0.,
                                )
                                .text_size(px(12.))
                                .text_color(fg_muted()),
                            ),
                    )
                    .child(if live {
                        if ops.tunnel_starting {
                            "启动中"
                        } else {
                            "运行中"
                        }
                    } else {
                        "已停止"
                    })
                    .when(live && !url.is_empty(), |s| {
                        s.child(self.action(
                            format!("copy-url-{i}"),
                            "复制地址",
                            false,
                            cx,
                            move |_, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()))
                            },
                        ))
                    })
                    .child(self.action(
                        format!("start-tunnel-{i}"),
                        if live { "停止" } else { "启动" },
                        false,
                        cx,
                        move |app, cx| {
                            if !live {
                                app.start_tunnel(i, cx)
                            } else {
                                app.tunnel_toggle(cx)
                            }
                        },
                    ))
                    .when(!live, |s| {
                        s.child(self.action(
                            format!("edit-tunnel-{i}"),
                            "编辑",
                            false,
                            cx,
                            move |app, cx| app.open_tunnel(Some(i), cx),
                        ))
                        .child(self.action(
                            format!("delete-tunnel-{i}"),
                            "删除",
                            false,
                            cx,
                            move |app, cx| {
                                if i < app.state.tunnels.len() {
                                    app.state.tunnels.remove(i);
                                    app.persist();
                                    cx.notify()
                                }
                            },
                        ))
                    })
            })
            .collect::<Vec<_>>();
        // 连接操作固定在列表上方。说明占用剩余宽度，长文案换行不挤压新建按钮。
        let help = "将本机端口映射到公网 HTTPS 地址，用于调试 Webhook 或远程演示。";
        let hint = "新建后自动启动连接，并为本地端口分配公网 HTTPS 地址。";
        ws::document()
            .relative()
            .py(px(14.))
            .px(px(16.))
            .gap(px(14.))
            .text_size(px(13.))
            .text_color(fg_color())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .flex_none()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .flex_1()
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(WEIGHT_SEMIBOLD)
                                    .child("内网穿透"),
                            )
                            .child(div().text_color(fg_secondary()).child(help)),
                    )
                    .child(
                        self.action("tunnel-new", "新建连接", true, cx, |app, cx| {
                            app.open_tunnel(None, cx)
                        })
                        .flex_none(),
                    ),
            )
            .when(rows.is_empty(), |s| s.child(empty(5, "暂无穿透连接", hint)))
            .when(!rows.is_empty(), |s| {
                s.child(
                    div()
                        .id("tunnel-list")
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .flex_1()
                        .min_h(px(0.))
                        .overflow_y_scroll()
                        .children(rows)
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(fg_muted())
                                .child(ops.tunnel_output.clone()),
                        ),
                )
            })
            .into_any_element()
    }
    pub(in crate::app) fn tunnel_form(&self, dialog: Dialog, cx: &mut Context<Self>) -> Dialog {
        let detail = &self.features.ops.detail;
        dialog
            .w(px(560.))
            .title(if detail.tunnel_edit.is_some() {
                "编辑穿透"
            } else {
                "创建公网穿透"
            })
            .description("创建并启动将通过 cloudflared 公开本地服务。")
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(self.ops_field("名称", InputId::TunnelName, "例如 本地网站", cx))
                    .child(self.ops_field("本地端口或地址", InputId::TunnelUrl, "8080", cx))
                    .child(self.ops_field(
                        "Cloudflare Tunnel Token（可选）",
                        InputId::TunnelToken,
                        "留空使用随机域名",
                        cx,
                    )),
            )
            .footer(
                DialogFooter::new()
                    .child(
                        self.dialog_action("cancel-tunnel", "取消", false, cx, |app, cx| {
                            app.features.ops.detail.tunnel_form = false;
                            app.features.forms.tunnel_token.clear();
                            cx.notify()
                        }),
                    )
                    .child(self.dialog_action(
                        "save-tunnel",
                        if detail.tunnel_edit.is_some() {
                            "保存"
                        } else {
                            "创建并启动"
                        },
                        true,
                        cx,
                        Self::save_tunnel,
                    )),
            )
    }
    pub(in crate::app) fn open_tunnel(&mut self, i: Option<usize>, cx: &mut Context<Self>) {
        let draft = i
            .and_then(|n| self.state.tunnels.get(n))
            .cloned()
            .unwrap_or_default();
        let f = &mut self.features.forms;
        f.tunnel_name = draft.name;
        f.tunnel_url = draft.url;
        f.tunnel_token = draft.token;
        self.features.ops.detail.tunnel_form = true;
        self.features.ops.detail.tunnel_edit = i;
        cx.notify()
    }
    fn save_tunnel(&mut self, cx: &mut Context<Self>) {
        let f = &self.features.forms;
        let name = f.tunnel_name.trim().to_string();
        let mut url = f.tunnel_url.trim().to_string();
        let token = f.tunnel_token.trim().to_string();
        if let Ok(port) = url.parse::<u16>()
            && port > 0
        {
            url = format!("http://127.0.0.1:{port}")
        }
        if name.is_empty()
            || token.is_empty()
                && !url::Url::parse(&url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
        {
            self.set_toast("请填写名称和本地端口或地址", cx);
            return;
        }
        let index = self.features.ops.detail.tunnel_edit;
        if self
            .state
            .tunnels
            .iter()
            .enumerate()
            .any(|(i, p)| Some(i) != index && p.name == name)
        {
            self.set_toast("名称已存在", cx);
            return;
        }
        let row = TunnelProfile { name, url, token };
        self.features.ops.detail.tunnel_form = false;
        self.features.forms.tunnel_token.clear();
        if let Some(i) = index {
            self.state.tunnels[i] = row
        } else {
            self.state.tunnels.push(row);
            self.start_tunnel(self.state.tunnels.len() - 1, cx)
        }
        self.persist();
        cx.notify()
    }
    pub(in crate::app) fn start_tunnel(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.features.ops.tunnel_starting || self.features.ops.tunnel_running {
            self.set_toast("请先停止正在运行的穿透连接", cx);
            return;
        }
        let Some(tunnel) = self.state.tunnels.get(i) else {
            return;
        };
        self.features.ops.detail.active_tunnel = Some(tunnel.name.clone());
        self.features.forms.tunnel_url = tunnel.url.clone();
        self.features.forms.tunnel_token = tunnel.token.clone();
        self.tunnel_toggle(cx);
        self.features.forms.tunnel_token.clear();
    }
}
