use super::{
    LogicWindow, Menu,
    document::{Session, Turn},
    graph::{Graph, Kind},
    progress::{Drawing, Stream},
    protocol::{Answer, Change, Request},
    study::{Lesson, Live as StudyTask, script::Line},
};
use crate::{
    app::{GxboardApp, acp, assistant::redact},
    store::Settings,
};
use gpui::{App, AppContext, Context};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

// 这些服务默认会先推理十几秒才出第一个字。关掉推理后首字在半秒内到达，讲义才能边讲边画。
// 返回各自接受的取值；其他服务不传这个参数。
fn no_reasoning(endpoint: &str, model: &str) -> Option<&'static str> {
    let url = url::Url::parse(endpoint).ok()?;
    let host = url.host_str()?;
    if host == "api.commandcode.ai"
        && url.path() == "/provider/v1/chat/completions"
        && model.eq_ignore_ascii_case("deepseek/deepseek-v4.1-flash")
    {
        return Some("off");
    }
    if host == "api.deepseek.com" && model.to_ascii_lowercase().starts_with("deepseek") {
        return Some("none");
    }
    None
}

#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
#[test]
fn reasoning_is_only_disabled_for_the_known_endpoints() {
    let endpoint = "https://api.commandcode.ai/provider/v1/chat/completions";
    let model = "deepseek/deepseek-v4.1-flash";
    assert_eq!(no_reasoning(endpoint, model), Some("off"));
    assert_eq!(no_reasoning(endpoint, "other"), None);
    assert_eq!(
        no_reasoning("https://api.deepseek.com/chat/completions", "deepseek-flash"),
        Some("none")
    );
    assert_eq!(
        no_reasoning("https://api.deepseek.com/v1", "deepseek-chat"),
        Some("none")
    );
    assert_eq!(
        no_reasoning("https://example.org/provider/v1/chat/completions", model),
        None
    );
}

#[derive(Clone, PartialEq)]
pub(super) struct Model {
    pub(super) name: String,
    key: String,
    base: String,
    acp: String,
    profile: String,
    pub(super) stream: bool,
}

impl Model {
    pub(super) fn resolve(settings: &Settings, profile: &str, plain: bool) -> Result<Self, String> {
        if profile.is_empty() && !settings.ai_acp.is_empty() {
            return Ok(Self {
                name: settings.ai_acp.clone(),
                key: String::new(),
                base: String::new(),
                acp: settings.ai_acp.clone(),
                profile: String::new(),
                stream: false,
            });
        }
        let (name, base, key, id) = if profile.is_empty() && settings.ai_configured {
            (
                &settings.ai_model,
                &settings.ai_base_url,
                &settings.ai_api_key,
                &settings.ai_active,
            )
        } else if !profile.is_empty() {
            let p = settings
                .ai_profiles
                .iter()
                .find(|p| p.id == profile)
                .ok_or("所选模型已移除，请重新选择")?;
            (&p.model, &p.base, &p.key, &p.id)
        } else {
            return Err("请先在模型设置中保存一个模型，也可以手动画图".into());
        };
        if name.trim().is_empty() || base.trim().is_empty() {
            return Err("模型配置不完整，请检查模型名称和地址".into());
        }
        Ok(Self {
            name: name.trim().into(),
            key: key.clone(),
            base: base.trim().trim_end_matches('/').into(),
            acp: String::new(),
            profile: id.clone(),
            stream: !plain && *id == settings.ai_active,
        })
    }

    // 探针用：返回服务地址和密钥，密钥只交给本机请求。
    #[cfg(all(test, feature = "workspace-tests", debug_assertions))]
    pub(super) fn endpoint(&self) -> (String, String) {
        (self.base.clone(), self.key.clone())
    }

    fn tag(&self) -> String {
        format!(
            "{}\n{}\n{}\n{}",
            self.profile, self.name, self.base, self.acp
        )
    }

    fn study_tag(&self) -> String {
        format!("{}\n学习模式", self.tag())
    }

    pub(super) fn send(
        self,
        messages: Value,
        stop: &AtomicBool,
        update: impl Fn(&str) + Send + Sync + 'static,
    ) -> Result<String, String> {
        if !self.acp.is_empty() {
            return acp::run(&self.acp, Some(messages), stop, update);
        }
        let url = if self.base.ends_with("/chat/completions") {
            self.base
        } else {
            format!("{}/chat/completions", self.base)
        };
        let mut body = json!({"model": self.name, "messages": messages, "stream": self.stream});
        let reply = if let Some(effort) = no_reasoning(&url, &self.name) {
            // 只在尚未收到正文时允许回退：服务不接受这个参数时去掉它重发一次。
            body["reasoning_effort"] = json!(effort);
            let started = AtomicBool::new(false);
            let result = crate::chat::complete(
                url.clone(),
                self.key.clone(),
                body.to_string(),
                stop,
                |part| {
                    if !part.is_empty() {
                        started.store(true, Ordering::Relaxed);
                    }
                    update(part);
                },
            );
            match result {
                Err(error)
                    if (error.starts_with("HTTP 400 ") || error.starts_with("HTTP 422 "))
                        && !started.load(Ordering::Relaxed)
                        && !stop.load(Ordering::Relaxed) =>
                {
                    body.as_object_mut().unwrap().remove("reasoning_effort");
                    crate::chat::complete(url, self.key, body.to_string(), stop, update)
                }
                other => other,
            }
        } else {
            crate::chat::complete(url, self.key, body.to_string(), stop, update)
        }?;
        if !reply.calls.is_empty() {
            return Err("画布只接受图数据，未执行模型返回的工具操作".into());
        }
        Ok(reply.text)
    }
}

pub(super) fn model_label(owner: &GxboardApp, profile: &str) -> String {
    let settings = &owner.state.settings;
    if !profile.is_empty() {
        return settings
            .ai_profiles
            .iter()
            .find(|p| p.id == profile)
            .map(|p| p.model.clone())
            .unwrap_or_else(|| "重新选择模型".into());
    }
    if !settings.ai_acp.is_empty() {
        return acp::AGENTS
            .iter()
            .find(|a| a.id == settings.ai_acp)
            .map(|a| a.name.into())
            .unwrap_or_else(|| settings.ai_acp.clone());
    }
    if settings.ai_configured {
        settings.ai_model.clone()
    } else {
        "选择模型".into()
    }
}

enum Reply {
    Diagram(String),
    Study(Lesson),
}

pub(super) struct Running {
    request: Request,
    model: Model,
    stop: Arc<AtomicBool>,
    stream: Arc<Mutex<Stream>>,
    started: std::time::Instant,
    study: Option<StudyTask>,
    quick: bool,
    pending: Option<Result<Reply, String>>,
    preview_shown: std::cell::Cell<bool>,
}

impl Running {
    pub fn graph_preview(&self, session: &Session) -> Option<(Arc<Graph>, &str)> {
        if self.study.is_some()
            || !self.request.current_revision(session)
            || session.doc.view.focus != self.request.view_focus
        {
            return None;
        }
        let graph = self.stream.lock().unwrap().graph.clone()?;
        self.preview_shown.set(true);
        Some((graph, &self.request.scope))
    }

    // 正在写的板书：已经写完的行，界面按行画出来。
    pub fn lesson_preview(&self, session: &Session, target: &str) -> Option<Vec<Line>> {
        let task = self.study.as_ref()?;
        if task.target != target || !self.request.current_revision(session) {
            return None;
        }
        Some(task.lines())
    }

    pub fn recent_nodes(&self) -> std::collections::VecDeque<(Kind, String)> {
        self.stream.lock().unwrap().recent.clone()
    }

    pub fn status(&self) -> (String, String) {
        if self.pending.is_some() {
            return ("已收到回复".into(), "完成当前编辑后再合并".into());
        }
        let elapsed = self.started.elapsed().as_secs();
        if let Some(lesson) = &self.study {
            return lesson.status(elapsed);
        }
        let stage = if self.request.retried {
            "AI 正在根据你的修改重新生成"
        } else if self.request.decompose {
            "AI 正在拆解节点"
        } else {
            "AI 正在生成"
        };
        let detail = self.stream.lock().unwrap().summary();
        (format!("{stage} · {elapsed} 秒"), detail)
    }
    fn restore(&self, session: &mut Session) {
        if !self.quick && !self.request.decompose && session.doc.draft.is_empty() {
            session.doc.draft = self.request.question.clone();
            session.touch();
        }
    }

    fn receive(
        &mut self,
        session: &Session,
        reply: Reply,
    ) -> Result<(Answer, Option<(String, Lesson)>), String> {
        let lesson = match reply {
            Reply::Diagram(raw) => return self.request.receive(session, &raw).map(|a| (a, None)),
            Reply::Study(lesson) => lesson,
        };
        let study = self.study.as_ref().ok_or("学习任务已结束")?;
        if session.doc.archived || study.revision != session.revision {
            return Err("画布内容已变化，已保留你的修改，请重新讲解".into());
        }
        let mut change = Change {
            graph: session.doc.graph.clone(),
            title: None,
            focus: study.target.clone(),
            message: String::new(),
        };
        // 空画布只需要一个保存讲解的主题节点，后续追问沿用同一个节点。
        if change.graph.nodes.is_empty() {
            let topic = lesson.topic_node();
            change.focus = topic.id.clone();
            if session.doc.title == "未命名画布" {
                change.title = Some(topic.title.clone());
            }
            change.graph.nodes.push(topic);
        }
        let id = change.focus.clone();
        if change.graph.node(&id).is_none() {
            return Err("未找到讲解对应的知识点，请重试".into());
        }
        Ok((Answer::Apply(change), Some((id, lesson))))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl LogicWindow {
    pub(super) fn live_request(&self, cx: &App) -> Option<&Running> {
        let r = self.running.get(&self.current().doc.id)?;
        (self.model(self.active, cx).as_ref() == Ok(&r.model)).then_some(r)
    }

    pub(super) fn model(&self, index: usize, cx: &App) -> Result<Model, String> {
        let owner = self.owner.upgrade().ok_or("工作台已关闭")?;
        let state = &owner.read(cx).state;
        Model::resolve(
            &state.settings,
            &self.docs[index].doc.model,
            state.assistant.plain,
        )
    }

    pub(super) fn send(&mut self, decompose: bool, cx: &mut Context<Self>) {
        self.start_request(decompose, false, cx);
    }

    pub(super) fn teach(&mut self, cx: &mut Context<Self>) {
        self.start_request(false, true, cx);
    }

    fn start_request(&mut self, decompose: bool, quick: bool, cx: &mut Context<Self>) {
        let index = self.active;
        let session = &self.docs[index];
        if self.running.contains_key(&session.doc.id) || self.editor.is_some() {
            return;
        }
        let question = if quick {
            if !session.doc.study.enabled || session.doc.graph.nodes.is_empty() {
                return;
            }
            super::study::QUICK_LESSON.to_owned()
        } else if decompose && session.doc.study.enabled {
            "把选中概念拆成一层组成部分，画出它们之间的关系。每个节点说明含义和用途，不安排学习任务。".to_owned()
        } else if decompose {
            "将选中节点拆解为可编辑的内部步骤，保持与上层输入输出一致。".to_owned()
        } else {
            session.doc.draft.trim().to_string()
        };
        if question.is_empty() {
            return;
        }
        let quotes = self.annotate.quotes.clone();
        let result = self.model(index, cx).and_then(|model| {
            Request::new(session, question, decompose).map(|request| Running {
                study: (session.doc.study.enabled && !decompose)
                    .then(|| StudyTask::new(session, &request, &quotes)),
                quick,
                request,
                model,
                stop: Arc::new(AtomicBool::new(false)),
                stream: Arc::default(),
                started: std::time::Instant::now(),
                pending: None,
                preview_shown: Default::default(),
            })
        });
        match result {
            Ok(task) => {
                let s = &mut self.docs[index];
                if !decompose && !quick {
                    s.doc.draft.clear();
                    s.touch();
                }
                s.error.clear();
                s.feedback.clear();
                s.highlights.clear();
                self.menu = Menu::None;
                self.drawing = None;
                self.playback = None;
                self.study_example = false;
                self.study_json = None;
                // 标注引用随这一轮提问发出，发出后不再重复带入。
                self.annotate.quotes.clear();
                self.dispatch(index, task, cx);
                self.schedule(cx);
            }
            Err(e) => {
                self.docs[index].error = e;
                cx.notify();
            }
        }
    }

    fn dispatch(&mut self, index: usize, mut task: Running, cx: &mut Context<Self>) {
        let session = &mut self.docs[index];
        let quotes = self.annotate.quotes.clone();
        let study = task.study.clone();
        let messages = if study.is_some() {
            Value::Null
        } else {
            match task
                .request
                .messages(&session.recent(&task.model.tag()), &quotes)
            {
                Ok(m) => m,
                Err(e) => {
                    task.restore(session);
                    session.error = e;
                    cx.notify();
                    return;
                }
            }
        };
        let id = task.request.doc_id.clone();
        let stop = task.stop.clone();
        let model = task.model.clone();
        if task.request.retried {
            task.stream = Arc::default();
            task.preview_shown.set(false);
        }
        let stream = task.stream.clone();
        let request = task.request.clone();
        self.running.insert(id.clone(), task);
        let abort = stop.clone();
        // 多个检索和讲解线程只标记内容有变化，由界面线程统一取帧。
        let dirty = Arc::new(AtomicBool::new(false));
        let changes = dirty.clone();
        let pulse = stream.clone();
        let origin = id.clone();
        let learning = study.is_some();
        cx.spawn(async move |this, cx| {
            let mut last = None;
            let mut ticks = 0;
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(if learning {
                        15
                    } else {
                        160
                    }))
                    .await;
                ticks += 1;
                let update = changes.swap(false, Ordering::Relaxed);
                if learning && !update && ticks < 10 {
                    continue;
                }
                ticks = 0;
                let active = this.update(cx, |view, cx| {
                    let task = view.running.get(&origin)?;
                    if task.pending.is_some() || !Arc::ptr_eq(&pulse, &task.stream) {
                        return None;
                    }
                    if view.current().doc.id == origin {
                        let status = task.status();
                        if update || last.as_ref() != Some(&status) {
                            last = Some(status);
                            cx.notify();
                        }
                    }
                    Some(())
                });
                if !matches!(active, Ok(Some(()))) {
                    break;
                }
            }
        })
        .detach();
        let (notify, mut updates) = tokio::sync::mpsc::channel(1);
        if !learning {
            let active_stream = stream.clone();
            let document_id = id.clone();
            cx.spawn(async move |this, cx| {
                while updates.recv().await.is_some() {
                    let active = this.update(cx, |view, cx| {
                        let request = view.running.get(&document_id)?;
                        if !Arc::ptr_eq(&active_stream, &request.stream) {
                            return None;
                        }
                        if view.current().doc.id == document_id {
                            cx.notify();
                        }
                        Some(())
                    });
                    if !matches!(active, Ok(Some(()))) {
                        break;
                    }
                }
            })
            .detach();
        }
        let future = cx.background_spawn(async move {
            if let Some(study) = study {
                // 新讲解不等检索：问题发出即开始流式生成，每写完一行通知界面取帧。
                return study
                    .run(model, &abort, move || dirty.store(true, Ordering::Relaxed))
                    .map(Reply::Study);
            }
            model
                .send(messages, &abort, move |part| {
                    let mut progress = stream.lock().unwrap();
                    if progress.push(part) {
                        if let Some(graph) = progress
                            .snapshot
                            .as_deref()
                            .and_then(|value| request.preview(value))
                        {
                            progress.graph = Some(Arc::new(graph));
                        }
                        let _ = notify.try_send(());
                    }
                })
                .map(Reply::Diagram)
        });
        cx.spawn(async move |this, cx| {
            let result = future.await;
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                let Some(current) = this.running.get_mut(&id) else {
                    return;
                };
                if !Arc::ptr_eq(&stop, &current.stop) {
                    return;
                }
                current.pending = Some(result);
                this.finish_pending(&id, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn finish_pending(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.editing_document(id) || (self.current().doc.id == id && self.drag.is_some()) {
            return;
        }
        if !self.running.get(id).is_some_and(|r| r.pending.is_some()) {
            return;
        }
        let Some(mut task) = self.running.remove(id) else {
            return;
        };
        let Some(index) = self.docs.iter().position(|s| s.doc.id == id) else {
            return;
        };
        let result = if self.model(index, cx).as_ref().ok() != Some(&task.model) {
            Err("接收模型已变化，本轮结果未应用".into())
        } else {
            task.pending
                .take()
                .unwrap()
                .and_then(|reply| task.receive(&self.docs[index], reply))
        };
        let story = matches!(&result, Ok((_, Some((_, lesson)))) if lesson.is_story());
        let s = &mut self.docs[index];
        match result {
            Ok((Answer::Retry, _)) => self.dispatch(index, task, cx),
            Ok((Answer::Apply(change), lesson)) => {
                let initial = s.doc.graph.nodes.is_empty();
                let changed = change.graph != s.doc.graph;
                let operating = index == self.active
                    && (matches!(self.menu, Menu::Actions(..) | Menu::Add | Menu::Detail)
                        || self.link_from.is_some());
                let keep_selection = (lesson.is_some() && !changed)
                    || operating
                    || s.doc.view.selected != task.request.selected
                    || s.doc.view.focus != task.request.view_focus;
                let drawing = if lesson.is_none()
                    && index == self.active
                    && !cx.reduce_motion()
                    && !task.preview_shown.get()
                {
                    Drawing::plan(&s.doc.graph, &change.graph)
                } else {
                    None
                };
                let selected = if keep_selection {
                    s.doc.view.selected.clone()
                } else {
                    change.focus
                };
                let applied = if lesson.is_some() && !changed {
                    Ok(())
                } else {
                    s.commit(change.graph, change.title, &selected)
                };
                match applied {
                    Err(e) => {
                        task.restore(s);
                        s.error = e;
                    }
                    Ok(()) => {
                        if operating && !selected.is_empty() && !s.doc.graph.exists(&selected) {
                            self.menu = Menu::None;
                            self.link_from = None;
                        }
                        s.error.clear();
                        let mut study_page = None;
                        let mut answer = None;
                        s.feedback = if let Some((id, lesson)) = lesson {
                            let node = s.doc.graph.node(&id).unwrap();
                            let message = if s.doc.topic() == Some(node) {
                                String::new()
                            } else {
                                format!(
                                    "「{}」的图解已完成 · {} 份资料",
                                    node.title,
                                    lesson.source_count()
                                )
                            };
                            answer = Some(lesson.summary());
                            study_page = Some((id, s.doc.study.add_lesson(node, lesson)));
                            s.study_review = None;
                            message
                        } else if change.message.is_empty() {
                            if changed {
                                "已更新画布，可一次撤销本轮修改".into()
                            } else {
                                "已定位相关步骤".into()
                            }
                        } else {
                            change.message
                        };
                        let tag = if task.study.is_some() {
                            task.model.study_tag()
                        } else {
                            task.model.tag()
                        };
                        if s.conversation_model != tag {
                            s.turns.clear();
                            s.conversation_model = tag;
                        }
                        s.turns.push_back(Turn {
                            question: task.request.question.clone(),
                            answer: answer.unwrap_or_else(|| s.feedback.clone()),
                            study_page,
                            revision: s.revision,
                        });
                        while s.turns.len() > 12 {
                            s.turns.pop_front();
                        }
                        if index != self.active {
                            s.doc.unread = true;
                        }
                        s.touch();
                        if index == self.active && initial {
                            self.adapt_layout();
                        }
                        if index == self.active && !keep_selection {
                            self.show_selected();
                        }
                        if let Some(drawing) = drawing {
                            self.start_drawing(drawing, cx);
                        }
                        // 新讲解生成后按幕自动播放一遍；减少动效时停在静态阅读。
                        if story && index == self.active && !cx.reduce_motion() {
                            self.start_story(cx);
                        }
                    }
                }
            }
            Err(e) => {
                task.restore(s);
                s.error = redact(&e).chars().take(500).collect();
            }
        }
        self.schedule(cx);
    }

    pub(super) fn stop(&mut self, cx: &mut Context<Self>) {
        self.stop_at(self.active, cx);
    }

    pub(super) fn stop_at(&mut self, index: usize, cx: &mut Context<Self>) {
        let s = &mut self.docs[index];
        if let Some(task) = self.running.remove(&s.doc.id) {
            task.restore(s);
            s.feedback = "已停止生成，当前画布已保留".into();
        }
        self.schedule(cx);
    }

    pub(super) fn cancel_all(&mut self) {
        self.playback = None;
        self.stop_followup();
        for s in &mut self.docs {
            if let Some(task) = self.running.remove(&s.doc.id) {
                task.restore(s);
            }
        }
    }
}
