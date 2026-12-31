use super::{
    speech::{self, Event},
    *,
};
use std::sync::mpsc::TryRecvError;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Starting,
    Listening,
    Finishing,
    Waiting,
    Speaking,
}

pub(super) struct Voice {
    pub chat: bool,
    pub phase: Phase,
    pub partial: String,
    pub levels: [f32; 24],
    listener: Option<speech::Job>,
    speaker: Option<speech::Job>,
    resume_at: Option<Instant>,
    poll: Option<Task<()>>,
    observers: Option<(Subscription, Subscription)>,
}

impl Voice {
    fn new(chat: bool) -> Self {
        Self {
            chat,
            phase: Phase::Starting,
            partial: String::new(),
            levels: [0.; 24],
            listener: None,
            speaker: None,
            resume_at: None,
            poll: None,
            observers: None,
        }
    }

    fn after_playback(&mut self) {
        self.phase = Phase::Starting;
        self.speaker = None;
        self.partial.clear();
        self.levels.fill(0.);
        // 给设备缓冲区留出尾音时间，打断朗读时也不要录入扬声器的残音。
        self.resume_at = Some(Instant::now() + Duration::from_millis(200));
    }

    fn next_event(&mut self) -> Option<Event> {
        if self.resume_at.is_some_and(|at| Instant::now() >= at) {
            self.resume_at = None;
            self.listener.as_ref()?.resume();
        }
        let job = self.speaker.as_ref().or(self.listener.as_ref())?;
        match job.try_recv() {
            Ok(event) => Some(event),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Event::Error("语音服务意外退出，请重试".into()))
            }
        }
    }
}

fn append_text(draft: &mut String, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    if draft.ends_with(|c: char| c.is_ascii_alphanumeric())
        && text.starts_with(|c: char| c.is_ascii_alphanumeric())
    {
        draft.push(' ');
    }
    draft.push_str(text);
}

fn hang_up(text: &str) -> bool {
    matches!(
        text.trim_end_matches(['。', '！', '.', '!']),
        "结束语音对话" | "结束语音聊天" | "退出语音模式" | "停止语音对话" | "挂断电话"
    )
}

fn narration(text: &str, private: bool) -> String {
    if private {
        return "结果里有工作区数据，请在屏幕上查看。".into();
    }
    use std::sync::LazyLock;
    static SKIP: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?s)```.*?(?:```|$)|`[^`\n]*`|https?://[^\s)）。，]+|[*#_~>\[\]]")
            .unwrap()
    });
    let text = redact(text);
    let text = SKIP.replace_all(&text, "");
    let text = text
        .lines()
        .filter(|s| !s.contains('|'))
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return "请在屏幕上查看完整回答。".into();
    }
    let mut chars = text.chars();
    let mut short: String = chars.by_ref().take(480).collect();
    if chars.next().is_some() {
        if let Some(pos) = short.rfind(['。', '！', '？', '!', '?']) {
            short.truncate(pos);
        }
        short.push_str("。其余内容请在屏幕上查看。");
    }
    short
}

impl GxboardApp {
    pub(in crate::app) fn dictate_shortcut(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.features.assistant.voice.as_ref() {
            None => self.begin_voice_input(false, w, cx),
            Some(v) if !v.chat => self.voice_primary(cx),
            _ => {}
        }
    }

    pub(super) fn begin_voice_input(&mut self, chat: bool, w: &mut Window, cx: &mut Context<Self>) {
        let a = &self.features.assistant;
        if !a.visible
            || a.voice.is_some()
            || a.task.is_some()
            || a.bookmark_loading.is_some()
            || !w.is_window_active()
            || !w.visibility().is_visible()
            || (chat && (!self.features.forms.chat_input.is_empty() || !a.refs.is_empty()))
        {
            return;
        }
        if a.composer
            .borrow()
            .as_ref()
            .and_then(|e| e.upgrade())
            .is_some_and(|e| e.read(cx).is_composing())
        {
            return;
        }
        let mut voice = Voice::new(chat);
        voice.listener = Some(speech::listen());
        self.mount_voice(voice, w, cx);
    }

    fn mount_voice(&mut self, mut voice: Voice, w: &mut Window, cx: &mut Context<Self>) {
        voice.observers = Some((
            cx.observe_window_activation(w, |app, w, cx| {
                if !w.is_window_active() {
                    app.suspend_voice(cx);
                }
            }),
            cx.observe_window_visibility(w, |app, visibility, _, cx| {
                if !visibility.is_visible() {
                    app.suspend_voice(cx);
                }
            }),
        ));
        voice.poll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(45))
                    .await;
                if !this
                    .update(cx, |app, cx| {
                        while let Some(event) = app
                            .features
                            .assistant
                            .voice
                            .as_mut()
                            .and_then(Voice::next_event)
                        {
                            app.voice_event(event, cx);
                        }
                        app.features.assistant.voice.is_some()
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        }));
        self.composer_changed();
        self.features.assistant.dismissed = true;
        self.features.assistant.voice = Some(voice);
        self.features.active_input = None;
        w.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(super) fn release_voice(&mut self, keep: bool) {
        if let Some(voice) = self.features.assistant.voice.take() {
            if keep {
                append_text(&mut self.features.forms.chat_input, &voice.partial);
            }
            self.features.active_input = Some(InputId::ChatInput);
        }
    }

    fn suspend_voice(&mut self, cx: &mut Context<Self>) {
        if self.features.assistant.voice.is_some() {
            self.release_voice(true);
            self.features.assistant.error = "切到后台，语音已结束".into();
            cx.notify();
        }
    }

    pub(super) fn end_voice_input(&mut self, cx: &mut Context<Self>) {
        let pending = self
            .features
            .assistant
            .task
            .as_ref()
            .is_some_and(|t| t.voice);
        self.release_voice(false);
        if pending {
            self.stop_task(cx);
        }
        cx.notify();
    }

    pub(super) fn voice_primary(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.features.assistant.voice.as_mut() else {
            return;
        };
        match v.phase {
            Phase::Listening => {
                if let Some(job) = &v.listener {
                    job.finish();
                    v.phase = Phase::Finishing;
                }
            }
            Phase::Speaking if v.chat => v.after_playback(),
            _ => return,
        }
        cx.notify();
    }

    fn voice_event(&mut self, event: Event, cx: &mut Context<Self>) {
        let Some(v) = self.features.assistant.voice.as_mut() else {
            return;
        };
        match event {
            Event::Ready if v.phase == Phase::Starting => v.phase = Phase::Listening,
            Event::Partial { text, level } if v.phase == Phase::Listening => {
                v.levels.rotate_left(1);
                v.levels[23] = level.clamp(0., 1.);
                v.partial = text;
            }
            Event::Final(text) if matches!(v.phase, Phase::Listening | Phase::Finishing) => {
                let chat = v.chat;
                let text = text.trim();
                if text.is_empty() {
                    self.release_voice(true);
                    self.features.assistant.error = "没听清，请靠近麦克风再试一次".into();
                } else if chat && hang_up(text) {
                    self.release_voice(false);
                } else if !chat
                    || text.starts_with('/')
                    || !self.features.forms.chat_input.is_empty()
                    || !self.features.assistant.refs.is_empty()
                {
                    self.release_voice(false);
                    append_text(&mut self.features.forms.chat_input, text);
                    self.composer_changed();
                    if chat {
                        self.features.assistant.error = "请核对草稿和引用后手动发送".into();
                    }
                } else {
                    v.partial.clear();
                    v.phase = Phase::Waiting;
                    self.features.forms.chat_input = text.to_owned();
                    self.submit_message(true, cx);
                }
            }
            Event::Spoken if v.phase == Phase::Speaking && v.chat => v.after_playback(),
            Event::Spoken if v.phase == Phase::Speaking => self.release_voice(false),
            Event::Error(message) => {
                self.release_voice(true);
                self.features.assistant.error = message;
            }
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn speak_answer(&mut self, task: &Run, text: &str) {
        let assistant = &mut self.features.assistant;
        if !assistant.visible || text.trim().is_empty() {
            return;
        }
        if !task.voice {
            if self.state.assistant.auto_read && !task.private_result && assistant.voice.is_none() {
                assistant.pending_reading = Some(narration(text, false));
            }
            return;
        }
        if let Some(v) = &mut assistant.voice
            && v.phase == Phase::Waiting
            && let Some(listener) = &v.listener
        {
            v.phase = Phase::Speaking;
            v.speaker = Some(listener.speak(narration(text, task.private_result)));
        }
    }

    pub(super) fn play_pending_reply(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let a = &mut self.features.assistant;
        let Some(text) = a.pending_reading.take() else {
            return;
        };
        // 回复到达时窗口可能已隐藏。丢弃这轮朗读，避免切回来后突然播放。
        if self.state.assistant.auto_read
            && a.visible
            && a.conversation_visible
            && !a.history
            && a.menu.is_empty()
            && a.voice.is_none()
            && a.task.is_none()
            && self.dialog.is_none()
            && self.features.forms.chat_input.is_empty()
            && w.is_window_active()
            && w.visibility().is_visible()
        {
            self.read_aloud(text, w, cx);
        }
    }

    pub(super) fn read_message(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let a = &self.features.assistant;
        if !a.visible || a.voice.is_some() || a.task.is_some() || !w.is_window_active() {
            return;
        }
        let Some(message) = self.state.messages.get(index) else {
            return;
        };
        self.read_aloud(narration(&message.content, false), w, cx);
    }

    fn read_aloud(&mut self, text: String, w: &mut Window, cx: &mut Context<Self>) {
        let mut voice = Voice::new(false);
        voice.phase = Phase::Speaking;
        voice.speaker = Some(speech::speak(text));
        self.mount_voice(voice, w, cx);
    }
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "workspace-tests")]
    use super::{Event, GxboardApp, Mode};
    use super::{Phase, Voice, hang_up, narration};
    #[cfg(feature = "workspace-tests")]
    use gpui::{AppContext, Context, px, size};

    #[test]
    fn narrate_plain_text_and_keep_private_outputs_on_screen() {
        assert_eq!(
            narration("你好，**青野**。\n```sh\nrm example\n```", false),
            "你好，青野。"
        );
        assert!(!narration("password=12345", false).contains("12345"));
        assert!(!narration("https://example.org/secret", false).contains("secret"));
        assert!(!narration("我的服务器", true).contains("服务器"));
        assert!(narration(&"测".repeat(600), false).contains("其余内容"));
        assert!(hang_up("结束语音对话。"));
        assert!(!hang_up("怎么结束语音对话？"));
    }

    #[test]
    fn interrupt_waits_for_output_to_drain_before_reopening() {
        let mut v = Voice::new(true);
        v.phase = Phase::Speaking;
        v.after_playback();
        assert!(v.phase == Phase::Starting && v.resume_at.is_some());
        assert!(v.next_event().is_none());
    }

    #[cfg(feature = "workspace-tests")]
    #[gpui::test]
    fn text_reading_requires_opt_in_and_discards_hidden_or_private_replies(
        cx: &mut gpui::TestAppContext,
    ) {
        let board =
            cx.new(|cx| GxboardApp::from_workspace(Default::default(), Default::default(), cx));
        board.update(cx, |app, cx| {
            app.show_assistant(cx);
            let mut task = super::Run::default();
            app.speak_answer(&task, "默认不读");
            assert!(app.features.assistant.pending_reading.is_none());
            app.state.assistant.auto_read = true;
            app.speak_answer(&task, "你好，**青野**");
            assert_eq!(
                app.features.assistant.pending_reading.as_deref(),
                Some("你好，青野")
            );
            assert!(app.features.assistant.voice.is_none());
            app.dismiss_assistant();
            assert!(app.features.assistant.pending_reading.is_none());
            app.speak_answer(&task, "迟到的回答");
            assert!(app.features.assistant.pending_reading.is_none());
            app.show_assistant(cx);
            task.private_result = true;
            app.speak_answer(&task, "工作区明细");
            assert!(app.features.assistant.pending_reading.is_none());
        });
    }

    #[cfg(feature = "workspace-tests")]
    fn fake_ready(app: &mut GxboardApp, chat: bool, cx: &mut Context<GxboardApp>) {
        app.features.assistant.voice = Some(Voice::new(chat));
        app.voice_event(Event::Ready, cx);
        for text in ["不完整", "实时字幕"] {
            app.voice_event(
                Event::Partial {
                    text: text.into(),
                    level: 0.5,
                },
                cx,
            );
        }
    }

    #[cfg(feature = "workspace-tests")]
    #[gpui::test]
    fn dictation_uses_only_the_final_transcript_and_never_sends(cx: &mut gpui::TestAppContext) {
        let board =
            cx.new(|cx| GxboardApp::from_workspace(Default::default(), Default::default(), cx));
        board.update(cx, |app, cx| {
            app.show_assistant(cx);
            app.features.forms.chat_input = "Hello".into();
            fake_ready(app, false, cx);
            app.end_voice_input(cx);
            assert_eq!(app.features.forms.chat_input, "Hello");
            fake_ready(app, false, cx);
            app.voice_event(Event::Final("World".into()), cx);
            assert_eq!(app.features.forms.chat_input, "Hello World");
            fake_ready(app, false, cx);
            app.dismiss_assistant();
            app.voice_event(Event::Final("迟到的结果".into()), cx);
            assert_eq!(app.features.forms.chat_input, "Hello World实时字幕");
            assert!(app.state.messages.is_empty() && app.features.assistant.voice.is_none());
        });
    }

    #[cfg(feature = "workspace-tests")]
    #[gpui::test]
    fn handsfree_requires_review_and_cannot_confirm_its_own_action(cx: &mut gpui::TestAppContext) {
        let board =
            cx.new(|cx| GxboardApp::from_workspace(Default::default(), Default::default(), cx));
        board.update(cx, |app, cx| {
            app.show_assistant(cx);
            app.state.assistant.mode = Mode::Auto;
            fake_ready(app, true, cx);
            app.voice_event(Event::Final("你好，请帮我打开笔记。".into()), cx);
            app.voice_event(Event::Final("确认".into()), cx);
            assert_eq!(app.state.messages.len(), 1);
            assert!(
                app.features
                    .assistant
                    .task
                    .as_ref()
                    .is_some_and(|t| t.voice && t.review)
            );
            assert!(app.desktop.active().is_none());
            app.approve_batch(false, cx);
            assert!(app.features.assistant.voice.is_none());
            fake_ready(app, true, cx);
            app.voice_event(Event::Final("结束语音对话。".into()), cx);
            assert!(app.features.assistant.voice.is_none());
            fake_ready(app, true, cx);
            app.voice_event(Event::Final("/shell test".into()), cx);
            assert_eq!(app.features.forms.chat_input, "/shell test");
            assert_eq!(app.state.messages.len(), 2);
            assert!(
                app.features.assistant.task.is_none() && app.features.assistant.voice.is_none()
            );
        });
    }

    #[cfg(feature = "workspace-tests")]
    #[gpui::test]
    fn voice_display_releases_input_on_escape_and_window_deactivation(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|app| {
            gpui_component::init(app);
            crate::theme::sync_components(app);
            app.set_reduce_motion(true);
        });
        let board = cx.new(|cx| {
            let mut app = GxboardApp::from_workspace(Default::default(), Default::default(), cx);
            app.show_assistant(cx);
            app.assistant_menu("voice", cx);
            app
        });
        let (_, cx) = cx.add_window_view(|w, cx| gpui_component::Root::new(board.clone(), w, cx));
        cx.simulate_resize(size(px(780.), px(590.)));
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.update(|window, app| window.simulate_next_frame(app));
            cx.run_until_parked();
            cx.update(|window, app| window.draw(app).clear(app));
        };
        draw(cx);
        assert!(cx.debug_bounds("voice-intro").is_some());
        for escape in [true, false] {
            cx.update(|w, cx| {
                w.activate_window();
                board.update(cx, |app, cx| {
                    app.mount_voice(Voice::new(true), w, cx);
                    app.voice_event(Event::Ready, cx);
                    app.voice_event(
                        Event::Partial {
                            text: "未发送".into(),
                            level: 0.6,
                        },
                        cx,
                    );
                });
            });
            draw(cx);
            assert!(cx.debug_bounds("voice-strip").is_some());
            if escape {
                cx.simulate_keystrokes("escape")
            } else {
                cx.deactivate_window()
            }
            draw(cx);
            board.read_with(cx, |app, _| {
                assert!(app.features.assistant.visible && app.features.assistant.voice.is_none());
                assert_eq!(
                    app.features.forms.chat_input,
                    if escape { "" } else { "未发送" }
                );
                assert!(app.state.messages.is_empty());
            });
        }
    }
}
