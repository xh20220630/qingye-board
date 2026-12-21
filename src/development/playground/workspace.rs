//! 组合示例仅展示真实的工作区部件。示例请求不产生网络访问，也不触发工作台的连接、持久化和后台任务。
use super::*;
use crate::ui::workspace as ws;
use gpui_component::tab::{Tab, TabBar};

/// 侧栏、页签和正文共同引用一组样本，不为预览复制正式客户端的状态机。
const REQUESTS: [(&str, &str, &str, &str); 4] = [
    (
        "GET",
        "用户详情",
        "users",
        "{\n  \"id\": 42,\n  \"name\": \"Qingye\",\n  \"active\": true\n}",
    ),
    (
        "GET",
        "订单列表",
        "orders",
        "[\n  { \"id\": 42, \"status\": \"paid\" }\n]",
    ),
    (
        "POST",
        "创建订单",
        "orders/create",
        "{\n  \"id\": 42,\n  \"created\": true\n}",
    ),
    ("GET", "服务状态", "status", "{\n  \"status\": \"ok\"\n}"),
];

pub(super) struct Sample {
    mode: usize,
    current: usize,
    history: bool,
    headers: bool,
    response_headers: bool,
    enabled: bool,
    search: Entity<InputState>,
    addresses: Vec<Entity<InputState>>,
    _search: Subscription,
}

impl Sample {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("搜索接口名称或路径"));
        let subscription = window.subscribe(&search, cx, |_, ev: &InputEvent, w, _| {
            if matches!(ev, InputEvent::Change) {
                w.refresh()
            }
        });
        let addresses = REQUESTS
            .iter()
            .map(|(_, _, path, _)| {
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .default_value(format!("https://api.example.com/{path}"))
                })
            })
            .collect();
        Self {
            mode: 0,
            current: 0,
            history: false,
            headers: false,
            response_headers: false,
            enabled: true,
            search,
            addresses,
            _search: subscription,
        }
    }

    fn collection(&self, compact: bool, cx: &mut Context<Playground>) -> Div {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut items = stack()
            .id("sample-list")
            .flex_1()
            .overflow_y_scroll()
            .gap(px(3.));
        let mut found = false;
        for offset in 0..REQUESTS.len() {
            let i = if self.history {
                REQUESTS.len() - 1 - offset
            } else {
                offset
            };
            let (method, title, path, _) = REQUESTS[i];
            if !format!("{title} {path}").to_lowercase().contains(&query) {
                continue;
            }
            found = true;
            items = items.child(
                ws::request_item(("sample-api-row", i), self.current == i, method, title).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.sample.current = i;
                        cx.notify()
                    }),
                ),
            );
        }
        ws::rail(if compact { 192. } else { 242. })
            .child(
                ws::heading("server", "接口管理")
                    .child(mini("sample-add", "plus", "新建请求").on_click(announce("新建请求"))),
            )
            .child(
                ui::segments(
                    "sample-lib",
                    usize::from(self.history),
                    ["接口集合", "请求历史"],
                )
                .on_click(cx.listener(|this, i: &usize, _, cx| {
                    this.sample.history = *i == 1;
                    cx.notify()
                })),
            )
            .child(form::Field::new(&self.search, "搜索接口").kind(form::Kind::Search))
            .child(
                div()
                    .px(px(7.))
                    .text_color(fg_muted())
                    .text_size(px(12.))
                    .child(if self.history {
                        "本次会话"
                    } else {
                        "工作台"
                    }),
            )
            .child(items.when(!found, |s| {
                s.child(div().p_3().text_color(fg_muted()).child("没有匹配的接口"))
            }))
    }

    fn api(&self, compact: bool, cx: &mut Context<Playground>) -> Div {
        let (method, _, _, body) = REQUESTS[self.current];
        let tabs = TabBar::new("sample-requests")
            .folder()
            .min_w_0()
            .menu(true)
            .children(REQUESTS.iter().map(|(method, name, _, _)| {
                // 和实际请求标签共用同一方法徽标，切换强调色不改变 HTTP 动词配色。
                Tab::new()
                    .label(*name)
                    .prefix(ui::request::method_badge(method))
            }))
            .selected_index(self.current)
            .on_click(cx.listener(|this, i: &usize, _, cx| {
                this.sample.current = *i;
                cx.notify()
            }));
        let address = line()
            .flex_none()
            .gap(px(8.))
            .px(px(14.))
            .py(px(12.))
            .child(div().w(px(86.)).flex_none().child(form::FixedValue::new(
                "sample-method",
                "请求方法",
                method,
                form::Kind::Method,
            )))
            .child(
                div().flex_1().min_w_0().child(
                    form::Field::new(&self.addresses[self.current], "请求 URL")
                        .kind(form::Kind::Address),
                ),
            )
            .child(
                ui::action_button("sample-send", "send", "发送", true)
                    .on_click(announce("仅展示本地响应，不发送请求")),
            )
            .child(
                ui::action_button("sample-save", "save", "保存用例", false)
                    .on_click(|_, w, cx| show_dialog(w, cx)),
            );
        let checkbox = |id| {
            form::checkbox(id)
                .checked(self.enabled)
                .accessibility_label("启用示例参数")
                .on_click(cx.listener(|this, v: &bool, _, cx| {
                    this.sample.enabled = *v;
                    cx.notify()
                }))
        };
        let fields = if self.headers {
            ["Accept", "application/json"]
        } else {
            ["id", "42"]
        };
        let grid = ws::grid()
            .mx(px(14.))
            .mt(px(12.))
            .flex_none()
            .child(ws::pair_head(
                if self.headers {
                    ["请求头名称", "请求头值"]
                } else {
                    ["参数名", "参数值"]
                },
                checkbox("sample-all"),
            ))
            .child(
                line()
                    .h(px(38.))
                    .child(div().w(px(40.)).px(px(10.)).child(checkbox("sample-field")))
                    .children(fields.map(|v| {
                        div()
                            .min_w_0()
                            .flex_1()
                            .border_l_1()
                            .border_color(border_soft())
                            .px(px(10.))
                            .text_color(if self.enabled { fg_color() } else { fg_muted() })
                            .child(v)
                    }))
                    .child(div().w(px(40.))),
            );
        let response = line()
            .h(px(42.))
            .gap(px(9.))
            .flex_none()
            .px(px(14.))
            .child(
                div().flex_1().min_w_0().child(
                    text_tabs(
                        "sample-response",
                        usize::from(!self.response_headers),
                        &["响应头", "响应体"],
                    )
                    .on_click(cx.listener(|this, i: &usize, _, cx| {
                        this.sample.response_headers = *i == 0;
                        cx.notify()
                    })),
                ),
            )
            .child(ws::status("200 成功", success_text_color(), true))
            .child(div().w(px(1.)).h(px(15.)).bg(border()))
            .child(
                div()
                    .text_color(fg_secondary())
                    .text_size(px(13.))
                    .child("86 ms"),
            );
        let result = if self.response_headers {
            "Content-Type: application/json\nCache-Control: no-cache"
        } else {
            body
        };
        let editor = ws::document()
            .child(ws::sessions().child(ws::session_slot().child(tabs)))
            .child(address)
            .child(
                div().px(px(14.)).child(
                    text_tabs(
                        "sample-params",
                        usize::from(self.headers),
                        &["参数", "请求头"],
                    )
                    .on_click(cx.listener(|this, i: &usize, _, cx| {
                        this.sample.headers = *i == 1;
                        cx.notify()
                    })),
                ),
            )
            .child(grid)
            .child(div().flex_1().max_h(px(50.)).min_h(px(8.)))
            .child(ws::separator(false))
            .child(response)
            .child(
                ws::grid().flex_1().min_h_0().m(px(14.)).child(
                    div()
                        .id("sample-json")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p(px(14.))
                        .font_family(MONO)
                        .text_size(px(15.))
                        .line_height(px(24.))
                        .child(ui::request::response_text(
                            result.to_owned(),
                            !self.response_headers,
                        )),
                ),
            );
        ws::split(true)
            .child(self.collection(compact, cx))
            .child(editor)
    }
}

impl Playground {
    pub(super) fn workspace(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let sample = &self.sample;
        let compact = window.viewport_size().width.as_f32() < 910.;
        let tabs = text_tabs(
            "sample-pages",
            sample.mode,
            &["接口请求", "数据库", "服务器"],
        )
        .on_click(cx.listener(|this, i: &usize, _, cx| {
            this.sample.mode = *i;
            cx.notify()
        }));
        // 两种空状态用于看真实行宽、折页和主次按钮，示例不会建立连接。
        let body =
            if sample.mode == 0 {
                sample.api(compact, cx)
            } else {
                let db = sample.mode == 1;
                let (icon, name, title, note, action, other) = if db {
                    (
                        "database",
                        "数据库连接",
                        "数据库连接",
                        "新建连接，开始浏览数据和编写查询",
                        "新建连接",
                        "打开 SQL 练习场",
                    )
                } else {
                    (
                        "server",
                        "服务器",
                        "远程文件",
                        "从左侧新建连接，连接后浏览远程文件",
                        "新建 SSH 连接",
                        "查看 Docker",
                    )
                };
                ws::split(true)
                    .child(
                        ws::rail(if compact { 211. } else { 250. })
                            .child(ws::heading(icon, name).child(
                                mini("sample-new", "plus", action).on_click(announce(action)),
                            ))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(fg_muted())
                                    .p_2()
                                    .child("暂无连接"),
                            ),
                    )
                    .child(
                        ws::document().child(
                            ws::empty(&crate::ui::art::STATION, title, note)
                                .flex_1()
                                .child(
                                    line()
                                        .gap(px(10.))
                                        .child(
                                            command_button("sample-open", true)
                                                .label(action)
                                                .on_click(announce(action)),
                                        )
                                        .child(
                                            command_button("sample-other", false)
                                                .label(other)
                                                .on_click(announce(other)),
                                        ),
                                ),
                        ),
                    )
            };
        stack()
            .size_full()
            .child(ws::header().child(tabs))
            .child(body.with_animation(
                ("sample-enter", sample.mode),
                ui::ease(ui::motion::REVEAL, ui::motion::enabled(window, cx)),
                |s, v| s.opacity(0.65 + 0.35 * v),
            ))
            .into_any_element()
    }
}
