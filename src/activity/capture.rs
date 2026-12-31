use super::{
    classify, evidence,
    model::{Action, Activity, Category, Operation, Source},
    ocr::{Reader, Reading},
    projects::image_name,
    screen::Scene,
    timeline::{Observation, Sample},
};
use crate::bookmarks::browser;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    mem::size_of,
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    System::{
        StationsAndDesktops::{GetThreadDesktop, GetUserObjectInformationW, UOI_IO},
        SystemInformation::GetTickCount,
        Threading::GetCurrentThreadId,
    },
    UI::{
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        WindowsAndMessaging::{
            GetForegroundWindow, GetWindowDisplayAffinity, GetWindowTextW,
            GetWindowThreadProcessId, IsWindowVisible,
        },
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Signal {
    Waiting,
    Observing,
    Idle,
    Private,
    Unavailable,
    NoScreen,
    NoSite,
    NoOcr,
    NoProjects,
}

impl Signal {
    pub fn label(self) -> &'static str {
        match self {
            Self::Waiting => "切到其他应用后，稳定停留才会形成节点",
            Self::Observing => "正在识别前台变化",
            Self::Idle => "已空闲 2 分钟，活动后自动继续",
            Self::Private => "已跳过敏感窗口",
            Self::Unavailable => "当前桌面或窗口不可访问，已跳过",
            Self::NoScreen => "画面不可用，仅识别前台信息",
            Self::NoSite => "尚未识别地址，保留可用的页面信息",
            Self::NoOcr => "本机文字识别不可用，仍记录前台变化",
            Self::NoProjects => "无法检查项目监听，前台识别仍在继续",
        }
    }
}

#[derive(Clone)]
pub(super) struct Permit {
    pub epoch: Arc<AtomicU64>,
    pub version: u64,
}

impl Permit {
    pub fn cancelled(&self) -> bool {
        self.epoch.load(Ordering::Acquire) != self.version
    }
}

fn desktop_active() -> bool {
    let mut current: i32 = 0;
    unsafe {
        let desktop = GetThreadDesktop(GetCurrentThreadId());
        !desktop.is_null()
            && GetUserObjectInformationW(
                desktop,
                UOI_IO,
                (&mut current as *mut i32).cast(),
                size_of::<i32>() as u32,
                null_mut(),
            ) != 0
            && current != 0
    }
}

fn idle() -> bool {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        GetLastInputInfo(&mut last) != 0 && GetTickCount().wrapping_sub(last.dwTime) >= 120_000
    }
}

fn hash(data: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    data.hash(&mut h);
    h.finish()
}

#[derive(Clone, PartialEq, Eq)]
struct Address {
    domain: String,
    location: Option<String>,
}

#[derive(Default)]
struct Page {
    address: Option<Address>,
    pending: Option<mpsc::Receiver<Option<Address>>>,
    last: Option<Instant>,
    refresh: bool,
}

impl Page {
    fn check(&mut self, hwnd: usize, pid: u32, title: &str, changed: bool, permit: &Permit) {
        self.refresh |= changed;
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(address) => self.address = address,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => self.address = None,
            }
            self.pending = None;
        }
        let interval = if self.refresh || self.address.is_none() {
            4
        } else {
            25
        };
        if self
            .last
            .is_some_and(|last| last.elapsed() < Duration::from_secs(interval))
        {
            return;
        }
        self.last = Some(Instant::now());
        self.refresh = false;
        let (tx, rx) = mpsc::sync_channel(1);
        let permit = permit.clone();
        let title = title.to_owned();
        // UI Automation 由浏览器进程响应，不能阻塞前台切换、手动标记或停止。
        if std::thread::Builder::new()
            .name("activity-browser".into())
            .spawn(move || {
                let result =
                    browser::observe(hwnd, pid, title, &|| permit.cancelled(), |url| Address {
                        domain: url.host_str().unwrap_or_default().to_owned(),
                        location: evidence::location(url),
                    });
                let _ = tx.send(result);
            })
            .is_ok()
        {
            self.pending = Some(rx);
        }
    }
}

pub(super) fn still_current(handle: usize, pid: u32, title: &str) -> bool {
    let hwnd = handle as _;
    let mut active_pid = 0;
    let mut raw = [0; 2048];
    if !desktop_active() || idle() || unsafe { GetForegroundWindow() } != hwnd {
        return false;
    }
    let mut affinity = 0;
    if unsafe {
        GetWindowThreadProcessId(hwnd, &mut active_pid) == 0
            || (GetWindowDisplayAffinity(hwnd, &mut affinity) != 0 && affinity != 0)
    } || active_pid != pid
    {
        return false;
    }
    let len = unsafe { GetWindowTextW(hwnd, raw.as_mut_ptr(), raw.len() as i32) };
    len > 0 && title.encode_utf16().eq(raw[..len as usize].iter().copied())
}

#[derive(Default)]
struct Selection {
    baseline: Option<Operation>,
    pending: Option<Operation>,
    initialized: bool,
}

impl Selection {
    fn observe(&mut self, next: Option<Operation>) -> Option<Operation> {
        if !self.initialized {
            self.initialized = true;
            self.baseline = next;
            return None;
        }
        if next.is_none() || self.baseline == next {
            self.pending = None;
            return None;
        }
        if self.pending != next {
            self.pending = next;
            return None;
        }
        self.pending = None;
        self.baseline = next.clone();
        next
    }
}

#[derive(Default)]
struct Content {
    last: Option<Instant>,
    probe: Option<Instant>,
    pending: Option<mpsc::Receiver<Option<Reading>>>,
    selection: Selection,
    no_ocr: bool,
    refresh: bool,
    text: Vec<String>,
    revision: u64,
}

impl Content {
    fn update(&mut self, lines: Vec<String>) {
        if lines.is_empty() {
            return;
        }
        if self.text.is_empty() {
            self.text = lines;
        } else if evidence::different(&self.text, &lines) {
            self.revision += 1;
            self.text = lines;
        }
    }

    fn poll(
        &mut self,
        reader: &mut Reader,
        handle: usize,
        pid: u32,
        title: &str,
        permit: &Permit,
    ) -> Option<Operation> {
        let mut selected = None;
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Some(reading)) => {
                    self.no_ocr = !reading.ocr_available;
                    self.update(reading.text);
                    selected = self.selection.observe(reading.selection);
                    self.refresh |= selected.is_some();
                }
                Err(mpsc::TryRecvError::Empty) => return None,
                _ => {
                    self.selection.pending = None;
                }
            }
            self.pending = None;
        }
        if self
            .probe
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(1000))
        {
            let detail = self.last.is_none()
                || (self.refresh
                    && self
                        .last
                        .is_some_and(|t| t.elapsed() >= Duration::from_secs(8)));
            self.pending = reader.request(handle, pid, title, permit, detail);
            self.probe = Some(Instant::now());
            if self.pending.is_some() && detail {
                self.last = self.probe;
                self.refresh = false;
            }
        }
        selected
    }
}

#[derive(Default)]
pub(super) struct Capture {
    current: Option<(usize, u32, String)>,
    context: Option<(u64, Instant)>,
    scene: Scene,
    page: Page,
    content: Content,
    reader: Reader,
    pub selection: Option<Activity>,
}

impl Capture {
    pub fn sample(&mut self, permit: &Permit) -> (Sample, Signal) {
        self.selection = None;
        let result = if permit.cancelled() || !desktop_active() {
            Err(Signal::Unavailable)
        } else if idle() {
            Err(Signal::Idle)
        } else {
            self.foreground(permit)
        };
        match result {
            Ok(focus) => focus,
            Err(signal) => {
                self.selection = None;
                self.current = None;
                self.reset_context();
                (
                    if signal == Signal::Idle {
                        Sample::Idle
                    } else {
                        Sample::Skip
                    },
                    signal,
                )
            }
        }
    }

    fn reset_context(&mut self) {
        self.scene = Scene::default();
        self.page = Page::default();
        self.content = Content::default();
        self.context = None;
    }

    fn foreground(&mut self, permit: &Permit) -> Result<(Sample, Signal), Signal> {
        let hwnd = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        if hwnd.is_null()
            || unsafe {
                GetWindowThreadProcessId(hwnd, &mut pid) == 0 || IsWindowVisible(hwnd) == 0
            }
        {
            return Err(Signal::Unavailable);
        }
        if pid == std::process::id() {
            return Err(Signal::Waiting);
        }
        let mut affinity = 0;
        if unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) != 0 && affinity != 0 } {
            return Err(Signal::Private);
        }
        let handle = hwnd as usize;
        if !self
            .current
            .as_ref()
            .is_some_and(|(h, p, _)| (*h, *p) == (handle, pid))
        {
            self.current = Some((handle, pid, image_name(pid).ok_or(Signal::Unavailable)?));
        }
        let exe = &self.current.as_ref().unwrap().2;
        #[cfg(test)]
        if exe != "activity-sample" {
            return Err(Signal::Unavailable);
        }
        if exe.trim().is_empty() || exe.chars().count() > 128 || classify::blocked(exe, "") {
            return Err(Signal::Private);
        }
        let mut raw = [0; 2048];
        let n = unsafe { GetWindowTextW(hwnd, raw.as_mut_ptr(), raw.len() as i32) };
        if n <= 0 || n as usize >= raw.len() - 1 {
            return Err(Signal::Unavailable);
        }
        let title = String::from_utf16_lossy(&raw[..n as usize]);
        #[cfg(test)]
        if title != "Activity sample" {
            return Err(Signal::Unavailable);
        }
        if classify::blocked(exe, &title) {
            return Err(Signal::Private);
        }
        let web = classify::browser(exe);
        let mut activity = classify::classify(exe, &title, None);
        let key = hash((
            handle,
            pid,
            &activity.title,
            &activity.document,
            &activity.project,
        ));
        if self.context.is_none_or(|(k, _)| k != key) {
            self.scene = Scene::default();
            self.page = Page::default();
            self.content = Content::default();
            self.context = Some((key, Instant::now()));
        }
        let mut signal = Signal::Observing;
        if permit.cancelled() || unsafe { GetForegroundWindow() } != hwnd {
            return Err(Signal::Unavailable);
        }
        let changed = self.scene.observe(hwnd).unwrap_or_else(|| {
            signal = Signal::NoScreen;
            false
        });
        let stable = self.context.unwrap().1.elapsed();
        if web && stable >= Duration::from_millis(400) {
            let previous = self.page.address.clone();
            self.page.check(handle, pid, &title, changed, permit);
            if previous.is_some() && self.page.address != previous {
                self.content = Content::default();
            }
            if let Some(address) = &self.page.address {
                if classify::blocked(exe, &address.domain) {
                    return Err(Signal::Private);
                }
                activity = classify::classify(exe, &title, Some(&address.domain));
                activity.location.clone_from(&address.location);
            } else {
                signal = Signal::NoSite;
            }
        }
        self.content.refresh |= changed;
        let can_read = !matches!(activity.category, Category::Communication | Category::Media)
            && activity.app != "终端"
            && !matches!(
                exe.as_str(),
                "explorer" | "mstsc" | "anydesk" | "teamviewer"
            );
        if can_read && stable >= Duration::from_millis(1400) && signal != Signal::NoScreen {
            if let Some(op) = self
                .content
                .poll(&mut self.reader, handle, pid, &title, permit)
            {
                let mut event = Activity::new(
                    Action::Event,
                    activity.category,
                    Source::Accessibility,
                    &activity.app,
                );
                event.operation = Some(op);
                event.domain.clone_from(&activity.domain);
                event.project.clone_from(&activity.project);
                self.selection = Some(event);
            }
            if self.content.no_ocr && signal == Signal::Observing {
                signal = Signal::NoOcr;
            }
            activity.visible_text.clone_from(&self.content.text);
            if self.content.revision > 0 {
                activity.action = Action::ContentChanged;
                activity.source = Source::Screen;
            }
        }
        if permit.cancelled() || unsafe { GetForegroundWindow() } != hwnd {
            return Err(Signal::Unavailable);
        }
        let key = hash((key, self.content.revision));
        Ok((
            Sample::from(Observation {
                key,
                activity,
                scene_changed: changed,
            }),
            signal,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_stable_selection_changes_are_operations() {
        let selected = |name: &str| {
            Some(Operation {
                verb: "选中列表项".into(),
                target: Some(name.into()),
                outcome: None,
            })
        };
        let mut state = Selection::default();
        for item in ["甲", "甲", "乙", "甲", "丙"] {
            assert_eq!(state.observe(selected(item)), None);
        }
        assert_eq!(state.observe(selected("丙")), selected("丙"));
        assert_eq!(state.observe(selected("丙")), None);
        assert_eq!(state.observe(None), None);
        assert_eq!(state.observe(selected("丙")), None);
    }

    #[test]
    #[ignore = "需要前台运行 activity-sample.exe 验收窗口"]
    fn isolated_foreground_sample() {
        use crate::activity::timeline::Timeline;
        let permit = Permit {
            epoch: Arc::new(AtomicU64::new(0)),
            version: 0,
        };
        let mut capture = Capture::default();
        let mut timeline = Timeline::new();
        let start = Instant::now();
        let mut first = None;
        let mut last = Signal::Waiting;
        let mut content = false;
        let mut selected = false;
        let mut frame = false;
        while start.elapsed() < Duration::from_secs(48) {
            let (sample, signal) = capture.sample(&permit);
            if signal != last {
                eprintln!("status {signal:?}");
                last = signal;
            }
            let at = start.elapsed().as_millis() as u64;
            if let Sample::Focus(ref seen) = sample {
                assert_eq!(seen.activity.app, "activity-sample");
                first.get_or_insert(at);
                frame |= seen.scene_changed;
                content |= seen.activity.action == Action::ContentChanged;
            }
            timeline.sample(at, sample);
            if let Some(event) = capture.selection.take() {
                selected = true;
                timeline.event(at, event);
                eprintln!("selection confirmed");
            }
            if first.is_some_and(|t| at - t > 22_000)
                || (content
                    && selected
                    && timeline
                        .active_node()
                        .is_some_and(|n| n.activity.action == Action::ContentChanged))
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let s = timeline.finish(start.elapsed().as_millis() as u64);
        s.validate().unwrap();
        for node in &s.nodes {
            eprintln!(
                "{}ms · {:?} · {} lines",
                node.offset_ms,
                node.activity.action,
                node.activity.visible_text.len()
            );
        }
        assert!(first.is_some(), "未找到指定验收窗口");
        assert!(frame, "未捕捉到稳定的画面变化");
        assert!(
            s.nodes.iter().any(|n| !n.activity.visible_text.is_empty()),
            "未识别测试窗口文字"
        );
        assert!(
            s.nodes
                .iter()
                .any(|n| n.activity.action == Action::ContentChanged),
            "画面文字切换未形成节点"
        );
        assert!(selected, "未确认列表选中项");
    }
}
