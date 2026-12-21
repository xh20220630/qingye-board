//! Loopback HTTP capture. CONNECT entries carry endpoint metadata only.
use super::{
    GxboardApp,
    api_ui::{fields::Cell, response::network_art},
    state::InputId,
};
use crate::{
    capture::{self, Flow},
    theme::*,
};
use gpui::{prelude::*, *};
use std::time::Duration;

const FILTERS: [&str; 18] = [
    "全部",
    "HTTP",
    "HTTPS",
    "HTTP/1",
    "HTTP/2",
    "JSON",
    "XML",
    "文本",
    "HTML",
    "JS",
    "图片",
    "媒体",
    "二进制",
    "1xx",
    "2xx",
    "3xx",
    "4xx",
    "5xx",
];

fn matches_filter(flow: &Flow, filter: usize) -> bool {
    let tls = flow.method == "CONNECT" || flow.url.starts_with("https://");
    let content = flow
        .response
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("content-type:"))
        .unwrap_or_default()
        .to_ascii_lowercase();
    match filter {
        1 => !tls,
        2 => tls,
        3 => flow
            .request
            .lines()
            .next()
            .is_some_and(|line| line.contains("HTTP/1")),
        4 => flow
            .request
            .lines()
            .next()
            .is_some_and(|line| line.contains("HTTP/2")),
        5 => content.contains("json"),
        6 => content.contains("xml"),
        7 => content.contains("text/plain"),
        8 => content.contains("html"),
        9 => content.contains("javascript"),
        10 => content.contains("image/"),
        11 => content.contains("audio/") || content.contains("video/"),
        12 => content.contains("octet-stream"),
        13..=17 => flow.status.starts_with(&(filter - 12).to_string()),
        _ => true,
    }
}

fn cell(label: impl Into<SharedString>, width: f32) -> Div {
    div()
        .when(width > 0., |s| s.flex_none().w(px(width)))
        .when(width == 0., |s| s.flex_1())
        .min_w(px(0.))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .child(label.into())
}

impl GxboardApp {
    pub(super) fn render_api_capture(&self, cx: &mut Context<Self>) -> AnyElement {
        let (running, flows, error) = capture::snapshot();
        let paused = running && capture::paused();
        let wb = &self.features.api.workbench;
        let query = self.features.forms.capture_search.trim().to_lowercase();
        let visible = flows
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, flow)| {
                matches_filter(flow, wb.filter)
                    && (query.is_empty()
                        || [
                            &flow.url,
                            &flow.method,
                            &flow.status,
                            &flow.request,
                            &flow.response,
                        ]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&query)))
            })
            .collect::<Vec<_>>();
        let port = if running {
            capture::port().to_string()
        } else {
            wb.port.clone()
        };
        let row_base = || {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(7.))
                .text_size(px(12.))
        };
        let rows =
            visible
                .iter()
                .enumerate()
                .map(|(i, &(index, f))| {
                    let good = f.status.parse::<u16>().is_ok_and(|s| s < 400);
                    let host = url::Url::parse(&f.url)
                        .ok()
                        .and_then(|u| u.host_str().map(String::from))
                        .unwrap_or_else(|| f.url.clone());
                    row_base()
                        .id(format!("flow-{index}"))
                        .cursor_pointer()
                        .bg(if wb.flow == Some(index) {
                            primary_soft()
                        } else if i % 2 == 0 {
                            surface_color()
                        } else {
                            inset_color()
                        })
                        .hover(|s| s.bg(primary_soft()))
                        .child(div().w(px(12.)).child(
                            div().size(px(8.)).rounded_full().bg(if good {
                                success_color()
                            } else {
                                rgb(0xef4444)
                            }),
                        ))
                        .child(cell((i + 1).to_string(), 42.))
                        .child(cell(
                            if f.method == "CONNECT" { "TLS" } else { "HTTP" },
                            36.,
                        ))
                        .child(
                            cell(f.method.clone(), 68.)
                                .text_color(super::api_ui::method_color(&f.method))
                                .font_weight(WEIGHT_SEMIBOLD),
                        )
                        .child(cell(f.url.clone(), 0.))
                        .child(cell("—", 120.))
                        .child(cell(f.status.clone(), 60.).text_color(if good {
                            success_color()
                        } else {
                            rgb(0xdc2626)
                        }))
                        .child(cell(host, 148.))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            let wb = &mut app.features.api.workbench;
                            wb.flow = if wb.flow == Some(index) {
                                None
                            } else {
                                Some(index)
                            };
                            cx.notify()
                        }))
                })
                .collect::<Vec<_>>();
        let header = row_base()
            .bg(inset_color())
            .font_weight(WEIGHT_SEMIBOLD)
            .text_color(fg_secondary())
            .border_b_1()
            .border_color(border())
            .children(
                [
                    ("", 12.),
                    ("#", 42.),
                    ("类型", 36.),
                    ("方法", 68.),
                    ("URL", 0.),
                    ("应用程序", 120.),
                    ("状态码", 60.),
                    ("主机", 148.),
                ]
                .into_iter()
                .map(|(label, w)| cell(label, w)),
            );
        let bar = div()
            .flex()
            .items_center()
            .flex_none()
            .gap(px(8.))
            .py(px(10.))
            .mb(px(8.))
            .border_b_1()
            .border_color(border())
            .text_size(px(13.))
            .child(div().size(px(10.)).rounded_full().bg(if paused {
                rgb(0xf59e0b)
            } else if running {
                rgb(0x22c55e)
            } else {
                rgb(0xc4c4c4)
            }))
            .child(div().font_weight(WEIGHT_SEMIBOLD).child(if paused {
                "已暂停"
            } else if running {
                "抓包中"
            } else {
                "未开启"
            }))
            .child(
                div()
                    .ml(px(4.))
                    .pl(px(12.))
                    .border_l_1()
                    .border_color(border())
                    .font_family(MONO)
                    .child(format!("127.0.0.1:{port}")),
            )
            .when(running, |s| {
                s.child(self.action(
                    "capture-pause",
                    if paused { "继续" } else { "暂停" },
                    false,
                    cx,
                    move |_, cx| {
                        capture::pause(!paused);
                        cx.notify()
                    },
                ))
            })
            .when(!running, |s| {
                s.child(
                    self.api_icon_button("edit-port", "CreateOutline", cx, |app, cx| {
                        let wb = &mut app.features.api.workbench;
                        wb.edit_port = !wb.edit_port;
                        cx.notify()
                    }),
                )
                .when(wb.edit_port, |s| {
                    s.child(
                        div()
                            .w(px(88.))
                            .child(self.api_field(Cell::Port, "端口", cx)),
                    )
                })
            })
            .child(div().flex_1())
            .child(
                self.action("capture-proxy", "系统代理", false, cx, |_, cx| {
                    cx.open_url("ms-settings:network-proxy")
                }),
            )
            .child(
                self.action("capture-ssl", "SSL 证书", false, cx, |app, cx| {
                    app.set_toast("HTTPS 仅转发连接，不解密请求内容", cx)
                }),
            )
            .child(self.action(
                "toggle-capture",
                if running {
                    "停止抓包"
                } else {
                    "开始抓包"
                },
                true,
                cx,
                move |app, cx| {
                    if running {
                        app.capture_stop(cx)
                    } else {
                        app.capture_start(cx)
                    }
                },
            ));
        let guide = div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .text_color(fg_secondary())
            .text_size(px(12.))
            .child(network_art(false))
            .child(
                div()
                    .font_weight(WEIGHT_BOLD)
                    .text_color(fg_color())
                    .text_size(px(15.))
                    .child(if !flows.is_empty() {
                        "没有匹配的请求"
                    } else if paused {
                        "抓包已暂停"
                    } else if running {
                        "等待网络请求"
                    } else {
                        "准备抓包"
                    }),
            )
            .child(if !flows.is_empty() {
                "清除筛选可查看全部请求"
            } else if paused {
                "点击地址旁的播放按钮继续抓包"
            } else if running {
                "通过代理的请求将在这里实时显示"
            } else {
                "点击右上角「开始抓包」，在这里查看请求与响应"
            })
            .when(!flows.is_empty(), |s| {
                s.child(
                    self.action("clear-filter", "清除筛选", false, cx, |app, cx| {
                        app.features.api.workbench.filter = 0;
                        app.features.forms.capture_search.clear();
                        cx.notify()
                    }),
                )
            });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .px(px(14.))
            .pb(px(10.))
            .text_color(fg_color())
            .bg(surface_color())
            .child(bar)
            .when_some(error, |s, e| {
                s.child(div().text_color(rgb(0xdc2626)).text_size(px(12.)).child(e))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .my(px(4.))
                    .flex_none()
                    .text_size(px(13.))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .child("请求列表")
                    .child(
                        div()
                            .rounded(px(5.))
                            .bg(primary_soft())
                            .px(px(6.))
                            .text_size(px(11.))
                            .font_family(MONO)
                            .child(visible.len().to_string()),
                    )
                    .child(self.api_icon_button(
                        "capture-clear",
                        "TrashOutline",
                        cx,
                        Self::capture_clear,
                    ))
                    .child(div().flex_1())
                    .child(div().w(px(380.)).child(self.input_box(
                        InputId::CaptureSearch,
                        "搜索网址、主机、方法…",
                        cx,
                    ))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .items_center()
                    .gap(px(2.))
                    .pt(px(4.))
                    .pb(px(9.))
                    .text_size(px(12.))
                    .text_color(fg_secondary())
                    .child(
                        super::section_tabs(
                            "capture-filters",
                            wb.filter,
                            FILTERS,
                            cx,
                            |a, i, _| {
                                a.features.api.workbench.filter = i;
                                a.features.api.workbench.flow = None;
                            },
                        )
                        .menu(true),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(border())
                    .rounded(px(8.))
                    .child(header)
                    .when(visible.is_empty(), |s| s.child(guide))
                    .when(!visible.is_empty(), |s| {
                        s.child(
                            div()
                                .id("capture-flow-list")
                                .overflow_y_scroll()
                                .flex_1()
                                .min_h(px(0.))
                                .flex()
                                .flex_col()
                                .children(rows),
                        )
                    }),
            )
            .when_some(wb.flow.and_then(|index| flows.get(index)), |s, f| {
                let detail = format!("{}\n\n{}", f.request, f.response);
                let copy = detail.clone();
                s.child(
                    div()
                        .flex()
                        .flex_col()
                        .mt(px(6.))
                        .h(relative(0.42))
                        .min_h(px(160.))
                        .border_1()
                        .border_color(border())
                        .rounded(px(8.))
                        .p(px(10.))
                        .gap(px(6.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(12.))
                                .child(cell(format!("{}  {}", f.method, f.url), 0.))
                                .child(format!("{} ms", f.elapsed_ms))
                                .child(self.action(
                                    "copy-flow",
                                    "复制",
                                    false,
                                    cx,
                                    move |_, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy.clone(),
                                        ))
                                    },
                                ))
                                .child(self.action(
                                    "close-flow",
                                    "关闭",
                                    false,
                                    cx,
                                    |app, cx| {
                                        app.features.api.workbench.flow = None;
                                        cx.notify()
                                    },
                                )),
                        )
                        .child(
                            div()
                                .id("flow-detail")
                                .flex_1()
                                .min_h(px(0.))
                                .overflow_scroll()
                                .font_family(MONO)
                                .text_size(px(12.))
                                .child(detail),
                        ),
                )
            })
            .into_any_element()
    }
    pub(super) fn capture_start(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self
            .features
            .api
            .workbench
            .port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|p| *p != 0)
        else {
            self.set_toast("请输入 1–65535 之间的端口", cx);
            return;
        };
        self.features.api.workbench.edit_port = false;
        capture::pause(false);
        match capture::start(port) {
            Ok(()) => {
                cx.notify();
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(500))
                            .await;
                        let alive = crate::capture::is_running();
                        let _ = this.update(cx, |_this, cx| cx.notify());
                        if !alive {
                            break;
                        }
                    }
                })
                .detach();
            }
            Err(error) => self.set_toast(format!("抓包启动失败：{error}"), cx),
        }
    }

    pub(super) fn capture_stop(&mut self, cx: &mut Context<Self>) {
        crate::capture::stop();
        self.set_toast("抓包代理已停止", cx);
        cx.notify();
    }

    pub(super) fn capture_clear(&mut self, cx: &mut Context<Self>) {
        crate::capture::clear();
        self.features.api.workbench.flow = None;
        cx.notify();
    }
}
