//! Request tabs hold independent drafts and responses. Only the active draft is mirrored
//! to shared inputs used by the suite editor.

use super::{GxboardApp, state::InputId};
use crate::{store::ApiStep, theme::*};
use gpui::{prelude::*, *};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    menu::{DropdownMenu, PopupMenuItem},
};
mod actions;
pub(super) mod fields;
mod icons;
mod performance;
pub(super) mod response;
mod review;
pub(super) mod runtime;

use fields::{Cell, Draft};
use icons::icon;

pub(super) const API_METHODS: &[&str] =
    &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
const BODY_TYPES: &[&str] = &["无", "JSON", "Text", "XML", "Raw", "Form-data", "Urlencode"];
const AUTH_TYPES: &[&str] = &["无", "Basic Auth", "Bearer Token", "API Key"];

fn api_commands(
    m: gpui_component::menu::PopupMenu,
    owner: &WeakEntity<GxboardApp>,
    has_response: bool,
    window: &mut Window,
    cx: &mut Context<gpui_component::menu::PopupMenu>,
) -> gpui_component::menu::PopupMenu {
    use super::menus::{command, described, icon};
    let item = |glyph, label| command(owner, glyph, label, move |app, cx| app.api_more(label, cx));
    let nested = owner.clone();
    m.accessibility_label("请求操作")
        .min_w(px(232.))
        .item(item("save", "保存"))
        .item(item("folder-kanban", "我的集合"))
        .item(item("clock-arrow-left", "请求历史"))
        .separator()
        .submenu_with_icon(
            Some(icon("file-input")),
            "导入与导出",
            window,
            cx,
            move |m, _, _| {
                let entry = |glyph, label| {
                    command(&nested, glyph, label, move |app, cx| {
                        app.api_more(label, cx)
                    })
                };
                m.min_w(px(186.))
                    .item(entry("file-text", "导入报文"))
                    .item(entry("terminal", "导入 cURL"))
                    .separator()
                    .item(entry("file-output", "导出 cURL"))
            },
        )
        .item(item("file-down", "下载响应").disabled(!has_response))
        .item(item("code-xml", "生成代码"))
        .separator()
        .item(item("list-plus", "添加接口测试"))
        .item(item("test-tubes", "生成测试用例"))
        .item(item("cookie", "管理 Cookie"))
        .item(item("variable", "环境变量"))
        .separator()
        .item(command(owner, "eraser", "清除响应", |app, cx| {
            app.api_more("清除", cx)
        }))
        .item(described(
            owner,
            "rotate-ccw",
            "重置请求",
            "将当前请求恢复为默认值",
            |app, cx| app.api_more("重置", cx),
        ))
}

pub(super) struct ApiWorkbench {
    review: Option<review::Review>,
    return_to_load: bool,
    performance: performance::Performance,
    pub(super) cases_tab: usize,
    drafts: Vec<Draft>,
    selected: usize,
    pub(super) dialog: Option<&'static str>,
    collapsed: bool,
    response_tab: usize,
    view: usize,
    search: String,
    show_search: bool,
    data: String,
    pub(super) env: String,
    pub(super) excluded: std::collections::HashSet<String>,
    cookies: std::collections::HashMap<String, String>,
    pub(super) port: String,
    pub(super) edit_port: bool,
    pub(super) filter: usize,
    pub(super) flow: Option<usize>,
}
impl Default for ApiWorkbench {
    fn default() -> Self {
        Self {
            review: None,
            return_to_load: false,
            performance: Default::default(),
            cases_tab: 0,
            drafts: vec![Draft::default()],
            selected: 0,
            dialog: None,
            collapsed: false,
            response_tab: 1,
            view: 0,
            search: String::new(),
            show_search: false,
            data: String::new(),
            env: String::new(),
            excluded: Default::default(),
            cookies: Default::default(),
            port: "9000".into(),
            edit_port: false,
            filter: 0,
            flow: None,
        }
    }
}
impl ApiWorkbench {
    fn current(&self) -> &Draft {
        &self.drafts[self.selected]
    }
    fn current_mut(&mut self) -> &mut Draft {
        &mut self.drafts[self.selected]
    }
    pub(super) fn set_name(&mut self, name: String) {
        self.current_mut().name = name;
    }
}

fn request_title<'a>(method: &str, name: &'a str) -> &'a str {
    name.strip_prefix(method)
        .and_then(|s| s.strip_prefix(' '))
        .filter(|s| s.starts_with('/'))
        .unwrap_or(name)
}

pub(super) fn method_color(method: &str) -> Rgba {
    match method {
        "GET" => success_text_color(),
        "POST" => tone(3),
        "PUT" => tone(0),
        "PATCH" => tone(5),
        "DELETE" => rgb(if is_dark() { 0xff8980 } else { 0xc73431 }),
        _ => fg_secondary(),
    }
}

impl GxboardApp {
    pub(super) fn render_api_lab(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.features.api.tab.min(3);
        let content = match tab {
            0 => self.render_api_capture(cx),
            2 => self.performance_panel(cx),
            3 => self.render_api_cases(cx),
            _ => self.render_api_request(window, cx),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .min_h(px(0.))
            .min_w(px(0.))
            .bg(surface_color())
            .overflow_hidden()
            .relative()
            .child(self.render_api_top_tabs(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .min_w(px(0.))
                    .child(content)
                    .with_animation(
                        format!("api-mode-{tab}"),
                        super::studio::ease(140, !self.state.settings.reduced_motion),
                        |el, v| el.opacity(0.7 + v * 0.3),
                    ),
            )
            .into_any_element()
    }

    fn render_api_top_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let tabs = [
            ("抓包调试", "RadioOutline"),
            ("API 请求", "PaperPlaneOutline"),
            ("接口压测", "SpeedometerOutline"),
            ("测试用例", "ListOutline"),
        ];
        let current = self.features.api.tab;
        let items = tabs.into_iter().enumerate().map(|(i, (label, glyph))| {
            gpui_component::tab::Tab::new()
                .prefix(icon(
                    glyph,
                    16.,
                    if current == i {
                        on_accent()
                    } else {
                        fg_secondary()
                    },
                ))
                .label(label)
        });
        div()
            .flex_none()
            .h(px(45.))
            .flex()
            .items_center()
            .px(px(12.))
            .border_b_1()
            .border_color(border())
            .child(super::section_tabs(
                "api-sections",
                current,
                items,
                cx,
                |app, i, _| {
                    app.features.api.tab = i;
                    app.features.api.workbench.cases_tab = 0;
                    app.features.api.workbench.dialog = None;
                    app.features.active_input = None;
                },
            ))
            .into_any_element()
    }

    pub(super) fn api_icon_button(
        &self,
        id: &'static str,
        glyph: &'static str,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        Button::new(id)
            .ghost()
            .small()
            .size(px(30.))
            .p_0()
            .child(icon(glyph, 16., fg_secondary()))
            .on_click(cx.listener(move |app, _, _, cx| action(app, cx)))
            .into_any_element()
    }

    pub(super) fn new_request(&mut self, cx: &mut Context<Self>) {
        self.features.api.tab = 1;
        self.select_api_tab(self.features.api.workbench.drafts.len(), false, cx);
    }

    pub(super) fn open_request_slot(&mut self, cx: &mut Context<Self>) {
        self.features.api.tab = 1;
        let wb = &self.features.api.workbench;
        let empty = self.features.forms.api_url.is_empty()
            && self.features.forms.api_body.is_empty()
            && wb.current().name == "未命名"
            && wb
                .current()
                .pairs
                .iter()
                .all(|g| g.iter().all(|r| r.key.is_empty() && r.value.is_empty()))
            && wb.current().before.is_empty()
            && wb.current().script.is_empty()
            && wb.current().auth == 0
            && wb.current().user.is_empty()
            && wb.current().password.is_empty()
            && wb.current().timeout == "30000"
            && wb.current().options == [true; 6]
            && wb.current().body_kind == 0
            && self.features.api.status.is_none()
            && self.features.api.error.is_none()
            && self.features.api.method_idx == 0
            && self.features.api.editing_case.is_none();
        if !empty {
            self.select_api_tab(wb.drafts.len(), false, cx);
        }
        self.features.api.workbench.dialog = None;
        self.features.active_input = Some(InputId::ApiUrl);
        cx.notify()
    }
    pub(super) fn library_request(
        &mut self,
        step: &ApiStep,
        suite: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.features.api.sending {
            self.set_toast("等待请求完成", cx);
            return;
        }
        if let Some(suite) = &suite {
            self.features.api.suite_selected = Some(suite.clone());
            self.remember(format!("api:{}", step.id));
            self.stash_api();
            if let Some(i) = self.features.api.workbench.drafts.iter().position(|d| {
                d.editing
                    .as_ref()
                    .is_some_and(|(s, k)| s == suite && *k == step.id)
            }) {
                self.features.api.tab = 1;
                self.restore_api(i, cx);
                return;
            }
        }
        self.open_request_slot(cx);
        self.load_request(step, cx);
        self.features.api.editing_case = suite.map(|s| (s, step.id.clone()));
    }

    pub(super) fn close_request_review(&mut self) {
        self.features.api.workbench.review = None;
    }
    pub(super) fn reviewing_request(&self) -> bool {
        self.features.api.workbench.review.is_some()
    }
    pub(super) fn http_shortcut(&mut self, ctrl: bool, key: &str, cx: &mut Context<Self>) -> bool {
        if self.features.api.workbench.review.is_some() {
            if key == "escape" {
                self.features.api.workbench.review = None;
                cx.notify()
            }
            return key == "escape" || ctrl && matches!(key, "s" | "enter" | "t");
        }
        if self.features.api.workbench.dialog.is_some() {
            if key == "escape" {
                self.features.api.workbench.dialog = None;
                return true;
            }
            return false;
        }
        match (ctrl, key) {
            (true, "enter") => self.send_api_request(cx),
            (true, "s") => self.api_suite_save_current(cx),
            (true, "t") => self.new_request(cx),
            _ => return false,
        }
        true
    }
    fn stash_api(&mut self) {
        let f = &self.features.forms;
        let api = &mut self.features.api;
        let d = api.workbench.current_mut();
        d.url = f.api_url.clone();
        d.body = f.api_body.clone();
        d.tab = api.request_tab;
        d.method = api.method_idx;
        d.editing = api.editing_case.clone();
        d.result = if api.status.is_some() || api.error.is_some() {
            Some(crate::net::HttpResponse {
                body: api.response_body.clone(),
                headers: api.response_headers.clone(),
                status: api.status,
                error: api.error.clone(),
                elapsed_ms: api.elapsed_ms.unwrap_or_default(),
            })
        } else {
            None
        };
    }

    fn restore_api(&mut self, index: usize, cx: &mut Context<Self>) {
        let api = &mut self.features.api;
        api.workbench.selected = index;
        api.workbench.dialog = None;
        api.workbench.search.clear();
        api.workbench.response_tab = 1;
        api.workbench.show_search = false;
        api.history_visible = false;
        let d = api.workbench.current();
        let f = &mut self.features.forms;
        self.features.active_input = d.url.is_empty().then_some(InputId::ApiUrl);
        f.api_url = d.url.clone();
        f.api_body = d.body.clone();
        (f.api_expect_status, f.api_expect_body) = d.script_fields();
        api.method_idx = d.method;
        api.request_tab = d.tab;
        api.editing_case = d.editing.clone();
        let result = d.result.clone().unwrap_or_default();
        api.status = result.status;
        api.elapsed_ms = result.status.map(|_| result.elapsed_ms);
        api.error = result.error;
        api.response_body = result.body;
        api.response_headers = result.headers;
        cx.notify()
    }

    fn select_api_tab(&mut self, index: usize, close: bool, cx: &mut Context<Self>) {
        if self.features.api.sending {
            self.set_toast("等待请求完成", cx);
            return;
        }
        self.stash_api();
        let wb = &mut self.features.api.workbench;
        let next = if close {
            if index >= wb.drafts.len() {
                return;
            }
            wb.drafts.remove(index);
            if wb.drafts.is_empty() {
                wb.drafts.push(Draft::default());
            }
            (wb.selected - usize::from(index < wb.selected)).min(wb.drafts.len() - 1)
        } else {
            if index == wb.drafts.len() {
                wb.drafts.push(Draft::default());
            }
            index
        };
        self.restore_api(next, cx)
    }

    fn request_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let wb = &self.features.api.workbench;
        let count = wb.drafts.len();
        use super::studio::mini;
        let items = wb
            .drafts
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let method = API_METHODS[if wb.selected == i {
                    self.features.api.method_idx
                } else {
                    d.method
                }];
                let tint = method_color(method);
                let name = if d.name.is_empty() || d.name == "未命名" {
                    format!("未命名 {}", i + 1)
                } else {
                    request_title(method, &d.name).to_string()
                };
                gpui_component::tab::Tab::new()
                    .label(name)
                    .prefix(
                        div()
                            .text_color(tint)
                            .bg(tint.opacity(0.09))
                            .rounded(px(4.))
                            .text_size(px(11.))
                            .px(px(5.))
                            .font_weight(WEIGHT_BOLD)
                            .child(method),
                    )
                    .suffix(
                        mini(("close-http", i), "x", "关闭请求")
                            .size(px(20.))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                cx.stop_propagation();
                                a.select_api_tab(i, true, cx)
                            })),
                    )
            })
            .collect::<Vec<_>>();
        div()
            .flex()
            .flex_1()
            .items_center()
            .min_w_0()
            .px(px(8.))
            .gap(px(5.))
            .h(px(41.))
            .border_b_1()
            .border_color(border())
            .child(div().flex_1().min_w_0().child(super::session_tabs(
                "request-drafts",
                wb.selected,
                items,
                cx,
                |a, i, _, cx| a.select_api_tab(i, false, cx),
            )))
            .child(
                mini("new-api-draft", "plus", "新建请求  Ctrl+T")
                    .on_click(cx.listener(move |a, _, _, cx| a.select_api_tab(count, false, cx))),
            )
            .into_any_element()
    }

    fn api_library(&self, cx: &mut Context<Self>) -> AnyElement {
        use super::studio::{illustration, mini};
        let history = self.features.panes.api_history;
        let q = self.features.forms.api_library.trim().to_lowercase();
        let mut rows = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .gap(px(3.))
            .id("http-collection")
            .overflow_y_scroll();
        let mut seen = 0usize;
        let groups: Vec<_> = if history {
            vec![(
                None,
                "本次会话",
                self.features.api.history.iter().rev().collect::<Vec<_>>(),
            )]
        } else {
            self.state
                .api_suites
                .iter()
                .map(|s| {
                    (
                        Some(s.id.clone()),
                        s.name.as_str(),
                        s.steps.iter().collect(),
                    )
                })
                .collect()
        };
        for (suite, label, steps) in groups {
            let mut first = true;
            for step in steps {
                if !format!("{} {} {} {}", label, step.method, step.name, step.url)
                    .to_lowercase()
                    .contains(&q)
                {
                    continue;
                }
                if first {
                    rows = rows.child(
                        div()
                            .pl(px(7.))
                            .py(px(6.))
                            .truncate()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(fg_muted())
                            .child(label.to_owned()),
                    );
                    first = false;
                }
                let selected = suite.is_some()
                    && self
                        .features
                        .api
                        .editing_case
                        .as_ref()
                        .is_some_and(|(_, id)| *id == step.id);
                let subtitle = if history {
                    url::Url::parse(&step.url)
                        .ok()
                        .map(|u| format!("{}{}", u.host_str().unwrap_or_default(), u.path()))
                        .unwrap_or_else(|| step.name.clone())
                } else {
                    request_title(&step.method, &step.name).to_string()
                };
                let sid = suite.clone();
                let step = step.clone();
                rows = rows.child(
                    div()
                        .id(("saved-step", seen))
                        .flex_none()
                        .h(px(35.))
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(7.))
                        .rounded(px(7.))
                        .when(selected, |s| s.bg(picked_color()))
                        .cursor_pointer()
                        .hover(|s| s.bg(primary_soft()))
                        .active(|s| s.opacity(0.65))
                        .child(
                            div()
                                .text_color(method_color(&step.method))
                                .text_size(px(11.))
                                .font_weight(WEIGHT_SEMIBOLD)
                                .child(step.method.clone()),
                        )
                        .child(div().truncate().text_size(px(13.)).child(subtitle))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.library_request(&step, sid.clone(), cx)
                        })),
                );
                seen += 1;
            }
        }
        if seen == 0 {
            rows = rows.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .py(px(27.))
                    .text_color(fg_muted())
                    .text_size(px(12.))
                    .child(
                        illustration(if history { 2 } else { 0 })
                            .w(px(106.))
                            .h(px(66.)),
                    )
                    .child(if !q.is_empty() {
                        "没有匹配的接口"
                    } else if history {
                        "还没有请求记录"
                    } else {
                        "保存的请求会显示在这里"
                    }),
            );
        }
        div()
            .flex()
            .flex_col()
            .w(px(216.))
            .flex_none()
            .bg(surface_color())
            .border_r_1()
            .border_color(border())
            .px(px(11.))
            .py(px(12.))
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pl(px(6.))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .child("接口管理")
                    .child(
                        mini("add-http", "plus", "新建请求")
                            .on_click(cx.listener(|a, _, _, cx| a.new_request(cx))),
                    ),
            )
            .child(self.input_box(InputId::ApiLibrary, "搜索接口", cx))
            .child(
                super::section_tabs(
                    "api-library-tabs",
                    usize::from(history),
                    ["接口集合", "请求历史"],
                    cx,
                    |a, i, _| a.features.panes.api_history = i == 1,
                )
                .gap(px(6.))
                .flex_none(),
            )
            .child(rows)
            .child(self.action(
                "http-environment",
                if self.features.api.workbench.env.is_empty() {
                    "环境变量"
                } else {
                    "环境变量 · 已配置"
                },
                false,
                cx,
                |a, cx| a.api_more("环境变量", cx),
            ))
            .into_any_element()
    }

    fn render_api_request(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        use super::studio::mini;
        let api = &self.features.api;
        let wb = &api.workbench;
        let method = API_METHODS[api.method_idx];
        let selected = api.method_idx;
        let method_owner = cx.weak_entity();
        let owner = cx.weak_entity();
        let has_response = api.status.is_some();
        let height = self
            .features
            .panes
            .height(true, window, self.state.settings.layout == "side");
        let combo = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .h(px(38.))
            .items_center()
            .rounded(px(8.))
            .border_1()
            .border_color(border())
            .id("url-combo")
            .hover(|s| s.border_color(primary_ring()))
            .overflow_hidden()
            .child(
                crate::app::command_button("api-method", false)
                    .accessibility_label(format!("请求方法 {method}"))
                    .ghost()
                    .w(px(96.))
                    .text_color(method_color(method))
                    .font_weight(WEIGHT_BOLD)
                    .child(method)
                    .child(super::kit_icon("chevron-down", 14., fg_secondary()))
                    .dropdown_menu(move |m, _, _| {
                        let mut m = m
                            .accessibility_label("请求方法")
                            .min_w(px(162.))
                            .check_side(gpui_component::Side::Right);
                        for (i, &name) in API_METHODS.iter().enumerate() {
                            let owner = method_owner.clone();
                            let glyph = match name {
                                "GET" => "arrow-down-left",
                                "POST" => "plus",
                                "PUT" => "arrow-up-right",
                                "PATCH" => "pencil",
                                "DELETE" => "trash",
                                "HEAD" => "file-text",
                                _ => "list-checks",
                            };
                            m = m.item(
                                PopupMenuItem::element(move |_, _| {
                                    div()
                                        .flex_1()
                                        .text_size(px(13.))
                                        .text_color(method_color(name))
                                        .font_weight(WEIGHT_SEMIBOLD)
                                        .child(name)
                                })
                                .accessibility_label(name)
                                .icon(super::menus::icon(glyph))
                                .checked(i == selected)
                                .on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |app, cx| {
                                        app.features.api.method_idx = i;
                                        cx.notify();
                                    });
                                }),
                            );
                        }
                        m
                    }),
            )
            .child(div().flex_1().min_w(px(0.)).child(self.api_field(
                Cell::Url,
                "输入请求 URL，或粘贴 cURL",
                cx,
            )));
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(14.))
            .py(px(9.))
            .child(combo)
            .child(
                self.action("request-review", "预览", false, cx, |a, cx| {
                    a.review_request(false, None, false, cx)
                })
                .h(px(37.)),
            )
            .child(
                Button::new("api-send")
                    .primary()
                    .h(px(37.))
                    .px(px(14.))
                    .rounded(px(8.))
                    .loading(api.sending)
                    .child(icon("PaperPlaneOutline", 16., on_accent()))
                    .child(if api.sending { "发送中" } else { "发送" })
                    .tooltip("发送请求  Ctrl+Enter")
                    .on_click(cx.listener(|a, _, _, cx| a.send_api_request(cx))),
            )
            .child(
                Button::new("api-save")
                    .h(px(37.))
                    .px(px(11.))
                    .rounded(px(8.))
                    .child(super::kit_icon("save", 15., fg_secondary()))
                    .child(if api.editing_case.is_some() {
                        "保存用例"
                    } else {
                        "存为用例"
                    })
                    .on_click(cx.listener(|a, _, _, cx| a.api_suite_save_current(cx))),
            )
            .child(
                mini("api-more", "ellipsis", "更多操作")
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |m, window, cx| {
                        api_commands(m, &owner, has_response, window, cx)
                    }),
            );
        let editor = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .bg(surface_color())
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .bg(inset_color())
                    .pl(px(8.))
                    .border_b_1()
                    .border_color(border())
                    .child(
                        mini("http-tree", "panel-left", "显示或隐藏接口列表").on_click(
                            cx.listener(|a, _, _, cx| {
                                a.features.panes.api_hidden = !a.features.panes.api_hidden;
                                cx.notify()
                            }),
                        ),
                    )
                    .child(self.request_tabs(cx)),
            )
            .child(bar)
            .when(wb.return_to_load, |s| {
                s.child(div().px_3().flex().justify_end().child(self.action(
                    "back-performance",
                    "返回接口压测",
                    false,
                    cx,
                    |a, cx| {
                        a.features.api.workbench.return_to_load = false;
                        a.features.api.tab = 2;
                        cx.notify()
                    },
                )))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(27.))
                    .flex_none()
                    .px(px(14.))
                    .gap(px(6.))
                    .child(super::kit_icon("pencil", 14., fg_muted()))
                    .child(
                        div()
                            .flex_1()
                            .child(self.api_field(Cell::Name, "未命名", cx)),
                    )
                    .child(
                        mini(
                            "collapse-api",
                            if wb.collapsed {
                                "panel-bottom-open"
                            } else {
                                "panel-bottom-close"
                            },
                            "显示或隐藏响应",
                        )
                        .on_click(cx.listener(|a, _, _, cx| {
                            a.features.api.workbench.collapsed =
                                !a.features.api.workbench.collapsed;
                            cx.notify()
                        })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_h(px(0.))
                    .when(!wb.collapsed, |s| s.flex_none().h(px(height)))
                    .when(wb.collapsed, |s| s.flex_1())
                    .child(self.request_pane(cx)),
            )
            .when(!wb.collapsed, |el| {
                el.child(self.splitter(true, height, cx))
                    .child(self.render_api_response(cx))
            });
        div()
            .flex()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .when(!self.features.panes.api_hidden, |s| {
                s.child(self.api_library(cx))
            })
            .child(editor)
            .into_any_element()
    }

    fn request_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        let api = &self.features.api;
        let d = api.workbench.current();
        let items = ["参数", "请求头", "请求体", "脚本", "授权", "设置"]
            .into_iter()
            .enumerate()
            .map(|(i, label)| {
                let count = if i < 2 {
                    d.pairs[i]
                        .iter()
                        .filter(|r| r.enabled && !r.key.trim().is_empty())
                        .count()
                } else {
                    0
                };
                if count > 0 {
                    format!("{label} ({count})")
                } else {
                    label.to_owned()
                }
            });
        let nav = div().px(px(9.)).flex_none().child(
            super::tabs("request-tabs", api.request_tab, items, cx, |a, i, _| {
                a.features.api.request_tab = i
            })
            .with_size(gpui_component::Size::Medium),
        );
        let content = match api.request_tab {
            0 | 1 => self.api_pairs(api.request_tab, cx),
            2 => div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(self.api_select("数据类型", BODY_TYPES, d.body_kind, |app, i| app.features.api.workbench.current_mut().body_kind = i, cx))
                .child(match d.body_kind {
                    0 => div()
                        .text_color(fg_muted())
                        .text_size(px(12.))
                        .p(px(18.))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(super::studio::illustration(2).w(px(85.)).h(px(53.)))
                        .child("此请求没有请求体")
                        .into_any_element(),
                    5 | 6 => self.api_pairs(2, cx),
                    _ => div()
                        .px(px(12.))
                        .child(self.input_box(InputId::ApiBody, "请求体", cx))
                        .into_any_element(),
                })
                .into_any_element(),
            3 => div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(12.))
                .child(div().flex().items_center().gap(px(7.)).child(self.api_toggle(0,"启用脚本","",cx)).child(self.action("js-pre","请求前",d.before_selected,cx,|a,cx|{a.features.api.workbench.current_mut().before_selected=true;cx.notify()})).child(self.action("js-post","响应后",!d.before_selected,cx,|a,cx|{a.features.api.workbench.current_mut().before_selected=false;cx.notify()})).child(div().flex_1()).child(self.action("js-example","插入示例",false,cx,|a,cx|{
let d=a.features.api.workbench.current_mut();if d.before_selected{d.before.push_str("\npm.request.headers.upsert({key: \"X-Request-Time\", value: String(Date.now())});\n");}else{d.script.push_str("\npm.test(\"请求成功\", () => pm.expect(pm.response.code).to.be.within(200, 299));\nconsole.log(pm.response.responseTime, \"ms\");\n");}cx.notify()})))
                .child(self.api_field(
                    if d.before_selected { Cell::Before } else {Cell::Script},
                    if d.before_selected {"// JavaScript · pm.request、pm.environment"}else{"// JavaScript · pm.test、pm.expect、pm.response、console.log"},
                    cx,
                ))
                .into_any_element(),
            4 => div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .text_size(px(13.))
                .child(self.api_select("授权类型", AUTH_TYPES, d.auth, |app, i| app.features.api.workbench.current_mut().auth = i, cx))
                .when(d.auth == 1 || d.auth == 3, |s| {
                    s.child(
                        div()
                            .px(px(12.))
                            .child(if d.auth == 1 { "用户名" } else { "Key" })
                            .child(self.api_field(
                                Cell::AuthUser,
                                if d.auth == 1 {
                                    "Username"
                                } else {
                                    "Header 名"
                                },
                                cx,
                            )),
                    )
                })
                .when(d.auth > 0, |s| {
                    s.child(
                        div()
                            .px(px(12.))
                            .child(["", "密码", "Token", "Value"][d.auth])
                            .child(self.api_field(
                                Cell::AuthSecret,
                                ["", "Password", "Bearer Token", "值"][d.auth],
                                cx,
                            )),
                    )
                })
                .into_any_element(),
            _ => div()
                .flex()
                .flex_col()
                .p(px(14.))
                .gap(px(13.))
                .text_size(px(13.))
                .child(div().font_weight(WEIGHT_SEMIBOLD).child("请求设置"))
                .child(self.api_toggle(1, "自动保存", "发送请求后是否自动保存到历史记录。", cx))
                .child(self.api_toggle(
                    2,
                    "使用 Cookie",
                    "自动保存响应 Cookie，并在请求头中带上相关 Cookie。",
                    cx,
                ))
                .child(
                    div()
                        .text_color(fg_secondary())
                        .child("SSL 证书校验 · 已开启"),
                )
                .child(self.api_toggle(
                    3,
                    "参数省略等号",
                    "如果请求参数值为空值，拼接 URL 时将省略等号。",
                    cx,
                ))
                .child(self.api_toggle(
                    4,
                    "URL 输入提示",
                    "在 URL 输入框下拉中显示历史请求的 URL。",
                    cx,
                ))
                .child(self.api_toggle(5, "跟随重定向", "遇到 301 / 302 时自动跟随跳转。", cx))
                .child("超时（毫秒）")
                .child(self.api_field(Cell::Timeout, "30000", cx))
                .into_any_element(),
        };
        div()
            .flex_1()
            .min_w(px(280.))
            .flex()
            .flex_col()
            .min_h(px(0.))
            .child(nav)
            .child(
                div()
                    .id("api-request-body")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(content),
            )
            .into_any_element()
    }

    fn api_toggle(
        &self,
        index: usize,
        label: &'static str,
        hint: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .gap(px(6.))
            .items_start()
            .text_size(px(13.))
            .child(
                Checkbox::new(format!("api-option-{index}"))
                    .small()
                    .checked(self.features.api.workbench.current().options[index])
                    .on_click(cx.listener(move |app, v, _, cx| {
                        app.features.api.workbench.current_mut().options[index] = *v;
                        cx.notify()
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(label)
                    .child(div().text_color(fg_muted()).text_size(px(12.)).child(hint)),
            )
            .into_any_element()
    }

    fn api_select(
        &self,
        label: &'static str,
        values: &'static [&'static str],
        selected: usize,
        select: fn(&mut Self, usize),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let value = values[selected];
        let owner = cx.weak_entity();
        div()
            .flex()
            .h(px(36.))
            .items_center()
            .px(px(12.))
            .gap(px(8.))
            .text_size(px(13.))
            .child(label)
            .child(
                super::command_button(label, false)
                    .accessibility_label(format!("{label} {value}"))
                    .label(value)
                    .child(super::kit_icon("chevron-down", 14., fg_secondary()))
                    .dropdown_menu(move |m, _, _| {
                        super::menus::choices(
                            m.accessibility_label(label),
                            &owner,
                            values,
                            selected,
                            |v| match v {
                                "无" => "ban",
                                "Basic Auth" => "lock",
                                "Bearer Token" => "key-round",
                                "API Key" => "key",
                                "JSON" => "braces",
                                "XML" => "code-xml",
                                "Form-data" => "paperclip",
                                "Urlencode" => "link",
                                _ => "file-text",
                            },
                            select,
                        )
                    }),
            )
            .into_any_element()
    }
}

fn parse_curl(line: &str) -> Result<ApiStep, String> {
    let words = shlex::split(line).ok_or("引号不匹配")?;
    let mut args = words.into_iter();
    if !matches!(args.next().as_deref(), Some("curl" | "curl.exe")) {
        return Err("请把 cURL 请求粘贴到地址栏".into());
    }
    let mut step = ApiStep::default();
    let mut headers = Vec::new();
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("缺少 {flag} 的值"));
        match flag.as_str() {
            "-H" | "--header" => headers.push(value()?),
            "-X" | "--request" => step.method = value()?.to_uppercase(),
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--json" => {
                step.body = value()?;
                if flag == "--json" {
                    headers.push("Content-Type: application/json".into())
                }
            }
            "--url" => step.url = value()?,
            "-L" | "--location" | "--compressed" | "-s" | "-S" | "-sS" => {}
            _ if flag.starts_with("http://") || flag.starts_with("https://") => step.url = flag,
            _ => return Err(format!("不支持的 cURL 参数 {flag}")),
        }
    }
    if step.method.is_empty() {
        step.method = if step.body.is_empty() { "GET" } else { "POST" }.into()
    }
    if !API_METHODS.contains(&step.method.as_str()) || step.url.is_empty() {
        return Err("请求方法或地址无效".into());
    }
    step.headers = headers.join("\n");
    Ok(step)
}

fn curl_text(step: &ApiStep) -> String {
    let quote = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let mut out = format!("curl -X {} {}", step.method, quote(&step.url));
    for line in step.headers.lines() {
        out.push_str(&format!(" -H {}", quote(line)))
    }
    if !step.body.is_empty() {
        out.push_str(&format!(" --data-raw {}", quote(&step.body)))
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{curl_text, parse_curl};
    #[test]
    fn method_is_not_repeated_in_saved_request_tabs() {
        assert_eq!(super::request_title("GET", "GET /v1/items"), "/v1/items");
        assert_eq!(
            super::request_title("GET", "GET health check"),
            "GET health check"
        );
        assert_eq!(super::request_title("POST", "/v1/items"), "/v1/items");
    }

    #[test]
    fn curl_round_trip() {
        let step =
            parse_curl("curl https://example.org -H 'X-Test: one two' --data-raw 'abc'").unwrap();
        assert_eq!(step.method, "POST");
        let mut step = step;
        step.body = "a'b 中".into();
        let imported = parse_curl(&curl_text(&step)).unwrap();
        assert_eq!(imported.body, step.body);
        assert_eq!(imported.headers, step.headers);
        assert!(parse_curl("curl --config file").is_err());
    }
}
