use super::{
    Concept, LessonUi,
    animation::{Focus, Line, LineStream, Step, narrate},
};
use crate::{
    app::{
        assistant::redact,
        logic_canvas::{
            LogicWindow,
            document::Session,
            study::skill,
            paper::ink_mini,
            ui::{action, blue, col, colored_action, row},
        },
    },
    theme::*,
};
use gpui::{prelude::*, *};
use gpui_component::tooltip::Tooltip;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const STORY: &str = include_str!("../../../../../skills/qingye-study/references/story.md");

enum Update {
    Step(Line),
    Done(Result<String, String>),
}

enum Transport {
    Idle,
    Playing { _timer: Task<()> },
    Waiting,
    Paused,
}

enum Mode {
    Generating,
    Narrated,
    Local(&'static str),
}

// 一步在讲解里的位置：第几个主题的第几幕，以及它是否对应图中的一次变化。
#[derive(Clone, Copy)]
pub(super) struct Meta {
    pub(super) part: usize,
    pub(super) scene: usize,
    pub(super) focus: Option<Focus>,
}

pub(in crate::app::logic_canvas) struct Playback {
    doc: String,
    revision: u64,
    node: Option<String>,
    page: Option<usize>,
    pub(super) index: usize,
    story: bool,
    scenes: usize,
    mode: Mode,
    stop: Arc<AtomicBool>,
    steps: Vec<Step>,
    meta: Vec<Meta>,
    cues: Vec<usize>,
    current: usize,
    replay: usize,
    received: usize,
    transport: Transport,
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Playback {
    fn with(session: &Session, index: usize, steps: Vec<Step>, meta: Vec<Meta>) -> Self {
        let node = session.doc.topic();
        let cues = meta
            .iter()
            .enumerate()
            .filter(|(_, m)| m.focus.is_some())
            .map(|(i, _)| i)
            .collect();
        Self {
            doc: session.doc.id.clone(),
            revision: session.revision,
            node: node.map(|n| n.id.clone()),
            page: node.and_then(|n| session.reading(n)).map(|(i, _)| i),
            index,
            story: false,
            scenes: 0,
            mode: Mode::Generating,
            stop: Arc::default(),
            steps,
            meta,
            cues,
            current: 0,
            replay: 0,
            received: 0,
            transport: Transport::Idle,
        }
    }

    fn new(session: &Session, index: usize, steps: Vec<Step>) -> Self {
        let meta = steps
            .iter()
            .map(|s| Meta {
                part: index,
                scene: 0,
                focus: Some(s.focus),
            })
            .collect();
        Self::with(session, index, steps, meta)
    }

    fn story(session: &Session, beats: Vec<(Step, Meta)>) -> Self {
        let scenes = beats.iter().map(|(_, m)| m.scene + 1).max().unwrap_or(0);
        let (steps, meta): (Vec<_>, Vec<_>) = beats.into_iter().unzip();
        let mut player = Self::with(session, 0, steps, meta);
        player.story = true;
        player.scenes = scenes;
        player
    }

    fn matches(&self, session: &Session) -> bool {
        let node = session.doc.topic();
        session.doc.study.enabled
            && self.doc == session.doc.id
            && self.revision == session.revision
            && self.node.as_deref() == node.map(|n| n.id.as_str())
            && self.page == node.and_then(|n| session.reading(n)).map(|(i, _)| i)
    }

    fn key(&self) -> ElementId {
        // 只有一条箭头时，重播不改变步骤编号，也要重新开始这一帧。
        let frame = self.replay * self.steps.len() + self.current;
        let key = if matches!(self.transport, Transport::Idle) {
            "study-preview"
        } else {
            "study-frame"
        };
        (key, frame).into()
    }

    pub(super) fn frame(&self) -> (ElementId, Option<Focus>, usize, usize) {
        let meta = self.meta[self.current];
        (self.key(), meta.focus, meta.part, meta.scene)
    }

    // 当前播放到的那一幕。分幕讲解用它决定展开哪一幕、图上高亮哪一步。
    pub(super) fn beat(
        &self,
        part: usize,
        scene: usize,
    ) -> Option<(ElementId, &Step, Option<Focus>)> {
        let meta = self.meta[self.current];
        (meta.part == part && meta.scene == scene)
            .then(|| (self.key(), &self.steps[self.current], meta.focus))
    }

    // 已经拿到讲稿的步骤数。播放追上它时要等下一句。
    fn available(&self) -> usize {
        self.received
            .checked_sub(1)
            .and_then(|i| self.cues.get(i))
            .map_or(0, |&i| i + 1)
    }

    fn last(&self) -> bool {
        self.current + 1 == self.steps.len()
    }

    fn pause_at(&mut self, index: usize) {
        self.transport = Transport::Paused;
        self.current = index.min(self.steps.len() - 1);
    }

    fn play(&mut self, cx: &mut Context<LogicWindow>) {
        if self.last() {
            self.current = 0;
            self.replay += 1;
        }
        self.schedule(cx);
    }

    fn schedule(&mut self, cx: &mut Context<LogicWindow>) {
        if self.last() {
            self.transport = Transport::Paused;
            return;
        }
        let stop = self.stop.clone();
        let seconds = self.steps[self.current].seconds;
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(seconds))
                .await;
            let _ = this.update(cx, |view, cx| {
                view.check_playback();
                if let Some(player) = view
                    .playback
                    .as_mut()
                    .filter(|p| Arc::ptr_eq(&p.stop, &stop))
                {
                    player.advance(cx);
                    cx.notify();
                }
            });
        });
        self.transport = Transport::Playing { _timer: timer };
    }

    fn advance(&mut self, cx: &mut Context<LogicWindow>) {
        // 主动播放本机预览时可以向前看。开始讲解后，等下一句完整到达再换图。
        if matches!(self.mode, Mode::Generating)
            && self.received > 0
            && self.current + 1 >= self.available()
        {
            self.transport = Transport::Waiting;
        } else {
            self.current += 1;
            self.schedule(cx);
        }
    }

    fn receive(&mut self, line: Line, cx: &mut Context<LogicWindow>) {
        let previous = self.received;
        let Some(&index) = self.cues.get(previous) else {
            return;
        };
        let Some(step) = self.steps.get_mut(index) else {
            return;
        };
        line.apply(step);
        self.received += 1;
        self.refresh(previous, cx);
    }

    fn ready(&mut self, mode: Mode, cx: &mut Context<LogicWindow>) {
        let previous = self.received;
        if matches!(mode, Mode::Narrated) {
            self.received = self.cues.len();
        }
        self.mode = mode;
        self.refresh(previous, cx);
    }

    fn refresh(&mut self, previous: usize, cx: &mut Context<LogicWindow>) {
        let available = self.available();
        match self.transport {
            Transport::Idle if cx.reduce_motion() => self.transport = Transport::Paused,
            Transport::Idle => self.play(cx),
            Transport::Paused => (),
            // 正在预览的这一步刚换上新讲稿，给它完整的阅读时间。
            _ if previous <= self.current && self.current < available => self.schedule(cx),
            Transport::Waiting => self.advance(cx),
            Transport::Playing { .. } => (),
        }
        cx.notify();
    }

    pub(super) fn panel(&self, cx: &mut Context<LogicWindow>) -> Div {
        let panel = col()
            .gap(px(6.))
            .mt(px(9.))
            .pt(px(8.))
            .border_t_1()
            .border_color(border_soft())
            .text_size(px(13.))
            .line_height(px(20.));
        let step = &self.steps[self.current];
        let available = self.available();
        let state = match self.mode {
            _ if self.current < available && step.tag.is_empty() => "本机演示 · 数值核对",
            Mode::Generating if matches!(self.transport, Transport::Waiting) => "等待下一步",
            Mode::Generating if self.current < available => "AI 讲解",
            Mode::Generating => "本机预览",
            Mode::Narrated => "AI 讲解",
            Mode::Local(_) if self.current < available => "AI 讲解 · 生成中断",
            Mode::Local(reason) => reason,
        };
        let label = if self.story {
            format!(
                "第 {} / {} 幕 · {state}",
                self.meta[self.current].scene + 1,
                self.scenes
            )
        } else {
            state.to_owned()
        };
        let playing = matches!(
            self.transport,
            Transport::Playing { .. } | Transport::Waiting
        );
        let (icon, toggle) = if self.last() {
            ("rotate-ccw", "重播")
        } else if playing {
            ("pause", "暂停")
        } else {
            ("play", "播放")
        };
        let mut controls = row()
            .gap(px(3.))
            .text_size(px(12.))
            .text_color(fg_secondary())
            .child(label)
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .ml(px(3.))
                    .text_color(blue())
                    .font_weight(WEIGHT_MEDIUM)
                    .child(step.tag.clone()),
            )
            .child(format!("{} / {}", self.current + 1, self.steps.len()));
        for (id, icon, title, delta, disabled) in [
            (
                "study-back",
                "chevron-left",
                "上一步",
                -1isize,
                self.current == 0,
            ),
            ("study-play", icon, toggle, 0, false),
            ("study-next", "chevron-right", "下一步", 1, self.last()),
        ] {
            controls = controls.child(
                div()
                    .id((id, self.index))
                    .debug_selector(move || id.into())
                    .child(
                        ink_mini(id, icon, title)
                            .disabled(disabled)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                let Some(player) = view.playback.as_mut() else {
                                    return;
                                };
                                if delta != 0 {
                                    player.pause_at(player.current.saturating_add_signed(delta));
                                } else if matches!(
                                    player.transport,
                                    Transport::Playing { .. } | Transport::Waiting
                                ) {
                                    player.pause_at(player.current);
                                } else {
                                    player.play(cx);
                                }
                                cx.notify();
                            })),
                    ),
            );
        }
        let current = self.current;
        panel.child(controls).when(!step.text.is_empty(), |panel| {
            panel.child(
                div()
                    .id(("study-cue", current))
                    .debug_selector(move || format!("study-cue-{current}"))
                    .min_h(px(40.))
                    .text_color(fg_color())
                    .child(step.text.clone()),
            )
        })
    }
}

impl Concept {
    pub(super) fn button(
        &self,
        i: usize,
        active: Option<&Playback>,
        cx: &mut Context<LogicWindow>,
    ) -> Stateful<Div> {
        if let Some(player) = active {
            let (icon, label) = if matches!(player.mode, Mode::Generating) {
                ("square", "取消生成")
            } else {
                ("x", "收起动画")
            };
            return action(("study-dismiss", i), icon, label)
                .when(matches!(player.mode, Mode::Generating), |b| {
                    b.child(div().text_size(px(12.)).text_color(blue()).child(format!(
                        "{}/{}",
                        player.received,
                        player.cues.len()
                    )))
                    .tooltip(|w, cx| Tooltip::new("已生成的讲解步数，点击取消生成").build(w, cx))
                })
                .debug_selector(|| "study-dismiss".into())
                .on_click(cx.listener(|view, _, _, cx| {
                    view.playback = None;
                    cx.notify();
                }));
        }
        let concept = self.clone();
        colored_action(("study-animate", i), "circle-play", "生成动画", blue())
            .debug_selector(move || format!("study-animate-{i}"))
            .bg(blue().opacity(0.13))
            .tooltip(|w, cx| Tooltip::new("用当前模型生成这张图的分步讲解").build(w, cx))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.animate_concept(i, &concept, cx);
            }))
    }
}

impl LessonUi {
    // 把整份讲解拆成可以逐拍播放的步骤：每一幕先出文字，再逐步演示图。
    pub(super) fn beats(&self) -> Vec<(Step, Meta)> {
        let mut beats = Vec::new();
        for (p, part) in self.parts.iter().enumerate() {
            for (s, scene) in part.scenes.iter().enumerate() {
                if !scene.text.is_empty() {
                    let mut step = Step::new(Focus::Item(0), "");
                    step.tag = scene.title.clone();
                    step.seconds = (2 + scene
                        .text
                        .iter()
                        .map(|t| t.chars().count() as u64 / 40)
                        .sum::<u64>())
                    .clamp(2, 8);
                    beats.push((
                        step,
                        Meta {
                            part: p,
                            scene: s,
                            focus: None,
                        },
                    ));
                }
                if let Some(figure) = &scene.figure {
                    for step in figure.steps() {
                        let focus = step.focus;
                        beats.push((
                            step,
                            Meta {
                                part: p,
                                scene: s,
                                focus: Some(focus),
                            },
                        ));
                    }
                }
            }
        }
        beats
    }

    pub(super) fn story_request(&self, steps: &[Step], meta: &[Meta]) -> Value {
        let mut cues = Vec::new();
        for (step, m) in steps.iter().zip(meta) {
            // 只有演示图的那几步需要讲稿，文字拍不出现在请求里。
            if m.focus.is_none() {
                continue;
            }
            let Some(figure) = self.parts[m.part].scenes[m.scene].figure.as_ref() else {
                continue;
            };
            cues.push(json!({
                "id": cues.len() + 1,
                "scene": redact(&self.parts[m.part].scenes[m.scene].title),
                "focus": redact(&figure.cue(step)),
                "intent": step.focus.intent(figure),
            }));
        }
        let scenes: Vec<Value> = self
            .parts
            .iter()
            .flat_map(|p| p.scenes.iter())
            .map(|s| {
                json!({
                    "title": redact(&s.title),
                    "text": s.text.iter().map(|t| redact(t)).collect::<Vec<_>>(),
                })
            })
            .collect();
        skill::messages(
            STORY,
            &json!({
                "term": redact(&self.parts.iter().map(|p| p.term.as_str()).collect::<Vec<_>>().join("、")),
                "answer": redact(&self.parts.iter().map(|p| p.answer.as_str()).collect::<Vec<_>>().join(" ")),
                "scenes": scenes,
                "cues": cues,
            }),
        )
    }

    pub(super) fn story_button(
        &self,
        i: usize,
        active: Option<&Playback>,
        cx: &mut Context<LogicWindow>,
    ) -> Stateful<Div> {
        // 每个主题各有一个按钮，标识和调试选择器都按主题区分。
        let tag = |name: &str| {
            if i == 0 {
                name.to_owned()
            } else {
                format!("{name}-{i}")
            }
        };
        if let Some(player) = active {
            let (icon, label) = if matches!(player.mode, Mode::Generating) {
                ("square", "取消生成")
            } else {
                ("x", "收起讲解")
            };
            return action(("study-story-dismiss", i), icon, label)
                .when(matches!(player.mode, Mode::Generating), |b| {
                    b.child(
                        div()
                            .text_size(px(12.))
                            .text_color(blue())
                            .child(format!("{}/{}", player.received, player.cues.len())),
                    )
                    .tooltip(|w, cx| Tooltip::new("已生成的讲稿步数，点击取消生成").build(w, cx))
                })
                .debug_selector(move || tag("study-story-dismiss").into())
                .on_click(cx.listener(|view, _, _, cx| {
                    view.playback = None;
                    cx.notify();
                }));
        }
        colored_action(("study-story-play", i), "circle-play", "播放讲解", blue())
            .debug_selector(move || tag("study-story-play").into())
            .bg(blue().opacity(0.13))
            .tooltip(|w, cx| Tooltip::new("逐幕播放这份讲解，并让当前模型为图配讲稿").build(w, cx))
            .on_click(cx.listener(|view, _, _, cx| view.start_story(cx)))
    }
}

impl LogicWindow {
    pub(super) fn seek_illustration(&mut self, focus: Focus, cx: &mut Context<Self>) {
        if let Some(player) = &mut self.playback {
            let here = player.meta[player.current];
            let same_scene = |m: &Meta| m.focus == Some(focus) && m.part == here.part && m.scene == here.scene;
            let index = player
                .meta
                .iter()
                .position(same_scene)
                .or_else(|| player.meta.iter().position(|m| m.focus == Some(focus)));
            if let Some(index) = index {
                player.pause_at(index);
                cx.notify();
            }
        }
    }

    pub(super) fn seek_scene(&mut self, part: usize, scene: usize, cx: &mut Context<Self>) {
        if let Some(player) = &mut self.playback
            && let Some(index) = player
                .meta
                .iter()
                .position(|m| m.part == part && m.scene == scene)
        {
            player.pause_at(index);
            cx.notify();
        }
    }

    pub(in crate::app::logic_canvas) fn check_playback(&mut self) {
        if self
            .playback
            .as_ref()
            .is_some_and(|p| !p.matches(self.current()))
        {
            self.playback = None;
        }
    }

    // 当前阅读的那份分幕讲解。旧版图解没有分幕，不参与逐幕播放。
    pub(super) fn reading_story(&self) -> Option<LessonUi> {
        let topic = self.current().doc.topic()?;
        let (_, lesson) = self.current().reading(topic)?;
        lesson.ui.clone().filter(LessonUi::is_story)
    }

    pub(in crate::app::logic_canvas) fn start_story(&mut self, cx: &mut Context<Self>) {
        let Some(ui) = self.reading_story() else {
            return;
        };
        let player = Playback::story(self.current(), ui.beats());
        if player.steps.is_empty() {
            return;
        }
        if player.cues.is_empty() {
            let mut player = player;
            player.ready(Mode::Local("文字讲解"), cx);
            self.playback = Some(player);
            return;
        }
        let Ok(model) = self.model(self.active, cx) else {
            let mut player = player;
            player.ready(Mode::Local("未配置模型 · 本机讲解"), cx);
            self.playback = Some(player);
            return;
        };
        let messages = ui.story_request(&player.steps, &player.meta);
        self.narrate_with(player, messages, model, cx);
    }

    fn animate_concept(&mut self, i: usize, concept: &Concept, cx: &mut Context<Self>) {
        let player = Playback::new(self.current(), i, concept.visual.steps());
        let Ok(model) = self.model(self.active, cx) else {
            let mut player = player;
            player.ready(Mode::Local("未配置模型 · 本机演示"), cx);
            self.playback = Some(player);
            return;
        };
        let messages = concept.animation_request(&player.steps);
        self.narrate_with(player, messages, model, cx);
    }

    fn narrate_with(
        &mut self,
        player: Playback,
        messages: Value,
        model: crate::app::logic_canvas::runtime::Model,
        cx: &mut Context<Self>,
    ) {
        let total = player.cues.len();
        let stop = player.stop.clone();
        self.playback = Some(player);
        cx.notify();

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let abort = stop.clone();
        let sender = model.clone();
        cx.background_spawn(async move {
            let stream = std::sync::Mutex::new(LineStream::default());
            let lines = tx.clone();
            let result = sender.send(messages, &abort, move |part| {
                stream.lock().unwrap().push(part, total, |line| {
                    let _ = lines.send(Update::Step(line));
                });
            });
            let _ = tx.send(Update::Done(result));
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while let Some(update) = rx.recv().await {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let keep = this.update(cx, |view, cx| {
                    view.check_playback();
                    let unchanged = view.model(view.active, cx).as_ref() == Ok(&model);
                    let Some(player) = view
                        .playback
                        .as_mut()
                        .filter(|p| Arc::ptr_eq(&stop, &p.stop))
                    else {
                        return false;
                    };
                    if !unchanged {
                        stop.store(true, Ordering::Relaxed);
                        player.ready(Mode::Local("模型已换 · 本机讲解"), cx);
                        return false;
                    }
                    match update {
                        Update::Step(line) => {
                            player.receive(line, cx);
                            true
                        }
                        Update::Done(reply) => {
                            let mode = match reply {
                                Ok(raw) if narrate(&mut player.steps, &player.cues, &raw) => {
                                    Mode::Narrated
                                }
                                Ok(_) => Mode::Local("格式异常 · 本机讲解"),
                                Err(_) => Mode::Local("请求失败 · 本机讲解"),
                            };
                            player.ready(mode, cx);
                            false
                        }
                    }
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
}

#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
mod tests {
    use super::super::LessonUi;
    use super::super::animation::narrate;
    use super::{Focus, Mode, Playback, Step, Transport};
    use crate::app::logic_canvas::window_tests::{click, setup};
    use gpui::TestAppContext;

    fn line(id: usize) -> super::Line {
        serde_json::from_value(serde_json::json!({
            "id":id,"tag":format!("第{id}项"),"text":format!("这句话来自第{id}项"),"seconds":2
        }))
        .unwrap()
    }

    #[gpui::test]
    fn replay_restarts_a_single_step_without_advancing_past_it(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, Default::default());
        view.update(cx, |view, cx| {
            let steps = LessonUi::legacy().concepts[0].visual.steps();
            let mut player = Playback::new(view.current(), 0, steps.into_iter().take(1).collect());
            player.play(cx);
            let (frame, focus, _, _) = player.frame();
            player.play(cx);
            assert_ne!(player.frame().0, frame);
            assert_eq!(player.frame().1, focus);
            assert!(matches!(player.transport, Transport::Paused));
        });
    }

    #[gpui::test]
    fn story_beats_open_each_scene_with_its_text_before_the_figure(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, Default::default());
        view.update(cx, |view, _| {
            let ui = LessonUi::example();
            let beats = ui.beats();
            let first = &beats[0].1;
            assert!(first.focus.is_none() && first.part == 0 && first.scene == 0);
            assert!(beats.iter().any(|(s, m)| m.scene == 1 && m.focus == Some(s.focus)));
            let reading = beats.iter().filter(|(_, m)| m.focus.is_none()).count();
            let player = Playback::story(view.current(), beats);
            assert!(player.story && player.scenes == 4);
            assert_eq!(player.cues.len(), player.steps.len() - reading);
            assert!(reading >= 12);
            let request = ui.story_request(&player.steps, &player.meta);
            let context: serde_json::Value =
                serde_json::from_str(request[1]["content"].as_str().unwrap()).unwrap();
            let cues = context["cues"].as_array().unwrap();
            assert_eq!(cues.len(), player.cues.len());
            assert_eq!(cues[0]["id"], 1);
            assert_eq!(context["scenes"].as_array().unwrap().len(), 12);
        });
    }

    #[gpui::test]
    fn playback_waits_for_the_next_line_and_respects_pause_and_resume(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, Default::default());
        view.update(cx, |v, _| v.legacy_example = true);
        click(cx, "logic-study");
        click(cx, "study-example");
        cx.update(|_, app| app.set_reduce_motion(false));
        view.update(cx, |view, cx| {
            let mut player = Playback::new(
                view.current(),
                0,
                LessonUi::legacy().concepts[0].visual.steps(),
            );
            player.receive(line(1), cx);
            assert_eq!(player.received, 1);
            assert_eq!(player.steps[0].tag, "第1项");
            assert!(matches!(player.transport, Transport::Playing { .. }));
            view.playback = Some(player);
        });
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(2100));
        cx.run_until_parked();
        view.update(cx, |view, cx| {
            let player = view.playback.as_mut().unwrap();
            assert_eq!(player.current, 0);
            assert!(matches!(player.transport, Transport::Waiting));
            player.receive(line(2), cx);
            assert_eq!(player.current, 1);
            assert!(matches!(player.transport, Transport::Playing { .. }));
        });
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(2100));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        click(cx, "study-play");
        view.update(cx, |view, cx| {
            let player = view.playback.as_mut().unwrap();
            assert!(matches!(player.transport, Transport::Paused));
            player.receive(line(3), cx);
            assert_eq!(player.current, 1);
            assert!(matches!(player.transport, Transport::Paused));
        });
        click(cx, "study-play");
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(1600));
        view.update(cx, |view, cx| {
            view.playback.as_mut().unwrap().receive(line(4), cx)
        });
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(500));
        cx.run_until_parked();
        view.update(cx, |view, _| {
            assert_eq!(view.playback.as_ref().unwrap().current, 2)
        });
        click(cx, "study-dismiss");
        assert!(view.read_with(cx, |v, _| v.playback.is_none()));
    }

    #[gpui::test]
    fn partial_failure_keeps_the_valid_prefix_and_advances_into_local_steps(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = setup(cx, Default::default());
        click(cx, "logic-study");
        cx.update(|_, app| app.set_reduce_motion(false));
        view.update(cx, |view, cx| {
            let mut player = Playback::new(
                view.current(),
                0,
                LessonUi::legacy().concepts[0].visual.steps(),
            );
            let local = player.steps[1].text.clone();
            player.receive(line(1), cx);
            player.advance(cx);
            assert!(matches!(player.transport, Transport::Waiting));
            player.ready(Mode::Local("请求失败 · 本机演示"), cx);
            assert_eq!(player.current, 1);
            assert_eq!(player.steps[0].tag, "第1项");
            assert_eq!(player.steps[1].text, local);
            assert!(matches!(player.transport, Transport::Playing { .. }));
        });
    }

    #[gpui::test]
    fn preview_keeps_the_selected_step_when_narration_arrives(cx: &mut TestAppContext) {
        let (view, cx) = setup(cx, Default::default());
        view.update(cx, |v, _| v.legacy_example = true);
        click(cx, "logic-study");
        click(cx, "study-example");
        cx.update(|_, app| app.set_reduce_motion(false));
        view.update(cx, |view, cx| {
            let steps = LessonUi::legacy().concepts[0].visual.steps();
            view.playback = Some(Playback::new(view.current(), 0, steps));
            cx.notify();
        });
        cx.update(|w, cx| w.draw(cx).clear(cx));
        click(cx, "study-result-1-0");
        view.update(cx, |view, cx| {
            let player = view.playback.as_mut().unwrap();
            assert!(matches!(player.mode, Mode::Generating));
            assert_eq!(player.frame().1, Some(Focus::Sum(1)));
            player.ready(Mode::Narrated, cx);
            assert_eq!(player.frame().1, Some(Focus::Sum(1)));
            assert!(matches!(player.transport, Transport::Paused));
        });
    }

    #[test]
    fn narration_only_replaces_the_steps_that_have_a_figure() {
        let step = |text: &str| Step::new(Focus::Item(0), text);
        let mut steps = vec![step("第一幕的文字"), step("图里的第一步"), step("图里的第二步")];
        let script = serde_json::json!({"steps":[
            {"id":1,"tag":"第一步","text":"这一步来自模型的讲稿。","seconds":3},
            {"id":2,"tag":"第二步","text":"这一步也来自模型的讲稿。","seconds":4}
        ]})
        .to_string();
        assert!(narrate(&mut steps, &[1, 2], &script));
        assert_eq!(steps[0].text, "第一幕的文字");
        assert_eq!(steps[1].tag, "第一步");
        assert_eq!(steps[2].seconds, 4);
        assert!(!narrate(&mut steps, &[1, 2, 0], &script));
    }
}
