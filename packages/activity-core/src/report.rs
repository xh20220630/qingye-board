use super::model::{Action, Activity, Category, SCHEMA, Session, Status, duration};
use chrono::{TimeDelta, Timelike};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fmt::Write,
    sync::Arc,
};

pub(crate) fn escape(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            '&' => result.push_str("&amp;"),
            '\\' | '[' | ']' | '*' | '_' | '|' | '~' | '\u{60}' => {
                result.push('\\');
                result.push(c);
            }
            c if c.is_control()
                || matches!(c, '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') =>
            {
                result.push(' ')
            }
            _ => result.push(c),
        }
    }
    result
}

// 摘要是有序投影，序号与 JSON 一一对应。按分类合并会丢掉 A → B → A 的返回路径。
pub fn markdown(session: &Session) -> String {
    let start = session.start();
    let end = session.at(session.elapsed_ms);
    let mut out = format!(
        "# 青野足迹 · {}\n\n{} 至 {} · {} 个节点 · 前台停留 {}\n\n",
        start.format("%Y-%m-%d"),
        start.format("%H:%M:%S"),
        end.format(if start.date_naive() == end.date_naive() {
            "%H:%M:%S"
        } else {
            "%Y-%m-%d %H:%M:%S"
        }),
        session.nodes.len(),
        duration(session.focus_ms())
    );
    let _ = writeln!(
        out,
        "{} · {}\n",
        escape(&session.device.label()),
        start.format("UTC%:z")
    );
    if session.status != Status::Completed {
        out.push_str("> 此会话未正常结束，仅包含已保存的节点。\n\n");
    }
    for n in &session.nodes {
        let activity = &n.activity;
        let at = start + TimeDelta::milliseconds(n.offset_ms as i64);
        let fmt = if start.date_naive() == at.date_naive() {
            "%H:%M:%S"
        } else {
            "%m-%d %H:%M:%S"
        };
        let _ = write!(out, "{}. {}　", n.seq, at.format(fmt));
        describe(&mut out, activity, n.duration_ms);
        out.push('\n');
    }
    if session.nodes.is_empty() {
        out.push_str("没有达到记录条件的节点。\n");
    }
    out
}

pub(crate) fn describe(out: &mut String, activity: &Activity, duration_ms: u64) {
    out.push_str(&escape(&activity.description()));
    if !activity.app.is_empty() && activity.subject() != activity.app {
        let _ = write!(out, "（{}）", escape(&activity.app));
    }
    if let Some(place) = activity.location.as_ref().or(activity.domain.as_ref())
        && activity.subject() != *place
    {
        let _ = write!(out, " · {}", escape(place));
    }
    if let Some(text) = activity.visible_text.first() {
        let _ = write!(out, " · 画面文字「{}」", escape(text));
    }
    if duration_ms > 0 {
        let _ = write!(out, " · {}", duration(duration_ms));
    }
}

pub fn compress(json: &[u8]) -> anyhow::Result<String> {
    let session = Session::from_json(json)?;
    Ok(markdown(&session))
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct NodeRef {
    pub session_index: usize,
    pub seq: usize,
}

pub fn sort_history(sessions: &mut [Arc<Session>]) {
    sessions.sort_by_cached_key(|s| std::cmp::Reverse((s.start(), s.id.clone())));
}

#[derive(Default, Debug, Serialize)]
pub struct Tag {
    pub count: usize,
    pub active_days: usize,
    pub foreground_ms: u64,
    pub nodes: Vec<NodeRef>,
}

#[derive(Debug, Default, Serialize)]
pub struct Profile {
    pub schema_version: u8,
    pub session_ids: Vec<String>,
    pub active_days: usize,
    pub foreground_ms: u64,
    pub hourly_ms: [u64; 24],
    pub transitions: BTreeMap<String, usize>,
    pub tag_index: BTreeMap<String, Tag>,
}

impl Profile {
    pub fn build(sessions: &[Arc<Session>]) -> Self {
        let mut profile = Self {
            schema_version: SCHEMA,
            ..Default::default()
        };
        let mut days = BTreeSet::new();
        let mut tag_days = HashSet::new();
        let devices: Vec<_> = sessions
            .iter()
            .map(|s| format!("设备/{}", s.device.label()))
            .collect();
        for (session_index, session) in sessions.iter().enumerate() {
            profile.session_ids.push(session.id.clone());
            let start = session.start();
            let mut previous: Option<(Category, u64)> = None;
            for node in &session.nodes {
                let a = &node.activity;
                let link = NodeRef {
                    session_index,
                    seq: node.seq,
                };
                let mut time = start + TimeDelta::milliseconds(node.offset_ms as i64);
                let first = time.date_naive();
                // 区间右端不计入下一天，手动标记和项目启动按发生日计数。
                let last = (time
                    + TimeDelta::milliseconds(node.duration_ms.saturating_sub(1) as i64))
                .date_naive();
                for tag in node.tags.iter().chain([&devices[session_index]]) {
                    let item = profile.tag_index.entry(tag.clone()).or_default();
                    item.count += 1;
                    for day in first.iter_days().take_while(|d| *d <= last) {
                        if tag_days.insert((tag.as_str(), day)) {
                            item.active_days += 1;
                        }
                    }
                    item.foreground_ms += node.duration_ms;
                    item.nodes.push(link);
                }
                if a.action.foreground()
                    || matches!(a.action, Action::Event | Action::ProjectStarted)
                {
                    days.insert(first);
                }
                if !a.action.foreground() {
                    if !matches!(
                        a.action,
                        Action::Mark | Action::ProjectStarted | Action::Event
                    ) {
                        previous = None;
                    }
                    continue;
                }
                if let Some((category, end)) = previous
                    && category != a.category
                    && end == node.offset_ms
                {
                    let label = format!("{} → {}", category.label(), a.category.label());
                    *profile.transitions.entry(label).or_default() += 1;
                }
                previous = Some((a.category, node.offset_ms + node.duration_ms));
                profile.foreground_ms += node.duration_ms;
                let mut left = node.duration_ms;
                while left > 0 {
                    days.insert(time.date_naive());
                    let ms_in_hour = u64::from(time.minute() * 60 + time.second()) * 1000
                        + u64::from(time.timestamp_subsec_millis());
                    let part = left.min(3_600_000 - ms_in_hour);
                    profile.hourly_ms[time.hour() as usize] += part;
                    time += TimeDelta::milliseconds(part as i64);
                    left -= part;
                }
            }
        }
        profile.active_days = days.len();
        profile
    }

    pub fn ranked(&self, prefix: &str) -> Vec<(&str, &Tag)> {
        let mut values = self
            .tag_index
            .iter()
            .filter(|(key, _)| key.starts_with(prefix))
            .map(|(key, value)| (key.as_str(), value))
            .collect::<Vec<_>>();
        values.sort_by_key(|(_, tag)| std::cmp::Reverse((tag.foreground_ms, tag.count)));
        values
    }
}
