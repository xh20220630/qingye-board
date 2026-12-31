use super::*;
use crate::{
    activity::{app::Format, model::duration, report::Tag},
    ui::workspace as ws,
};
use gpui_component::tooltip::Tooltip;

const GROUPS: [(&str, &str); 10] = [
    ("分类", "layers"),
    ("应用", "app-window"),
    ("内容", "scan-text"),
    ("网站", "globe"),
    ("文档", "file-text"),
    ("项目", "folder-code"),
    ("格式", "file-braces"),
    ("动作", "mouse-pointer-click"),
    ("主题", "tags"),
    ("设备", "monitor"),
];

impl Journal {
    fn hours(&self, compact: bool) -> AnyElement {
        let p = &self.history.profile;
        let peak = p.hourly_ms.iter().copied().max().unwrap_or_default();
        let peak_hour = p
            .hourly_ms
            .iter()
            .position(|&v| v == peak)
            .unwrap_or_default();
        let best = p.transitions.iter().max_by_key(|(_, count)| **count);
        let mut timeline = row().items_end().w_full().gap(px(6.));
        for (hour, &ms) in p.hourly_ms.iter().enumerate() {
            let height =
                ((if compact { 26. } else { 60. }) * (ms as f64 / peak.max(1) as f64)) as f32;
            let color = if ms == 0 {
                border()
            } else if ms == peak {
                tone(1)
            } else {
                tone(1).opacity(0.48)
            };
            let caption = format!("{hour:02}:00 – {:02}:00　{}", hour + 1, duration(ms));
            timeline = timeline.child(
                column()
                    .id(("hour", hour))
                    .flex_1()
                    .gap(px(6.))
                    .items_center()
                    .tooltip(move |w, cx| Tooltip::new(caption.clone()).build(w, cx))
                    .child(
                        div()
                            .h(px(height.max(3.)))
                            .w_full()
                            .rounded_t(px(3.))
                            .bg(color),
                    )
                    .child(
                        muted(if hour % 3 == 0 {
                            format!("{hour:02}")
                        } else {
                            " ".to_string()
                        })
                        .text_size(px(11.))
                        .font_family(MONO)
                        .h(px(15.)),
                    ),
            );
        }
        let mut summary = row()
            .child(kit_icon("clock", 15., tone(1)))
            .child(label("活跃时段"));
        if peak > 0 {
            summary = summary.child(muted(format!(
                "停留最多　{peak_hour:02}:00 – {:02}:00",
                peak_hour + 1
            )));
        }
        summary = summary.child(div().flex_1());
        if let Some((flow, count)) = best {
            summary = summary.child(muted(format!("常见切换　{flow} · {count} 次")));
        }
        column()
            .flex_none()
            .px(px(26.))
            .py(px(if compact { 6. } else { 12. }))
            .gap(px(if compact { 5. } else { 10. }))
            .child(summary)
            .child(timeline.h(px(if compact { 50. } else { 84. })))
            .into_any_element()
    }

    fn references(&self, key: &str, tag: &Tag, cx: &mut Context<Self>) -> AnyElement {
        let title = key.to_owned();
        let list = uniform_list(
            "tag-refs",
            tag.nodes.len(),
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                let Some(tag) = app.history.profile.tag_index.get(&title) else {
                    return vec![];
                };
                range
                    .filter_map(|i| {
                        let reference = *tag.nodes.get(i)?;
                        let session = app.history.sessions.get(reference.session_index)?;
                        let node = session.nodes.get(reference.seq - 1)?;
                        let name = node.activity.description();
                        let at = session
                            .at(node.offset_ms)
                            .format("%m-%d  %H:%M:%S")
                            .to_string();
                        Some(
                            ws::item(("ref", i), false)
                                .h(px(54.))
                                .gap(px(14.))
                                .w_full()
                                .role(gpui::accesskit::Role::Button)
                                .focusable()
                                .tab_stop(true)
                                .aria_label(format!("查看原始节点，{at}，{name}"))
                                .focus_visible(|s| {
                                    s.bg(picked_color()).border_1().border_color(accent_ink())
                                })
                                .child(muted(at).font_family(MONO).flex_none())
                                .child(kit_icon(
                                    track::icon(node),
                                    17.,
                                    track::category_color(node.activity.category),
                                ))
                                .child(label(name).flex_1())
                                .child(muted(if node.duration_ms == 0 {
                                    "时间点".to_string()
                                } else {
                                    duration(node.duration_ms)
                                }))
                                .child(kit_icon("chevron-right", 15., fg_secondary()))
                                .on_click(cx.listener(move |app, _, window, cx| {
                                    app.visit_node(reference, window, cx);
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
        column()
            .flex_1()
            .px(px(22.))
            .child(
                row()
                    .flex_none()
                    .h(px(78.))
                    .gap(px(12.))
                    .child(
                        mini("back-profile", "arrow-left", "返回画像").on_click(cx.listener(
                            |app, _, window, cx| {
                                app.tag = None;
                                window.focus(&app.focus, cx);
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        column()
                            .flex_1()
                            .gap(px(4.))
                            .child(heading(key.to_owned()))
                            .child(muted(format!(
                                "{} 天 · {} 个节点 · 前台停留 {} · 选择一行回看原始时间线",
                                tag.active_days,
                                tag.count,
                                duration(tag.foreground_ms)
                            ))),
                    ),
            )
            .child(list)
            .into_any_element()
    }

    pub(super) fn profile(&self, width: f32, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.history.profile;
        if p.session_ids.is_empty() {
            return self.empty_track(true, cx);
        }
        if let Some(key) = &self.tag
            && let Some(tag) = p.tag_index.get(key)
        {
            return self.references(key, tag, cx);
        }
        let days = format!(
            "活跃 {} 天 · {} 次记录 · 前台停留 {}",
            p.active_days,
            p.session_ids.len(),
            duration(p.foreground_ms)
        );
        let query = self.search.read(cx).value().trim().to_lowercase();
        let compact = height < 625. || self.information;
        let header = row()
            .h(px(if compact { 62. } else { 74. }))
            .px(px(25.))
            .flex_none()
            .border_b_1()
            .border_color(border_soft())
            .child(
                column()
                    .flex_1()
                    .gap(px(3.))
                    .child(heading("行为画像"))
                    .child(muted(days)),
            )
            .child(
                div()
                    .w(px(if width > 900. { 226. } else { 176. }))
                    .child(form::Field::new(&self.search, "筛选当前标签").kind(form::Kind::Search)),
            )
            .child(
                action("profile-json", "file-down", "导出画像", false)
                    .tooltip("导出明文 JSON，包含标签和节点索引")
                    .disabled(self.busy.is_some())
                    .on_click(cx.listener(|app, _, _, cx| app.export(Format::Profile, cx))),
            );
        let group = self.tag_group;
        let tabs = GROUPS.iter().enumerate().map(|(i, (name, symbol))| {
            tab(if width < 865. { "" } else { symbol }, name, i == group)
        });
        let mut panel = column()
            .flex_1()
            .min_h_0()
            .child(header)
            .when(height >= 590. || !self.information, |s| {
                s.child(self.hours(compact))
            })
            .child(
                row()
                    .flex_none()
                    .h(px(54.))
                    .px(px(22.))
                    .border_t_1()
                    .border_color(border_soft())
                    .child(
                        ui::segments("tag-group", group, tabs)
                            .w(px(if width < 865. { 644. } else { 804. }))
                            .on_click(cx.listener(|app, i: &usize, _, cx| {
                                app.tag_group = *i;
                                cx.notify();
                            })),
                    )
                    .when(width > 1000., |s| {
                        s.child(div().flex_1()).child(muted("按前台停留时长排序"))
                    }),
            );
        let prefix = format!("{}/", GROUPS[group].0);
        let ranked = p
            .ranked(&prefix)
            .into_iter()
            .filter(|(k, _)| *k != "分类/记录节点")
            .filter(|(k, _)| query.is_empty() || k[prefix.len()..].to_lowercase().contains(&query))
            .map(|(k, t)| {
                let color = t.nodes.first().filter(|_| group == 0).map_or(tone(1), |r| {
                    let node = &self.history.sessions[r.session_index].nodes[r.seq - 1];
                    track::category_color(node.activity.category)
                });
                (k.to_owned(), t.foreground_ms, t.count, color, t.active_days)
            })
            .collect::<Vec<_>>();
        if ranked.is_empty() {
            let help = if query.is_empty() {
                format!("还没有可识别的{}标签", GROUPS[group].0)
            } else {
                format!("没有匹配的{}标签，试试其他关键词。", GROUPS[group].0)
            };
            return panel
                .child(
                    row()
                        .flex_1()
                        .justify_center()
                        .child(kit_icon("tags", 18., fg_muted()))
                        .child(note(help)),
                )
                .into_any_element();
        }
        let max = ranked[0].1.max(1);
        let list = uniform_list(
            ("ranked", group),
            ranked.len(),
            cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| {
                        let (key, total, count, color, days) = ranked.get(i)?;
                        let text = key.strip_prefix(&prefix).unwrap_or(key).to_owned();
                        let name = key.clone();
                        let fraction = *total as f32 / max as f32;
                        let color = *color;
                        Some(
                            ws::item(("tag", i), false)
                                .h(px(50.))
                                .gap(px(14.))
                                .w_full()
                                .role(gpui::accesskit::Role::Button)
                                .focusable()
                                .tab_stop(true)
                                .aria_label(format!("{name}，{days} 天，{count} 个节点，查看来源"))
                                .focus_visible(|s| {
                                    s.bg(picked_color()).border_1().border_color(accent_ink())
                                })
                                .child(kit_icon(GROUPS[group].1, 17., color))
                                .child(label(text).w(px(if width < 860. { 166. } else { 222. })))
                                .child(
                                    row()
                                        .flex_1()
                                        .rounded_full()
                                        .bg(rail_color())
                                        .h(px(6.))
                                        .child(
                                            div()
                                                .h_full()
                                                .rounded_full()
                                                .w(relative(fraction))
                                                .bg(color.opacity(0.76)),
                                        ),
                                )
                                .child(
                                    muted(format!("{days} 天 · {count} 个节点"))
                                        .text_right()
                                        .w(px(134.)),
                                )
                                .child(muted(duration(*total)).text_right().w(px(100.)))
                                .child(kit_icon("chevron-right", 15., fg_secondary()))
                                .on_click(cx.listener(move |app, _, window, cx| {
                                    app.tag = Some(name.clone());
                                    window.focus(&app.focus, cx);
                                    cx.notify();
                                }))
                                .into_any_element(),
                        )
                    })
                    .collect()
            }),
        )
        .w_full()
        .flex_1()
        .min_h_0();
        panel = panel.child(column().flex_1().px(px(17.)).pb(px(10.)).child(list));
        panel.into_any_element()
    }
}
