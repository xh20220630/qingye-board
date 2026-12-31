use super::*;
use crate::app::voice_studio::service;
use gpui_component::{Disableable, scroll::ScrollableElement};
use std::os::windows::process::CommandExt;

#[derive(Deserialize)]
struct Sound {
    id: String,
    name: String,
    engine: String,
    source: String,
}

#[derive(Default)]
pub(super) struct Library {
    selected: Option<service::ReplyVoice>,
    options: Vec<Sound>,
    expanded: bool,
    loading: bool,
    error: bool,
    pub saving: bool,
}

impl Library {
    pub fn refresh(&mut self) {
        self.selected = service::assistant_voice();
        self.expanded = false;
        self.error = false;
    }
}

fn studio(args: &[&str]) -> Option<Vec<u8>> {
    let (mut command, _files) = service::reply_command().ok()?;
    let output = command
        .args(args)
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

impl GxboardApp {
    fn toggle_sounds(&mut self, cx: &mut Context<Self>) {
        let sounds = &mut self.features.assistant.sounds;
        sounds.expanded = !sounds.expanded;
        cx.notify();
        if !sounds.expanded || sounds.loading || sounds.saving {
            return;
        }
        sounds.loading = true;
        sounds.error = false;
        let list = cx.background_spawn(async move {
            let json = studio(&["--voices"])?;
            serde_json::from_slice::<Vec<Sound>>(&json).ok()
        });
        cx.spawn(async move |this, cx| {
            let result = list.await;
            let _ = this.update(cx, |app, cx| {
                let sounds = &mut app.features.assistant.sounds;
                sounds.loading = false;
                sounds.error = result.is_none();
                sounds.options = result.unwrap_or_default();
                cx.notify();
            });
        })
        .detach();
    }

    fn choose_sound(&mut self, id: String, cx: &mut Context<Self>) {
        let sounds = &mut self.features.assistant.sounds;
        if sounds.saving {
            return;
        }
        sounds.saving = true;
        cx.notify();
        let save = cx.background_spawn(async move {
            if id.is_empty() {
                service::reset_assistant_voice()
            } else {
                studio(&["--select", &id]).is_some()
            }
        });
        cx.spawn(async move |this, cx| {
            let saved = save.await;
            let _ = this.update(cx, |app, cx| {
                let sounds = &mut app.features.assistant.sounds;
                sounds.saving = false;
                if saved {
                    sounds.refresh();
                } else {
                    app.set_toast("无法设置回复音色，请在语音工作室检查模型", cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn auto_read_switch(&self, cx: &mut Context<Self>) -> AnyElement {
        crate::ui::form::switch("auto-read")
            .label("自动朗读文字回复")
            .checked(self.state.assistant.auto_read)
            .on_click(cx.listener(|app, on: &bool, _, cx| {
                app.state.assistant.auto_read = *on;
                app.persist();
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn reply_sound_picker(&self, cx: &mut Context<Self>) -> Div {
        let sounds = &self.features.assistant.sounds;
        let (selected, current) = sounds
            .selected
            .as_ref()
            .map(|s| (s.voice.as_str(), s.name.as_str()))
            .unwrap_or(("", "Windows 系统语音"));
        let mut view = ui::col().gap(px(6.)).child(
            ui::row()
                .child(
                    command_button("reply-sound", false)
                        .ghost()
                        .bg(inset_color())
                        .rounded(px(12.))
                        .disabled(sounds.saving)
                        .child(kit_icon("volume-2", 15., fg_secondary()))
                        .child(div().truncate().max_w(px(282.)).child(if sounds.saving {
                            "正在保存音色…".into()
                        } else {
                            format!("回复音色 · {current}")
                        }))
                        .child(kit_icon(
                            if sounds.expanded {
                                "chevron-up"
                            } else {
                                "chevron-down"
                            },
                            14.,
                            fg_muted(),
                        ))
                        .on_click(cx.listener(|app, _, _, cx| app.toggle_sounds(cx))),
                )
                .child(div().flex_1())
                .child(self.auto_read_switch(cx))
                .child(
                    studio::mini("manage-sounds", "audio-lines", "管理或录制音色")
                        .w(px(116.))
                        .gap(px(5.))
                        .child("语音工作室")
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.dismiss_assistant();
                            app.open_voice_studio(cx);
                        })),
                ),
        );
        if !sounds.expanded {
            return view;
        }
        if sounds.loading {
            return view.child(ui::muted("正在读取本机音色…"));
        }
        let mut list = ui::col().max_h(px(158.)).min_h_0().pr(px(8.)).gap_1();
        let system = Sound {
            id: String::new(),
            name: "Windows 系统语音".into(),
            engine: "系统".into(),
            source: String::new(),
        };
        for (i, sound) in std::iter::once(&system)
            .chain(sounds.options.iter())
            .enumerate()
        {
            let id = sound.id.clone();
            let picked = selected == id;
            let origin = match sound.source.as_str() {
                "preset" => "预设 · ",
                "local" => "个人 · ",
                _ => "",
            };
            let engine = match sound.engine.as_str() {
                "breeze" => "Breeze",
                "kokoro" => "Kokoro",
                _ => "系统",
            };
            list = list.child(
                ws::item(("reply-voice", i), picked)
                    .h(px(34.))
                    .flex_none()
                    .child(kit_icon(
                        if picked { "check" } else { "audio-lines" },
                        14.,
                        fg_secondary(),
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(sound.name.clone()),
                    )
                    .child(ui::muted(format!("{origin}{engine}")))
                    .on_click(cx.listener(move |app, _, _, cx| app.choose_sound(id.clone(), cx))),
            );
        }
        view = view.child(list.overflow_y_scrollbar().id("reply-sounds"));
        if sounds.error || sounds.options.is_empty() {
            view = view.child(ui::muted(
                "未找到可用的工作室音色，请在语音工作室检查模型和运行环境。",
            ));
        }
        view
    }
}
