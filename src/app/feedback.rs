use super::{GxboardApp, kit_icon, state::InputId};
use crate::theme::*;
use gpui::{prelude::*, *};

pub(super) fn notice(
    error: bool,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
) -> Div {
    // 蓝色用于说明，红色用于错误，避免选择红色强调色后普通提示看起来像失败。
    let color = if error { danger_text() } else { tone(0) };
    div()
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(8.))
        .border_1()
        .border_color(color.opacity(0.32))
        .bg(color.opacity(0.07))
        .child(kit_icon(if error { "circle-alert" } else { "info" }, 17., color).flex_none())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .text_size(px(13.))
                .text_color(fg_secondary())
                .child(
                    div()
                        .font_weight(WEIGHT_SEMIBOLD)
                        .text_size(px(14.))
                        .text_color(if error { color } else { fg_color() })
                        .child(title.into()),
                )
                .child(description.into()),
        )
}

pub(super) fn connection_hint(error: &str) -> &'static str {
    let e = error.to_lowercase();
    if ["refused", "10061", "拒绝连接", "积极拒绝"]
        .iter()
        .any(|t| e.contains(t))
    {
        "连接被拒绝。请检查主机、端口和服务是否已启动。"
    } else if [
        "password",
        "authenticat",
        "access denied",
        "permission denied",
        "认证",
        "权限",
    ]
    .iter()
    .any(|t| e.contains(t))
    {
        "身份验证或访问被拒绝。请核对用户名、密码或私钥及访问权限。"
    } else if ["timeout", "timed out", "超时", "10060"]
        .iter()
        .any(|t| e.contains(t))
    {
        "连接超时。请确认网络、代理、隧道和防火墙设置。"
    } else if ["resolve", "dns", "11001", "解析", "主机名"]
        .iter()
        .any(|t| e.contains(t))
    {
        "找不到主机。请核对地址和名称解析配置。"
    } else if e.contains("certificate") || e.contains("tls") {
        "安全连接失败。请检查证书、域名和系统时间。"
    } else {
        "请核对连接配置、请求内容和访问权限，展开详情查看具体原因。"
    }
}
pub(super) fn highlight(value: &str, query: &str) -> StyledText {
    let base = StyledText::new(value.to_owned());
    if query.trim().is_empty() {
        return base;
    }
    let Ok(pattern) = regex::RegexBuilder::new(&regex::escape(query.trim()))
        .case_insensitive(true)
        .build()
    else {
        return base;
    };
    base.with_highlights(pattern.find_iter(value).map(|m| {
        (
            m.range(),
            HighlightStyle {
                background_color: Some(accent_color().opacity(0.21).into()),
                color: Some(fg_color().into()),
                font_weight: Some(WEIGHT_BOLD),
                ..Default::default()
            },
        )
    }))
}
impl GxboardApp {
    pub(super) fn validate_fields(
        &mut self,
        issues: Vec<(InputId, &'static str)>,
        cx: &mut Context<Self>,
    ) -> bool {
        let first = issues.first().map(|v| v.0);
        self.features.issues = issues;
        if let Some(id) = first {
            self.features.active_input = Some(id);
            cx.notify();
        }
        first.is_none()
    }
}
