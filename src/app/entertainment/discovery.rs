use super::*;
use douyin_brige::Preference;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum Source {
    #[default]
    Local,
    Public,
    Account,
}

impl GxboardApp {
    pub(super) fn set_channel_source(&mut self, source: Source, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        if source == p.source || (source == Source::Account && p.profile().web.is_none()) {
            return;
        }
        p.stop();
        p.error = None;
        p.source = source;
        p.options = SearchOptions::default();
        p.suggestions.clear();
        self.features.forms.douyin_search_key.clear();
        self.features.active_input = None;
        cx.notify();
    }

    pub(in crate::app) fn save_public_search_key(&mut self, cx: &mut Context<Self>) {
        let key = self.features.forms.douyin_search_key.trim();
        if key.is_empty() || key.len() > 512 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            self.set_toast("请输入有效的 Tavily API Key", cx);
            return;
        }
        let p = &mut self.features.entertainment;
        let mut data = p.library.clone();
        data.search_key = key.to_string();
        if p.commit(data) {
            self.features.forms.douyin_search_key.clear();
            self.features.active_input = None;
            self.set_toast("搜索密钥已加密保存，搜索时才会使用", cx);
        }
        cx.notify();
    }

    pub(super) fn forget_public_search_key(&mut self, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        p.stop();
        let mut data = p.library.clone();
        data.search_key.clear();
        if p.commit(data) {
            self.features.forms.douyin_search_key.clear();
            self.set_toast("已移除本机搜索密钥", cx);
        }
        cx.notify();
    }

    pub(super) fn show_discovery(
        &mut self,
        videos: Vec<Video>,
        source: String,
        cx: &mut Context<Self>,
    ) {
        let p = &mut self.features.entertainment;
        if videos.is_empty() {
            p.error = Some(format!("{source} 没有匹配的公开视频，原清单已保留。"));
            cx.notify();
            return;
        }
        let uid = p.profile().uid.clone();
        let mut queue = WatchQueue::new(&uid);
        if queue.append(VideoBatch { uid, videos }).is_err() {
            return;
        }
        p.playback.queue = queue;
        p.playback.source = source;
        p.playback.previews.clear();
        p.playback.scroll = UniformListScrollHandle::default();
        p.playback.next = None;
        p.playback.more_error = None;
        p.adding_link = false;
        p.error = None;
        self.features.active_input = None;
        self.features.studio.refocus = true;
        self.show_entertainment(Tab::Home, cx);
    }

    pub(super) fn recommend_douyin(&mut self, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        if p.task.is_some() || p.read_error.is_some() {
            return;
        }
        if p.source == Source::Account && p.profile().web.is_some() {
            p.playback.requested_feed = true;
            self.request_douyin(Request::Account(AccountPage::default()), cx);
            return;
        }
        let items = p
            .profile()
            .discovery
            .recommend(&p.playback.public_hits, p.playback.round);
        p.playback.round = p.playback.round.wrapping_add(1);
        let has_more = items.len() == 12;
        self.show_discovery(items, "青野推荐".into(), cx);
        if has_more {
            self.features.entertainment.playback.next = Some(Next::Local);
        }
    }

    pub(super) fn more_douyin(&mut self, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        if self.route != Route::Entertainment
            || p.tab != Tab::Home
            || p.task.is_some()
            || p.read_error.is_some()
        {
            return;
        }
        let Some(next) = p.playback.next.clone() else {
            return;
        };
        p.playback.more_error = None;
        match next {
            Next::Account(page) => self.request_douyin(Request::Account(page), cx),
            Next::Local => {
                let videos = p.profile().discovery.recommend_more(
                    &p.playback.public_hits,
                    p.playback.round.saturating_sub(1),
                    &p.playback.queue,
                );
                let batch = VideoBatch {
                    uid: p.profile().uid.clone(),
                    videos,
                };
                p.playback.append_page(batch, vec![], Next::Local);
                cx.notify();
            }
        }
    }

    pub(super) fn rate_douyin(
        &mut self,
        video: &Video,
        preference: Preference,
        cx: &mut Context<Self>,
    ) {
        let p = &mut self.features.entertainment;
        let mut data = p.library.clone();
        let active = data.profiles[data.active]
            .discovery
            .toggle(video, preference);
        if p.commit(data) {
            p.playback.round = 0;
            self.set_toast(
                if !active {
                    "已撤销本条反馈"
                } else if preference == Preference::More {
                    "下次青野推荐将优先展示相似内容"
                } else {
                    "下次青野推荐将减少相似内容"
                },
                cx,
            );
        }
        cx.notify();
    }

    pub(super) fn open_douyin_video(&mut self, video: &Video, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        let mut data = p.library.clone();
        data.profiles[data.active].discovery.opened(&video.id);
        p.commit(data);
        cx.open_url(&video.url());
        cx.notify();
    }

    pub(super) fn paste_douyin_links(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.set_toast("剪贴板中没有文本", cx);
            return;
        };
        self.import_douyin_links(&text, cx);
    }

    pub(super) fn import_douyin_links(&mut self, text: &str, cx: &mut Context<Self>) {
        if text.len() > 512 * 1024 || text.lines().count() > 500 {
            self.set_toast("每次最多导入 500 行、512 KB", cx);
            return;
        }
        let p = &mut self.features.entertainment;
        if p.task.is_some() || p.read_error.is_some() {
            return;
        }
        let mut queue = p.playback.queue.clone();
        let mut data = p.library.clone();
        let profile = &mut data.profiles[data.active];
        let mut seen = std::collections::HashSet::new();
        let mut skipped = 0;
        let mut videos = Vec::new();
        for line in text.lines().filter(|s| !s.trim().is_empty()) {
            if let Some(v) = library::manual_video(line)
                && seen.insert(v.id.clone())
            {
                videos.push(v);
            } else {
                skipped += 1;
            }
        }
        if videos.is_empty() {
            self.set_toast("请使用抖音作品原链接，每行一条，空格后可附标题", cx);
            return;
        }
        let before = queue.remaining();
        for video in videos.iter_mut().rev() {
            *video = profile.discovery.import(video).clone();
        }
        let total = videos.len();
        if queue
            .append(VideoBatch {
                uid: profile.uid.clone(),
                videos,
            })
            .is_err()
        {
            return;
        }
        if p.commit(data) {
            let added = queue.remaining() - before;
            p.playback.queue = queue;
            if p.playback.source.is_empty() {
                p.playback.source = "本地导入".into();
            }
            p.playback.round = 0;
            self.features.forms.douyin_link.clear();
            self.set_toast(
                format!("本地收录 {total} 条，队列新增 {added} 条，跳过 {skipped} 行"),
                cx,
            );
        }
        cx.notify();
    }

    pub(super) fn clear_douyin_discovery(&mut self, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        if !p.confirming_clear {
            return;
        }
        let mut data = p.library.clone();
        let discovery = &mut data.profiles[data.active].discovery;
        discovery.clear_preferences();
        discovery.clear_imports();
        if p.commit(data) {
            p.playback = Playback::new(&p.profile().uid);
            p.confirming_clear = false;
            self.set_toast("已清除当前档案的导入、待看与推荐偏好", cx);
        }
        cx.notify();
    }
}
