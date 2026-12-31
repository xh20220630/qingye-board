use super::{
    GxboardApp, Next, Panel, Source, Tab,
    library::words,
    profiles::{Binding, Draft},
};
use douyin_brige::{
    SearchOptions, VideoBatch,
    webview::{self, Progress},
};
use gpui::Context;
use std::{sync::OnceLock, time::Duration};
use tokio::sync::mpsc;

pub(super) struct Pairing {
    pub index: Option<usize>,
    pub name: String,
    pub status: &'static str,
    pub login: Option<(String, Draft)>,
}

#[derive(Clone)]
pub(super) struct Query {
    pub terms: Vec<String>,
    pub options: SearchOptions,
}

#[derive(Clone, Default)]
pub(super) struct AccountPage {
    pub query: Option<Query>,
    pub cursor: webview::Cursor,
}

pub(super) enum Request {
    Pair(bool),
    Account(AccountPage),
    Suggest(String),
    Public(Query, String),
}

enum Update {
    Progress(Progress),
    Confirmed(String, Draft),
    Loaded(VideoBatch, String, Vec<String>, Option<AccountPage>),
    Failure(String),
}

fn run_site(
    request: Request,
    binding: Option<Binding>,
    uid: String,
    tx: &mpsc::UnboundedSender<Update>,
) -> Result<Update, &'static str> {
    let notify = |progress| {
        !tx.is_closed()
            && (progress == Progress::Check || tx.send(Update::Progress(progress)).is_ok())
    };
    if let Request::Pair(first) = request {
        let draft = Draft::prepare(first)?;
        let handle = webview::bind(&draft.path, &notify)?;
        return Ok(Update::Confirmed(handle, draft));
    }
    let binding = binding.ok_or("请先绑定抖音账号")?;
    let dir = binding.path()?;
    let Request::Account(page) = request else {
        return Err("无效的抖音操作");
    };
    let (job, label) = match &page.query {
        None => (webview::Request::Feed, String::from("抖音推荐")),
        Some(q) => (
            webview::Request::Search(&q.terms, q.options),
            format!("抖音搜索 · {}", q.terms.join(" · ")),
        ),
    };
    let (results, cursor) = webview::fetch_page(&dir, &binding.handle, job, page.cursor, &notify)?;
    Ok(Update::Loaded(
        VideoBatch {
            uid,
            videos: results.videos,
        },
        label,
        results.previews,
        Some(AccountPage {
            query: page.query,
            cursor,
        }),
    ))
}

fn start(
    request: Request,
    binding: Option<Binding>,
    uid: String,
    tx: mpsc::UnboundedSender<Update>,
) -> Result<(), &'static str> {
    if let Request::Public(query, key) = request {
        static RT: OnceLock<Option<tokio::runtime::Runtime>> = OnceLock::new();
        let rt = RT
            .get_or_init(|| {
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .ok()
            })
            .as_ref()
            .ok_or("无法启动搜索任务")?;
        rt.spawn(async move {
            let job = async {
                let client = douyin_brige::PublicSearch::new(&key)?;
                client.search(&query.terms, query.options).await
            };
            let result = tokio::select! {
                _ = tx.closed() => return,
                result = tokio::time::timeout(Duration::from_secs(90), job) => result,
            };
            let event = match result {
                Ok(Ok(videos)) => Update::Loaded(
                    VideoBatch { uid, videos },
                    format!("公开网页 · {}", query.terms.join(" · ")),
                    vec![],
                    None,
                ),
                Ok(Err(e)) => Update::Failure(e.to_string()),
                Err(_) => Update::Failure("等待超时，已停止请求，请重试".into()),
            };
            let _ = tx.send(event);
        });
    } else {
        std::thread::Builder::new()
            .name("douyin-webview".into())
            .spawn(move || {
                let event = run_site(request, binding, uid, &tx)
                    .unwrap_or_else(|e| Update::Failure(e.into()));
                let _ = tx.send(event);
            })
            .map_err(|_| "无法启动抖音后台窗口")?;
    }
    Ok(())
}

impl Panel {
    pub(super) fn accept_login(&mut self, handle: String, draft: Draft) {
        let Some(pair) = &mut self.pair else { return };
        if self.library.profiles.iter().enumerate().any(|(i, a)| {
            Some(i) != pair.index
                && a.web.as_ref().is_some_and(|web| {
                    web.handle.eq_ignore_ascii_case(&handle) || web.folder == draft.folder
                })
        }) {
            self.error = Some("该抖音号已绑定，请切换到已有账号".into());
            self.pair = None;
        } else if let Some(index) = pair.index
            && self.library.profiles.get(index).is_none_or(|p| {
                p.web
                    .as_ref()
                    .map_or(!p.uid.is_empty(), |b| b.handle != handle)
            })
        {
            self.error = Some("登录身份与原账号不同，未替换绑定".into());
            self.pair = None;
        } else {
            pair.status = "请核对抖音号后确认绑定";
            pair.login = Some((handle, draft));
        }
    }
}

impl GxboardApp {
    pub(in crate::app) fn cancel_pairing(&mut self) {
        let p = &mut self.features.entertainment;
        p.return_channel = false;
        if p.editing.take().is_some() {
            self.features.forms.douyin_name.clear();
        }
        if p.pair.is_some() {
            p.stop();
        }
        p.removing = None;
    }

    pub(in crate::app) fn search_douyin(&mut self, cx: &mut Context<Self>) {
        let p = &self.features.entertainment;
        if p.task.is_some() || p.read_error.is_some() {
            return;
        }
        let terms = words(&self.features.forms.douyin_query);
        if terms.is_empty() || terms.len() > 8 {
            self.set_toast("请输入 1 至 8 个关键词，用逗号分隔", cx);
            return;
        }
        let query = Query {
            terms,
            options: p.options,
        };
        let request = match p.source {
            Source::Local => {
                let videos = p
                    .profile()
                    .discovery
                    .search(&query.terms, &p.playback.public_hits);
                self.show_discovery(
                    videos,
                    format!("本地搜索 · {}", query.terms.join(" · ")),
                    cx,
                );
                return;
            }
            Source::Public => {
                if p.library.search_key.is_empty() {
                    self.set_toast("先保存 Tavily API Key，或使用本地搜索", cx);
                    return;
                }
                Request::Public(query, p.library.search_key.clone())
            }
            Source::Account => Request::Account(AccountPage {
                query: Some(query),
                ..Default::default()
            }),
        };
        self.request_douyin(request, cx);
    }

    pub(super) fn request_douyin(&mut self, request: Request, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        if p.task.is_some() || p.read_error.is_some() {
            return;
        }
        if let Request::Suggest(word) = request {
            p.suggestions = douyin_brige::expand_topic(&word);
            p.error = None;
            cx.notify();
            return;
        }
        if matches!(request, Request::Account(_)) && p.profile().web.is_none() {
            self.open_douyin_accounts(cx);
            return;
        }
        let (tx, mut rx) = mpsc::unbounded_channel();
        let profile_id = p.profile().id.clone();
        p.error = None;
        p.generation += 1;
        let generation = p.generation;
        let appending = matches!(&request, Request::Account(page) if !page.cursor.is_start());
        let busy = match &request {
            Request::Pair(_) => "正在核对抖音登录",
            Request::Account(_) if appending => "正在加载更多视频",
            Request::Account(page) if page.query.is_some() => "正在用当前账号搜索视频",
            Request::Account(_) => "正在获取当前账号的推荐",
            Request::Public(..) => "正在检索抖音公开网页",
            Request::Suggest(_) => unreachable!(),
        };
        p.busy = busy;
        p.reading = None;
        if let Err(error) = start(
            request,
            p.profile().web.clone(),
            p.profile().uid.clone(),
            tx,
        ) {
            p.pair = None;
            if appending {
                p.playback.more_error = Some(error.into());
            } else {
                p.error = Some(error.into());
            }
            cx.notify();
            return;
        }
        p.appending = appending;
        p.task = Some(cx.spawn(async move |owner, cx| {
            loop {
                let event = rx
                    .recv()
                    .await
                    .unwrap_or_else(|| Update::Failure("抖音后台任务已结束，请重试".into()));
                let terminal = !matches!(event, Update::Progress(_));
                let result = owner.update(cx, |app, cx| {
                    let p = &mut app.features.entertainment;
                    if !p.current(generation, &profile_id) {
                        return false;
                    }
                    if terminal {
                        p.task = None;
                        p.appending = false;
                        p.reading = None;
                    }
                    match event {
                        Update::Progress(progress) => {
                            p.reading = match progress {
                                Progress::Reading(at, total) if total > 1 => Some((at, total)),
                                _ => None,
                            };
                            p.busy = match progress {
                                Progress::Login => "请在抖音官网窗口用手机扫码登录",
                                Progress::Verification => "请在抖音官网窗口完成安全验证",
                                _ => busy,
                            };
                            if let Some(pair) = &mut p.pair {
                                pair.status = p.busy;
                            }
                        }
                        Update::Confirmed(handle, draft) => p.accept_login(handle, draft),
                        Update::Failure(reason) if appending => {
                            p.playback.more_error = Some(reason)
                        }
                        Update::Failure(reason) => {
                            p.error = Some(reason);
                            p.pair = None;
                        }
                        Update::Loaded(batch, label, previews, page) => {
                            if batch.uid != p.profile().uid {
                                p.error = Some("账号已变更，原清单已保留".into());
                                cx.notify();
                                return false;
                            }
                            if appending && let Some(page) = page {
                                p.playback.append_page(batch, previews, Next::Account(page));
                                cx.notify();
                                return true;
                            }
                            if page.is_none() && !batch.videos.is_empty() {
                                p.playback.public_hits = batch.videos.clone();
                                p.playback.round = 0;
                            }
                            if !batch.videos.is_empty() {
                                app.show_discovery(batch.videos, label, cx);
                                let list = &mut app.features.entertainment.playback;
                                list.previews = previews;
                                list.next = page.map(Next::Account);
                            } else if !previews.is_empty() {
                                p.playback.previews = previews;
                                if p.playback.queue.remaining() == 0 {
                                    p.playback.source = label;
                                    p.playback.next = page.map(Next::Account);
                                    p.playback.more_error = None;
                                    p.playback.scroll = Default::default();
                                }
                                app.show_entertainment(Tab::Home, cx);
                            } else {
                                app.show_discovery(vec![], label, cx);
                            }
                        }
                    }
                    cx.notify();
                    true
                });
                if terminal || !matches!(result, Ok(true)) {
                    break;
                }
            }
        }));
        cx.notify();
    }
}
