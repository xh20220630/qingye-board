use super::*;
use crate::app::api_suite_ui::new_id;
use crate::store::ApiSuite;
use gpui_component::dialog::{Dialog, DialogFooter};

#[derive(Clone)]
pub(super) struct Review {
    step: ApiStep,
    resolved: ApiStep,
    destination: Option<String>,
    editing: Option<(String, String)>,
    adding: bool,
    deleted: bool,
    actual: bool,
    reveal: bool,
    // 展开和显隐分开保存，展开详情不会自动显示密钥。
    expanded: bool,
    details: String,
    draft: uuid::Uuid,
}

pub(super) fn target(step: &ApiStep) -> String {
    url::Url::parse(&step.url)
        .map(|u| {
            format!(
                "{} {}{}",
                step.method,
                u.origin().ascii_serialization(),
                u.path()
            )
        })
        .unwrap_or_else(|_| format!("{} · 地址未解析", step.method))
}

fn masked_url(raw: &str) -> String {
    let Ok(mut url) = url::Url::parse(raw) else {
        return "地址未解析".into();
    };
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_fragment(None);
    if url.query().is_some() {
        let keys = url
            .query_pairs()
            .map(|(k, _)| k.into_owned())
            .collect::<Vec<_>>();
        url.set_query(None);
        for k in keys {
            url.query_pairs_mut().append_pair(&k, "***");
        }
    }
    url.to_string()
}
fn content(step: &ApiStep, reveal: bool) -> String {
    let url = if reveal {
        step.url.clone()
    } else {
        masked_url(&step.url)
    };
    let params = url::Url::parse(&url)
        .ok()
        .map(|u| {
            u.query_pairs()
                .map(|(k, v)| format!("{k} = {v}"))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let headers = step
        .headers
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            if reveal || l.to_lowercase().starts_with("content-type:") {
                l.to_owned()
            } else {
                format!("{}: ••••", l.split_once(':').map_or("…", |v| v.0))
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let body = if step.body.is_empty() {
        "无"
    } else if reveal {
        &step.body
    } else {
        "已隐藏，显示原值可核对请求体"
    };
    format!(
        "{}  {url}\n\n查询参数 · {}\n{params}\n\n请求头 · {}\n{headers}\n\n请求体 · {} B\n{body}",
        step.method,
        params.lines().count(),
        headers.lines().count(),
        step.body.len()
    )
}
impl GxboardApp {
    pub(in crate::app) fn review_request(
        &mut self,
        adding: bool,
        suite: Option<String>,
        actual: bool,
        cx: &mut Context<Self>,
    ) {
        let api = &self.features.api;
        let wb = &api.workbench;
        let d = wb.current();
        let mut step = if actual {
            let Some(s) = d.sent.clone() else { return };
            s
        } else {
            match self.api_request_step_from_forms() {
                Ok(s) => s,
                Err(e) => {
                    self.request_issue(format!("请先完善当前请求 · {e}"), cx);
                    return;
                }
            }
        };
        if suite.is_some() {
            step.expect_status = self.features.forms.api_expect_status.trim().to_string();
            step.expect_body = self.features.forms.api_expect_body.clone()
        }
        let mut resolved = step.clone();
        let mut details = if actual {
            "发送时快照 · 已应用前置脚本与环境变量，显示客户端配置的请求头".to_owned()
        } else {
            let skipped = d.pairs[0]
                .iter()
                .filter(|r| !r.enabled && !r.key.trim().is_empty())
                .count();
            format!(
                "来自当前请求 · 已跳过 {skipped} 个禁用参数 · 超时 {} 秒",
                step.timeout_secs
            )
        };
        if !actual {
            match runtime::resolve(&mut resolved, &wb.env) {
                Ok(u) => {
                    if api.tab == 1 && d.options[2] {
                        runtime::attach_cookie(&mut resolved, &u, &wb.cookies)
                    }
                }
                Err(e) => {
                    self.request_issue(e, cx);
                    return;
                }
            }
            if !step.scripts_disabled && !step.pre_script.trim().is_empty() {
                details.push_str(" · 预览不会运行前置脚本，实际发送值可能变化")
            }
        }
        let original = api.editing_case.clone();
        let editing = original.clone().filter(|(sid, id)| {
            self.state
                .api_suites
                .iter()
                .any(|s| s.id == *sid && s.steps.iter().any(|p| p.id == *id))
        });
        let deleted = original.is_some() && editing.is_none();
        let updating = adding && suite.is_none() && api.tab == 1;
        let editing = editing.filter(|_| updating);
        let destination = suite
            .or_else(|| editing.as_ref().map(|v| v.0.clone()))
            .or_else(|| api.suite_selected.clone())
            .filter(|id| self.state.api_suites.iter().any(|s| s.id == *id))
            .or_else(|| self.state.api_suites.first().map(|s| s.id.clone()));
        self.features.forms.case_title = if step.name == "未命名"
            || step.name.trim().is_empty()
            || (step.name.starts_with('/')
                && step.name
                    == url::Url::parse(&resolved.url)
                        .map(|u| u.path().to_string())
                        .unwrap_or_default())
        {
            target(&resolved)
        } else {
            step.name.clone()
        };
        let review = Review {
            step,
            resolved,
            destination,
            editing,
            adding,
            deleted,
            actual,
            reveal: false,
            expanded: !adding,
            details,
            draft: d.id,
        };
        self.features.api.workbench.review = Some(review);
        if adding {
            self.features.active_input = Some(InputId::CaseTitle)
        }
        cx.notify()
    }
    fn store_case(&mut self, cx: &mut Context<Self>) {
        let title = self.features.forms.case_title.trim().to_string();
        if title.is_empty() {
            self.validate_fields(vec![(InputId::CaseTitle, "请填写用例名称")], cx);
            return;
        }
        let Some(review) = self.features.api.workbench.review.take() else {
            return;
        };
        let mut step = review.step;
        step.name = title.clone();
        let id = review.destination.unwrap_or_else(|| {
            let id = new_id("suite");
            self.state.api_suites.push(ApiSuite {
                id: id.clone(),
                name: "默认测试集".into(),
                steps: vec![],
                last_ok: None,
                last_log: String::new(),
            });
            id
        });
        let Some(suite) = self.state.api_suites.iter_mut().find(|s| s.id == id) else {
            self.set_toast("测试集已变化，请重新选择", cx);
            return;
        };
        let existing = review
            .editing
            .and_then(|(sid, old)| suite.steps.iter_mut().find(|p| sid == id && p.id == old));
        let step_id = if let Some(old) = existing {
            step.id = old.id.clone();
            *old = step;
            old.id.clone()
        } else {
            let sid = step.id.clone();
            suite.steps.push(step);
            sid
        };
        suite.last_log.clear();
        suite.last_ok = None;
        let msg = format!("已保存到「{}」 · {}", suite.name, title);
        let api = &mut self.features.api;
        if review.draft == api.workbench.current().id {
            api.workbench.set_name(title);
            api.editing_case = Some((id.clone(), step_id.clone()))
        }
        api.suite_selected = Some(id);
        api.workbench.cases_tab = 0;
        self.remember(format!("api:{step_id}"));
        self.persist();
        self.set_toast(msg, cx);
    }
    pub(in crate::app) fn review_dialog_body(&self) -> crate::app::dialogs::DialogBody {
        let initial = self.features.api.workbench.review.clone().unwrap();
        Box::new(move |app, d, _, cx| {
            let review = app
                .features
                .api
                .workbench
                .review
                .as_ref()
                .unwrap_or(&initial);
            app.review_panel(d, review, cx)
        })
    }
    fn review_panel(&self, dialog: Dialog, r: &Review, cx: &mut Context<Self>) -> Dialog {
        let update = r
            .editing
            .as_ref()
            .is_some_and(|v| Some(&v.0) == r.destination.as_ref());
        let title = if !r.adding {
            if r.actual {
                "已发送的请求"
            } else {
                "请求预览"
            }
        } else if update {
            "更新测试用例"
        } else if r.deleted {
            "原用例已删除 · 另存为新用例"
        } else {
            "保存新用例"
        };
        let mut panel = div().flex().flex_col().w_full().min_w_0().gap(px(16.));
        let dialog = if r.adding {
            // 菜单按稳定的测试集 ID 提交选择，重名或调整顺序都不会改变既有保存逻辑。
            let selected = r.destination.clone();
            let current = self
                .state
                .api_suites
                .iter()
                .find(|suite| Some(&suite.id) == selected.as_ref())
                .map(|suite| suite.name.clone())
                .unwrap_or_else(|| "默认测试集（新建）".to_owned());
            let owner = cx.weak_entity();
            let destination = if self.state.api_suites.is_empty() {
                // 没有可切换的目标时只展示即将创建的默认测试集。
                // 固定保存位置使用普通只读文本，不继承请求摘要的方法色。
                form::FixedValue::new(
                    "case-fixed-destination",
                    "保存到",
                    current,
                    form::Kind::Text,
                )
                .into_any_element()
            } else {
                form::select("case-destinations", current)
                    .w_full()
                    .dropdown_menu(move |mut m, _, cx| {
                        // 只在打开菜单时取名称和 ID，输入用例名称时无需每帧复制全部分组。
                        let Ok(suites) = owner.read_with(cx, |app, _| {
                            app.state
                                .api_suites
                                .iter()
                                .map(|suite| (suite.id.clone(), suite.name.clone()))
                                .collect::<Vec<_>>()
                        }) else {
                            return m;
                        };
                        m = m
                            .min_w(px(236.))
                            .accessibility_label("选择测试集")
                            .check_side(gpui_component::Side::Right);
                        for (id, name) in &suites {
                            let checked = selected.as_ref() == Some(id);
                            let target = id.clone();
                            let owner = owner.clone();
                            m = m.item(PopupMenuItem::new(name.clone()).checked(checked).on_click(
                                move |_, _, cx| {
                                    let _ = owner.update(cx, |app, cx| {
                                        if let Some(review) = &mut app.features.api.workbench.review
                                        {
                                            review.destination = Some(target.clone());
                                        }
                                        cx.notify();
                                    });
                                },
                            ));
                        }
                        m
                    })
                    .into_any_element()
            };
            panel = panel.child(form::case_fields(
                self.input_box(InputId::CaseTitle, "用例名称", cx),
                destination,
            ));
            form::case_dialog(dialog, title)
        } else {
            dialog.title(title).w(px(696.))
        };
        let address = if r.reveal {
            r.resolved.url.clone()
        } else {
            masked_url(&r.resolved.url)
        };
        let reveal = form::reveal_button(r.reveal).on_click(cx.listener(|app, _, _, cx| {
            if let Some(review) = &mut app.features.api.workbench.review {
                review.reveal ^= true;
            }
            cx.notify()
        }));
        let expand = form::details_button(r.expanded).on_click(cx.listener(|app, _, _, cx| {
            if let Some(review) = &mut app.features.api.workbench.review {
                review.expanded ^= true;
            }
            cx.notify()
        }));
        panel = panel
            .child(form::request_line(
                r.resolved.method.clone(),
                address,
                reveal,
                expand,
            ))
            .when(r.expanded, |p| {
                p.child(form::request_details(
                    r.details.clone(),
                    content(&r.resolved, r.reveal),
                ))
            });
        dialog.overlay_closable(false).child(panel).footer(
            DialogFooter::new()
                .child(self.dialog_action(
                    "close-review",
                    if r.adding { "取消" } else { "关闭" },
                    false,
                    cx,
                    |a, cx| {
                        a.features.api.workbench.review = None;
                        cx.notify()
                    },
                ))
                .when(r.adding, |s| {
                    s.child(self.dialog_action(
                        "apply-review",
                        if update {
                            "确认更新"
                        } else {
                            "保存新用例"
                        },
                        true,
                        cx,
                        Self::store_case,
                    ))
                }),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{ApiStep, content, target};
    #[test]
    fn review_hides_values_and_reports_keep_origin_and_path() {
        let s = ApiStep {
            method: "GET".into(),
            url: "https://me:secret@example.org:8000/health?q=secret&tag=1&tag=2".into(),
            headers: "X-Key: secret".into(),
            body: "secret".into(),
            ..Default::default()
        };
        let masked = content(&s, false);
        assert!(!masked.contains("secret"));
        assert!(masked.contains("查询参数 · 3"));
        assert!(content(&s, true).contains("tag = 2"));
        assert_eq!(target(&s), "GET https://example.org:8000/health")
    }
}
