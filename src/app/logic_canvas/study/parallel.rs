use super::{
    Lesson, Source, Task,
    search::{Material, Provider},
    skill::parse,
    visuals::{LessonUi, concise_answer, short},
};
use crate::app::logic_canvas::progress::Stream;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

type Delta = Box<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Default, Clone)]
pub(super) struct Pipeline(Arc<OnceLock<Vec<Arc<Track>>>>);

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Phase {
    #[default]
    Searching,
    Teaching,
    Revising,
    Reformatting,
    Done,
}

struct Track {
    query: (String, String),
    state: Mutex<State>,
    ready: Condvar,
}

#[derive(Default)]
struct State {
    phase: Phase,
    remaining: usize,
    queries: std::collections::HashSet<(Provider, String)>,
    refining: bool,
    hits: Vec<Material>,
    error: Option<String>,
    bound: usize,
    stream: Stream,
    fallback: Option<Value>,
}

impl State {
    // 已收到的讲解：分幕讲解是整个对象，旧版图解取第一个概念。
    fn part(&self) -> Option<&Value> {
        let data = self.stream.snapshot.as_deref()?;
        if data.get("term").is_some() {
            return Some(data);
        }
        data.pointer("/concepts/0")
            .or_else(|| data.pointer("/lesson/ui/concepts/0"))
    }
}

fn has_figure(part: &Value) -> bool {
    part["visual"].is_object() || part["figure"].is_object()
}

impl Track {
    fn new(query: (String, String), remaining: usize) -> Arc<Self> {
        Arc::new(Self {
            query,
            state: Mutex::new(State {
                remaining,
                ..Default::default()
            }),
            ready: Condvar::new(),
        })
    }

    fn deliver(&self, result: Result<Vec<Material>, String>) {
        let mut state = self.state.lock().unwrap();
        state.remaining = state.remaining.saturating_sub(1);
        match result {
            Ok(pages) => {
                for page in pages {
                    if super::search::safe_url(&page.source.url)
                        && !page.excerpt.trim().is_empty()
                        && !state.hits.iter().any(|m| m.source.url == page.source.url)
                    {
                        state.hits.push(page);
                    }
                }
            }
            Err(e) => state.error = Some(e),
        }
        self.ready.notify_one();
    }

    fn reserve(&self, provider: Provider, query: &str) -> bool {
        let mut state = self.state.lock().unwrap();
        let key = query
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
        if !state.queries.insert((provider, key)) {
            return false;
        }
        state.remaining += 1;
        true
    }

    fn launch(self: &Arc<Self>, provider: Provider, query: String, stop: Arc<AtomicBool>) {
        if stop.load(Ordering::Relaxed) || !self.reserve(provider, &query) {
            return;
        }
        let track = self.clone();
        // 检索工作线程独立结束，避免较慢的备用来源在返回讲解时被强制等待。
        let worker = std::thread::Builder::new()
            .name("study-search".into())
            .spawn(move || {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let result = std::panic::catch_unwind(|| provider.fetch(&query))
                    .unwrap_or_else(|_| Err("资料源暂不可用".into()));
                if !stop.load(Ordering::Relaxed) {
                    track.deliver(result);
                }
            });
        if worker.is_err() {
            self.deliver(Err("无法启动资料检索".into()));
        }
    }

    fn wait(&self, stop: &AtomicBool) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        state.phase = Phase::Searching;
        while state.hits.len() <= state.bound
            && (state.remaining > 0 || state.refining)
            && !stop.load(Ordering::Relaxed)
        {
            state = self
                .ready
                .wait_timeout(state, Duration::from_millis(60))
                .unwrap()
                .0;
        }
        if stop.load(Ordering::Relaxed) {
            return Err("已停止学习".into());
        }
        if state.hits.is_empty() {
            return Err(state
                .error
                .take()
                .unwrap_or_else(|| format!("未找到「{}」的可用资料，请换个关键词", self.query.0)));
        }
        if state.hits.len() <= state.bound {
            return Err("本轮资料不足以支持讲解，请补充主题或换个关键词".into());
        }
        Ok(())
    }

    fn materials(&self) -> Vec<Material> {
        let mut state = self.state.lock().unwrap();
        // 查询结果只追加。本次请求可引用的编号冻结到下一次修正，迟到的来源不会顶替已有出处。
        // 修正过程中保留上一版预览，旧编号不能借用后来才收到的来源。
        if let Some(mut previous) = state
            .part()
            .filter(|v| v["answer"].is_string() || v["meaning"].is_string())
            .cloned()
        {
            if previous["source"]
                .as_u64()
                .is_some_and(|n| n > state.bound as u64)
            {
                previous["source"] = Value::Null;
            }
            state.fallback = Some(previous);
        }
        state.bound = state.hits.len();
        state.hits.clone()
    }
}

impl Task {
    fn start_search(&self, terms: &Value, stop: &Arc<AtomicBool>) -> Result<(), String> {
        if stop.load(Ordering::Relaxed) {
            return Err("已停止学习".into());
        }
        let pairs = self.choose(terms)?;
        let providers = Provider::configured();
        let tracks = self.pipeline.0.get_or_init(|| {
            pairs
                .iter()
                .map(|pair| {
                    let track = Track::new(pair.clone(), 0);
                    for &provider in providers {
                        track.launch(provider, provider.query(&pair.0, &pair.1), stop.clone());
                    }
                    track
                })
                .collect()
        });
        if !tracks.iter().map(|t| &t.query).eq(pairs.iter()) {
            return Err("检索词在生成中发生变化，请重新讲解".into());
        }
        Ok(())
    }

    fn extract(
        &self,
        send: impl Fn(Value, Delta) -> Result<String, String>,
        on_terms: impl Fn(&Value) -> bool + Send + Sync + 'static,
    ) -> Result<Value, String> {
        let prefix = Mutex::new(Some(String::new()));
        let keywords = send(
            self.keywords(),
            Box::new(move |part| {
                let mut buffer = prefix.lock().unwrap();
                let Some(raw) = buffer.as_mut() else {
                    return false;
                };
                if raw.len() + part.len() > 8192 {
                    *buffer = None;
                    return false;
                }
                raw.push_str(part);
                if part.contains(']')
                    && let Some(end) = raw.find(']')
                    && let Ok(data) = parse(&format!("{}}}", &raw[..=end]))
                    && data["terms"].is_array()
                    && on_terms(&data)
                {
                    *buffer = None;
                    return true;
                }
                false
            }),
        )?;
        parse(&keywords)
    }

    fn supplement(&self, names: &[String], data: &Value, stop: &Arc<AtomicBool>) -> bool {
        let Some(tracks) = self.pipeline.0.get() else {
            return false;
        };
        let Ok(expansions) = self.expansions(data, names) else {
            return false;
        };
        for (i, zh, en) in expansions {
            for &provider in Provider::configured() {
                tracks[i].launch(provider, provider.query(&zh, &en), stop.clone());
            }
        }
        true
    }

    fn finish_refining(&self) {
        if let Some(tracks) = self.pipeline.0.get() {
            for track in tracks {
                track.state.lock().unwrap().refining = false;
                track.ready.notify_all();
            }
        }
    }

    fn direct(
        &self,
        names: Vec<String>,
        stop: &Arc<AtomicBool>,
        send: impl Fn(Value, Delta) -> Result<String, String> + Send + Sync + 'static,
    ) -> Result<Lesson, String> {
        self.pipeline.0.get_or_init(|| {
            names
                .iter()
                .map(|name| {
                    let track = Track::new((name.clone(), name.clone()), 0);
                    track.state.lock().unwrap().refining = true;
                    track.launch(Provider::initial(name), name.clone(), stop.clone());
                    track
                })
                .collect()
        });
        let send = Arc::new(send);
        let setting = Arc::new(OnceLock::new());
        let shared = setting.clone();
        let background = send.clone();
        let task = self.clone();
        let signal = stop.clone();
        // 补充查询可迟到或失败。只有原词没有可用资料的主题需要等它。
        let worker = std::thread::Builder::new()
            .name("study-keywords".into())
            .spawn(move || {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let stream = task.clone();
                    let cancel = signal.clone();
                    let mentions = names.clone();
                    let result = task.extract(
                        |messages, delta| background(messages, delta),
                        move |data| stream.supplement(&mentions, data, &cancel),
                    );
                    if let Ok(data) = result {
                        if let Some(scene) = data["setting"].as_str().filter(|s| short(s, 128)) {
                            let _ = shared.set(Some(scene.to_owned()));
                        }
                        task.supplement(&names, &data, &signal);
                    }
                }));
                task.finish_refining();
            });
        if worker.is_err() {
            self.finish_refining();
        }
        self.generate(stop, &setting, |messages, delta| send(messages, delta))
    }

    pub fn run(
        &self,
        stop: &Arc<AtomicBool>,
        send: impl Fn(Value, Delta) -> Result<String, String> + Sync + Send + 'static,
    ) -> Result<Lesson, String> {
        if stop.load(Ordering::Relaxed) {
            return Err("已停止学习".into());
        }
        if let Some(names) = self.explicit_terms() {
            return self.direct(names, stop, send);
        }
        let setting = OnceLock::new();
        let send = &send;
        let setting = &setting;
        std::thread::scope(|scope| {
            let (ready, started) = std::sync::mpsc::sync_channel(1);
            let extraction = scope.spawn(move || {
                let task = self.clone();
                let cancel = stop.clone();
                let data = self.extract(send, move |value| {
                    let ok = task.start_search(value, &cancel).is_ok();
                    if ok {
                        let _ = ready.try_send(());
                    }
                    ok
                })?;
                self.start_search(&data, stop)?;
                let shared = data["setting"].as_str().filter(|s| short(s, 128));
                let _ = setting.set(shared.map(str::to_owned));
                Ok::<(), String>(())
            });
            // 流式词表可先触发讲解。最终仍要核对完整词表，非流式接口只走一次完整解析。
            let draft = started
                .recv()
                .ok()
                .map(|()| self.generate(stop, setting, send));
            extraction.join().map_err(|_| "检索词任务已中断")??;
            draft.unwrap_or_else(|| self.generate(stop, setting, send))
        })
    }

    fn generate(
        &self,
        stop: &AtomicBool,
        setting: &OnceLock<Option<String>>,
        send: impl Fn(Value, Delta) -> Result<String, String> + Sync,
    ) -> Result<Lesson, String> {
        let tracks = self.pipeline.0.get().ok_or("没有可用的检索词")?;
        std::thread::scope(|scope| {
            let jobs: Vec<_> = tracks
                .iter()
                .map(|track| {
                    let send = &send;
                    scope.spawn(move || {
                        track.wait(stop)?;
                        let lesson = self.explain(
                            stop,
                            &[&track.query.0],
                            // 首个开讲的主题决定是否采用共同场景，后到的提示不改变其他段落。
                            setting.get_or_init(|| None).as_deref(),
                            |more| {
                                if more {
                                    track.wait(stop)?;
                                }
                                Ok(track.materials())
                            },
                            |messages, phase| {
                                let track = track.clone();
                                {
                                    let mut state = track.state.lock().unwrap();
                                    state.phase = phase;
                                    state.stream = Stream::default();
                                }
                                send(
                                    messages,
                                    Box::new(move |part| {
                                        track.state.lock().unwrap().stream.lesson(part)
                                    }),
                                )
                            },
                        )?;
                        let mut state = track.state.lock().unwrap();
                        state.phase = Phase::Done;
                        state.fallback = None;
                        Ok::<_, String>(lesson)
                    })
                })
                .collect();
            let mut results = Vec::new();
            for job in jobs {
                results.push(job.join().map_err(|_| "讲解任务已中断")??);
            }
            if stop.load(Ordering::Relaxed) {
                return Err("已停止学习".into());
            }
            LessonUi::combine(results)
        })
    }

    #[cfg(all(test, feature = "workspace-tests", debug_assertions))]
    pub(super) fn run_with(
        &self,
        stop: &AtomicBool,
        mut send: impl FnMut(Value, bool) -> Result<String, String> + Send,
        lookup: impl Fn(&str, &str, &AtomicBool) -> Result<Vec<Material>, String>,
    ) -> Result<Lesson, String> {
        let terms = self.choose(&parse(&send(self.keywords(), false)?)?)?;
        let mut task = self.clone();
        task.pipeline = Pipeline::default();
        task.pipeline.0.get_or_init(|| {
            terms
                .into_iter()
                .map(|pair| {
                    let track = Track::new(pair, 1);
                    track.deliver(lookup(&track.query.0, &track.query.1, stop));
                    track
                })
                .collect()
        });
        let model = Mutex::new(send);
        task.generate(stop, &OnceLock::new(), |messages, _| {
            model.lock().unwrap()(messages, true)
        })
    }

    pub fn snapshot(&self) -> Option<(Value, Vec<Source>)> {
        let tracks = self.pipeline.0.get()?;
        let mut sources = Vec::new();
        let mut items = Vec::new();
        let mut any = false;
        for track in tracks {
            let state = track.state.lock().unwrap();
            let fresh = state.part();
            let previous = state
                .fallback
                .as_ref()
                .filter(|_| fresh.is_none_or(|v| !has_figure(v)));
            if let Some(item) = previous
                .or(fresh)
                .filter(|item| item["term"].as_str().is_some_and(|s| !s.is_empty()))
            {
                let bound = state.bound;
                let id = item["source"]
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .filter(|&n| n > 0 && n <= bound);
                let mut item = item.clone();
                item["source"] = id
                    .map(|n| json!(sources.len() + n))
                    .unwrap_or(Value::Null);
                if item.get("scenes").is_none() {
                    // 旧版图解只预览释义和图。
                    let meaning = item["meaning"].as_str().unwrap_or_default();
                    let meaning = if previous.is_some() && !concise_answer(meaning) {
                        fresh
                            .filter(|new| new["term"] == item["term"])
                            .and_then(|new| new["meaning"].as_str())
                            .unwrap_or_default()
                    } else {
                        meaning
                    };
                    item = json!({
                        "term":item["term"], "meaning":meaning,
                        "visual":item["visual"], "caption":item["caption"],
                        "source":item["source"]
                    });
                }
                items.push(item);
                sources.extend(state.hits.iter().take(bound).map(|m| m.source.clone()));
                any = true;
            } else {
                let status = if state.phase == Phase::Searching {
                    "正在检索资料…"
                } else {
                    "正在准备讲解…"
                };
                items.push(json!({"term":track.query.0, "_pending":status}));
            }
        }
        let version = if items.iter().any(|item| item.get("scenes").is_some()) {
            2
        } else {
            1
        };
        let data = if version == 2 {
            json!({"version":2, "parts":items})
        } else {
            json!({"version":1, "concepts":items})
        };
        any.then(|| (data, sources))
    }

    pub fn status(&self, elapsed: u64) -> (String, String) {
        let Some(tracks) = self.pipeline.0.get() else {
            return (
                format!("提炼检索词 · {elapsed} 秒"),
                "识别问题中的概念".into(),
            );
        };
        let (mut found, mut pending, mut teaching, mut repair) = (0, 0, 0, false);
        let mut refining = false;
        let mut expanded = 0;
        for track in tracks {
            let s = track.state.lock().unwrap();
            refining |= s.refining;
            if track.query.0 == track.query.1 {
                expanded += s.queries.len().saturating_sub(1);
            }
            found += s.hits.len();
            pending += s.remaining;
            teaching += usize::from(s.phase != Phase::Searching);
            repair |= matches!(s.phase, Phase::Revising | Phase::Reformatting);
        }
        let stage = if repair {
            "正在修正图解"
        } else if teaching > 0 {
            "正在讲解"
        } else {
            "联网检索"
        };
        let detail = if found == 0 {
            tracks
                .iter()
                .map(|t| t.query.0.as_str())
                .collect::<Vec<_>>()
                .join(" · ")
        } else if pending > 0 {
            format!("已找到 {found} 份资料 · 仍有 {pending} 路检索")
        } else {
            format!("已找到 {found} 份资料")
        };
        let detail = if expanded > 0 {
            format!("{detail} · 补充检索 {expanded} 项")
        } else if refining {
            format!("{detail} · 正在提取关键词")
        } else {
            detail
        };
        (format!("{stage} · {elapsed} 秒"), detail)
    }
}

#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
mod tests {
    use super::*;
    use crate::app::logic_canvas::{
        document::{Document, Session},
        protocol::Request,
    };
    use std::sync::mpsc;

    #[test]
    fn literal_source_can_finish_while_extraction_is_still_blocked() {
        let session = Session::new(Document::default());
        let request = Request::new(&session, "什么是星际消光？".into(), false).unwrap();
        let task = Task::new(&session, &request, "mock", &[]);
        let track = Track::new(("星际消光".into(), "星际消光".into()), 1);
        track.state.lock().unwrap().refining = true;
        task.pipeline.0.get_or_init(|| vec![track.clone()]);
        let (keywords, ready) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let (done, finished) = mpsc::channel();
        let gate = Mutex::new(gate);
        let job = std::thread::spawn(move || {
            let lesson = task.run(&Arc::new(AtomicBool::new(false)), move |messages, delta| {
                let input: Value =
                    serde_json::from_str(messages[1]["content"].as_str().unwrap()).unwrap();
                if input["terms"].is_null() {
                    assert_eq!(input["mentions"][0], "星际消光");
                    keywords.send(()).unwrap();
                    gate.lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(4))
                        .unwrap();
                    return Err("提词失败".into());
                }
                assert_eq!(input["materials"][0]["title"], "original");
                let data = json!({
                    "term":"星际消光","origin":"同样远的恒星，为什么它显得更暗？",
                    "scene":"光在传播途中遇到尘埃。","meaning":"尘埃使沿途的光减弱。",
                    "visual":{"type":"flow","steps":["星光","尘埃","变暗"]},
                    "caption":"路径中的尘埃越多，收到的光越少。","source":1
                })
                .to_string();
                delta(&data);
                Ok(data)
            });
            done.send(lesson).unwrap();
        });
        ready.recv_timeout(Duration::from_secs(2)).unwrap();
        track.deliver(Ok(vec![article("original")]));
        let lesson = finished
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
            .unwrap();
        release.send(()).unwrap();
        job.join().unwrap();
        assert_eq!(lesson.sources[0].title, "original");
    }

    #[test]
    fn expansions_match_original_mentions_and_are_deduplicated_per_language() {
        let session = Session::new(Document::default());
        let request = Request::new(&session, "光合作用和热力学".into(), false).unwrap();
        let task = Task::new(&session, &request, "mock", &[]);
        let names = task.explicit_terms().unwrap();
        let data = json!({"terms":[
            {"zh":"热力学","en":"Thermodynamics","mention":"热力学"},
            {"zh":"光合反应","en":"Photosynthesis","mention":"光合作用"},
            {"zh":"无关词","en":"Other","mention":"其他"}
        ]});
        let result = task.expansions(&data, &names).unwrap();
        assert_eq!(
            result.iter().map(|(i, _, _)| *i).collect::<Vec<_>>(),
            [1, 0]
        );
        let track = Track::new(("光合作用".into(), "光合作用".into()), 0);
        assert!(track.reserve(Provider::Chinese, "光合作用"));
        assert!(!track.reserve(Provider::Chinese, "光合作用"));
        assert!(track.reserve(Provider::English, "Photosynthesis"));
        assert!(!track.reserve(Provider::English, " photosynthesis "));
        assert_eq!(track.state.lock().unwrap().remaining, 2);
        let bad = json!({"terms":[{"zh":"文件","en":"a@b.com","mention":"光合作用"}]});
        assert!(task.expansions(&bad, &names).is_err());
    }

    fn article(label: &str) -> Material {
        Material {
            source: Source {
                title: label.into(),
                url: format!("https://example.org/{label}"),
            },
            excerpt: "公开资料的摘要，解释一个具体过程。".into(),
        }
    }

    #[test]
    fn legacy_stream_keeps_the_last_decoded_text_across_split_unicode_escapes() {
        let mut state = State::default();
        assert!(
            state
                .stream
                .lesson(r#"{"version":1,"concepts":[{"term":"水循环","meaning":"蒸"#)
        );
        assert_eq!(state.part().unwrap()["meaning"], "蒸");
        state.stream.lesson(r#"发\u7684\uD83D"#);
        assert_eq!(state.part().unwrap()["meaning"], "蒸");
        assert!(state.stream.lesson(r#"\uDCA7"#));
        assert_eq!(state.part().unwrap()["meaning"], "蒸发的💧");
        state
            .stream
            .lesson(r#"","scene":"热水杯","visual":{"type":"flow","steps":["#);
        assert!(state.part().unwrap().get("visual").is_none());
        state.stream.lesson(r#""热水","水汽"]},"caption":"热"#);
        assert_eq!(state.part().unwrap()["caption"], "热");
        assert_eq!(state.part().unwrap()["visual"]["steps"][1], "水汽");
    }

    #[test]
    fn definition_appears_immediately_and_the_route_only_when_complete() {
        let session = Session::new(Document::default());
        let request = Request::new(&session, "内网穿透".into(), false).unwrap();
        let task = Task::new(&session, &request, "mock", &[]);
        let track = Track::new(("内网穿透".into(), "NAT traversal".into()), 0);
        task.pipeline.0.get_or_init(|| vec![track.clone()]);
        let stream = |s: &str| track.state.lock().unwrap().stream.lesson(s);
        let preview = || task.snapshot().unwrap().0["concepts"][0].clone();
        assert!(stream(
            r#"{"term":"内网穿透","meaning":"内网穿透让外网设备访问内网里的服务"#,
        ));
        assert_eq!(preview()["meaning"], "内网穿透让外网设备访问内网里的服务");
        assert!(stream(r#"。","visual":{"type":"route","nodes":["#));
        assert!(!stream(concat!(
            r#"{"label":"外网手机","icon":"phone"},{"label":"公网中转","icon":"server"},"#,
            r#"{"label":"内网电脑","icon":"computer"}],"#,
            r#""links":[{"from":3,"to":2,"label":"建立通道"},"#,
            r#"{"from":1,"to":2,"label":"请求访问"},{"from":2,"to":3,"label":"沿通道转发"}]"#
        )));
        let partial = preview();
        assert_eq!(partial["meaning"], "内网穿透让外网设备访问内网里的服务。");
        assert!(partial["visual"].is_null());
        assert!(partial.get("_chart").is_none());
        assert!(stream("}"));
        assert_eq!(preview()["visual"]["links"][0]["label"], "建立通道");
        assert!(stream(r#","caption":"内网电脑先连上中转服务器"#));
        assert_eq!(preview()["caption"], "内网电脑先连上中转服务器");
    }

    #[test]
    fn a_streamed_term_can_start_before_the_last_keyword_packet() {
        let session = Session::new(Document::default());
        let request = Request::new(&session, "请从这段话解释海风的成因".into(), false).unwrap();
        let task = Task::new(&session, &request, "mock", &[]);
        let track = Track::new(("海风".into(), "Sea breeze".into()), 2);
        task.pipeline.0.get_or_init(|| vec![track.clone()]);
        track.deliver(Ok(vec![article("first")]));
        let (started, events) = mpsc::channel();
        let gate = Mutex::new(events);
        let stop = Arc::new(AtomicBool::new(false));
        let lesson = task
            .run(&stop, move |messages, delta| {
                let input: Value =
                    serde_json::from_str(messages[1]["content"].as_str().unwrap()).unwrap();
                if input["terms"].is_null() {
                    let prefix = r#"{"terms":[{"zh":"海风","en":"Sea breeze"}]"#;
                    assert!(delta(prefix));
                    gate.lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(2))
                        .unwrap();
                    track.deliver(Ok(vec![article("late")]));
                    return Ok(format!("{prefix}}}"));
                }
                if input["materials"].as_array().unwrap().len() == 1 {
                    started.send(()).unwrap();
                    return Ok(json!({"insufficient":true}).to_string());
                }
                assert_eq!(input["materials"][1]["title"], "late");
                Ok(json!({
                    "term":"海风","origin":"正午岸边的旗子向陆地飘。","meaning":"来自海上的风","scene":"白天的沙滩",
                    "visual":{"type":"flow","steps":["气温不同","空气流动"]},
                    "caption":"温差带来气压差","source":2
                })
                .to_string())
            })
            .unwrap();
        assert_eq!(lesson.sources[0].title, "late");
    }

    #[test]
    fn direct_concept_stream_keeps_first_drawing_during_a_correction() {
        let session = Session::new(Document::default());
        let request = Request::new(&session, "水循环".into(), false).unwrap();
        let task = Task::new(&session, &request, "mock", &[]);
        let track = Track::new(("水循环".into(), "Water cycle".into()), 2);
        task.pipeline.0.get_or_init(|| vec![track.clone()]);
        track.deliver(Ok(vec![article("first")]));
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let check = |_: Value, delta: Delta| -> Result<String, String> {
            let n = calls.fetch_add(1, Ordering::Relaxed) + 1;
            let data = concat!(
                r#"{"term":"水循环","origin":"玻璃上哪来的水","meaning":"蒸发凝结","scene":"窗户","#,
                r#""visual":{"type":"flow","steps":["水汽","水滴"]},"caption":"降温凝结","source":2}"#
            );
            let (prefix, rest) = data.split_once("凝结").unwrap();
            delta(prefix);
            let (snapshot, sources) = task.snapshot().unwrap();
            let item = &snapshot["concepts"][0];
            if n == 1 {
                assert_eq!(item["meaning"], "蒸发");
                track.deliver(Ok(vec![article("second")]));
            } else {
                assert_eq!(sources.len(), 2);
                assert_eq!(item["visual"]["type"], "flow");
                assert_eq!(item["meaning"], "蒸发凝结");
                assert!(item["source"].is_null());
            }
            let (begin, end) = rest.split_once(",\"steps").unwrap();
            delta(&format!("凝结{begin}"));
            assert_eq!(
                task.snapshot().unwrap().0["concepts"][0]["visual"].is_object(),
                n == 2
            );
            delta(&format!(",\"steps{end}"));
            Ok(data.into())
        };
        let lesson = task
            .generate(&AtomicBool::new(false), &OnceLock::new(), check)
            .unwrap();
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        assert_eq!(lesson.sources[0].title, "second");
        assert_eq!(lesson.title, "水循环");
    }

    #[test]
    fn topics_start_on_first_source_in_either_order_and_freeze_their_own_citations() {
        let session = Session::new(Document::default());
        let request = Request::new(&session, "甲和乙".into(), false).unwrap();
        let task = Task::new(&session, &request, "mock", &[]);
        let a = Track::new(("甲".into(), "A".into()), 2);
        let b = Track::new(("乙".into(), "B".into()), 2);
        task.pipeline.0.get_or_init(|| vec![a.clone(), b.clone()]);
        b.deliver(Ok(vec![article("b")]));
        let (started, events) = mpsc::channel();
        let (allow, gate) = mpsc::channel();
        let lock = Mutex::new(gate);
        let stop = AtomicBool::new(false);
        let setting = OnceLock::from(Some("同一场景".into()));
        std::thread::scope(|scope| {
            let job = scope.spawn(|| {
                task.generate(&stop, &setting, |messages, delta| {
                    let input: Value =
                        serde_json::from_str(messages[1]["content"].as_str().unwrap()).unwrap();
                    assert_eq!(input["setting"], "同一场景");
                    let term = input["terms"][0].as_str().unwrap();
                    assert_eq!(input["materials"].as_array().unwrap().len(), 1);
                    let result = json!({
                        "term":term,"origin":"观察变化","meaning":"定义","scene":"场景",
                        "visual":{"type":"flow","steps":[term,"结束"]},
                        "caption":"解读","source":1
                    })
                    .to_string();
                    delta(&result);
                    started.send(term.to_owned()).unwrap();
                    if term == "乙" {
                        lock.lock()
                            .unwrap()
                            .recv_timeout(Duration::from_secs(3))
                            .unwrap();
                    }
                    Ok(result)
                })
            });
            assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), "乙");
            b.deliver(Ok(vec![article("late")]));
            let (preview, sources) = task.snapshot().unwrap();
            assert_eq!(sources.len(), 1);
            assert_eq!(preview["concepts"][0]["term"], "甲");
            assert_eq!(preview["concepts"][1]["source"], 1);
            a.deliver(Ok(vec![article("a")]));
            assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), "甲");
            allow.send(()).unwrap();
            let lesson = job.join().unwrap().unwrap();
            assert_eq!(
                lesson
                    .sources
                    .iter()
                    .map(|s| s.title.as_str())
                    .collect::<Vec<_>>(),
                ["a", "b"]
            );
            assert_eq!(lesson.ui.unwrap().terms().collect::<Vec<_>>(), ["甲", "乙"]);
            assert_eq!(a.state.lock().unwrap().remaining, 1);
        });
    }
}
