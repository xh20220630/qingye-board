use crate::model::{Action, Activity, Category, Device, Session};
use chrono::{Datelike, NaiveDate, TimeDelta, Timelike};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
    sync::Arc,
};

type Key = usize;
const MIN_SAMPLES: usize = 2;
const EVENT_GAP_MS: u64 = 10 * 60 * 1000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Feature {
    pub device_kind: String,
    pub platform: String,
    pub category: Category,
    pub verb: String,
    pub app: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
}

impl Feature {
    // 训练和导出共用此投影，避免自由文本、完整地址和设备标识进入样本。
    fn extract(device: &Device, a: &Activity) -> Option<Self> {
        if !(a.action.foreground() || matches!(a.action, Action::ProjectStarted | Action::Event)) {
            return None;
        }
        let object = a
            .operation
            .as_ref()
            .and_then(|op| op.target.as_ref())
            .or(a.domain.as_ref())
            .or(a.project.as_ref())
            .or(a.document.as_ref())
            .cloned();
        let verb = if a.action == Action::ContentChanged {
            match (&a.domain, &a.project, &a.document) {
                (Some(_), _, _) => Action::Site.label(),
                (_, Some(_), _) => Action::Workspace.label(),
                (_, _, Some(_)) => Action::Document.label(),
                _ => Action::App.label(),
            }
        } else {
            a.verb()
        };
        Some(Self {
            device_kind: device.kind.clone(),
            platform: device.platform.clone(),
            category: a.category,
            verb: verb.to_owned(),
            app: a.app.clone(),
            object,
        })
    }

    pub fn label(&self) -> String {
        if let Some(obj) = &self.object {
            format!("{} · {obj}", self.verb)
        } else if self.app.is_empty() {
            self.verb.clone()
        } else {
            format!("{} · {}", self.verb, self.app)
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Metrics {
    pub observations: usize,
    pub transitions: usize,
    pub evaluated: usize,
    pub correct: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub feature: Feature,
    pub occurrences: usize,
    pub samples: usize,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Forecast {
    pub basis: &'static str,
    pub items: Vec<Suggestion>,
}

#[derive(Debug, Serialize)]
pub struct Predictions<'a> {
    pub schema_version: u8,
    pub local_date: String,
    pub context: Option<&'a Feature>,
    pub next_activity: Forecast,
    pub daily_activities: Forecast,
    pub metrics: Metrics,
    pub active_days: usize,
}

#[derive(Clone, Copy)]
struct Context {
    previous: Option<Key>,
    current: Key,
    seq: usize,
    hour: u32,
    weekday: u32,
}

#[derive(Default)]
struct Sequence {
    current: Option<Context>,
    guess: Option<Key>,
    last_span: Option<(usize, Key)>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Condition {
    Pair(Key, Key),
    Period(Key, u32),
    Current(Key),
    App(String, String, Option<u32>),
}

impl Condition {
    fn label(&self) -> &'static str {
        match self {
            Self::Pair(..) => "相同的前两步",
            Self::Period(..) => "同一活动和时段",
            Self::Current(..) => "相同的上一步",
            Self::App(_, _, Some(_)) => "相同设备类型、应用和时段",
            Self::App(..) => "相同设备类型和应用",
        }
    }
}

#[derive(Default)]
struct Counts {
    total: usize,
    targets: BTreeMap<Key, usize>,
}

#[derive(Default)]
pub struct BehaviorModel {
    keys: BTreeMap<Feature, Key>,
    states: Vec<Feature>,
    counts: BTreeMap<Condition, Counts>,
    days: BTreeMap<NaiveDate, BTreeSet<Key>>,
    metrics: Metrics,
    latest: Option<Context>,
    live: Sequence,
    live_id: Option<String>,
    processed: usize,
}

impl BehaviorModel {
    pub fn train(sessions: &[Arc<Session>]) -> Self {
        let mut model = Self::default();
        model
            .replay(sessions, None)
            .expect("in-memory training has no output");
        model
    }

    pub fn metrics(&self) -> Metrics {
        self.metrics
    }

    pub fn active_days(&self) -> usize {
        self.days.len()
    }

    pub fn context(&self) -> Option<&Feature> {
        self.latest.map(|ctx| &self.states[ctx.current])
    }

    pub fn predictions(&self, date: NaiveDate) -> Predictions<'_> {
        Predictions {
            schema_version: crate::model::SCHEMA,
            local_date: date.to_string(),
            context: self.context(),
            next_activity: self.next(),
            daily_activities: self.for_day(date),
            metrics: self.metrics(),
            active_days: self.active_days(),
        }
    }

    pub fn next(&self) -> Forecast {
        let Some(ctx) = self.latest else {
            return Forecast::default();
        };
        let Some((condition, counts)) = self.distribution(ctx) else {
            return Forecast::default();
        };
        self.ranked(
            condition.label(),
            &counts.targets,
            counts.total,
            Some(ctx.current),
        )
    }

    // 以出现过的日期计数。今天尚未结束，不作为自己的训练样本。
    pub fn for_day(&self, date: NaiveDate) -> Forecast {
        let past = self.days.range(..date);
        let weekly = past
            .clone()
            .filter(|(day, _)| day.weekday() == date.weekday())
            .count()
            >= 3;
        let mut counts = BTreeMap::new();
        let mut total = 0;
        for (day, states) in past {
            if weekly && day.weekday() != date.weekday() {
                continue;
            }
            total += 1;
            for &key in states {
                *counts.entry(key).or_default() += 1;
            }
        }
        if total < MIN_SAMPLES {
            return Forecast::default();
        }
        self.ranked(
            if weekly {
                "过去相同星期几的活跃日"
            } else {
                "过去的活跃日"
            },
            &counts,
            total,
            None,
        )
    }

    fn ranked(
        &self,
        basis: &'static str,
        counts: &BTreeMap<Key, usize>,
        total: usize,
        omit: Option<Key>,
    ) -> Forecast {
        let mut items: Vec<_> = counts
            .iter()
            .filter(|(key, _)| Some(**key) != omit)
            .collect();
        items.sort_by_key(|(key, n)| (std::cmp::Reverse(**n), **key));
        let items = items
            .into_iter()
            .take(3)
            .map(|(&key, &n)| Suggestion {
                feature: self.states[key].clone(),
                occurrences: n,
                samples: total,
            })
            .collect();
        Forecast { basis, items }
    }

    fn conditions(&self, ctx: Context) -> Vec<Condition> {
        let mut keys = Vec::with_capacity(5);
        let f = &self.states[ctx.current];
        if let Some(prev) = ctx.previous {
            keys.push(Condition::Pair(prev, ctx.current));
        }
        keys.push(Condition::Period(ctx.current, ctx.hour / 4));
        keys.push(Condition::Current(ctx.current));
        if !f.app.is_empty() {
            for hour in [Some(ctx.hour / 4), None] {
                keys.push(Condition::App(f.device_kind.clone(), f.app.clone(), hour));
            }
        }
        keys
    }

    fn distribution(&self, ctx: Context) -> Option<(Condition, &Counts)> {
        self.conditions(ctx).into_iter().find_map(|key| {
            let c = self.counts.get(&key)?;
            (c.total >= MIN_SAMPLES && c.targets.keys().any(|k| *k != ctx.current))
                .then_some((key, c))
        })
    }

    fn guess(&self, ctx: Context) -> Option<Key> {
        let (_, counts) = self.distribution(ctx)?;
        counts
            .targets
            .iter()
            .filter(|(k, _)| **k != ctx.current)
            .max_by_key(|(k, n)| (**n, std::cmp::Reverse(**k)))
            .map(|(&k, _)| k)
    }

    // 同一个录制会话可能反复收到补全快照。仅在语义键被订正时才需回放，心跳和 OCR 补充不重复学习。
    pub fn update_live(&mut self, saved: &[Arc<Session>], session: &Session) {
        if self.live_id.as_deref() != Some(&session.id) {
            if self.live_id.is_some() {
                *self = Self::train(saved);
            }
            self.live_id = Some(session.id.clone());
            self.latest = None;
        }
        let revised = self.live.last_span.is_some_and(|(index, key)| {
            session
                .nodes
                .get(index)
                .and_then(|node| Feature::extract(&session.device, &node.activity))
                .as_ref()
                != Some(&self.states[key])
        });
        if revised || session.nodes.len() < self.processed {
            *self = Self::train(saved);
            self.live_id = Some(session.id.clone());
            self.latest = None;
        }
        let mut sequence = std::mem::take(&mut self.live);
        for index in self.processed..session.nodes.len() {
            self.observe(&mut sequence, session, index);
        }
        self.processed = session.nodes.len();
        self.live = sequence;
    }

    fn observe(
        &mut self,
        stream: &mut Sequence,
        s: &Session,
        index: usize,
    ) -> Option<(Context, Key)> {
        let node = &s.nodes[index];
        let a = &node.activity;
        if a.action == Action::Mark {
            return None;
        }
        let Some(feature) = Feature::extract(&s.device, a) else {
            *stream = Sequence::default();
            self.latest = None;
            return None;
        };
        let key = *self.keys.entry(feature.clone()).or_insert_with(|| {
            let id = self.states.len();
            self.states.push(feature);
            id
        });
        let time = s.at(node.offset_ms);
        let last = (time + TimeDelta::milliseconds(node.duration_ms.saturating_sub(1) as i64))
            .date_naive();
        for day in time.date_naive().iter_days().take_while(|d| *d <= last) {
            self.days.entry(day).or_default().insert(key);
        }
        self.metrics.observations += 1;
        if let Some(prev) = stream.current {
            let prior = &s.nodes[prev.seq - 1];
            let end = stream
                .last_span
                .map(|(i, _)| s.nodes[i].offset_ms + s.nodes[i].duration_ms);
            let gap = node
                .offset_ms
                .saturating_sub(end.unwrap_or(0).max(prior.offset_ms + prior.duration_ms));
            if gap > EVENT_GAP_MS
                || (a.action.foreground() && end.is_some_and(|v| v < node.offset_ms))
            {
                *stream = Sequence::default();
            }
        }
        if a.action.foreground() {
            stream.last_span = Some((index, key));
        }
        let mut context = Context {
            previous: stream.current.map(|c| c.current),
            current: key,
            seq: node.seq,
            hour: time.hour(),
            weekday: time.weekday().number_from_monday(),
        };
        let mut pair = None;
        if let Some(prev) = stream.current {
            if prev.current == key {
                context.previous = prev.previous;
            } else {
                // 先验证在上一步做出的预测，再把当前真实结果加入计数。
                if let Some(guess) = stream.guess {
                    self.metrics.evaluated += 1;
                    self.metrics.correct += usize::from(guess == key);
                }
                self.metrics.transitions += 1;
                for condition in self.conditions(prev) {
                    let counts = self.counts.entry(condition).or_default();
                    counts.total += 1;
                    *counts.targets.entry(key).or_default() += 1;
                }
                pair = Some((prev, key));
            }
        }
        stream.current = Some(context);
        stream.guess = self.guess(context);
        self.latest = Some(context);
        pair
    }

    fn replay(
        &mut self,
        sessions: &[Arc<Session>],
        mut writer: Option<&mut dyn Write>,
    ) -> io::Result<usize> {
        let mut order = Vec::new();
        let mut sequences = Vec::new();
        for (i, s) in sessions.iter().enumerate() {
            sequences.push(Sequence::default());
            let start = s.start().timestamp_millis();
            for (j, n) in s.nodes.iter().enumerate() {
                order.push((start + n.offset_ms as i64, s.id.as_str(), j, i));
            }
        }
        order.sort_unstable();
        let mut rows = 0;
        for (_, _, index, i) in order {
            let s = &sessions[i];
            if let Some((from, to)) = self.observe(&mut sequences[i], s, index)
                && let Some(output) = writer.as_deref_mut()
            {
                let line = serde_json::json!({
                    "schema_version":1,"task":"next_activity",
                    "source":{"session_id":s.id,"from_seq":from.seq,"to_seq":index+1},
                    "input":{"weekday":from.weekday,"hour":from.hour,
                        "previous":from.previous.map(|id|&self.states[id]),"current":self.states[from.current]},
                    "target":self.states[to]
                });
                serde_json::to_writer(&mut *output, &line)?;
                output.write_all(b"\n")?;
                rows += 1;
            }
        }
        Ok(rows)
    }
}

pub fn write_dataset(sessions: &[Arc<Session>], mut output: impl Write) -> io::Result<usize> {
    let mut model = BehaviorModel::default();
    let mut rows = model.replay(sessions, Some(&mut output))?;
    let mut recent = std::collections::VecDeque::new();
    for (date, keys) in &model.days {
        let activities: Vec<_> = keys.iter().map(|&id| &model.states[id]).collect();
        let weekday = date.weekday().number_from_monday();
        let line = serde_json::json!({
            "schema_version":1, "task":"daily_activities", "source":{"local_date":date.to_string()},
            "input":{"weekday":weekday,"recent_days":recent}, "target":activities
        });
        serde_json::to_writer(&mut output, &line)?;
        output.write_all(b"\n")?;
        rows += 1;
        if recent.len() == 7 {
            recent.pop_front();
        }
        recent.push_back(serde_json::json!({"weekday":weekday,"activities":activities}));
    }
    Ok(rows)
}
