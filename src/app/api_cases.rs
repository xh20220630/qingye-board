use super::{GxboardApp, api_suite_ui::new_id, api_ui::API_METHODS, state::InputId};
use crate::{store::ApiSuite, theme::*};
use gpui::{prelude::*, *};

pub(super) fn import_suite(bytes: &[u8]) -> Result<ApiSuite, String> {
    let mut suite: ApiSuite =
        serde_json::from_slice(bytes).map_err(|e| format!("无法载入用例：{e}"))?;
    if suite.steps.is_empty() || suite.steps.len() > 1000 {
        return Err("测试集需要包含 1–1000 个步骤".into());
    }
    suite.id = new_id("suite");
    for (i, step) in suite.steps.iter_mut().enumerate() {
        if !API_METHODS.contains(&step.method.as_str())
            || !url::Url::parse(&step.url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
            || step.timeout_secs > 300
        {
            return Err(format!("第 {} 步的请求方法、URL 或超时无效", i + 1));
        }
        if !step.pre_script.is_empty() || !step.post_script.is_empty() {
            step.scripts_disabled = true;
        }
        step.id = format!("{}-{i}", suite.id);
    }
    suite.last_ok = None;
    suite.last_log.clear();
    Ok(suite)
}

impl GxboardApp {
    pub(super) fn api_restore_suite(&self, cx: &mut Context<Self>) {
        self.open_file(cx, |app, path, cx| {
            let result = std::fs::metadata(&path)
                .map_err(|e| e.to_string())
                .and_then(|m| {
                    if m.len() > 8 * 1024 * 1024 {
                        return Err("测试集文件超过 8 MB".into());
                    }
                    import_suite(&std::fs::read(path).map_err(|e| e.to_string())?)
                });
            match result {
                Ok(suite) => {
                    app.features.api.suite_selected = Some(suite.id.clone());
                    app.state.api_suites.push(suite);
                    app.features.forms.api_case_search.clear();
                    app.persist();
                    app.set_toast("已导入，脚本默认关闭，请核对后启用并保存", cx);
                }
                Err(e) => app.set_toast(e, cx),
            }
        })
    }

    fn move_case(&mut self, suite_id: &str, from: usize, to: usize, cx: &mut Context<Self>) {
        if let Some(suite) = self.state.api_suites.iter_mut().find(|s| s.id == suite_id)
            && from < suite.steps.len()
            && to < suite.steps.len()
        {
            suite.steps.swap(from, to);
            suite.last_ok = None;
            suite.last_log.clear();
            self.persist();
            cx.notify();
        }
    }

    pub(super) fn render_api_cases(&self, cx: &mut Context<Self>) -> AnyElement {
        let api = &self.features.api;
        let tab = api.workbench.cases_tab;
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .mb(px(10.))
            .child(div().w(px(278.)).child(super::tabs(
                "case-tabs",
                tab,
                ["用例", "测试报告", "文档"],
                cx,
                |a, i, _| a.features.api.workbench.cases_tab = i,
            )))
            .child(div().flex_1())
            .child(div().text_color(fg_muted()).child(format!(
                    "环境变量 {} 项",
                    api.workbench
                        .env
                        .lines()
                        .filter(|l| l.contains('='))
                        .count()
                )));
        let panel = div()
            .flex()
            .flex_1()
            .flex_col()
            .min_h(px(0.))
            .p(px(12.))
            .text_size(px(12.))
            .text_color(fg_color())
            .child(bar);
        if tab == 3 {
            return panel
                .child(self.render_api_collections(cx))
                .into_any_element();
        }
        if tab == 4 {
            return panel.child(self.render_api_suites(cx)).into_any_element();
        }
        let suites = &self.state.api_suites;
        if tab == 1 || tab == 2 {
            let mut summaries = div()
                .id("case-reports")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll();
            if tab == 1 {
                summaries = summaries.child(
                    div().flex().gap(px(8.)).mb(px(12.)).children(
                        [
                            ("用例", suites.iter().map(|s| s.steps.len()).sum::<usize>()),
                            (
                                "通过",
                                suites
                                    .iter()
                                    .map(|s| s.last_log.matches(". PASS ").count())
                                    .sum(),
                            ),
                            (
                                "失败",
                                suites
                                    .iter()
                                    .map(|s| s.last_log.matches(". FAIL ").count())
                                    .sum(),
                            ),
                            (
                                "已运行",
                                suites.iter().map(|s| s.last_log.lines().count()).sum(),
                            ),
                        ]
                        .into_iter()
                        .map(|(label, count)| {
                            div()
                                .flex_1()
                                .p(px(12.))
                                .border_1()
                                .border_color(border())
                                .rounded(px(8.))
                                .child(label)
                                .child(
                                    div()
                                        .text_size(px(22.))
                                        .font_weight(WEIGHT_BOLD)
                                        .child(count.to_string()),
                                )
                        }),
                    ),
                );
            }
            for suite in suites {
                summaries = summaries.child(
                    div()
                        .py(px(8.))
                        .font_weight(WEIGHT_SEMIBOLD)
                        .child(suite.name.clone()),
                );
                if tab == 1 {
                    summaries = summaries.child(div().py(px(6.)).child(suite.last_log.clone()))
                } else {
                    summaries = summaries.children(suite.steps.iter().map(|s| {
                        div()
                            .p(px(10.))
                            .border_b_1()
                            .border_color(border())
                            .child(s.name.clone())
                            .child(
                                div()
                                    .text_color(fg_secondary())
                                    .child(format!("{} {} · {}", s.method, s.url, s.expect_status)),
                            )
                    }));
                }
            }
            return panel.child(summaries).into_any_element();
        }
        let summary = |title: String, id: Option<String>| {
            let active = api.suite_selected == id;
            div()
                .id(format!("case-group-{id:?}"))
                .px(px(10.))
                .py(px(4.))
                .rounded_full()
                .cursor_pointer()
                .bg(if active {
                    primary_soft()
                } else {
                    inset_color()
                })
                .child(title)
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.features.api.suite_selected = id.clone();
                    cx.notify()
                }))
        };
        let tools = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .mb(px(10.))
            .child(summary(
                format!(
                    "全部 ({})",
                    suites.iter().map(|s| s.steps.len()).sum::<usize>()
                ),
                None,
            ))
            .children(suites.iter().map(|s| {
                summary(
                    format!("{} ({})", s.name, s.steps.len()),
                    Some(s.id.clone()),
                )
            }))
            .child(div().flex_1())
            .child(
                div()
                    .w(px(180.))
                    .child(self.input_box(InputId::ApiCaseSearch, "搜索", cx)),
            )
            .child(self.action(
                "add-case",
                "从当前请求添加",
                false,
                cx,
                Self::api_suite_save_current,
            ))
            .child(self.action(
                "run-cases",
                if api.suite_running {
                    "运行中…"
                } else {
                    "全部运行"
                },
                true,
                cx,
                Self::run_case_group,
            ));
        let column = |text: &str, width: f32| {
            div()
                .when(width > 0., |s| s.w(px(width)))
                .when(width == 0., |s| s.flex_1())
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(text.to_owned())
        };
        let row = || {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .py(px(10.))
                .px(px(12.))
                .text_size(px(13.))
        };
        let header = row()
            .bg(inset_color())
            .font_weight(WEIGHT_SEMIBOLD)
            .border_b_1()
            .border_color(border())
            .child(column("", 36.))
            .child(column("名称", 0.))
            .child(column("分组", 90.))
            .child(column("运行结果", 160.))
            .child(column("", 110.));
        let mut list = div()
            .id("case-grid")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .border_1()
            .border_color(border())
            .rounded(px(8.))
            .child(header);
        let query = self.features.forms.api_case_search.trim().to_lowercase();
        let mut empty = true;
        for s in suites
            .iter()
            .filter(|s| api.suite_selected.as_ref().is_none_or(|id| id == &s.id))
        {
            for (i, step) in s.steps.iter().enumerate() {
                if !format!("{} {} {}", step.name, step.method, step.url)
                    .to_lowercase()
                    .contains(&query)
                {
                    continue;
                }
                empty = false;
                let (group, sid) = (s.id.clone(), s.id.clone());
                let draft = step.clone();
                let step_id = step.id.clone();
                let check = step.id.clone();
                let result = s
                    .last_log
                    .lines()
                    .nth(i)
                    .map(|l| {
                        if l.contains(". PASS ") {
                            "通过"
                        } else if l.contains(". FAIL ") {
                            "失败"
                        } else {
                            "未运行"
                        }
                    })
                    .unwrap_or("未运行");
                list = list.child(
                    row()
                        .border_b_1()
                        .border_color(border_soft())
                        .child(
                            div().w(px(36.)).child(
                                gpui_component::checkbox::Checkbox::new(format!(
                                    "case-check-{check}"
                                ))
                                .checked(!api.workbench.excluded.contains(&check))
                                .on_click(cx.listener(
                                    move |app, on, _, cx| {
                                        let set = &mut app.features.api.workbench.excluded;
                                        if *on {
                                            set.remove(&check);
                                        } else {
                                            set.insert(check.clone());
                                        }
                                        cx.notify()
                                    },
                                )),
                            ),
                        )
                        .child(
                            column(
                                &format!(
                                    "{} · {} {}",
                                    step.name,
                                    step.method,
                                    step.url.split(['?', '#']).next().unwrap_or("")
                                ),
                                0.,
                            )
                            .id(format!("case-name-{step_id}"))
                            .cursor_pointer()
                            .on_click(cx.listener(
                                move |app, _, _, cx| {
                                    app.library_request(&draft, Some(group.clone()), cx);
                                },
                            )),
                        )
                        .child(column(&s.name, 90.))
                        .child(column(result, 160.))
                        .child(div().w(px(110.)).flex().justify_end().child(self.action(
                            format!("case-delete-{step_id}"),
                            "删除",
                            false,
                            cx,
                            move |app, cx| {
                                app.api_suite_remove_step(sid.clone(), step_id.clone(), cx)
                            },
                        ))),
                );
            }
        }
        panel
            .child(tools)
            .child(list.when(empty, |s| {
                s.child(
                    div()
                        .p(px(24.))
                        .text_center()
                        .text_color(fg_muted())
                        .child("还没有测试用例，把当前请求添加进来即可"),
                )
            }))
            .into_any_element()
    }

    fn run_case_group(&mut self, cx: &mut Context<Self>) {
        let api = &mut self.features.api;
        if api.suite_running {
            return;
        }
        let suites = self
            .state
            .api_suites
            .iter()
            .filter(|s| api.suite_selected.as_ref().is_none_or(|id| id == &s.id))
            .cloned()
            .collect::<Vec<_>>();
        let env = api.workbench.env.clone();
        let excluded = api.workbench.excluded.clone();
        if !suites
            .iter()
            .any(|s| s.steps.iter().any(|step| !excluded.contains(&step.id)))
        {
            self.set_toast("没有勾选的用例", cx);
            return;
        }
        api.suite_running = true;
        cx.notify();
        let task = cx.background_spawn(async move {
            let mut reports = Vec::new();
            for suite in suites {
                let (passed, log) = super::api_ui::runtime::run_suite(&suite.steps, &env, |id| {
                    excluded.contains(id)
                });
                reports.push((suite, passed, log));
            }
            reports
        });
        cx.spawn(async move |this, cx| {
            let reports = task.await;
            let _ = this.update(cx, |app, cx| {
                for (suite, passed, log) in reports {
                    if let Some(s) = app
                        .state
                        .api_suites
                        .iter_mut()
                        .find(|s| s.id == suite.id && s.steps == suite.steps)
                    {
                        s.last_ok = Some(passed);
                        s.last_log = log
                    }
                }
                app.features.api.suite_running = false;
                app.features.api.workbench.cases_tab = 1;
                app.persist();
                cx.notify()
            });
        })
        .detach()
    }

    fn render_api_collections(&self, cx: &mut Context<Self>) -> AnyElement {
        let search = self.features.forms.api_case_search.trim().to_lowercase();
        let mut list=div().id("api-cases").flex().flex_col().flex_1().min_h(px(0.)).overflow_y_scroll().gap(px(10.)).p(px(16.)).text_size(px(12.)).text_color(fg_color())
        .child(div().flex().items_center().gap(px(10.))
            .child(div().flex_1().child(self.input_box(InputId::ApiCaseSearch,"按测试集、方法或 URL 筛选",cx)))
            .child(self.action("new-request","新建请求",true,cx,Self::new_request))
            .child(self.action("import-suite","导入测试集",false,cx,|app,cx|app.api_restore_suite(cx))))
        .child(div().text_color(fg_muted()).child("按排列顺序运行整个测试集。备份中的请求数据绑定当前 Windows 用户，导入后不会自动发送。"));
        let mut found = false;
        for suite in &self.state.api_suites {
            let mut rows = Vec::new();
            for (i, step) in suite.steps.iter().enumerate() {
                if !format!("{} {} {}", suite.name, step.method, step.url)
                    .to_lowercase()
                    .contains(&search)
                {
                    continue;
                }
                let (up, down, sid, del) = (
                    suite.id.clone(),
                    suite.id.clone(),
                    suite.id.clone(),
                    suite.id.clone(),
                );
                let draft = step.clone();
                let id = step.id.clone();
                rows.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .py(px(7.))
                        .border_t_1()
                        .border_color(border_soft())
                        .child(div().w(px(84.)).text_color(accent_color()).child(format!(
                            "{}  {}",
                            i + 1,
                            step.method
                        )))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(step.url.clone()),
                        )
                        .when(i > 0, |s| {
                            s.child(self.action(
                                format!("up-{id}"),
                                "上移",
                                false,
                                cx,
                                move |app, cx| app.move_case(&up, i, i - 1, cx),
                            ))
                        })
                        .when(i + 1 < suite.steps.len(), |s| {
                            s.child(self.action(
                                format!("down-{id}"),
                                "下移",
                                false,
                                cx,
                                move |app, cx| app.move_case(&down, i, i + 1, cx),
                            ))
                        })
                        .child(self.action(
                            format!("case-edit-{id}"),
                            "编辑",
                            false,
                            cx,
                            move |app, cx| {
                                app.library_request(&draft, Some(sid.clone()), cx);
                            },
                        ))
                        .child(self.action(
                            format!("case-delete-{id}"),
                            "移除",
                            false,
                            cx,
                            move |app, cx| app.api_suite_remove_step(del.clone(), id.clone(), cx),
                        )),
                );
            }
            if rows.is_empty() && !suite.name.to_lowercase().contains(&search) {
                continue;
            }
            found = true;
            let (export, run, open) = (suite.id.clone(), suite.id.clone(), suite.id.clone());
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .rounded(px(10.))
                    .bg(surface_color())
                    .border_1()
                    .border_color(border_soft())
                    .px(px(14.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .py(px(10.))
                            .child(div().flex_1().font_weight(WEIGHT_SEMIBOLD).child(format!(
                                "{} · {} 步",
                                suite.name,
                                suite.steps.len()
                            )))
                            .child(self.action(
                                format!("open-{open}"),
                                "查看结果",
                                false,
                                cx,
                                move |app, cx| {
                                    app.features.api.suite_selected = Some(open.clone());
                                    app.features.api.workbench.cases_tab = 4;
                                    cx.notify()
                                },
                            ))
                            .child(self.action(
                                format!("backup-{export}"),
                                "备份",
                                false,
                                cx,
                                move |app, cx| {
                                    if let Some(suite) =
                                        app.state.api_suites.iter().find(|s| s.id == export)
                                    {
                                        match serde_json::to_vec_pretty(suite) {
                                            Ok(bytes) => {
                                                app.save_file("gxboard-suite.json", bytes, cx)
                                            }
                                            Err(e) => app.set_toast(e.to_string(), cx),
                                        }
                                    }
                                },
                            ))
                            .child(self.action(
                                format!("run-{run}"),
                                "运行全部",
                                true,
                                cx,
                                move |app, cx| {
                                    app.features.api.suite_selected = Some(run.clone());
                                    app.features.api.workbench.cases_tab = 4;
                                    app.api_suite_run(run.clone(), cx);
                                    cx.notify()
                                },
                            )),
                    )
                    .children(rows),
            );
        }
        list.when(!found, |s| {
            s.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.))
                    .mt(px(20.))
                    .child(super::studio::illustration(2).w(px(150.)).h(px(94.)))
                    .text_color(fg_muted())
                    .child("没有匹配的用例。可在「API 请求」中保存，或从本机备份导入。"),
            )
        })
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::import_suite;
    #[test]
    fn import_validates_and_resets_identity() {
        let valid=br#"{"id":"previous","last_ok":true,"steps":[{"method":"GET","url":"http://localhost/","headers":"Accept: text/plain"}]}"#;
        let original = import_suite(valid).unwrap();
        assert_ne!(original.id, "previous");
        assert_eq!(original.last_ok, None);
        let copy = import_suite(&serde_json::to_vec(&original).unwrap()).unwrap();
        assert_ne!(copy.steps[0].id, original.steps[0].id);
        assert_eq!(copy.steps[0].headers, "Accept: text/plain");
        assert!(import_suite(br#"{"steps":[{"method":"GET","url":"file:///sample"}]}"#).is_err());
    }
}
