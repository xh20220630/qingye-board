// 实时讲解：问题发出后立即开始流式生成，不等检索。模型每写完一行，界面就画一行。
use super::{
    Lesson,
    script::{Line, Script, ScriptStream},
};
use super::super::{annotate::Quote, document::Session, protocol::Request, runtime::Model};
use crate::app::assistant::redact;
use chrono::Local;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

const GUIDE: &str = include_str!("../../../../skills/qingye-study/SKILL.md");

#[derive(Clone)]
pub(in crate::app::logic_canvas) struct Live {
    pub revision: u64,
    pub target: String,
    question: String,
    context: Value,
    lines: Arc<Mutex<Vec<Line>>>,
}

impl Live {
    pub fn new(session: &Session, request: &Request, quotes: &[Quote]) -> Self {
        let doc = &session.doc;
        let topic = doc.topic();
        let target = topic.map(|n| n.id.clone()).unwrap_or_default();
        let previous = topic.and_then(|n| session.reading(n).map(|(_, l)| l.outline()));
        let parents: Vec<_> = doc
            .graph
            .ancestors(&target)
            .iter()
            .filter_map(|id| doc.graph.node(id).map(|n| redact(&n.title)))
            .collect();
        let question = redact(&request.question);
        let context = json!({
            "canvas": redact(&doc.title),
            "parents": parents,
            "topic": topic.map(|n| json!({
                "title": redact(&n.title), "detail": redact(&n.detail),
                "input": redact(&n.input), "output": redact(&n.output),
            })),
            "question": question,
            "previous": previous.map(|text| redact(&text)),
            "quotes": quotes.iter().map(|q| json!({
                "label": redact(&q.label), "marks": redact(&q.marks), "text": redact(&q.text),
            })).collect::<Vec<_>>(),
        });
        Self {
            revision: session.revision,
            target,
            question,
            context,
            lines: Arc::default(),
        }
    }

    pub fn lines(&self) -> Vec<Line> {
        self.lines.lock().unwrap().clone()
    }

    pub fn status(&self, elapsed: u64) -> (String, String) {
        let count = self.lines.lock().unwrap().len();
        if count == 0 {
            (format!("正在开讲 · {elapsed} 秒"), "等待第一行".into())
        } else {
            (format!("边讲边画 · {elapsed} 秒"), format!("已写出 {count} 行"))
        }
    }

    fn messages(&self, note: Option<&str>) -> Value {
        let mut messages = vec![
            json!({"role": "system", "content": GUIDE}),
            json!({"role": "user", "content": self.context.to_string()}),
        ];
        if let Some(note) = note {
            messages.push(json!({"role": "user", "content": note}));
        }
        Value::Array(messages)
    }

    fn lesson(&self, script: Script) -> Lesson {
        Lesson {
            date: Local::now().date_naive().to_string(),
            question: self.question.clone(),
            title: script.title().to_owned(),
            explanation: script.say().to_owned(),
            ui: None,
            script: Some(script.lines),
            example: String::new(),
            quiz: String::new(),
            hint: String::new(),
            answer: String::new(),
            sources: Vec::new(),
        }
    }

    // 流式生成整份讲解。内容不完整时带着说明重试一次。
    pub fn run(
        self,
        model: Model,
        stop: &AtomicBool,
        touch: impl Fn() + Send + Sync + 'static,
    ) -> Result<Lesson, String> {
        let mut note: Option<String> = None;
        let touch = Arc::new(touch);
        for _ in 0..2 {
            let lines = self.lines.clone();
            lines.lock().unwrap().clear();
            touch();
            let stream = Arc::new(Mutex::new(ScriptStream::default()));
            let (sink, writer, wake) = (lines.clone(), stream.clone(), touch.clone());
            model.clone().send(self.messages(note.as_deref()), stop, move |part| {
                if writer
                    .lock()
                    .unwrap()
                    .push(part, |line| sink.lock().unwrap().push(line))
                {
                    wake();
                }
            })?;
            if stop.load(Ordering::Relaxed) {
                return Err("已停止学习".into());
            }
            let script = Script {
                lines: lines.lock().unwrap().clone(),
            };
            if script.complete() {
                return Ok(self.lesson(script));
            }
            note = Some(
                "上一次输出不完整：必须有 title、say、至少三幕 scene 和结尾的 key。请按同样的格式重新完整讲解。"
                    .into(),
            );
        }
        Err("讲解不完整，请重试".into())
    }
}
