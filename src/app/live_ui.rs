use super::{GxboardApp, menus::command, state::InputId};
use crate::{
    live::{BILI_ENDPOINT, BILI_EXAMPLE, Category, Feed, LIMIT, Message, Source, Status, Update},
    theme::*,
    ui::{art, kit_icon, mini, workspace as ws},
};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, button::ButtonVariants, menu::DropdownMenu};
use std::{path::PathBuf, sync::Arc, time::Duration};

pub(super) const TOOL: usize = 4;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Provider {
    #[default]
    Companion,
    Sdk,
    Bilibili,
    Local,
}

impl Provider {
    pub(super) fn search(query: &str) -> Option<Self> {
        let query = query.split_whitespace().collect::<String>().to_lowercase();
        if matches!(query.as_str(), "抖音" | "douyin") {
            return None;
        }
        let name = query
            .replace("青野", "")
            .replace("直播间", "")
            .replace("弹幕", "");
        match name.as_str() {
            "bilibili" | "b站" | "哔哩哔哩" => Some(Self::Bilibili),
            "抖音sdk" | "douyin-live-sdk" | "douyinsdk" | "sdk" => Some(Self::Sdk),
            "抖音" | "抖音直播伴侣" | "直播伴侣" | "douyin" => Some(Self::Companion),
            "其他平台" | "本机消息源" | "websocket" => Some(Self::Local),
            _ => None,
        }
    }

    fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Companion => ("monitor", "抖音直播伴侣"),
            Self::Sdk => ("cable", "抖音 · 本机 SDK"),
            Self::Bilibili => ("tv-minimal-play", "Bilibili"),
            Self::Local => ("plug", "其他平台 · 本机消息源"),
        }
    }
}

#[derive(Default)]
pub(super) struct Panel {
    feed: Feed,
    subscription: Option<Task<()>>,
    provider: Provider,
    session: Option<PathBuf>,
    bili_session: Option<PathBuf>,
    chat_only: bool,
    scroll: UniformListScrollHandle,
    detail: Option<Arc<Message>>,
}

impl Panel {
    pub(super) fn broadcast_check(
        &self,
        request: &str,
        room: &str,
    ) -> impl FnOnce() -> &'static str + Send + 'static {
        let request = request
            .split_whitespace()
            .collect::<String>()
            .to_lowercase();
        let provider = if request.contains("b站")
            || request.contains("bilibili")
            || request.contains("哔哩哔哩")
        {
            Provider::Bilibili
        } else if request.contains("直播伴侣")
            || (request.contains("抖音") && self.provider != Provider::Sdk)
        {
            Provider::Companion
        } else {
            self.provider
        };
        let status = self.feed.status;
        let has_room = self.feed.room.is_some();
        let current = provider == self.provider;
        let session = self.session.clone();
        let room = room.trim().to_owned();
        move || match provider {
            Provider::Companion if current && status == Status::WaitingLive => {
                "抖音直播伴侣显示当前未开播。"
            }
            Provider::Companion
                if current
                    && has_room
                    && matches!(status, Status::Reading | Status::WaitingWindow) =>
            {
                "抖音直播伴侣显示当前正在直播。"
            }
            Provider::Companion if current && status == Status::WaitingRoom => {
                "直播伴侣正在核对当前房间，暂时无法确认是否开播。"
            }
            Provider::Companion => crate::live::companion_status(),
            Provider::Sdk => match session {
                Some(path) => crate::live::sdk_status(&path, &room),
                None => "尚未选择本机 SDK 会话，无法确认是否开播。",
            },
            Provider::Bilibili | Provider::Local if current && status == Status::Subscribed => {
                "已订阅消息，但该来源未提供开播状态，无法确认是否正在直播。"
            }
            _ => "当前消息源未提供开播状态，无法确认是否正在直播。",
        }
    }

    fn own_project(&self) -> bool {
        self.provider == Provider::Bilibili
            && self.bili_session.as_ref().is_some_and(|path| {
                path.file_name().is_some_and(|name| {
                    name.to_string_lossy()
                        .to_ascii_lowercase()
                        .ends_with(".env")
                })
            })
    }

    pub(super) fn scroll_to_latest(&mut self) {
        self.detail = None;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn apply(&mut self, update: Update) -> bool {
        if let Update::State { status, room, gaps } = &update {
            if self.feed.status == *status && self.feed.room == *room && self.feed.gaps == *gaps {
                return false;
            }
            if self.feed.room.as_ref().map(|r| &r.id) != room.as_ref().map(|r| &r.id) {
                self.scroll_to_latest();
            }
        }
        self.feed.apply(update);
        true
    }

    fn reset(&mut self) {
        self.feed = Feed::default();
        self.scroll_to_latest();
    }

    fn status(&self) -> (&'static str, Rgba, &'static str) {
        match self.feed.status {
            Status::Idle => (
                "未连接",
                fg_muted(),
                match self.provider {
                    Provider::Sdk => {
                        "选择本机 SDK 的 session.json。房间号留空时跟随采集器，或接入服务中唯一的房间。"
                    }
                    Provider::Companion => {
                        "打开抖音直播伴侣，开播后保持互动消息浮窗可见。也可从左上角切换至 Bilibili、抖音 SDK 或其他平台。"
                    }
                    Provider::Bilibili => {
                        "从已授权的本机服务获取会话，或选择服务返回的 JSON 文件。"
                    }
                    Provider::Local => "请先启动其他平台的本机 WebSocket 转发服务。",
                },
            ),
            Status::Starting => ("正在连接", fg_secondary(), "正在准备本机读取器…"),
            Status::WaitingLive => ("等待开播", warning_text(), "开播后会自动读取本场消息。"),
            Status::WaitingRoom => (
                "等待房间",
                warning_text(),
                if self.provider == Provider::Sdk {
                    "请检查 SDK 采集器是否运行，也可以断开后指定房间号。"
                } else {
                    "正在等待直播伴侣更新房间信息，请确认已经登录并开播。"
                },
            ),
            Status::WaitingWindow => (
                "等待消息浮窗",
                warning_text(),
                "请展开直播伴侣的互动消息浮窗，保持可见并滚动到最新消息。",
            ),
            Status::Reading => (
                "读取中",
                success_text_color(),
                "消息浮窗可用，正在等待弹幕。",
            ),
            Status::Subscribed => (
                "已订阅",
                success_text_color(),
                match self.provider {
                    Provider::Bilibili if self.own_project() => {
                        "项目已授权，正在等待弹幕。断开会同时申请结束本次项目。"
                    }
                    Provider::Bilibili => {
                        "B 站已确认授权。请保持项目服务运行，确认已申请弹幕消息权限。"
                    }
                    Provider::Local => "本机 WebSocket 已连接，正在等待第一条消息。",
                    _ => "已连接本机 SDK，正在等待推送。请确认上游采集器在运行。",
                },
            ),
            Status::Reconnecting => (
                "正在重连",
                warning_text(),
                "连接中断，正在重试。断线期间可能漏读消息。",
            ),
            Status::Stopped => ("已断开", fg_muted(), "重新连接后会开始新的读取。"),
            Status::Failed => ("连接失败", danger_text(), "请检查连接设置后重试。"),
        }
    }

    fn rows(&self, search: &str) -> Vec<Arc<Message>> {
        let q = search.trim().to_lowercase();
        self.feed
            .messages()
            .iter()
            .filter(|m| !self.chat_only || m.category == Category::Chat)
            .filter(|m| {
                q.is_empty()
                    || m.author.to_lowercase().contains(&q)
                    || m.text.to_lowercase().contains(&q)
            })
            .cloned()
            .collect()
    }

    fn select_message(&mut self, search: &str, key: &str) -> bool {
        let rows = self.rows(search);
        if rows.is_empty() {
            return false;
        }
        // 弹幕会不断插到列表前面。按消息 ID 定位，避免下一次按键跳到另一条消息。
        let current = self
            .detail
            .as_ref()
            .and_then(|selected| rows.iter().position(|row| row.id == selected.id));
        let next = match (current, key) {
            (Some(i), "up") => i.saturating_sub(1),
            (Some(i), "down") => (i + 1).min(rows.len() - 1),
            _ => 0,
        };
        self.detail = Some(Arc::clone(&rows[next]));
        self.scroll.scroll_to_item(next, ScrollStrategy::Center);
        true
    }
}

fn line() -> Div {
    div().flex().items_center().min_w_0().gap(px(8.))
}

fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(px(12.))
        .text_color(fg_muted())
        .child(text.into())
}

impl GxboardApp {
    pub(super) fn choose_live_provider(&mut self, provider: Provider, cx: &mut Context<Self>) {
        let panel = &mut self.features.toolbox.live;
        if panel.provider == provider {
            return;
        }
        if panel.subscription.is_some() {
            self.set_toast("正在接收当前平台的消息，断开后可切换平台", cx);
            return;
        }
        panel.provider = provider;
        panel.chat_only = false;
        panel.reset();
        let forms = &mut self.features.forms;
        forms.live_search.clear();
        if provider == Provider::Bilibili && forms.live_bilibili.trim().is_empty() {
            forms.live_bilibili = BILI_ENDPOINT.into();
        }
        cx.notify();
    }

    pub(super) fn connect_live(&mut self, cx: &mut Context<Self>) {
        let panel = &mut self.features.toolbox.live;
        if panel.subscription.is_some() {
            return;
        }
        let forms = &self.features.forms;
        let source = match panel.provider {
            Provider::Companion => Source::DouyinCompanion,
            Provider::Sdk => {
                let Some(session) = panel.session.clone() else {
                    self.pick_live_session(cx);
                    return;
                };
                Source::DouyinSdk {
                    session,
                    room: forms.live_room.trim().to_owned(),
                }
            }
            Provider::Bilibili => match panel.bili_session.clone() {
                Some(path) if panel.own_project() => Source::BilibiliProject(path),
                Some(path) => Source::BilibiliFile(path),
                None => Source::BilibiliEndpoint(forms.live_bilibili.clone()),
            },
            Provider::Local => Source::LocalSocket(forms.live_socket.clone()),
        };
        panel.reset();
        panel.feed.status = Status::Starting;
        self.features.forms.live_search.clear();
        let mut updates = source.subscribe();
        panel.subscription = Some(cx.spawn(async move |owner, cx| {
            while let Some(first) = updates.recv().await {
                cx.background_executor()
                    .timer(Duration::from_millis(45))
                    .await;
                let mut batch = vec![first];
                while batch.len() < 256
                    && let Ok(next) = updates.try_recv()
                {
                    batch.push(next);
                }
                let result = owner.update(cx, |app, cx| {
                    let visible = app.in_live_room();
                    let panel = &mut app.features.toolbox.live;
                    let mut changed = false;
                    for update in batch {
                        changed |= panel.apply(update);
                    }
                    if changed && visible {
                        cx.notify();
                    }
                });
                if result.is_err() {
                    return;
                }
            }
            let _ = owner.update(cx, |app, cx| {
                let panel = &mut app.features.toolbox.live;
                panel.subscription = None;
                if panel.feed.error.is_none() {
                    panel.feed.stop();
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn disconnect_live(&mut self, cx: &mut Context<Self>) {
        let panel = &mut self.features.toolbox.live;
        panel.subscription = None;
        panel.feed.stop();
        cx.notify();
    }

    fn pick_live_session(&mut self, cx: &mut Context<Self>) {
        let provider = self.features.toolbox.live.provider;
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                if provider == Provider::Bilibili {
                    "选择项目配置 bilibili.env 或授权会话 JSON"
                } else {
                    "选择 SDK 会话文件"
                }
                .into(),
            ),
        });
        cx.spawn(async move |owner, cx| {
            if let Ok(Ok(Some(paths))) = dialog.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = owner.update(cx, |app, cx| {
                    let panel = &mut app.features.toolbox.live;
                    if panel.provider == provider && panel.subscription.is_none() {
                        panel.reset();
                        if provider == Provider::Bilibili {
                            panel.bili_session = Some(path);
                        } else {
                            panel.session = Some(path);
                        }
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn live_back(&mut self) -> bool {
        self.in_live_room() && self.features.toolbox.live.detail.take().is_some()
    }

    pub(super) fn first_live_result(&mut self, cx: &mut Context<Self>) {
        let search = &self.features.forms.live_search;
        if self.features.toolbox.live.select_message(search, "enter") {
            self.features.studio.refocus = true;
            cx.notify();
        }
    }

    pub(super) fn live_keys(&mut self, event: &KeyDownEvent, window: &Window) -> bool {
        if !self.in_live_room() {
            return false;
        }
        let key = &event.keystroke;
        let panel = &mut self.features.toolbox.live;
        if key.key == "f"
            && key.modifiers == Modifiers::control()
            && !panel.feed.messages().is_empty()
        {
            self.features.active_input = Some(InputId::LiveSearch);
            return true;
        }
        if !self.focus_handle.is_focused(window) || key.modifiers != Modifiers::default() {
            return false;
        }
        match key.key.as_str() {
            "up" | "down" => panel.select_message(&self.features.forms.live_search, &key.key),
            "home" if !panel.feed.messages().is_empty() => {
                panel.scroll_to_latest();
                true
            }
            _ => false,
        }
    }

    fn live_controls(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let panel = &self.features.toolbox.live;
        let active = panel.subscription.is_some();
        let (status, color, _) = panel.status();
        let current = panel.provider;
        let (icon, name) = current.label();
        let owner = cx.weak_entity();
        let mut header = ws::toolbar();
        if active {
            header = header.child(
                line().child(kit_icon(icon, 16., fg_secondary())).child(
                    caption(name)
                        .font_weight(WEIGHT_SEMIBOLD)
                        .text_color(fg_color()),
                ),
            );
        } else {
            header = header.child(
                crate::ui::form::select_base("live-source")
                    .h(px(32.))
                    .max_w(px(215.))
                    .accessibility_label(format!("切换消息源，当前为{name}"))
                    .child(kit_icon(icon, 16., fg_secondary()))
                    .child(div().min_w_0().truncate().child(name))
                    .child(kit_icon("chevron-down", 14., fg_secondary()))
                    .dropdown_menu(move |mut menu, _, _| {
                        menu = menu.min_w(px(230.)).accessibility_label("选择直播平台");
                        for source in [
                            Provider::Companion,
                            Provider::Sdk,
                            Provider::Bilibili,
                            Provider::Local,
                        ] {
                            let (icon, label) = source.label();
                            menu = menu.item(
                                command(&owner, icon, label, move |a, cx| {
                                    a.choose_live_provider(source, cx);
                                })
                                .checked(current == source),
                            );
                        }
                        menu
                    }),
            );
        }
        header = header.child(div().flex_1()).child(
            line()
                .gap(px(5.))
                .child(kit_icon(
                    if panel.feed.status == Status::Failed {
                        "circle-alert"
                    } else {
                        "radio"
                    },
                    15.,
                    color,
                ))
                .when(width > 375. || active, |s| {
                    s.child(caption(status).text_color(color))
                }),
        );
        if active {
            return header
                .when(
                    current == Provider::Bilibili
                        && panel.bili_session.is_none()
                        && panel.feed.status != Status::Starting,
                    |s| {
                        s.child(
                            mini(
                                "live-refresh",
                                "refresh-cw",
                                "重新获取授权并连接，重置当前列表",
                            )
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.disconnect_live(cx);
                                app.connect_live(cx);
                            })),
                        )
                    },
                )
                .child(self.icon_action(
                    "live-stop",
                    "unplug",
                    if panel.own_project() {
                        "断开并结束项目"
                    } else {
                        "断开连接"
                    },
                    false,
                    cx,
                    Self::disconnect_live,
                ));
        }
        header.child(
            self.icon_action(
                "live-start",
                "plug",
                if panel.own_project() {
                    "启动项目并连接"
                } else if matches!(panel.feed.status, Status::Failed | Status::Stopped) {
                    "重新连接"
                } else {
                    "连接直播间"
                },
                true,
                cx,
                Self::connect_live,
            )
            .disabled(match current {
                Provider::Sdk => panel.session.is_none(),
                Provider::Local => self.features.forms.live_socket.trim().is_empty(),
                Provider::Bilibili => {
                    panel.bili_session.is_none()
                        && self.features.forms.live_bilibili.trim().is_empty()
                }
                _ => false,
            }),
        )
    }

    fn live_setup(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let panel = &self.features.toolbox.live;
        let bar = ws::toolbar();
        let input = |id, hint, cx: &mut Context<Self>| {
            div().flex_1().min_w_0().child(self.input_box(id, hint, cx))
        };
        let filename = |file: &PathBuf| {
            file.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        match panel.provider {
            Provider::Sdk => bar
                .child(self.icon_action(
                    "live-session",
                    "folder-open",
                    if panel.session.is_some() {
                        "更换会话"
                    } else {
                        "选择会话"
                    },
                    false,
                    cx,
                    Self::pick_live_session,
                ))
                .when(width >= 540., |s| {
                    s.child(
                        caption(
                            panel
                                .session
                                .as_ref()
                                .map(filename)
                                .unwrap_or_else(|| "session.json".into()),
                        )
                        .max_w(px(220.)),
                    )
                })
                .child(input(InputId::LiveRoom, "房间号（留空自动选择）", cx)),
            Provider::Bilibili => {
                if let Some(file) = &panel.bili_session {
                    let kind = if panel.own_project() {
                        "自有项目"
                    } else {
                        "授权会话"
                    };
                    bar.child(caption(format!("{kind} · {}", filename(file))).flex_1())
                        .child(self.icon_action(
                            "live-bili-file",
                            "folder-open",
                            "更换文件",
                            false,
                            cx,
                            Self::pick_live_session,
                        ))
                        .child(self.icon_action(
                            "live-bili-url",
                            "link",
                            "改用地址",
                            false,
                            cx,
                            |a, cx| {
                                let panel = &mut a.features.toolbox.live;
                                panel.bili_session = None;
                                panel.reset();
                                if a.features.forms.live_bilibili.trim().is_empty() {
                                    a.features.forms.live_bilibili = BILI_ENDPOINT.into();
                                }
                                cx.notify();
                            },
                        ))
                } else {
                    bar.child(input(InputId::LiveBilibili, "本机授权服务地址", cx))
                        .child(self.icon_action(
                            "live-bili-file",
                            "folder-open",
                            "选择授权文件",
                            false,
                            cx,
                            Self::pick_live_session,
                        ))
                }
            }
            Provider::Local => bar.child(input(
                InputId::LiveSocket,
                "本机 WebSocket 地址，如 ws://127.0.0.1:9000/live",
                cx,
            )),
            Provider::Companion => unreachable!(),
        }
    }

    fn live_guide(&self, cx: &mut Context<Self>) -> AnyElement {
        let panel = &self.features.toolbox.live;
        let local = panel.provider == Provider::Local;
        let mut guide = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(20.))
            .w_full()
            .max_w(px(660.))
            .text_size(px(13.))
            .line_height(px(21.))
            .text_color(fg_secondary())
            .child(ws::heading(
                "radio",
                if local {
                    "接入其他平台"
                } else {
                    "连接 Bilibili 直播间"
                },
            ))
            .when_some(panel.feed.error.as_ref(), |s, error| {
                s.child(div().text_color(danger_text()).child(error.clone()))
            });
        if local {
            const SAMPLE: &str = r#"{"room":"101","id":"1","author":"观众","text":"你好","category":"chat","synthetic":true}"#;
            guide = guide
                .child("启动已授权的本机消息转发服务，在上方输入 ws://127.0.0.1:端口/路径，按回车连接。每个 WebSocket 文本帧发送一条 JSON 消息。")
                .child(div().font_family(MONO).p_2().bg(inset_color()).child(SAMPLE))
                .child("每条消息使用唯一的 id，正文放在 text。category 可为 chat、gift、like、member 或 social。测试消息请标记 synthetic。一次只读取一个房间。")
                .child(line().child(self.icon_action("live-copy-json", "copy", "复制消息示例", false, cx, |app, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(SAMPLE.into()));
                    app.set_toast("已复制消息示例", cx);
                })));
        } else {
            const COMMAND: &str = "node --env-file=bilibili.env bilibili-backend.mjs";
            const ENV: &str =
                "BILI_APP_ID=\nBILI_ACCESS_KEY_ID=\nBILI_ACCESS_KEY_SECRET=\nBILI_CODE=\n";
            guide = guide
                .child(if panel.own_project() {
                    "准备就绪。点击「启动项目并连接」后在本机申请授权并维持心跳。断开时会申请结束本次项目。"
                } else if panel.bili_session.is_some() {
                    "已选择授权会话。请保持后端的项目心跳，点击「连接直播间」。过期后需重新导入后端返回的 JSON。"
                } else {
                    "自有项目可直接选择 bilibili.env，需 Node.js 24 或更高版本。已有服务可在上方输入本机地址或选择授权会话 JSON。"
                })
                .child("1. 首次接入需有获批的 B 站开放平台项目及弹幕权限。向主播获取身份码，或用自己的身份码。")
                .child(line().flex_wrap()
                    .child(self.icon_action("live-bili-doc", "external-link", "官方授权说明", false, cx, |_, cx| {
                        cx.open_url("https://open-live.bilibili.com/document/eba8e2e1-847d-e908-2e5c-7a1ec7d9266f")
                    }))
                    .child(self.icon_action("live-bili-code", "external-link", "获取身份码", false, cx, |_, cx| {
                        cx.open_url("https://play-live.bilibili.com/")
                    })))
                .child("2. 把模板另存为 bilibili.env，填写项目 ID、开发者密钥和主播身份码。选择文件后点击「启动项目并连接」。文件含密钥，请勿分享或提交到仓库。")
                .child(line().flex_wrap()
                    .child(self.icon_action("live-bili-template", "download", "保存配置模板", false, cx, |app, cx| {
                        app.save_file("bilibili.env", ENV.as_bytes().to_vec(), cx);
                    }))
                    .child(self.icon_action("live-bili-env","folder-open","选择授权文件",false,cx, Self::pick_live_session)))
                .child("可选 · 多个客户端需要共享会话时，可另行运行本机授权服务。在配置目录执行下方命令，再通过地址连接。断开共享会话只停止读取，按 Ctrl+C 结束服务。")
                .child(line().child(self.icon_action("live-bili-export", "download", "导出服务示例", false, cx, |app, cx| {
                        app.save_file("bilibili-backend.mjs", BILI_EXAMPLE.to_vec(), cx);
                    })))
                .child(line().bg(inset_color()).p_2()
                    .child(div().flex_1().min_w_0().font_family(MONO).child(COMMAND))
                    .child(mini("live-bili-command", "copy", "复制启动命令").on_click(cx.listener(|app, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(COMMAND.into()));
                        app.set_toast("已复制启动命令", cx);
                    }))));
        }
        div()
            .id("live-guide")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(div().flex().justify_center().child(guide))
            .into_any_element()
    }

    pub(super) fn live_page(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let panel = &self.features.toolbox.live;
        let feed = &panel.feed;
        let active = panel.subscription.is_some();
        let (status, color, note) = panel.status();
        let info = feed.error.as_deref().unwrap_or(note);
        let mut page = ws::document().child(self.live_controls(width, cx));
        if !active && panel.provider != Provider::Companion {
            page = page.child(self.live_setup(width, cx));
        }
        if !active
            && feed.messages().is_empty()
            && matches!(panel.provider, Provider::Bilibili | Provider::Local)
        {
            return page.child(self.live_guide(cx)).into_any_element();
        }
        if let Some(room) = &feed.room {
            page = page.child(
                ws::toolbar()
                    .child(
                        line()
                            .flex_1()
                            .gap(px(4.))
                            .flex_col()
                            .items_start()
                            .when(!room.title.is_empty(), |s| {
                                s.child(
                                    caption(room.title.clone())
                                        .text_size(px(14.))
                                        .font_weight(WEIGHT_SEMIBOLD)
                                        .text_color(fg_color()),
                                )
                            })
                            .child(caption(format!("房间 {}", room.id))),
                    )
                    .when_some(room.online, |s, n| {
                        s.child(kit_icon("users", 16., fg_secondary()))
                            .child(caption(format!("在线 {n}")))
                    })
                    .when_some(room.likes, |s, n| {
                        s.child(kit_icon("heart", 16., fg_secondary()))
                            .child(caption(format!("点赞 {n}")))
                    }),
            );
        }
        if feed.messages().is_empty() && feed.pending().is_none() {
            if matches!(feed.status, Status::Starting | Status::Reconnecting) {
                return page
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .child(crate::ui::Loading::panel(info.to_owned(), &art::STATION)),
                    )
                    .into_any_element();
            }
            let title = match feed.status {
                Status::Idle if panel.provider == Provider::Sdk => "订阅已有的抖音直播间",
                Status::Idle => "在青野看实时弹幕",
                Status::Reading | Status::Subscribed => "等待新消息",
                _ => status,
            };
            return page
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(ws::empty(&art::STATION, title, info.to_owned())),
                )
                .into_any_element();
        }
        if matches!(
            feed.status,
            Status::WaitingWindow | Status::Reconnecting | Status::Failed
        ) {
            page = page.child(
                line()
                    .px(px(14.))
                    .py(px(6.))
                    .text_size(px(13.))
                    .text_color(color)
                    .child(info.to_owned()),
            );
        }
        let rows = panel.rows(&self.features.forms.live_search);
        let n = rows.len();
        let paused = feed.pending();
        let mut bar = ws::toolbar().child(div().flex_1().min_w_0().child(self.input_box(
            InputId::LiveSearch,
            "搜索昵称或消息  Ctrl+F",
            cx,
        )));
        if panel.provider != Provider::Companion {
            let filter = |app: &mut Self, cx: &mut Context<Self>| {
                let panel = &mut app.features.toolbox.live;
                panel.chat_only = !panel.chat_only;
                panel.scroll_to_latest();
                cx.notify();
            };
            let label = if panel.chat_only {
                "显示全部"
            } else {
                "只看弹幕"
            };
            bar = bar.child(if width >= 580. {
                self.icon_action("live-filter", "list-filter", label, false, cx, filter)
                    .ghost()
            } else {
                mini("live-filter", "list-filter", label)
                    .on_click(cx.listener(move |a, _, _, cx| filter(a, cx)))
            });
        }
        if active {
            let (icon, label) = if paused.is_some() {
                ("play", "恢复显示")
            } else {
                ("pause", "暂停显示")
            };
            bar = bar.child(
                self.icon_action("live-pause", icon, label, false, cx, |app, cx| {
                    let panel = &mut app.features.toolbox.live;
                    panel.feed.toggle_pause();
                    if panel.feed.pending().is_none() {
                        panel.scroll_to_latest();
                    }
                    cx.notify();
                }),
            );
        }
        page =
            page.child(
                bar.when(n > 0, |s| {
                    s.child(mini("live-top", "arrow-up", "回到列表顶部  Home").on_click(
                        cx.listener(|app, _, _, cx| {
                            app.features.toolbox.live.scroll_to_latest();
                            cx.notify();
                        }),
                    ))
                })
                .child(
                    mini("live-clear", "eraser", "清空本地消息").on_click(cx.listener(
                        |app, _, _, cx| {
                            let panel = &mut app.features.toolbox.live;
                            panel.feed.clear();
                            panel.scroll_to_latest();
                            app.features.forms.live_search.clear();
                            cx.notify();
                        },
                    )),
                ),
            );
        if n == 0 {
            page = page.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(caption("没有匹配的消息，试试其他关键词或筛选条件")),
            );
        } else {
            page = page.child(
                uniform_list(
                    "live-list",
                    n,
                    cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|i| rows.get(i))
                            .map(|row| app.live_row(row, cx))
                            .collect()
                    }),
                )
                .track_scroll(&panel.scroll)
                .flex_1()
                .min_h_0()
                .w_full(),
            );
        }
        if let Some(row) = &panel.detail {
            page = page.child(
                line()
                    .items_start()
                    .bg(inset_color())
                    .px(px(14.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(border_soft())
                    .child(
                        div()
                            .id("live-detail")
                            .flex_1()
                            .min_w_0()
                            .max_h(px(108.))
                            .overflow_y_scroll()
                            .text_size(px(14.))
                            .line_height(px(22.))
                            .child(format!("{}　{}", row.author, row.text)),
                    )
                    .child(
                        mini("live-close", "x", "收起详情 (Esc)").on_click(cx.listener(
                            |app, _, _, cx| {
                                app.live_back();
                                cx.notify();
                            },
                        )),
                    ),
            );
        }
        page.child(
            ws::sessions()
                .h(px(32.))
                .child(caption(format!("{n} / {} 条", feed.messages().len())))
                .child(
                    caption(if let Some(count) = paused {
                        format!("暂停显示 · 新增 {count} 条")
                    } else {
                        format!("本场新增 {} 条", feed.received)
                    })
                    .when(paused.is_some(), |s| s.text_color(warning_text())),
                )
                .child(div().flex_1())
                .when(feed.gaps > 0, |s| {
                    s.child(
                        caption(format!("可能漏读 {} 次", feed.gaps)).text_color(warning_text()),
                    )
                })
                .when(width >= 700., |s| {
                    s.child(caption(format!("按接收时间倒序 · 仅保留最近 {LIMIT} 条")))
                }),
        )
        .into_any_element()
    }

    fn live_row(&self, row: &Arc<Message>, cx: &mut Context<Self>) -> AnyElement {
        let selected = self
            .features
            .toolbox
            .live
            .detail
            .as_ref()
            .is_some_and(|m| m.id == row.id);
        let message = Arc::clone(row);
        let copy = Arc::clone(row);
        let kind = match row.category {
            Category::Chat => "弹幕",
            Category::Gift => "礼物",
            Category::Like => "点赞",
            Category::Member => "进出",
            Category::Social => "互动",
        };
        ws::item(format!("live-row-{}", row.id), selected)
            .w_full()
            .h(px(58.))
            .px(px(14.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        line()
                            .child(
                                caption(row.author.clone())
                                    .text_color(accent_ink())
                                    .font_weight(WEIGHT_SEMIBOLD),
                            )
                            .child(caption(kind).flex_none())
                            .when(row.history, |s| s.child(caption("历史").flex_none()))
                            .when(row.synthetic, |s| {
                                s.child(caption("模拟").text_color(warning_text()).flex_none())
                            })
                            .when(row.incomplete, |s| {
                                s.child(caption("内容不全").text_color(warning_text()))
                            })
                            .child(div().flex_1())
                            .child(
                                caption(row.time.format("%H:%M:%S").to_string())
                                    .font_family(MONO)
                                    .flex_none(),
                            ),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .text_color(fg_color())
                            .child(row.text.clone()),
                    ),
            )
            .on_click(cx.listener(move |app, _, _, cx| {
                app.features.toolbox.live.detail = (!selected).then(|| Arc::clone(&message));
                app.features.studio.refocus = true;
                cx.notify();
            }))
            .child(mini("live-copy", "copy", "复制消息").on_click(cx.listener(
                move |app, _, _, cx| {
                    cx.stop_propagation();
                    cx.write_to_clipboard(ClipboardItem::new_string(copy.text.clone()));
                    app.set_toast("已复制消息", cx);
                },
            )))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::Panel;
    use serde_json::json;

    #[test]
    fn broadcast_check_matches_the_selected_provider_and_room() {
        let mut panel = Panel::default();
        panel.apply(
            serde_json::from_value(json!({
                "kind":"state", "status":"reading", "gaps":0, "room":{"id":"42","title":"本机房间"}
            }))
            .unwrap(),
        );
        let answer = panel.broadcast_check("当前是否在直播", "")();
        assert!(answer.contains("正在直播") && !answer.contains("本机房间"));
        assert!(panel.broadcast_check("B 站现在开播了吗", "")().contains("无法确认"));
        panel.feed.status = super::Status::WaitingLive;
        assert!(panel.broadcast_check("抖音现在开播了吗", "")().contains("未开播"));
        panel.provider = super::Provider::Bilibili;
        panel.feed.status = super::Status::Subscribed;
        assert!(panel.broadcast_check("当前是否在直播", "")().contains("无法确认"));
    }

    #[test]
    fn keyboard_selection_follows_the_message_when_new_rows_arrive() {
        let mut panel = Panel::default();
        panel.apply(
            serde_json::from_value(json!({
                "kind": "state", "status": "reading", "gaps": 0,
                "room": {"id": "room", "title": "测试"}
            }))
            .unwrap(),
        );
        let message = |id: &str, text: &str| {
            serde_json::from_value(json!({
                "kind": "message", "category": "chat", "room": "room", "id": id,
                "author": "观众", "text": text, "time": "2026-10-14T14:00:00.000Z",
                "history": false, "synthetic": true, "incomplete": false
            }))
            .unwrap()
        };
        panel.apply(message("1", "问题一"));
        panel.apply(message("2", "跳过"));
        panel.apply(message("3", "问题二"));
        assert!(panel.select_message("问题", "enter"));
        assert_eq!(panel.detail.as_ref().unwrap().id, "3");
        panel.apply(message("4", "问题三"));
        assert!(panel.select_message("问题", "down"));
        assert_eq!(panel.detail.as_ref().unwrap().id, "1");
        assert!(panel.select_message("问题", "up"));
        assert_eq!(panel.detail.as_ref().unwrap().id, "3");
        panel.scroll_to_latest();
        assert!(panel.detail.is_none());
        assert!(!panel.select_message("无匹配", "enter"));
    }
}
