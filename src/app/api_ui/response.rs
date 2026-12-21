use super::*;

// 响应展示与预览共用高亮规则。断言与状态码只在实际会话内判断。
use crate::ui::request::response_text;

// 服务端状态与本地脚本分别显示。任一断言失败就突出失败，同时保留真实状态码。
fn response_badge(status: u16, checks: Option<(bool, usize)>) -> (String, Rgba) {
    if let Some((false, _)) = checks {
        return (format!("HTTP {status} · 校验失败"), danger_text());
    }
    let (label, color) = match status {
        200..=299 => ("成功", success_text_color()),
        300..=399 => ("重定向", warning_text()),
        400..=499 => ("请求错误", danger_text()),
        500.. => ("服务异常", danger_text()),
        _ => ("响应", fg_secondary()),
    };
    (format!("{status} {label}"), color)
}

fn hex_view(data: &[u8]) -> String {
    data.chunks(16)
        .enumerate()
        .map(|(i, row)| {
            let bytes = row
                .iter()
                .map(|x| format!("{x:02X}"))
                .collect::<Vec<_>>()
                .join(" ");
            format!("{:08X}  {bytes}", i * 16)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl GxboardApp {
    pub(super) fn render_api_response(&self, cx: &mut Context<Self>) -> AnyElement {
        let api = &self.features.api;
        let wb = &api.workbench;
        let panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(240.))
            .bg(surface_color())
            .text_color(fg_color());
        if api.status.is_none() || api.error.is_some() {
            return panel
                .child(
                    div()
                        .flex_none()
                        .h(px(33.))
                        .flex()
                        .items_center()
                        .px(px(16.))
                        .border_b_1()
                        .border_color(border())
                        .text_size(px(13.))
                        .font_weight(WEIGHT_SEMIBOLD)
                        .child("响应"),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .id("api-empty")
                        .overflow_y_scroll()
                        .items_center()
                        .when(api.error.is_none(), |s| s.justify_center())
                        .text_color(fg_secondary())
                        .p(px(16.))
                        .text_size(px(12.))
                        .when(!self.features.panes.short && api.error.is_none(), |s| {
                            // 只有待发送时展示插画，错误仍使用警告图标并保留原文。
                            s.child(
                                crate::ui::art::FLIGHT
                                    .image()
                                    .w(px(134.))
                                    .h(px(84.))
                                    .flex_none(),
                            )
                        })
                        .when(api.error.is_some(), |s| {
                            s.child(crate::app::kit_icon("circle-alert", 22., danger_text()))
                        })
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(WEIGHT_BOLD)
                                .text_color(if api.error.is_some() {
                                    danger_text()
                                } else {
                                    fg_color()
                                })
                                .child(if api.error.is_some() {
                                    if api.error.as_ref().is_some_and(|e| {
                                        e.contains("timed out") || e.contains("curl: (28)")
                                    }) {
                                        "请求超时"
                                    } else {
                                        "请求失败"
                                    }
                                } else if api.sending {
                                    "正在发送请求…"
                                } else {
                                    "等待发送请求"
                                }),
                        )
                        .when_some(api.error.clone(), |s, e| s.child(e))
                        .when(!api.sending && api.error.is_none(), |s| {
                            s.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .child("输入 URL 或粘贴 cURL，在地址栏按")
                                    .child(
                                        div()
                                            .px(px(4.))
                                            .py(px(1.))
                                            .rounded(px(4.))
                                            .border_1()
                                            .border_color(border())
                                            .bg(inset_color())
                                            .text_size(px(11.))
                                            .font_family(MONO)
                                            .child("Enter"),
                                    )
                                    .child("发送"),
                            )
                        }),
                )
                .into_any_element();
        }
        let status = api.status.unwrap_or(0);
        let checks = wb.current().check_result;
        let (badge, tint) = response_badge(status, checks);
        let head = api
            .response_headers
            .trim()
            .rsplit("\r\n\r\n")
            .next()
            .unwrap_or_default();
        let count = head.lines().skip(1).count();
        let version = head.split_whitespace().next().unwrap_or("").to_string();
        let json = serde_json::from_str::<serde_json::Value>(&api.response_body).ok();
        let media = head
            .lines()
            .filter_map(|v| v.split_once(':'))
            .find(|v| v.0.eq_ignore_ascii_case("content-type"))
            .map(|v| v.1.split(';').next().unwrap_or("").trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("未声明类型");
        let fallback = wb.response_tab == 1 && wb.view == 0 && json.is_none();
        let text = match wb.response_tab {
            0 => head.to_string(),
            4 => {
                if wb.current().script_log.is_empty() {
                    "暂无输出，可使用 console.log() 或 pm.test() 记录结果".to_string()
                } else {
                    wb.current().script_log.clone()
                }
            }
            2 => head
                .lines()
                .filter(|s| s.to_ascii_lowercase().starts_with("set-cookie:"))
                .collect::<Vec<_>>()
                .join("\n"),
            3 => format!(
                "响应耗时   {} ms\n响应大小   {} B\n响应头      {} 个\nHTTP 版本  {version}",
                api.elapsed_ms.unwrap_or_default(),
                api.response_body.len(),
                count
            ),
            _ => match wb.view {
                0 if json.is_some() => serde_json::to_string_pretty(&json).unwrap_or_default(),
                2 => hex_view(api.response_body.as_bytes()),
                _ => api.response_body.clone(),
            },
        };
        let copy = text.clone();
        let text = if wb.show_search && !wb.search.is_empty() {
            let search = wb.search.to_lowercase();
            text.lines()
                .filter(|line| line.to_lowercase().contains(&search))
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            text
        };
        panel
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .px(px(8.))
                    .h(px(36.))
                    .border_b_1()
                    .border_color(border())
                    .text_size(px(12.))
                    .child(
                        div().flex_1().min_w_0().child(
                            crate::app::tabs(
                                "response-tabs",
                                wb.response_tab,
                                [
                                    format!("响应头 ({count})"),
                                    "响应体".into(),
                                    "Set-Cookies".into(),
                                    "性能".into(),
                                    "脚本日志".into(),
                                ],
                                cx,
                                |a, i, _| a.features.api.workbench.response_tab = i,
                            )
                            .menu(true),
                        ),
                    )
                    .when(self.features.panes.compact != Some(true), |s| {
                        s.child(div().text_color(fg_muted()).child(version))
                    })
                    // 状态合并 HTTP 结果与断言结果，和工作区预览共用同一种图标与文字布局。
                    .child(crate::ui::workspace::status(
                        badge,
                        tint,
                        (200..300).contains(&status) && !matches!(checks, Some((false, _))),
                    ))
                    .when_some(
                        checks.filter(|r| r.0 && self.features.panes.compact != Some(true)),
                        |s, (_, count)| {
                            s.child(
                                div()
                                    .text_color(success_text_color())
                                    .child(format!("通过 {count} 条断言")),
                            )
                        },
                    )
                    .child(div().mx(px(6.)).h(px(15.)).w(px(1.)).bg(border()))
                    .child(format!("{} ms", api.elapsed_ms.unwrap_or_default()))
                    .when(self.features.panes.compact != Some(true), |s| {
                        s.child(format!(" · {} B", api.response_body.len()))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .h(px(36.))
                    .border_b_1()
                    .border_color(border())
                    .gap(px(6.))
                    .items_center()
                    .px(px(12.))
                    .when(wb.response_tab == 1, |s| {
                        s.child(div().w(px(202.)).child(crate::app::section_tabs(
                            "response-format",
                            wb.view,
                            [if fallback { "自动" } else { "JSON" }, "原始", "Hex"],
                            cx,
                            |a, i, _| a.features.api.workbench.view = i,
                        )))
                    })
                    .child(div().flex_1())
                    .when(wb.current().sent.is_some(), |s| {
                        s.child(self.action(
                            "sent-review",
                            "已发送请求",
                            false,
                            cx,
                            |a, cx| a.review_request(false, None, true, cx),
                        ))
                    })
                    .child(self.action(
                        "search-response",
                        "搜索",
                        wb.show_search,
                        cx,
                        |app, cx| {
                            app.features.api.workbench.show_search =
                                !app.features.api.workbench.show_search;
                            cx.notify()
                        },
                    ))
                    .child(self.api_icon_button(
                        // 复制内容仍由当前视图决定，图标和提示由统一控件提供。
                        RequestTool::CopyResponse,
                        cx,
                        move |a, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                            a.set_toast("已复制响应", cx)
                        },
                    )),
            )
            .when(wb.response_tab == 1, |s| {
                s.child(
                    div()
                        .flex_none()
                        .px_3()
                        .py_1()
                        .bg(inset_color())
                        .text_color(if fallback {
                            warning_text()
                        } else {
                            fg_secondary()
                        })
                        .text_size(px(13.))
                        .child(format!(
                            "{} · {}",
                            media,
                            if fallback {
                                if api.response_body.is_empty() {
                                    "响应体为空"
                                } else {
                                    "内容无法解析为 JSON，已回退到原始文本"
                                }
                            } else if wb.view == 0 {
                                "JSON 格式化"
                            } else if wb.view == 1 {
                                "原始文本"
                            } else {
                                "十六进制"
                            }
                        )),
                )
            })
            .when(wb.show_search, |s| {
                s.child(self.api_field(Cell::Search, "搜索响应内容", cx))
            })
            .child(
                div()
                    .id("api-response-body")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_scroll()
                    .p(px(14.))
                    .mx(px(11.))
                    .mb(px(10.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(border_soft())
                    .bg(inset_color())
                    .font_family(MONO)
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .when(wb.response_tab == 4 && checks.is_some_and(|r| !r.0), |s| {
                        s.text_color(danger_text())
                    })
                    .child(response_text(
                        text,
                        wb.response_tab == 1 && wb.view == 0 && json.is_some(),
                    )),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{danger_text, response_badge, response_text};

    #[test]
    fn http_success_never_masks_an_assertion_failure() {
        let (label, color) = response_badge(200, Some((false, 1)));
        assert!(label.contains("200") && label.contains("失败") && !label.contains("成功"));
        assert_eq!(color, danger_text());
        assert_eq!(response_badge(204, None).0, "204 成功");
        assert_eq!(response_badge(500, Some((true, 2))).1, danger_text());
    }

    #[test]
    fn response_highlights_accept_mixed_scripts_and_long_strings() {
        // 多字节字符和引号转义不能切断高亮的 UTF-8 范围，长响应直接回退到纯文本。
        for value in [
            serde_json::json!({"标题":"发布清单","items":[-1.5,true,null,"‘青也’"]}),
            serde_json::json!("中文".repeat(32000)),
        ] {
            let text = serde_json::to_string_pretty(&value).unwrap();
            let _ = response_text(text, true);
        }
    }
}
