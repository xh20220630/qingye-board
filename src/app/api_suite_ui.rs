//! API test suites / test cases: saved requests grouped into suites, with
//! status + body-substring assertions and a sequential run-all log.

use crate::ui::workspace as ws;
use gpui::prelude::*;
use gpui::*;
use gpui_component::button::ButtonVariants;

use crate::store::ApiSuite;
use crate::theme::*;

use super::GxboardApp;
use super::state::InputId;

pub(super) fn new_id(prefix: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|v| v.as_nanos())
        .unwrap_or_default();
    format!("{prefix}-{now}")
}

pub(super) fn status_matches(expected: &str, status: Option<u16>) -> bool {
    let expected = expected.trim().to_lowercase();
    if expected.is_empty() {
        return status
            .map(|value| (200..400).contains(&value))
            .unwrap_or(false);
    }
    if let Some(prefix) = expected.strip_suffix("xx") {
        if let Ok(first) = prefix.parse::<u16>() {
            return status.map(|value| value / 100 == first).unwrap_or(false);
        }
    }
    if let Some((start, end)) = expected.split_once('-') {
        if let (Ok(start), Ok(end)) = (start.parse::<u16>(), end.parse::<u16>()) {
            return status
                .map(|value| (start..=end).contains(&value))
                .unwrap_or(false);
        }
    }
    expected
        .parse::<u16>()
        .ok()
        .map(|expected| status == Some(expected))
        .unwrap_or(false)
}

impl GxboardApp {
    pub(super) fn render_api_suites(&self, cx: &mut Context<Self>) -> AnyElement {
        let suites = &self.state.api_suites;
        let selected_id = self
            .features
            .api
            .suite_selected
            .as_deref()
            .filter(|id| suites.iter().any(|suite| &suite.id == id))
            .map(str::to_string)
            .or_else(|| suites.first().map(|suite| suite.id.clone()));

        let list_rows = suites
            .iter()
            .map(|suite| {
                let id = suite.id.clone();
                let selected = selected_id.as_deref() == Some(suite.id.as_str());
                let dot = match suite.last_ok {
                    Some(true) => success_color(),
                    Some(false) => danger_text(),
                    None => fg_muted().opacity(0.55),
                };
                ws::item(format!("api-suite-{}", suite.id), selected)
                    .w_full()
                    .py(px(9.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.features.api.suite_selected = Some(id.clone());
                        this.features.active_input = None;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .child(div().size(px(7.0)).rounded_full().bg(dot))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(13.))
                                    .font_weight(WEIGHT_MEDIUM)
                                    .text_color(fg_color())
                                    .child(if suite.name.trim().is_empty() {
                                        "(未命名测试集)".to_string()
                                    } else {
                                        suite.name.clone()
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(fg_muted())
                                    .child(format!("{} 步", suite.steps.len())),
                            ),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();

        // 列表在紧凑模式给断言编辑器让出宽度，选择状态仍由同一测试集驱动。
        let left = ws::rail(if self.features.panes.compact == Some(true) {
            202.
        } else {
            244.
        })
        .child(ws::heading("list-checks", "接口测试集").child(ws::count(suites.len())))
        .child(self.input_box(InputId::ApiSuiteName, "新测试集名称", cx))
        .child(
            crate::ui::action_button("api-suite-create", "plus", "新建测试集", true)
                .on_click(cx.listener(|this, _, _, cx| this.api_suite_create(cx))),
        )
        .child(
            div()
                .id("api-suite-list")
                .flex()
                .flex_col()
                .gap(px(2.0))
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .when(list_rows.is_empty(), |s| {
                    s.child(
                        div()
                            .mt(px(6.0))
                            .h(px(46.0))
                            .rounded(px(8.0))
                            .border_1()
                            .border_dashed()
                            .border_color(border())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .text_color(fg_muted())
                            .child("还没有测试集"),
                    )
                })
                .children(list_rows),
        );

        let main = if let Some(selected_id) = selected_id.as_deref() {
            self.render_api_suite_main(selected_id, cx)
        } else {
            ws::empty(
                &crate::ui::art::FOLDER,
                "接口测试集",
                "先创建测试集，再添加当前 API 请求作为测试步骤。",
            )
            .flex_1()
            .into_any_element()
        };
        // 详情与空状态复用同一块底板，切换选中项时不重新分配侧栏宽度。
        ws::split(true)
            .child(left)
            .child(ws::document().child(main))
            .into_any_element()
    }

    fn render_api_suite_main(&self, suite_id: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some(suite) = self
            .state
            .api_suites
            .iter()
            .find(|suite| suite.id == suite_id)
        else {
            return div().into_any_element();
        };
        let suite_id_owned = suite.id.clone();
        let steps = suite
            .steps
            .iter()
            .enumerate()
            .map(|(index, step)| {
                let sid = suite_id.to_string();
                let step_id = step.id.clone();
                let draft = step.clone();
                let group = sid.clone();
                // 步骤与日志分层，左侧固定方法名的宽度，长地址继续占剩余空间。
                ws::panel()
                    .id(format!("api-step-{}", step.id))
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(spacing().radius))
                    .child(
                        div()
                            .w(px(22.0))
                            .text_size(px(11.0))
                            .text_color(fg_muted())
                            .child(format!("{}", index + 1)),
                    )
                    .child(
                        div()
                            .w(px(56.0))
                            .font_family(MONO)
                            .text_size(px(13.))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .text_color(super::api_ui::method_color(&step.method))
                            .child(step.method.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(WEIGHT_MEDIUM)
                                    .text_color(fg_color())
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(step.url.clone()),
                            )
                            .child(div().text_size(px(10.0)).text_color(fg_muted()).child(
                                format!(
                                    "期望状态：{} · 期望包含：{}",
                                    if step.expect_status.trim().is_empty() {
                                        "2xx/3xx"
                                    } else {
                                        step.expect_status.as_str()
                                    },
                                    if step.expect_body.trim().is_empty() {
                                        "(不检查)"
                                    } else {
                                        step.expect_body.as_str()
                                    }
                                ),
                            )),
                    )
                    .child(self.action(
                        format!("reload-{}", step.id),
                        "载入请求",
                        false,
                        cx,
                        move |app, cx| app.library_request(&draft, Some(group.clone()), cx),
                    ))
                    .child(
                        crate::app::command_button(format!("api-step-delete-{}", step.id), false)
                            .ghost()
                            .text_color(danger_text())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.api_suite_remove_step(sid.clone(), step_id.clone(), cx)
                            }))
                            .child("删除"),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();

        let method = super::api_ui::API_METHODS
            [self.features.api.method_idx % super::api_ui::API_METHODS.len()];
        let current_url = self.features.forms.api_url.trim().to_string();
        let current_summary = if current_url.is_empty() {
            "当前 API 请求尚未填写 URL".to_string()
        } else {
            format!("{method} {current_url}")
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .min_h(px(0.0))
            .id("api-suite-main-scroll")
            .overflow_y_scroll()
            .px(px(18.0))
            .pt(px(14.0))
            .pb(px(18.0))
            .gap(px(9.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(WEIGHT_SEMIBOLD)
                                    .text_color(fg_color())
                                    .child(suite.name.clone()),
                            )
                            .child(div().text_size(px(11.0)).text_color(fg_muted()).child(
                                match suite.last_ok {
                                    Some(true) => "最近运行：全部通过".to_string(),
                                    Some(false) => "最近运行：存在失败步骤".to_string(),
                                    None => format!("共 {} 个步骤 · 尚未运行", suite.steps.len()),
                                },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                // 批量运行是主操作，加载期间用进度指示替代播放图标，避免两个图标同时出现。
                                crate::app::command_button("api-suite-run", true)
                                    .loading(self.features.api.suite_running)
                                    .when(!self.features.api.suite_running, |b| {
                                        b.child(crate::ui::kit_icon("play", 14., on_accent()))
                                    })
                                    .on_click(cx.listener({
                                        let id = suite_id_owned.clone();
                                        move |this, _, _, cx| this.api_suite_run(id.clone(), cx)
                                    }))
                                    .child(if self.features.api.suite_running {
                                        "运行中…"
                                    } else {
                                        "运行全部"
                                    }),
                            )
                            .child(
                                crate::app::command_button("api-suite-delete", false)
                                    .ghost()
                                    .text_color(danger_text())
                                    .on_click(cx.listener({
                                        let id = suite_id_owned.clone();
                                        move |this, _, _, cx| this.api_suite_delete(id.clone(), cx)
                                    }))
                                    .child(
                                        if self.features.api.deleting.as_deref() == Some(suite_id) {
                                            "确认删除整个测试集"
                                        } else {
                                            "删除测试集"
                                        },
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(fg_secondary())
                    .child("按顺序运行各个步骤。默认情况下，2xx 和 3xx 状态码视为通过。"),
            )
            .child(
                div()
                    .flex()
                    // 两列断言沿标题基线对齐，说明文字不再挤占输入框内部。
                    .items_start()
                    .gap(px(12.))
                    .child(
                        crate::ui::form::stacked(
                            "期望状态",
                            self.input_box(InputId::ApiExpectStatus, "200 / 2xx / 200-299", cx),
                        )
                        .w(px(180.))
                        .flex_none(),
                    )
                    .child(
                        crate::ui::form::stacked(
                            "响应体包含（留空不检查）",
                            self.input_box(InputId::ApiExpectBody, "例如 Example Domain", cx),
                        )
                        .flex_1(),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(11.0))
                            .text_color(fg_secondary())
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(format!("当前请求：{current_summary}")),
                    )
                    .child(
                        crate::app::command_button("api-suite-add-current", false)
                            .on_click(cx.listener({
                                let id = suite_id_owned.clone();
                                move |this, _, _, cx| this.api_suite_add_current(id.clone(), cx)
                            }))
                            .child(crate::ui::kit_icon("plus", 15., fg_secondary()))
                            .child("添加当前 API 请求"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .text_color(fg_secondary())
                            .child(format!("步骤（{}）", suite.steps.len())),
                    )
                    .when(steps.is_empty(), |s| {
                        s.child(
                            div()
                                .text_size(px(13.))
                                .text_color(fg_muted())
                                .child("在「API 请求」填写请求，再添加到测试集。"),
                        )
                    })
                    .children(steps),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .text_color(fg_secondary())
                            .child("最近运行结果"),
                    )
                    .child(
                        ws::code_block()
                            .id("api-suite-log")
                            .w_full()
                            .min_h(px(100.))
                            .max_h(px(300.))
                            .text_color(if suite.last_ok == Some(false) {
                                danger_text()
                            } else {
                                fg_secondary()
                            })
                            .overflow_y_scroll()
                            .child(if suite.last_log.is_empty() {
                                "运行后显示每个步骤的自定义断言结果。".to_string()
                            } else {
                                suite.last_log.clone()
                            }),
                    ),
            )
            .into_any_element()
    }

    fn api_suite_create(&mut self, cx: &mut Context<Self>) {
        let name = self.features.forms.api_suite_name.trim().to_string();
        let name = if name.is_empty() {
            format!("测试集 {}", self.state.api_suites.len() + 1)
        } else {
            name
        };
        let id = new_id("suite");
        self.state.api_suites.push(ApiSuite {
            id: id.clone(),
            name,
            steps: Vec::new(),
            last_ok: None,
            last_log: String::new(),
        });
        self.features.api.suite_selected = Some(id);
        self.features.forms.api_suite_name.clear();
        self.features.active_input = None;
        self.persist();
        cx.notify();
    }

    pub(super) fn api_suite_save_current(&mut self, cx: &mut Context<Self>) {
        self.review_request(true, None, false, cx);
    }
    fn api_suite_add_current(&mut self, suite_id: String, cx: &mut Context<Self>) {
        self.review_request(true, Some(suite_id), false, cx)
    }
    pub(super) fn api_suite_remove_step(
        &mut self,
        suite_id: String,
        step_id: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(suite) = self.state.api_suites.iter_mut().find(|s| s.id == suite_id) {
            suite.steps.retain(|step| step.id != step_id);
            suite.last_ok = None;
            suite.last_log.clear();
        }
        self.persist();
        cx.notify();
    }

    fn api_suite_delete(&mut self, suite_id: String, cx: &mut Context<Self>) {
        if self.features.api.deleting.as_ref() != Some(&suite_id) {
            self.features.api.deleting = Some(suite_id);
            self.set_toast("再次点击删除测试集会移除全部步骤", cx);
            return;
        }
        self.features.api.deleting = None;
        self.state.api_suites.retain(|suite| suite.id != suite_id);
        if self.features.api.suite_selected.as_deref() == Some(suite_id.as_str()) {
            self.features.api.suite_selected = None;
        }
        self.persist();
        cx.notify();
    }

    pub(super) fn api_suite_run(&mut self, suite_id: String, cx: &mut Context<Self>) {
        if self.features.api.suite_running {
            return;
        }
        let Some(suite) = self
            .state
            .api_suites
            .iter()
            .find(|suite| suite.id == suite_id)
            .cloned()
        else {
            return;
        };
        if suite.steps.is_empty() {
            self.set_toast("测试集里还没有步骤", cx);
            return;
        }
        self.features.api.suite_running = true;
        self.features.active_input = None;
        cx.notify();
        let steps = suite.steps.clone();
        let env = self.features.api.workbench.env.clone();
        let task = cx.background_spawn(async move {
            super::api_ui::runtime::run_suite(&steps, &env, |_| false)
        });
        cx.spawn(async move |this, cx| {
            let (ok, log) = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(suite) = this
                    .state
                    .api_suites
                    .iter_mut()
                    .find(|s| s.id == suite_id && s.steps == suite.steps)
                {
                    suite.last_ok = Some(ok);
                    suite.last_log = log;
                }
                this.features.api.suite_running = false;
                this.persist();
                cx.notify();
            });
        })
        .detach();
    }
}
