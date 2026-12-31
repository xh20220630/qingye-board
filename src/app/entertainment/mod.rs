mod accounts;
mod backend;
mod bar;
mod channels;
mod discovery;
mod library;
mod profiles;
#[cfg(all(test, feature = "workspace-tests"))]
mod tests;
mod views;

use super::{GxboardApp, Route, state::InputId};
use crate::{
    theme::*,
    ui::{self, kit_icon, mini, workspace as ws},
};
use backend::{AccountPage, Pairing, Request};
use discovery::Source;
use douyin_brige::{SearchOptions, Video, VideoBatch, WatchQueue};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, button::ButtonVariants};
use library::{LOCAL, Library, Profile, words};
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
pub(super) enum Tab {
    #[default]
    Home,
    Channels,
    Records,
    Rules,
    Live,
}

const TABS: [(Tab, &str, &str); 5] = [
    (Tab::Home, "推荐", "circle-play"),
    (Tab::Channels, "频道", "layers"),
    (Tab::Live, "青野直播间", "tv-minimal-play"),
    (Tab::Records, "拦截记录", "list-clock"),
    (Tab::Rules, "偏好规则", "sliders-horizontal"),
];

#[derive(Clone)]
enum Next {
    Local,
    Account(AccountPage),
}

struct Playback {
    queue: WatchQueue,
    public_hits: Vec<Video>,
    round: usize,
    source: String,
    previews: Vec<String>,
    requested_feed: bool,
    scroll: UniformListScrollHandle,
    next: Option<Next>,
    more_error: Option<String>,
}

impl Playback {
    fn has_list(&self) -> bool {
        self.queue.remaining() > 0 || !self.previews.is_empty() || self.next.is_some()
    }

    fn new(uid: &str) -> Self {
        Self {
            queue: WatchQueue::new(uid),
            public_hits: Vec::new(),
            round: 0,
            source: String::new(),
            previews: Vec::new(),
            requested_feed: false,
            scroll: UniformListScrollHandle::default(),
            next: None,
            more_error: None,
        }
    }

    fn append_page(&mut self, batch: VideoBatch, previews: Vec<String>, next: Next) {
        let before = (self.queue.remaining(), self.previews.len());
        if self.queue.append(batch).is_err() {
            return;
        }
        for title in previews {
            if !self.previews.contains(&title) {
                self.previews.push(title);
            }
        }
        let added = (self.queue.remaining(), self.previews.len()) != before;
        self.next = added.then_some(next);
        self.more_error = None;
    }
}

impl Default for Playback {
    fn default() -> Self {
        Self::new(LOCAL)
    }
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) tab: Tab,
    library: Library,
    loaded: bool,
    first_login_available: bool,
    read_error: Option<&'static str>,
    error: Option<String>,
    task: Option<Task<()>>,
    generation: usize,
    busy: &'static str,
    reading: Option<(usize, usize)>,
    appending: bool,
    pair: Option<Pairing>,
    removing: Option<usize>,
    editing: Option<usize>,
    return_channel: bool,
    playback: Playback,
    parked: HashMap<String, Playback>,
    adding_link: bool,
    clearing: bool,
    suggestions: Vec<String>,
    options: SearchOptions,
    source: Source,
    confirming_clear: bool,
    bar: Option<AnyWindowHandle>,
    opening: bool,
}

impl Panel {
    fn progress_label(&self) -> String {
        if let Some((at, total)) = self.reading {
            format!("{} · {at} / {total} 个关键词", self.busy)
        } else {
            self.busy.into()
        }
    }

    fn current(&self, generation: usize, id: &str) -> bool {
        self.generation == generation && self.profile().id == id
    }

    fn stop(&mut self) {
        self.task = None;
        self.appending = false;
        self.reading = None;
        self.generation += 1;
        self.pair = None;
    }

    fn profile(&self) -> &Profile {
        self.library.profile()
    }

    fn commit(&mut self, mut next: Library) -> bool {
        if let Err(e) = next.save() {
            self.error = Some(e.into());
            return false;
        }
        self.library = next;
        self.error = None;
        true
    }
}

pub(super) fn logo(size: f32) -> Img {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    img(LOGO
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../../assets/studio/douyin.png").to_vec(),
            ))
        })
        .clone())
    .size(px(size))
    .rounded(px(size * 0.22))
    .flex_none()
}

fn row() -> Div {
    div().flex().items_center().min_w_0().gap(px(8.))
}
fn col() -> Div {
    div().flex().flex_col().min_w_0().gap(px(10.))
}
fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(fg_secondary())
        .child(text.into())
}
fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(px(16.))
        .font_weight(WEIGHT_SEMIBOLD)
        .child(text.into())
}

impl GxboardApp {
    pub(super) fn load_douyin(&mut self) {
        if self.features.entertainment.loaded {
            return;
        }
        let p = &mut self.features.entertainment;
        match Library::load() {
            Ok(data) => {
                p.library = data;
                p.playback = Playback::new(&p.profile().uid);
                if p.profile().web.is_some() {
                    p.source = Source::Account;
                }
                p.first_login_available = profiles::retained().is_some();
                p.loaded = true;
                p.read_error = None;
                self.load_douyin_rules();
            }
            Err(e) => p.read_error = Some(e),
        }
    }

    pub(super) fn maybe_account_feed(&mut self, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        if self.route == Route::Entertainment
            && p.tab == Tab::Home
            && p.source == Source::Account
            && p.profile().web.is_some()
            && p.task.is_none()
            && !p.playback.requested_feed
            && p.playback.source.is_empty()
            && p.playback.previews.is_empty()
        {
            self.recommend_douyin(cx);
        }
    }

    fn load_douyin_rules(&mut self) {
        let rules = &self.features.entertainment.profile().rules;
        self.features.forms.douyin_block = rules.block.join("，");
        self.features.forms.douyin_allow = rules.allow.join("，");
    }

    pub(super) fn in_live_room(&self) -> bool {
        self.route == Route::Entertainment && self.features.entertainment.tab == Tab::Live
    }

    pub(super) fn show_entertainment(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.go(Route::Entertainment, cx);
        let p = &mut self.features.entertainment;
        if p.tab != tab {
            p.stop();
            self.features.forms.douyin_search_key.clear();
            p.confirming_clear = false;
            p.clearing = false;
            p.error = None;
            p.tab = tab;
        }
        if tab == Tab::Live {
            self.remember("tool:live".into());
        } else if tab == Tab::Home {
            self.remember("tool:douyin".into());
        }
        cx.notify();
    }

    pub(super) fn open_douyin_accounts(&mut self, cx: &mut Context<Self>) {
        self.features.entertainment.return_channel =
            self.route == Route::Entertainment && self.features.entertainment.tab == Tab::Channels;
        self.go(Route::Settings, cx);
        self.settings_open_section(6, cx);
    }

    pub(super) fn stop_douyin(&mut self) {
        self.features.entertainment.stop();
        self.features.forms.douyin_search_key.clear();
        self.features.entertainment.confirming_clear = false;
    }

    pub(super) fn douyin_keys(
        &mut self,
        key: &Keystroke,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let p = &mut self.features.entertainment;
        if key.key == "escape"
            && self.route == Route::Settings
            && self.features.settings.section == 6
            && (p.pair.is_some() || p.editing.is_some() || p.removing.is_some())
        {
            if p.editing.take().is_some() {
                self.features.forms.douyin_name.clear();
            }
            self.cancel_pairing();
        } else if self.route != Route::Entertainment || p.tab == Tab::Live {
            return false;
        } else if p.tab == Tab::Home
            && p.playback.has_list()
            && self.focus_handle.is_focused(window)
            && key.modifiers == Modifiers::default()
            && matches!(key.key.as_str(), "pageup" | "pagedown" | "home" | "end")
        {
            let scroll = p.playback.scroll.0.borrow().base_handle.clone();
            let height = scroll.bounds().size.height;
            let y = match key.key.as_str() {
                "pageup" => scroll.offset().y + height,
                "pagedown" => scroll.offset().y - height,
                "home" => px(0.),
                _ => -scroll.max_offset().y,
            };
            scroll.set_offset(point(px(0.), y.clamp(-scroll.max_offset().y, px(0.))));
            if matches!(key.key.as_str(), "pagedown" | "end") {
                self.maybe_more_douyin(cx);
            }
        } else if key.key == "f" && key.modifiers == Modifiers::control() {
            self.show_entertainment(Tab::Channels, cx);
            self.features.studio.refocus = false;
            self.features.active_input = Some(InputId::DouyinQuery);
        } else if key.key == "escape"
            && (p.task.is_some() || p.adding_link || p.clearing || p.confirming_clear)
        {
            p.stop();
            p.adding_link = false;
            p.clearing = false;
            p.confirming_clear = false;
            self.features.active_input = None;
            self.features.studio.refocus = true;
        } else {
            return false;
        }
        cx.notify();
        true
    }

    fn switch_douyin(&mut self, index: usize, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        if index == p.library.active
            || p.library
                .profiles
                .get(index)
                .is_none_or(|a| a.uid.is_empty())
        {
            return;
        }
        let last = p.profile().id.clone();
        let mut data = p.library.clone();
        data.active = index;
        if p.commit(data) {
            self.load_douyin_playback(Some(last));
            self.maybe_account_feed(cx);
        }
        cx.notify();
    }

    fn load_douyin_playback(&mut self, previous: Option<String>) {
        let p = &mut self.features.entertainment;
        p.stop();
        p.suggestions.clear();
        p.options = SearchOptions::default();
        p.source = if p.profile().web.is_some() {
            Source::Account
        } else {
            Source::Local
        };
        p.confirming_clear = false;
        self.features.forms.douyin_search_key.clear();
        p.editing = None;
        p.removing = None;
        p.clearing = false;
        p.adding_link = false;
        let profile = p.library.profile();
        let next = p
            .parked
            .remove(&profile.id)
            .unwrap_or_else(|| Playback::new(&profile.uid));
        let old = std::mem::replace(&mut p.playback, next);
        if let Some(last) = previous {
            p.parked.insert(last, old);
        }
        self.features.forms.douyin_link.clear();
        self.features.forms.douyin_query.clear();
        self.features.forms.douyin_name.clear();
        self.load_douyin_rules();
    }

    pub(super) fn add_douyin_link(&mut self, cx: &mut Context<Self>) {
        let link = self.features.forms.douyin_link.clone();
        self.import_douyin_links(&link, cx);
    }

    fn advance_douyin(&mut self, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        // 先提交记录再移动队列。保存失败时，用户仍能处理原来的下一条。
        let mut next = p.playback.queue.clone();
        let video = next.take_next(&p.profile().active_rules());
        let records = next.drain_blocked();
        if !records.is_empty() || video.is_some() {
            let mut data = p.library.clone();
            let profile = &mut data.profiles[data.active];
            if let Some(video) = &video {
                profile.discovery.opened(&video.id);
            }
            let history = &mut profile.history;
            history.splice(..0, records.into_iter().rev());
            history.truncate(200);
            if !p.commit(data) {
                cx.notify();
                return;
            }
        }
        p.playback.queue = next;
        if let Some(video) = video {
            cx.open_url(&video.url());
        }
        cx.notify();
    }

    fn restore_douyin(&mut self, index: usize, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        let mut data = p.library.clone();
        let Some(record) = data.profiles[data.active].history.get_mut(index) else {
            return;
        };
        let mut next = p.playback.queue.clone();
        if next.restore_saved(record) != Ok(true) {
            return;
        }
        record.restored = true;
        if p.commit(data) {
            p.playback.queue = next;
            self.set_toast("已放回队首，本次不再拦截", cx);
        }
        cx.notify();
    }

    fn save_douyin_rules(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        let mut data = p.library.clone();
        let profile = &mut data.profiles[data.active];
        profile.rules.block = words(&self.features.forms.douyin_block);
        profile.rules.allow = words(&self.features.forms.douyin_allow);
        if enabled && profile.rules.block.is_empty() {
            self.set_toast("请先输入要拦截的关键词", cx);
            return;
        }
        profile.rules.version += 1;
        profile.enabled = enabled;
        if p.commit(data) {
            self.load_douyin_rules();
            self.set_toast(
                if enabled {
                    "规则已生效"
                } else {
                    "规则已保存，自动跳过已关闭"
                },
                cx,
            );
        }
        cx.notify();
    }
}
