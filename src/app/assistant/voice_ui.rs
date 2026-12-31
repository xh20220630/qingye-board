use super::{
    voice::{Phase, Voice},
    *,
};
use gpui_component::Disableable;
use ui::{col, muted, row};

fn waveform(voice: &Voice, reduced: bool) -> Div {
    let (mint, violet) = if is_dark() {
        (rgb(0x57ddc3), rgb(0xb39cff))
    } else {
        (rgb(0x068477), rgb(0x7258cd))
    };
    let mut bars = row().flex_none().h(px(30.)).gap(px(2.));
    for (i, level) in voice.levels.iter().enumerate() {
        let t = i as f32 / (voice.levels.len() - 1) as f32;
        let color = mint.blend(violet.opacity(t));
        let height = if reduced { 3. } else { 3. + 26. * level.sqrt() };
        bars = bars.child(div().w(px(2.5)).h(px(height)).rounded_full().bg(color));
    }
    bars
}

fn latest(text: &str) -> String {
    let start = text.char_indices().rev().nth(37).map_or(0, |(i, _)| i);
    if start == 0 {
        text.into()
    } else {
        format!("…{}", &text[start..])
    }
}

impl GxboardApp {
    pub(super) fn voice_intro(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let settings = &self.state.settings;
        let receiver = if let Some(agent) = crate::app::acp::agent(&settings.ai_acp) {
            Some(format!("ACP · {}", agent.name))
        } else {
            settings.ai_configured.then(|| settings.ai_model.clone())
        };
        let detail = match &receiver {
            Some(name) => format!("停顿后自动发送文字给 {name}，回答会朗读出来。"),
            None => "说「打开笔记」，停顿后自动提交并朗读。自由对话需先设置模型。".to_owned(),
        };
        ui::floating_surface()
            .id("voice-intro")
            .debug_selector(|| "voice-intro".into())
            .px(px(18.))
            .py(px(16.))
            .gap(px(9.))
            .child(self.reply_sound_picker(cx))
            .child(
                row()
                    .gap(px(12.))
                    .child(
                        col()
                            .flex_1()
                            .gap(px(5.))
                            .child(
                                row()
                                    .gap(px(8.))
                                    .child(kit_icon("audio-lines", 18., accent_color()))
                                    .child(
                                        div()
                                            .font_weight(WEIGHT_SEMIBOLD)
                                            .text_size(px(15.))
                                            .child("语音对话"),
                                    )
                                    .child(muted("本机转写 · 不保存录音")),
                            )
                            .child(
                                div()
                                    .text_color(fg_secondary())
                                    .text_size(px(13.))
                                    .child(detail),
                            )
                            .child(muted(
                                "操作前会请你确认。按 Esc 或说「结束语音对话」即可退出。",
                            )),
                    )
                    .when(receiver.is_none(), |s| {
                        s.child(
                            studio::mini("voice-settings", "settings-2", "设置模型")
                                .on_click(cx.listener(|a, _, _, cx| a.open_ai_settings(cx))),
                        )
                    })
                    .child(
                        command_button("voice-start", true)
                            .disabled(self.features.assistant.sounds.saving)
                            .rounded_full()
                            .h(px(36.))
                            .gap(px(6.))
                            .child(kit_icon("mic", 15., on_accent()))
                            .child("开始对话")
                            .on_click(cx.listener(|a, _, w, cx| a.begin_voice_input(true, w, cx))),
                    ),
            )
    }

    pub(super) fn voice_strip(&self, v: &Voice, cx: &mut Context<Self>) -> Stateful<Div> {
        let review = self
            .features
            .assistant
            .task
            .as_ref()
            .is_some_and(|t| t.review || t.waiting);
        let reading = !v.chat && v.phase == Phase::Speaking;
        let mode = if v.chat {
            "语音对话"
        } else if reading {
            "青野 AI"
        } else {
            "听写"
        };
        let (status, hint) = match v.phase {
            Phase::Starting => ("正在准备", "麦克风就绪后再说话"),
            Phase::Listening if v.chat => ("正在听", "说点什么，停顿后自动发送"),
            Phase::Listening => ("正在听", "说完停顿，文字会填入输入框"),
            Phase::Finishing => ("转写中", "正在整理最后几个字…"),
            Phase::Waiting if review => ("等待确认", "请在上方核对，麦克风已暂停"),
            Phase::Waiting => ("思考中", "正在处理，麦克风已暂停"),
            Phase::Speaking if reading => ("正在朗读", "按 Esc 停止朗读"),
            Phase::Speaking => ("正在朗读", "点「打断」继续说"),
        };
        let listening = v.phase == Phase::Listening;
        let speaking = v.phase == Phase::Speaking;
        let cancel = if v.chat {
            "结束语音对话 · Esc"
        } else if reading {
            "停止朗读 · Esc"
        } else {
            "取消本次听写 · Esc"
        };
        let mut actions = row().gap(px(9.));
        if listening || (speaking && v.chat) {
            let (icon, label) = if speaking {
                ("mic", "打断")
            } else if v.chat {
                ("arrow-up", "发送")
            } else {
                ("check", "完成")
            };
            actions = actions.child(
                command_button("voice-primary", false)
                    .ghost()
                    .rounded_full()
                    .bg(primary_soft())
                    .text_color(accent_color())
                    .h(px(34.))
                    .gap(px(5.))
                    .child(kit_icon(icon, 15., accent_color()))
                    .child(label)
                    .on_click(cx.listener(|a, _, _, cx| a.voice_primary(cx))),
            );
        }
        actions = actions.child(
            command_button("voice-end", false)
                .ghost()
                .size(px(36.))
                .p_0()
                .rounded_full()
                .accessibility_label(cancel)
                .tooltip(cancel)
                .when(v.chat, |s| s.bg(danger_text().opacity(0.13)))
                .child(if v.chat {
                    kit_icon("phone-off", 17., danger_text())
                } else {
                    kit_icon("x", 17., fg_secondary())
                })
                .on_click(cx.listener(|a, _, _, cx| a.end_voice_input(cx))),
        );
        let accent = if listening {
            success_text_color()
        } else {
            fg_secondary()
        };
        let partial = !v.partial.is_empty();
        row()
            .id("voice-strip")
            .debug_selector(|| "voice-strip".into())
            .gap(px(13.))
            .min_h(px(48.))
            .pr(px(2.))
            .child(ui::orb(42.))
            .child(
                col()
                    .flex_1()
                    .gap(px(2.))
                    .child(
                        row()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .text_color(accent)
                            .child(div().size(px(6.)).rounded_full().bg(accent))
                            .child(format!("{mode} · {status}")),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .max_h(px(44.))
                            .line_height(px(22.))
                            .overflow_hidden()
                            .text_size(px(15.))
                            .text_color(if partial { fg_color() } else { fg_secondary() })
                            .child(if partial {
                                latest(&v.partial)
                            } else {
                                hint.to_owned()
                            }),
                    ),
            )
            .when(listening, |s| s.child(waveform(v, cx.reduce_motion())))
            .when(speaking, |s| {
                s.child(kit_icon("volume-2", 19., fg_secondary()))
            })
            .child(actions)
    }
}
