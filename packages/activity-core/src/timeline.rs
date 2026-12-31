use super::model::{Action, Activity, Device, Session, Status};

#[derive(Clone, Copy, Debug)]
pub struct SamplingPolicy {
    pub stable_ms: u64,
    pub gap_ms: u64,
    pub enrich_ms: u64,
    pub scene_interval_ms: u64,
}

impl Default for SamplingPolicy {
    fn default() -> Self {
        Self {
            stable_ms: 1_400,
            gap_ms: 4_000,
            enrich_ms: 5_000,
            scene_interval_ms: 10_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    // 仅在采集端比较上下文是否切换，内部句柄不写入协议。
    pub key: u64,
    pub activity: Activity,
    pub scene_changed: bool,
}

impl Observation {
    fn same_context(&self, current: &Activity) -> bool {
        let next = &self.activity;
        current.action == next.action
            && current.category == next.category
            && current.app == next.app
            && current.title == next.title
            && current.operation == next.operation
            && current.domain == next.domain
            && current.location == next.location
            && current.project == next.project
            && current.document == next.document
            && current.port == next.port
            && current.labels == next.labels
    }

    fn adds_address(&self, current: &Activity) -> bool {
        current.app == self.activity.app
            && current.domain.is_none()
            && self.activity.domain.is_some()
            && matches!(current.action, Action::App | Action::ContentChanged)
            && matches!(self.activity.action, Action::Site | Action::ContentChanged)
    }
}

pub enum Sample {
    Focus(Box<Observation>),
    Skip,
    Idle,
}

impl From<Observation> for Sample {
    fn from(observation: Observation) -> Self {
        Self::Focus(Box::new(observation))
    }
}

struct Candidate {
    since: u64,
    seen: Observation,
}

pub struct Timeline {
    pub session: Session,
    policy: SamplingPolicy,
    active: Option<(u64, usize)>,
    pending: Option<Candidate>,
    idle: bool,
    paused: bool,
    last_sample: Option<u64>,
    last_scene: Option<u64>,
}

impl Default for Timeline {
    fn default() -> Self {
        Self::new()
    }
}

impl Timeline {
    pub fn new() -> Self {
        Self::with_device(Device::new("computer", std::env::consts::OS))
    }

    pub fn with_device(device: Device) -> Self {
        Self::with_policy(device, SamplingPolicy::default())
    }

    pub fn with_policy(device: Device, policy: SamplingPolicy) -> Self {
        Self {
            policy,
            session: Session::for_device(device),
            active: None,
            pending: None,
            idle: false,
            paused: false,
            last_sample: None,
            last_scene: None,
        }
    }

    fn extend(&mut self, at: u64) {
        if let Some((_, index)) = self.active {
            let node = &mut self.session.nodes[index];
            let until = self.pending.as_ref().map_or(at, |p| p.since);
            node.duration_ms = until.saturating_sub(node.offset_ms);
        }
    }

    fn close(&mut self, at: u64) -> bool {
        self.extend(at);
        self.pending = None;
        self.last_scene = None;
        self.active.take().is_some()
    }

    fn close_gap(&mut self, at: u64) -> bool {
        if let Some(last) = self.last_sample
            && at.saturating_sub(last) > self.policy.gap_ms
        {
            self.last_sample = None;
            return self.close(last);
        }
        false
    }

    pub fn active_node(&self) -> Option<&super::model::Node> {
        self.active.map(|(_, index)| &self.session.nodes[index])
    }

    fn point(&mut self, at: u64, activity: Activity) {
        self.session.elapsed_ms = at;
        self.extend(at);
        self.session.push(at, activity);
    }

    // true 表示节点边界需要持久化。停留中的采样仅在内存续时，不生成事件或磁盘写入。
    pub fn sample(&mut self, at: u64, sample: Sample) -> bool {
        if self.paused {
            return false;
        }
        let mut changed = self.close_gap(at);
        self.last_sample = Some(at);
        self.session.elapsed_ms = at;
        if matches!(sample, Sample::Idle) {
            if !self.idle {
                self.close(at);
                self.idle = true;
                self.point(at, Activity::point(Action::Idle));
                return true;
            }
            return changed;
        }
        if self.idle {
            self.point(at, Activity::point(Action::Return));
            self.idle = false;
            changed = true;
        }
        let Sample::Focus(seen) = sample else {
            return self.close(at) || changed;
        };
        let seen = *seen;

        if let Some((key, index)) = self.active
            && key == seen.key
        {
            let current = &self.session.nodes[index].activity;
            if seen.same_context(current) {
                if current.visible_text.is_empty() && !seen.activity.visible_text.is_empty() {
                    self.session.nodes[index].identify(seen.activity);
                    changed = true;
                }
                self.pending = None;
                self.extend(at);
                // 在同一节点累计已稳定的画面变化，不把滚动和动画展开成操作流水。
                if seen.scene_changed
                    && self
                        .last_scene
                        .is_none_or(|last| at.saturating_sub(last) >= self.policy.scene_interval_ms)
                {
                    self.session.nodes[index].scene_changes += 1;
                    self.last_scene = Some(at);
                }
                return changed;
            }
            if seen.adds_address(current)
                && self.pending.is_none()
                && at.saturating_sub(self.session.nodes[index].offset_ms) <= self.policy.enrich_ms
            {
                self.session.nodes[index].identify(seen.activity);
                self.extend(at);
                return true;
            }
        }
        match &mut self.pending {
            Some(p)
                if p.seen.key == seen.key
                    && (seen.same_context(&p.seen.activity)
                        || seen.adds_address(&p.seen.activity)) =>
            {
                p.seen = seen;
            }
            _ => {
                self.extend(at);
                self.pending = Some(Candidate { since: at, seen });
            }
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|p| at.saturating_sub(p.since) >= self.policy.stable_ms)
        {
            let next = self.pending.take().unwrap();
            // 只回溯到最近节点，避免把先于稳定确认到达的标记排到后面。
            let start = self
                .session
                .nodes
                .last()
                .map_or(next.since, |n| n.offset_ms.max(next.since));
            let index = self.session.push(start, next.seen.activity);
            self.active = Some((next.seen.key, index));
            self.last_scene = None;
            self.extend(at);
            changed = true;
        }
        changed
    }

    pub fn mark(&mut self, at: u64) {
        if self.paused {
            return;
        }
        self.close_gap(at);
        let mut note = Activity::point(Action::Mark);
        if let Some(p) = &self.pending {
            note = p.seen.activity.clone();
        } else if let Some((_, i)) = self.active {
            note = self.session.nodes[i].activity.clone();
        }
        note.action = Action::Mark;
        if let Some(operation) = note.operation.take() {
            note.title = operation.target;
        }
        note.source = super::model::Source::Manual;
        self.point(at, note);
    }

    pub fn event(&mut self, at: u64, activity: Activity) {
        if !self.paused && !self.idle {
            self.close_gap(at);
            self.point(at, activity);
        }
    }

    pub fn pause(&mut self, at: u64, paused: bool) {
        if self.paused == paused {
            return;
        }
        self.close_gap(at);
        self.close(at);
        self.idle = false;
        self.paused = paused;
        self.last_sample = None;
        self.point(
            at,
            Activity::point(if paused {
                Action::Pause
            } else {
                Action::Resume
            }),
        );
    }

    pub fn finish(mut self, at: u64) -> Session {
        self.close_gap(at);
        self.close(at);
        self.session.elapsed_ms = at;
        self.session.status = Status::Completed;
        self.session
    }
}
