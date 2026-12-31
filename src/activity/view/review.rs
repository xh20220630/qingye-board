use super::*;
use crate::{activity::model::duration, ui::workspace as ws};
use chrono::{Datelike, Local, NaiveDate};
use qingye_activity_core::day::Day;
use std::sync::Arc;

impl Journal {
    pub(super) fn show_day(&mut self, date: Option<NaiveDate>, cx: &mut Context<Self>) {
        self.date = date;
        cx.notify();
    }

    pub(super) fn last_day(&self, today: NaiveDate) -> NaiveDate {
        self.history
            .sessions
            .iter()
            .filter_map(|s| Day::date_range(s).map(|(_, last)| last))
            .max()
            .unwrap_or(today)
            .max(today)
    }

    pub(super) fn review(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let today = Local::now().date_naive();
        let date = self.date.unwrap_or(today);
        let day = Arc::new(Day::build(&self.history.sessions, date));
        let title = date.format("%Y 年 %-m 月 %-d 日").to_string();
        let next = date.succ_opt();
        let previous = date.pred_opt();
        let last = self.last_day(today);
        let header = row()
            .flex_none()
            .h(px(70.))
            .px(px(24.))
            .child(
                mini("prev-day", "chevron-left", "前一天")
                    .disabled(previous.is_none())
                    .on_click(cx.listener(move |app, _, _, cx| app.show_day(previous, cx))),
            )
            .child(heading(title).text_size(px(19.)).w(px(178.)).text_center())
            .child(
                mini("next-day", "chevron-right", "后一天")
                    .disabled(date >= last)
                    .on_click(cx.listener(move |app, _, _, cx| app.show_day(next, cx))),
            )
            .child(
                action("yesterday", "rotate-ccw-clock", "昨天", false)
                    .ml(px(7.))
                    .disabled(today.pred_opt() == Some(date))
                    .on_click(cx.listener(move |app, _, _, cx| app.show_day(today.pred_opt(), cx))),
            )
            .child(
                action("today", "calendar-days", "今天", false)
                    .disabled(today == date)
                    .on_click(cx.listener(move |app, _, _, cx| app.show_day(None, cx))),
            )
            .child(div().flex_1())
            .child(
                action("day-md", "file-down", "导出回顾", false)
                    .tooltip("按当天顺序导出 Markdown，跨日活动只计算当天停留")
                    .disabled(day.entries.is_empty() || self.busy.is_some())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let sessions = app.history.sessions.clone();
                        app.export_to(
                            None,
                            &format!("青野足迹-回顾-{date}.md"),
                            move |path| {
                                let day = Day::build(&sessions, date);
                                qingye_activity_core::files::export(
                                    path,
                                    day.markdown(&sessions).as_bytes(),
                                )
                            },
                            cx,
                        );
                    })),
            );
        let mut panel = column().flex_1().min_h_0().child(header);
        if day.entries.is_empty() {
            let closest = self
                .history
                .sessions
                .iter()
                .filter_map(|s| Day::date_range(s))
                .flat_map(|(first, last)| [first, last])
                .min_by_key(|d| (*d - date).num_days().unsigned_abs());
            return panel
                .child(
                    column()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        .child(kit_icon("calendar-days", 28., tone(1)))
                        .child(label("这一天还没有保存的记录"))
                        .when_some(closest, |v, d| {
                            v.child(
                                action("closest", "arrow-right", "前往有记录的日期", false)
                                    .on_click(
                                        cx.listener(move |app, _, _, cx| app.show_day(Some(d), cx)),
                                    ),
                            )
                        })
                        .when(closest.is_none(), |v| {
                            v.child(muted("结束一次记录后，可以在这里按天回看。"))
                        }),
                )
                .into_any_element();
        }
        let info = format!(
            "{} 次记录　{} 个节点　{} 个应用　累计停留 {}",
            day.session_count,
            day.entries.len(),
            day.app_count,
            duration(day.foreground_ms)
        );
        let mut overview = row()
            .flex_none()
            .px(px(27.))
            .pb(px(15.))
            .border_b_1()
            .border_color(border_soft())
            .child(muted(info).flex_1());
        if width >= 840.
            && let Some((&category, &ms)) = day.categories.iter().max_by_key(|(_, ms)| **ms)
        {
            overview = overview
                .child(kit_icon("clock", 14., track::category_color(category)))
                .child(muted(format!(
                    "停留最多　{} · {}",
                    category.label(),
                    duration(ms)
                )));
        }
        let list = uniform_list(
            ("day-nodes", date.num_days_from_ce() as usize),
            day.entries.len(),
            cx.processor(move |app, entries: std::ops::Range<usize>, _, cx| {
                entries
                    .filter_map(|i| {
                        let e = day.entries.get(i)?;
                        let r = e.origin;
                        let session = app.history.sessions.get(r.session_index)?;
                        let node = session.nodes.get(r.seq - 1)?;
                        let time = e.at.format("%H:%M:%S").to_string();
                        let a = &node.activity;
                        let name = a.description();
                        let place = if a.app.is_empty() || a.subject() == a.app {
                            session.device.label()
                        } else {
                            format!("{} · {}", a.app, session.device.label())
                        };
                        let subtitle = if e.continued {
                            format!("接续前一天 · {place}")
                        } else {
                            place
                        };
                        Some(
                            ws::item(("day-node", i), false)
                                .h(px(61.))
                                .w_full()
                                .gap(px(15.))
                                .role(gpui::accesskit::Role::Button)
                                .focusable()
                                .tab_stop(true)
                                .aria_label(format!("查看原始节点，{time}，{name}"))
                                .focus_visible(|s| {
                                    s.bg(picked_color()).border_1().border_color(accent_ink())
                                })
                                .child(muted(time).flex_none().font_family(MONO))
                                .child(kit_icon(
                                    track::icon(node),
                                    17.,
                                    track::category_color(a.category),
                                ))
                                .child(
                                    column()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(3.))
                                        .child(label(name))
                                        .child(muted(subtitle)),
                                )
                                .child(muted(a.category.label()).w(px(75.)))
                                .child(
                                    muted(if e.duration_ms > 0 {
                                        duration(e.duration_ms)
                                    } else {
                                        "时间点".into()
                                    })
                                    .w(px(113.))
                                    .text_right(),
                                )
                                .child(kit_icon("chevron-right", 15., fg_secondary()))
                                .on_click(cx.listener(move |app, _, window, cx| {
                                    app.visit_node(r, window, cx)
                                }))
                                .into_any_element(),
                        )
                    })
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full();
        panel = panel
            .child(overview)
            .child(column().flex_1().min_h_0().px(px(20.)).child(list));
        panel.into_any_element()
    }
}
