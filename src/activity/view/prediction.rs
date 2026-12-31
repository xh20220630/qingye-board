use super::*;
use crate::activity::capture::Signal;
use qingye_activity_core::learning::Forecast;

fn column_forecast(
    forecast: Forecast,
    daily: bool,
    context: String,
    hold: Option<(&str, &str)>,
) -> Div {
    let (icon, title, unit, message, color) = if daily {
        (
            "calendar-clock",
            "今天可能做的事",
            "天",
            "至少需要两个已记录的往日，才能比较每天常做的事。",
            tone(0),
        )
    } else {
        (
            "route",
            "下一步可能做什么",
            "次",
            "相似情况下至少发生过两次后续操作，才会在这里给出预测。",
            tone(1),
        )
    };
    let mut body = column()
        .flex_1()
        .min_w_0()
        .gap(px(9.))
        .child(
            row()
                .child(kit_icon(icon, 18., color))
                .child(label(title).text_size(px(16.))),
        )
        .child(muted(context));
    if forecast.items.is_empty() {
        let (heading, message) = hold.unwrap_or(("样本还不够", message));
        return body.child(
            column()
                .justify_center()
                .gap(px(9.))
                .py(px(23.))
                .child(label(heading.to_owned()).text_color(fg_secondary()))
                .child(note(message.to_owned())),
        );
    }
    for (i, suggestion) in forecast.items.into_iter().enumerate() {
        let fraction = suggestion.occurrences as f32 / suggestion.samples as f32;
        let feature = &suggestion.feature;
        let subtitle = if feature.object.is_some() && !feature.app.is_empty() {
            format!("{} · {}", feature.app, feature.category.label())
        } else {
            format!("{} · {}", feature.platform, feature.category.label())
        };
        let count = format!("{} / {} {unit}", suggestion.occurrences, suggestion.samples);
        body = body.child(
            column()
                .gap(px(5.))
                .pt(px(8.))
                .child(
                    row().child(label(feature.label()).flex_1()).child(
                        label(format!("{:.0}%", fraction * 100.))
                            .text_color(color)
                            .font_family(MONO)
                            .flex_none(),
                    ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .bg(color.opacity(0.12))
                        .rounded_full()
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .w(relative(fraction))
                                .bg(color.opacity(if i == 0 { 0.96 } else { 0.64 })),
                        ),
                )
                .child(
                    row()
                        .child(muted(subtitle).flex_1())
                        .child(muted(count).flex_none()),
                ),
        );
    }
    body.child(muted(format!("统计依据　{}", forecast.basis)).mt(px(9.)))
}

impl Journal {
    pub(super) fn prediction(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let model = &self.history.model;
        let metrics = model.metrics();
        let today = chrono::Local::now().date_naive();
        let (status, hold) = match &self.live {
            Some(w) if w.stopping => (
                "正在保存",
                Some(("正在结束记录", "保存后可查看最后一次活动的预测。")),
            ),
            Some(w) if w.paused() => (
                "已暂停学习",
                Some(("记录已暂停", "继续记录后，将从新的活动开始预测。")),
            ),
            Some(w) if w.signal == Signal::Idle => (
                "暂时空闲",
                Some(("正在等待活动", "恢复使用后，将重新确认活动。")),
            ),
            Some(w) if matches!(w.signal, Signal::Private | Signal::Unavailable) => (
                "已跳过当前窗口",
                Some(("暂不预测", "回到可识别的窗口后，将重新确认活动。")),
            ),
            Some(_) if model.context().is_none() => (
                "等待新活动",
                Some((
                    "正在确认活动",
                    "切到其他应用并停留片刻，确认节点后开始预测。",
                )),
            ),
            Some(_) => ("正在学习", None),
            None if metrics.observations == 0 => (
                "本机学习",
                Some((
                    "还没有活动记录",
                    "完成一次记录或导入已有记录，即可积累样本。",
                )),
            ),
            None if model.context().is_none() => (
                "本机学习",
                Some(("上一段活动已中断", "开启新记录后，从新的活动开始预测。")),
            ),
            None => ("本机学习", None),
        };
        let context = if hold.is_some() {
            "根据最近的活动顺序判断".into()
        } else {
            let current = if self.live.is_some() {
                "最近活动"
            } else {
                "上次活动"
            };
            model
                .context()
                .map(|f| format!("{current}　{}", f.label()))
                .unwrap_or_default()
        };
        let forecast = if hold.is_some() {
            Forecast::default()
        } else {
            model.next()
        };
        let next = column_forecast(forecast, false, context, hold);
        let date = today.format("%-m 月 %-d 日").to_string();
        let daily = column_forecast(
            model.for_day(today),
            true,
            format!("{date}　按往日出现频率估计"),
            None,
        );
        let subtitle = format!(
            "{status}　{} 个行为节点 · {} 次活动切换 · {} 个活跃日",
            metrics.observations,
            metrics.transitions,
            model.active_days()
        );
        let header = row()
            .h(px(76.))
            .px(px(26.))
            .flex_none()
            .border_b_1()
            .border_color(border_soft())
            .child(
                column()
                    .flex_1()
                    .gap(px(4.))
                    .child(heading("行为预测"))
                    .child(muted(subtitle)),
            )
            .child(
                action("export-training", "file-down", "导出训练集", false)
                    .tooltip(
                        "导出已保存记录的下一步和每日样本，明文 JSONL 可能包含应用、域名和文件名",
                    )
                    .disabled(!self.can_start() || metrics.observations == 0)
                    .on_click(cx.listener(|app, _, _, cx| app.export_training(cx))),
            );
        let spacing = if width > 900. { 32. } else { 22. };
        let columns = row()
            .w_full()
            .items_start()
            .gap(px(spacing))
            .py(px(25.))
            .child(next)
            .child(div().w(px(1.)).flex_none().h(px(250.)).bg(border_soft()))
            .child(daily);
        let performance = if metrics.evaluated > 0 {
            format!(
                "首选命中 {:.0}%　共验证 {} 次，命中 {} 次",
                metrics.correct as f64 * 100. / metrics.evaluated as f64,
                metrics.evaluated,
                metrics.correct
            )
        } else {
            "有预测后，下一次实际操作会用于检验命中情况。".to_string()
        };
        let detail=column().gap(px(9.)).pt(px(19.)).border_t_1().border_color(border_soft())
            .child(row().child(kit_icon("goal",17.,tone(1))).child(label("预测表现")).child(muted(performance)))
            .child(note("百分比是相似记录中的出现频率。每次先预测，再用实际操作核对和学习。暂停、空闲和不同会话之间的操作不会连成样本。"))
            .child(note("训练集为明文，包含应用及可识别的域名、项目名、文档名或操作对象。窗口标题、画面文字和完整地址不进入训练集。"));
        column()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .id("learning-results")
                    .overflow_y_scroll()
                    .px(px(spacing))
                    .pb(px(20.))
                    .child(columns)
                    .child(detail),
            )
            .into_any_element()
    }
}
