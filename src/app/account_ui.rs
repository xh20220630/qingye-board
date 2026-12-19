use super::{GxboardApp, Route, state::InputId};
use crate::{
    accounts::{self, Request},
    store::Account,
    theme::*,
};
use gpui::{prelude::*, *};

impl GxboardApp {
    pub(super) fn clear_credentials(&mut self) {
        self.features.forms.account_password.clear();
        self.features.forms.account_code.clear();
    }
    pub(super) fn close_profile(&mut self, cx: &mut Context<Self>) {
        self.clear_credentials();
        self.features.home.account = false;
        cx.notify();
    }
    pub(super) fn account_action(&mut self, action: &'static str, cx: &mut Context<Self>) {
        if self.features.home.account_busy {
            return;
        }
        let current = &self.state.account;
        let login = matches!(action, "register" | "login");
        if login != current.token.is_empty() {
            return;
        }
        let form = &self.features.forms;
        let endpoint = if login {
            form.account_endpoint
                .trim()
                .trim_end_matches('/')
                .to_owned()
        } else {
            current.endpoint.clone()
        };
        let mut req = Request {
            action: action.into(),
            ..Default::default()
        };
        if login {
            req.name = form.account_name.trim().to_owned();
            req.password = form.account_password.clone();
        } else {
            req.token = current.token.clone();
            if action == "redeem" {
                req.code = form.account_code.trim().to_string()
            }
            if action == "push" {
                req.notes = self.state.notes.clone();
                req.revision = current.revision;
            }
        }
        self.clear_credentials();
        self.features.home.account_busy = true;
        self.features.home.account_notice = "正在处理…".into();
        cx.notify();
        let job = cx.background_spawn(async move {
            let reply = accounts::send(&endpoint, req);
            (endpoint, reply)
        });
        cx.spawn(async move |this, cx| {
            let (endpoint, result) = job.await;
            let _ = this.update(cx, |app, cx| {
                app.features.home.account_busy = false;
                let state = &mut app.state.account;
                let message = if action == "logout" {
                    state.token.clear();
                    state.expires = 0;
                    state.payments = false;
                    state.revision = 0;
                    if result.is_ok() {
                        "已退出登录"
                    } else {
                        "已清除本机登录，服务端暂时无法注销会话"
                    }
                    .into()
                } else {
                    match result {
                        Err(e) => e.chars().take(110).collect(),
                        Ok(reply) => {
                            if login {
                                *state = Account {
                                    endpoint,
                                    name: reply.name,
                                    token: reply.token,
                                    ..Default::default()
                                };
                                app.features.forms.account_name = state.name.clone();
                                app.features.forms.account_endpoint = state.endpoint.clone();
                            }
                            state.expires = reply.expires;
                            state.payments = reply.payments;
                            match action {
                                "pull" => {
                                    if let Some(notes) = reply.notes {
                                        let (added, conflicts) =
                                            super::storage::merge(&mut app.state.notes, notes);
                                        state.revision = reply.revision;
                                        format!(
                                            "已合并 {added} 条笔记，保留 {conflicts} 条冲突副本"
                                        )
                                    } else {
                                        "服务端未返回笔记".into()
                                    }
                                }
                                "push" => {
                                    state.revision = reply.revision;
                                    format!("已上传已保存的笔记 · 第 {} 版", state.revision)
                                }
                                "redeem" | "verify" => "会员有效期已更新".into(),
                                "checkout" => {
                                    if reply
                                        .checkout_url
                                        .starts_with("https://checkout.stripe.com/")
                                    {
                                        cx.open_url(&reply.checkout_url);
                                        "完成支付后，请点击核对付款".into()
                                    } else {
                                        "收银台地址无效".into()
                                    }
                                }
                                "me" => "已刷新会员状态".into(),
                                _ => "已登录，首次同步请先拉取合并".into(),
                            }
                        }
                    }
                };
                app.features.home.account_notice = message;
                app.persist();
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn account_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let a = &self.state.account;
        let ui = &self.features.home;
        let signed = !a.token.is_empty();
        let membership = if a.expires > chrono::Utc::now().timestamp() {
            let date = chrono::DateTime::from_timestamp(a.expires, 0)
                .map(|d| {
                    d.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d")
                        .to_string()
                })
                .unwrap_or_default();
            format!("会员至 {date}  ·  2 MiB")
        } else {
            "普通账号  ·  256 KiB".into()
        };
        let button =
            |id: &'static str, label: &'static str, primary: bool, cx: &mut Context<Self>| {
                use gpui_component::Disableable;
                self.action(id, label, primary, cx, move |app, cx| {
                    app.account_action(id, cx)
                })
                .disabled(ui.account_busy)
            };
        let row = || div().w_full().flex().items_center().gap(px(8.));
        let second = || div().text_size(px(12.)).text_color(fg_secondary());
        let content = if !signed {
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .w_full()
                .child(
                    second().child("GXboard 独立账号 · 服务地址留空时，数据只保存在这台电脑上。"),
                )
                .child(self.input_box(
                    InputId::AccountEndpoint,
                    "自托管服务地址  https://…（选填）",
                    cx,
                ))
                .child(
                    row()
                        .child(div().flex_1().child(self.input_box(
                            InputId::AccountName,
                            "账号（至少 3 个字符）",
                            cx,
                        )))
                        .child(div().flex_1().child(self.input_box(
                            InputId::AccountPassword,
                            "密码（至少 10 个字符）",
                            cx,
                        ))),
                )
                .child(row().child(button("login", "登录", true, cx)).child(button(
                    "register",
                    "注册并登录",
                    false,
                    cx,
                )))
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .w_full()
                .child(
                    row()
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .font_weight(WEIGHT_SEMIBOLD)
                                .child(a.name.clone()),
                        )
                        .child(second().child(membership))
                        .child(button("me", "刷新", false, cx))
                        .child(button("logout", "退出", false, cx)),
                )
                .child(second().truncate().child(if a.endpoint.is_empty() {
                    "本机存储 · 仅同步已保存的笔记".into()
                } else {
                    format!("笔记同步 · {}", a.endpoint)
                }))
                .child(
                    row()
                        .child(button("pull", "拉取合并", true, cx))
                        .child(button("push", "上传笔记", false, cx))
                        .child(second().child(format!(
                            "本机 {} 条 · 已同步至第 {} 版",
                            self.state.notes.len(),
                            a.revision
                        ))),
                )
                .child(
                    row()
                        .child(div().flex_1().child(self.input_box(
                            InputId::AccountCode,
                            "一次性会员兑换码",
                            cx,
                        )))
                        .child(button("redeem", "兑换", false, cx)),
                )
                .when(a.payments, |d| {
                    d.child(
                        row()
                            .child(button("checkout", "购买 30 天会员", false, cx))
                            .child(button("verify", "核对付款", false, cx)),
                    )
                })
        };
        div()
            .id("account-shade")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000066))
            .on_click(cx.listener(|a, _, _, cx| a.close_profile(cx)))
            .child(
                div()
                    .id("account-panel")
                    .relative()
                    .occlude()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .w(px(490.))
                    .max_w(relative(0.96))
                    .max_h(relative(0.94))
                    .overflow_y_scroll()
                    .p(px(25.))
                    .rounded(px(14.))
                    .bg(surface_color())
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(15.))
                    .child(
                        row()
                            .child(super::studio::glyph(36.))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(19.))
                                    .font_weight(WEIGHT_BOLD)
                                    .child("个人空间"),
                            )
                            .child(
                                crate::app::studio::mini("account-dismiss", "x", "关闭个人空间")
                                    .on_click(cx.listener(|app, _, _, cx| app.close_profile(cx))),
                            ),
                    )
                    .child(
                        row()
                            .child(div().flex_1().child(self.input_box(
                                InputId::DisplayName,
                                "工作台称呼，默认使用开发者",
                                cx,
                            )))
                            .child(self.action(
                                "profile-save",
                                "保存称呼",
                                false,
                                cx,
                                |a, cx| {
                                    a.state.settings.display_name = a
                                        .features
                                        .forms
                                        .display_name
                                        .trim()
                                        .chars()
                                        .take(18)
                                        .collect();
                                    a.close_profile(cx);
                                    a.persist()
                                },
                            )),
                    )
                    .child(div().w_full().h(px(1.)).bg(border()))
                    .child(content)
                    .child(
                        row()
                            .child(
                                second()
                                    .flex_1()
                                    .line_height(px(18.))
                                    .child(ui.account_notice.clone()),
                            )
                            .child(self.action(
                                "profile-cloud",
                                "WebDAV 设置",
                                false,
                                cx,
                                |app, cx| {
                                    app.close_profile(cx);
                                    app.go(Route::Tools, cx);
                                    app.pick_tool(1, cx);
                                    app.features.notes.storage_visible = true
                                },
                            )),
                    ),
            )
            .into_any_element()
    }
}
