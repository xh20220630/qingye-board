use crate::{
    model::{Category, Session, duration},
    report::{NodeRef, describe, escape},
};
use chrono::{NaiveDate, NaiveTime, TimeDelta};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    sync::Arc,
};

#[derive(Clone, Debug)]
pub struct Entry {
    pub origin: NodeRef,
    pub at: NaiveTime,
    pub duration_ms: u64,
    pub continued: bool,
}

#[derive(Debug)]
pub struct Day {
    pub date: NaiveDate,
    pub entries: Vec<Entry>,
    pub session_count: usize,
    pub foreground_ms: u64,
    pub app_count: usize,
    pub categories: BTreeMap<Category, u64>,
}

impl Day {
    pub fn date_range(session: &Session) -> Option<(NaiveDate, NaiveDate)> {
        let first = session.nodes.first()?.offset_ms;
        let mut last = session.nodes.last()?.offset_ms;
        // 时间点可能嵌在跨午夜的活动中，最后一个节点未必是活动结束的时刻。
        if let Some(span) = session
            .nodes
            .iter()
            .rev()
            .find(|n| n.activity.action.foreground())
        {
            last = last.max(span.offset_ms + span.duration_ms.saturating_sub(1));
        }
        Some((
            session.at(first).date_naive(),
            session.at(last).date_naive(),
        ))
    }

    // 每台设备采用记录时的本地日期。切分 [开始, 结束) 区间，瞬时节点只归属发生日。
    pub fn build(sessions: &[Arc<Session>], date: NaiveDate) -> Self {
        let midnight = date.and_time(NaiveTime::MIN);
        let mut entries = Vec::new();
        let mut categories = BTreeMap::new();
        let mut apps = BTreeSet::new();
        let mut session_count = 0;
        let mut foreground_ms = 0;
        for (session_index, session) in sessions.iter().enumerate() {
            let since = (midnight - session.start().naive_local()).num_milliseconds();
            let until = since + 86_400_000;
            if until <= 0 || since > session.elapsed_ms as i64 {
                continue;
            }
            let count = entries.len();
            for node in &session.nodes {
                let start = node.offset_ms as i64;
                let end = start + node.duration_ms as i64;
                if start >= until {
                    break;
                }
                if start < since && end <= since {
                    continue;
                }
                let instant = start.max(since);
                let ms = (end.min(until) - instant) as u64;
                foreground_ms += ms;
                if !node.activity.app.is_empty() {
                    apps.insert(&node.activity.app);
                }
                if ms > 0 {
                    *categories.entry(node.activity.category).or_default() += ms;
                }
                entries.push(Entry {
                    origin: NodeRef {
                        session_index,
                        seq: node.seq,
                    },
                    at: NaiveTime::MIN + TimeDelta::milliseconds(instant - since),
                    duration_ms: ms,
                    continued: start < since,
                });
            }
            session_count += usize::from(entries.len() > count);
        }
        entries.sort_by_key(|e| e.at);
        Self {
            date,
            entries,
            session_count,
            foreground_ms,
            app_count: apps.len(),
            categories,
        }
    }

    pub fn markdown(&self, sessions: &[Arc<Session>]) -> String {
        let mut out = format!(
            "# 每日回顾 · {}\n\n{} 次记录 · {} 个应用 · 累计前台停留 {}\n\n",
            self.date,
            self.session_count,
            self.app_count,
            duration(self.foreground_ms)
        );
        for (i, entry) in self.entries.iter().enumerate() {
            let r = entry.origin;
            let session = &sessions[r.session_index];
            let a = &session.nodes[r.seq - 1].activity;
            let _ = write!(
                out,
                "{}. {}　{}",
                i + 1,
                entry.at.format("%H:%M:%S"),
                if entry.continued {
                    "接续前一天 · "
                } else {
                    ""
                }
            );
            describe(&mut out, a, entry.duration_ms);
            let _ = writeln!(
                out,
                " · {} · {} #{}",
                escape(&session.device.label()),
                &session.id[..8],
                r.seq
            );
        }
        out
    }
}
