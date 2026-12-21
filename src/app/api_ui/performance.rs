use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

use std::{collections::BTreeMap, sync::atomic::AtomicUsize};

#[derive(Default)]
pub(super) struct Performance {
    preset: usize,
    parallel: usize,
    active: Option<Arc<Progress>>,
    reports: Vec<Report>,
    history: bool,
}

struct Progress {
    total: usize,
    complete: AtomicUsize,
    stop: AtomicBool,
}

impl Progress {
    fn new(total: usize) -> Self {
        Self {
            total,
            complete: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
        }
    }
}

#[derive(Default)]
struct Report {
    at: String,
    target: String,
    parallel: usize,
    plan: usize,
    statuses: BTreeMap<u16, usize>,
    passed: usize,
    samples: Vec<u128>,
    elapsed: f64,
}

impl Report {
    fn pct(&self, p: usize) -> u128 {
        let index = (self.samples.len() * p).div_ceil(100).saturating_sub(1);
        self.samples.get(index).copied().unwrap_or(0)
    }
    fn rps(&self) -> f64 {
        self.samples.len() as f64 / self.elapsed.max(0.001)
    }
    fn mean(&self) -> f64 {
        self.samples.iter().sum::<u128>() as f64 / self.samples.len().max(1) as f64
    }
    fn status_text(&self) -> String {
        self.statuses
            .iter()
            .map(|(code, count)| {
                let name = if *code == 0 {
                    "传输失败".to_owned()
                } else {
                    format!("HTTP {code}")
                };
                format!("{name} × {count}")
            })
            .collect::<Vec<_>>()
            .join("      ")
    }
    fn summary(&self) -> String {
        let n = self.samples.len();
        format!(
            "## 接口测试 · {}\n\n{}   并发 {}\n\n完成 {n}/{}    成功 {}    失败 {}    耗时 {:.3} 秒    {:.2} RPS\n\n延迟 (ms)    平均 {:.1}    最短 {}    P50 {}    P95 {}    P99 {}    最长 {}\n\n{}",
            self.at,
            self.target,
            self.parallel,
            self.plan,
            self.passed,
            n - self.passed,
            self.elapsed,
            self.rps(),
            self.mean(),
            self.samples.first().unwrap_or(&0),
            self.pct(50),
            self.pct(95),
            self.pct(99),
            self.samples.last().unwrap_or(&0),
            self.status_text()
        )
    }
}

fn run_batch(
    progress: &Progress,
    parallel: usize,
    target: String,
    request: impl Fn() -> crate::net::HttpResponse + Sync,
) -> Report {
    let start = Instant::now();
    let parallel = parallel.clamp(1, 4).min(progress.total);
    let mut report = Report {
        at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        target,
        parallel,
        plan: progress.total,
        ..Default::default()
    };
    let next = AtomicUsize::new(0);
    let worker = || {
        let mut samples = Vec::new();
        while !progress.stop.load(Ordering::Relaxed)
            && next.fetch_add(1, Ordering::Relaxed) < progress.total
        {
            let response = request();
            let status = if response.error.is_some() {
                0
            } else {
                response.status.unwrap_or_default()
            };
            samples.push((status, response.elapsed_ms));
            progress.complete.fetch_add(1, Ordering::Relaxed);
        }
        samples
    };
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..parallel).map(|_| scope.spawn(worker)).collect();
        for handle in workers {
            for (status, ms) in handle.join().expect("request worker panicked") {
                report.samples.push(ms);
                *report.statuses.entry(status).or_default() += 1;
                if (200..300).contains(&status) {
                    report.passed += 1;
                }
            }
        }
    });
    report.elapsed = start.elapsed().as_secs_f64();
    report.samples.sort_unstable();
    report
}

fn report_target(method: &str, url: &str) -> String {
    let origin = url::Url::parse(url)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_default();
    format!("{method} {origin}")
}

const PRESETS: [(&str, usize); 4] = [("冒烟", 1), ("轻量", 3), ("标准", 5), ("压力", 10)];

impl GxboardApp {
    pub(super) fn performance_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.features.api.workbench.performance;
        let api = &self.features.api;
        let running = state.active.is_some();
        let names = ["压测台".into(), format!("历史报告 {}", state.reports.len())];
        let toolbar = div()
            .w(px(255.))
            .mb(px(10.))
            .child(crate::app::section_tabs(
                "bench-tabs",
                usize::from(state.history),
                names,
                cx,
                |a, i, _| a.features.api.workbench.performance.history = i == 1,
            ));
        let panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .px(px(12.))
            .pt(px(10.))
            .pb(px(12.))
            .text_color(fg_color())
            .text_size(px(13.))
            .child(toolbar);
        if state.history {
            return panel
                .child(
                    div()
                        .id("report-history")
                        .overflow_y_scroll()
                        .flex_1()
                        .min_h(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .when(state.reports.is_empty(), |s| s.child("暂无历史报告"))
                        .children(state.reports.iter().rev().map(|report| {
                            div()
                                .border_1()
                                .border_color(border())
                                .rounded(px(8.))
                                .p(px(12.))
                                .flex_none()
                                .child(report.summary())
                        })),
                )
                .into_any_element();
        }
        let label = |t: &'static str| div().text_color(fg_muted()).text_size(px(12.)).child(t);
        let config = div()
            .id("load-config")
            .w(px(355.))
            .flex_none()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12.))
            .pr(px(14.))
            .child(label("测试场景"))
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .children(PRESETS.iter().enumerate().map(|(i, (name, _))| {
                        self.action(
                            format!("preset-{i}"),
                            *name,
                            state.preset == i,
                            cx,
                            move |app, cx| {
                                app.features.api.workbench.performance.preset = i;
                                cx.notify()
                            },
                        )
                    })),
            )
            .child(label("并发上限"))
            .child(div().flex().gap(px(4.)).children((0..4).map(|i| {
                self.action(
                    format!("concurrency-{i}"),
                    (i + 1).to_string(),
                    state.parallel == i,
                    cx,
                    move |app, cx| {
                        app.features.api.workbench.performance.parallel = i;
                        cx.notify()
                    },
                )
            })))
            .child(label("目标请求"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .border_1()
                    .border_color(border())
                    .rounded(px(5.))
                    .child(
                        div()
                            .pl(px(6.))
                            .font_weight(WEIGHT_BOLD)
                            .text_color(method_color(API_METHODS[api.method_idx]))
                            .child(API_METHODS[api.method_idx]),
                    )
                    .child(div().flex_1().min_w(px(0.)).child(self.input_box(
                        InputId::ApiUrl,
                        "https://example.com/api",
                        cx,
                    ))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(format!(
                        "参数 · {}   请求头 · {}",
                        api.workbench.current().pairs[0]
                            .iter()
                            .filter(|p| p.enabled && !p.key.trim().is_empty())
                            .count(),
                        api.workbench.current().pairs[1]
                            .iter()
                            .filter(|p| p.enabled && !p.key.trim().is_empty())
                            .count()
                    ))
                    .child(self.action("load-review", "预览请求", false, cx, |a, cx| {
                        a.review_request(false, None, false, cx)
                    }))
                    .child(
                        self.action("edit-target", "编辑请求", false, cx, |app, cx| {
                            app.features.api.workbench.return_to_load = true;
                            app.features.api.tab = 1;
                            cx.notify()
                        }),
                    ),
            )
            .children(
                [
                    ("模式", "按次数".into()),
                    (
                        "实际并发",
                        (state.parallel + 1)
                            .min(PRESETS[state.preset].1)
                            .to_string(),
                    ),
                    ("总次数", PRESETS[state.preset].1.to_string()),
                    ("超时（ms）", api.workbench.current().timeout.clone()),
                    ("成功判定", "HTTP 2xx".into()),
                ]
                .into_iter()
                .map(|(key, value)| {
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(label(key))
                        .child(value)
                }),
            )
            .child(label("仅测试有权访问的接口。写操作会重复执行。"))
            .child(self.action(
                "run-benchmark",
                if running { "停止" } else { "开始压测" },
                true,
                cx,
                Self::benchmark,
            ));
        let latest = state.reports.last();
        let placeholder = Report::default();
        let data = if running {
            &placeholder
        } else {
            latest.unwrap_or(&placeholder)
        };
        let complete = state
            .active
            .as_ref()
            .map(|p| p.complete.load(Ordering::Relaxed))
            .unwrap_or(data.samples.len());
        let plan = state.active.as_ref().map(|p| p.total).unwrap_or_else(|| {
            if latest.is_some() {
                data.plan
            } else {
                PRESETS[state.preset].1
            }
        });
        let status = if let Some(p) = &state.active {
            if p.stop.load(Ordering::Relaxed) {
                "正在等待已发送的请求"
            } else {
                "运行中"
            }
        } else if latest.is_none() {
            "待运行"
        } else if complete < plan {
            "已停止"
        } else {
            "已完成"
        };
        let mut report = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .border_l_1()
            .border_color(border())
            .pl(px(20.))
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(div().font_weight(WEIGHT_SEMIBOLD).child("性能概览"))
                    .child(label(status))
                    .child(div().flex_1())
                    .when(!running && latest.is_some(), |s| {
                        s.child(self.action(
                            "copy-benchmark",
                            "复制报告",
                            false,
                            cx,
                            |app, cx| {
                                if let Some(r) =
                                    app.features.api.workbench.performance.reports.last()
                                {
                                    cx.write_to_clipboard(ClipboardItem::new_string(r.summary()));
                                    app.set_toast("已复制报告", cx)
                                }
                            },
                        ))
                        .child(self.action(
                            "save-benchmark",
                            "导出",
                            false,
                            cx,
                            |app, cx| {
                                if let Some(r) =
                                    app.features.api.workbench.performance.reports.last()
                                {
                                    app.save_file("report.md", r.summary().into_bytes(), cx)
                                }
                            },
                        ))
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .bg(inset_color())
                            .rounded_full()
                            .h(px(6.))
                            .child(
                                div()
                                    .h_full()
                                    .bg(accent_color())
                                    .rounded_full()
                                    .w(relative(complete as f32 / plan as f32)),
                            ),
                    )
                    .child(format!("{complete} / {plan}")),
            );
        let missing = data.samples.is_empty();
        let mut body = div()
            .id("active-report")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(13.))
            .child(
                div().flex().gap(px(10.)).children(
                    [
                        (
                            "成功率",
                            format!(
                                "{:.0}%",
                                100. * data.passed as f64 / data.samples.len().max(1) as f64
                            ),
                        ),
                        ("吞吐量 · RPS", format!("{:.2}", data.rps())),
                        ("平均延迟 · ms", format!("{:.1}", data.mean())),
                    ]
                    .into_iter()
                    .map(|(title, value)| {
                        div()
                            .flex_1()
                            .rounded(px(12.))
                            .p(px(14.))
                            .bg(inset_color())
                            .child(label(title))
                            .child(
                                div()
                                    .mt(px(8.))
                                    .text_size(px(23.))
                                    .font_weight(WEIGHT_SEMIBOLD)
                                    .child(if missing { "—".into() } else { value }),
                            )
                    }),
                ),
            );
        if missing {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(12.))
                    .text_color(fg_secondary())
                    .child(crate::app::kit_icon("activity", 34., accent_color()))
                    .child(if running {
                        "正在收集延迟样本"
                    } else {
                        "完成测试后查看延迟分布和响应状态"
                    }),
            );
        } else {
            let max = data.pct(100).max(1) as f32;
            body = body
                .child(div().mt(px(6.)).text_color(fg_secondary()).child(format!(
                    "{}    ·    {}    ·    并发 {}",
                    data.target, data.at, data.parallel
                )))
                .child(
                    div()
                        .mt(px(10.))
                        .font_weight(WEIGHT_SEMIBOLD)
                        .child("延迟分布"),
                )
                .children([50, 95, 99, 100].into_iter().map(|p| {
                    let ms = data.pct(p);
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(div().w(px(42.)).child(if p == 100 {
                            "最长".to_owned()
                        } else {
                            format!("P{p}")
                        }))
                        .child(
                            div()
                                .flex_1()
                                .bg(inset_color())
                                .h(px(12.))
                                .rounded(px(4.))
                                .child(
                                    div()
                                        .h_full()
                                        .rounded(px(4.))
                                        .bg(accent_color())
                                        .w(relative(ms as f32 / max)),
                                ),
                        )
                        .child(div().w(px(78.)).text_right().child(format!("{ms} ms")))
                }))
                .child(
                    div()
                        .mt(px(12.))
                        .font_weight(WEIGHT_SEMIBOLD)
                        .child(format!(
                            "响应状态    ·    成功 {}    失败 {}",
                            data.passed,
                            complete - data.passed
                        )),
                )
                .child(data.status_text());
        }
        report = report.child(body);
        panel
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .child(config)
                    .child(report),
            )
            .into_any_element()
    }

    pub(in crate::app) fn benchmark(&mut self, cx: &mut Context<Self>) {
        if let Some(active) = self.features.api.workbench.performance.active.as_ref() {
            active.stop.store(true, Ordering::Relaxed);
            cx.notify();
            return;
        }
        let step = match self.api_request_step_from_forms() {
            Ok(s) => s,
            Err(e) => {
                self.set_toast(e, cx);
                return;
            }
        };
        let env = self.features.api.workbench.env.clone();
        let state = &mut self.features.api.workbench.performance;
        let parallel = state.parallel + 1;
        let progress = Arc::new(Progress::new(PRESETS[state.preset].1));
        state.active = Some(progress.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                if !this
                    .update(cx, |app, cx| {
                        if app
                            .features
                            .api
                            .workbench
                            .performance
                            .active
                            .as_ref()
                            .is_some_and(|s| Arc::ptr_eq(s, &progress))
                        {
                            cx.notify();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
        let progress = state.active.as_ref().unwrap().clone();
        let task = cx.background_spawn(async move {
            run_batch(
                &progress,
                parallel,
                report_target(&step.method, &step.url),
                || {
                    let mut result =
                        super::runtime::execute(&step, &mut env.clone(), true, None, false);
                    if !result.ok() && result.response.error.is_none() {
                        result.response.error = Some(result.summary())
                    }
                    result.response
                },
            )
        });
        cx.spawn(async move |this, cx| {
            let report = task.await;
            let _ = this.update(cx, |app, cx| {
                let state = &mut app.features.api.workbench.performance;
                state.active = None;
                state.reports.push(report);
                if state.reports.len() > 20 {
                    state.reports.remove(0);
                }
                cx.notify()
            });
        })
        .detach()
    }
}

#[cfg(test)]
mod tests {
    use super::{AtomicUsize, Ordering, Progress, report_target, run_batch};
    #[test]
    fn aggregates_bounded_batch_and_redacts_report() {
        let p = Progress::new(10);
        let i = AtomicUsize::new(0);
        let target = report_target(
            "GET",
            "http://user:secret@localhost:8023/private?api_key=secret",
        );
        let r = run_batch(&p, 3, target, || {
            let n = i.fetch_add(1, Ordering::SeqCst);
            crate::net::HttpResponse {
                elapsed_ms: (n + 1) as u128,
                status: Some(if n < 7 { 200 } else { 500 }),
                ..Default::default()
            }
        });
        assert_eq!((r.pct(50), r.pct(95), r.pct(99)), (5, 10, 10));
        assert_eq!(r.mean(), 5.5);
        assert_eq!((r.passed, r.statuses[&500], r.parallel), (7, 3, 3));
        assert_eq!(p.complete.load(Ordering::Relaxed), 10);
        assert_eq!(r.target, "GET http://localhost:8023");
        assert!(!r.summary().contains("secret"));
    }
    #[test]
    fn stopped_batch_does_not_issue_remaining_requests() {
        let p = Progress::new(5);
        let r = run_batch(&p, 1, String::new(), || {
            p.stop.store(true, Ordering::Relaxed);
            crate::net::HttpResponse {
                error: Some("private".into()),
                ..Default::default()
            }
        });
        assert_eq!(r.samples.len(), 1);
        assert_eq!(r.passed, 0);
        assert!(!r.summary().contains("private"));
    }
}
