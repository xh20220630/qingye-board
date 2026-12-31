use super::{
    capture::{Capture, Permit, Signal},
    checkpoint::{Change, Checkpoint, Cursor},
    model::{Activity, Node, Session},
    projects::Projects,
    storage::Vault,
    timeline::{Sample, Timeline},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const TICK: Duration = Duration::from_millis(500);

#[derive(Clone, Copy)]
pub(super) struct Progress {
    pub elapsed_ms: u64,
    pub seq: usize,
    pub duration_ms: u64,
    pub scene_changes: u32,
}

impl Progress {
    pub fn metrics(node: &Node, progress: Option<Self>) -> (u64, u32) {
        if let Some(p) = progress.filter(|p| p.seq == node.seq) {
            (p.duration_ms, p.scene_changes)
        } else {
            (node.duration_ms, node.scene_changes)
        }
    }
}

pub(super) enum Update {
    Signal(Signal),
    Progress(Progress),
    Nodes(Box<Change>),
    Finished { session: Arc<Session>, saved: bool },
}

enum Request {
    Mark,
    Pause(u64, bool),
    Stop,
}

pub(super) struct Worker {
    epoch: Arc<AtomicU64>,
    commands: mpsc::Sender<(u64, Request)>,
    pub updates: mpsc::Receiver<Update>,
    pub snapshot: Arc<Session>,
    pub signal: Signal,
    pub progress: Option<Progress>,
    started: Instant,
    paused_at: Option<Instant>,
    paused_total: Duration,
    pub stopping: bool,
}

pub(super) trait Input: Default + 'static {
    fn poll(&mut self, permit: &Permit) -> (Sample, Signal, Vec<Activity>);
}

struct WindowsInput {
    capture: Capture,
    projects: Projects,
    next_check: Instant,
}

impl Default for WindowsInput {
    fn default() -> Self {
        Self {
            capture: Capture::default(),
            projects: Projects::new(),
            next_check: Instant::now(),
        }
    }
}

impl Input for WindowsInput {
    fn poll(&mut self, permit: &Permit) -> (Sample, Signal, Vec<Activity>) {
        let (sample, mut signal) = self.capture.sample(permit);
        let mut events = Vec::new();
        if matches!(signal, Signal::Idle | Signal::Unavailable | Signal::Private) {
            self.projects = Projects::new();
        } else if !permit.cancelled() && self.next_check <= Instant::now() {
            self.next_check = Instant::now() + Duration::from_secs(3);
            match self.projects.poll() {
                Ok(items) => events = items,
                Err(_) => signal = Signal::NoProjects,
            }
        }
        events.extend(self.capture.selection.take());
        (sample, signal, events)
    }
}

impl Worker {
    pub fn start(vault: Vault) -> std::io::Result<Self> {
        Self::with_input::<WindowsInput>(vault)
    }

    pub fn with_input<I: Input>(vault: Vault) -> std::io::Result<Self> {
        let (commands, rx) = mpsc::channel();
        let (tx, updates) = mpsc::channel();
        let epoch = Arc::new(AtomicU64::new(0));
        let permit = Permit {
            epoch: epoch.clone(),
            version: 0,
        };
        let started = Instant::now();
        let timeline = Timeline::with_device(super::model::Device::new("computer", "Windows"));
        let snapshot = Arc::new(timeline.session.clone());
        std::thread::Builder::new()
            .name("activity-recorder".into())
            .spawn(move || listen::<I>(timeline, vault, started, rx, tx, permit))?;
        Ok(Self {
            epoch,
            commands,
            updates,
            snapshot,
            started,
            signal: Signal::Waiting,
            progress: None,
            paused_at: None,
            paused_total: Duration::ZERO,
            stopping: false,
        })
    }

    pub fn elapsed_ms(&self) -> u64 {
        let now = self.paused_at.unwrap_or_else(Instant::now);
        (now - self.started)
            .saturating_sub(self.paused_total)
            .as_millis() as u64
    }

    pub fn paused(&self) -> bool {
        self.paused_at.is_some()
    }

    fn send(&self, command: Request) {
        let _ = self
            .commands
            .send((self.started.elapsed().as_millis() as u64, command));
    }

    pub fn toggle_pause(&mut self) {
        if self.stopping {
            return;
        }
        let version = self.epoch.fetch_add(1, Ordering::AcqRel) + 1;
        if let Some(since) = self.paused_at.take() {
            self.paused_total += since.elapsed();
        } else {
            self.paused_at = Some(Instant::now());
        }
        self.send(Request::Pause(version, self.paused()));
    }

    pub fn mark(&self) {
        if !self.stopping && !self.paused() {
            self.send(Request::Mark);
        }
    }

    pub fn stop(&mut self) {
        if !self.stopping {
            self.stopping = true;
            self.epoch.fetch_add(1, Ordering::AcqRel);
            self.send(Request::Stop);
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn listen<I: Input>(
    mut timeline: Timeline,
    vault: Vault,
    started: Instant,
    rx: mpsc::Receiver<(u64, Request)>,
    tx: mpsc::Sender<Update>,
    mut permit: Permit,
) {
    let mut input = I::default();
    let mut checkpoint = Checkpoint::default();
    let mut next_sample = Instant::now();
    let mut next_progress = Instant::now();
    let mut last = Signal::Waiting;
    let mut paused = false;
    let mut failed = false;
    let end = loop {
        let wait = if paused {
            Duration::from_secs(60)
        } else {
            next_sample.saturating_duration_since(Instant::now())
        };
        let request = match rx.recv_timeout(wait) {
            Ok((at, req)) => Some((at.max(timeline.session.elapsed_ms), req)),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break started.elapsed().as_millis() as u64;
            }
        };
        let cursor = Cursor::before(&timeline);
        let changed = match request {
            Some((at, Request::Stop)) => break at,
            Some((at, Request::Pause(version, pause))) => {
                paused = pause;
                permit.version = version;
                timeline.pause(at, paused);
                input = I::default();
                next_sample = Instant::now();
                true
            }
            Some((at, Request::Mark)) => {
                // 标记在暂停或结束前入队时仍应保留，仅使用已获得的上下文。
                timeline.mark(at);
                true
            }
            _ if paused || permit.cancelled() => continue,
            _ => {
                let at = started.elapsed().as_millis() as u64;
                next_sample = Instant::now() + TICK;
                let (sample, signal, events) = input.poll(&permit);
                if permit.cancelled() {
                    continue;
                }
                let mut changed = timeline.sample(at, sample);
                for item in events {
                    timeline.event(at, item);
                    changed = true;
                }
                if signal != last {
                    last = signal;
                    let _ = tx.send(Update::Signal(signal));
                }
                changed
            }
        };
        if changed {
            let delta = cursor.changes(&timeline.session);
            if checkpoint
                .persist(&vault, &timeline.session, &delta)
                .is_err()
            {
                failed = true;
                break timeline.session.elapsed_ms;
            }
            let _ = tx.send(Update::Nodes(Box::new(delta)));
        } else if next_progress <= Instant::now()
            && let Some(node) = timeline.active_node()
        {
            next_progress = Instant::now() + Duration::from_secs(1);
            let _ = tx.send(Update::Progress(Progress {
                elapsed_ms: timeline.session.elapsed_ms,
                seq: node.seq,
                duration_ms: node.duration_ms,
                scene_changes: node.scene_changes,
            }));
        }
    };
    permit.epoch.fetch_add(1, Ordering::AcqRel);
    drop(checkpoint);
    let session = Arc::new(timeline.finish(end));
    let saved = !failed && (session.nodes.is_empty() || vault.save(&session).is_ok());
    let _ = tx.send(Update::Finished { session, saved });
}
