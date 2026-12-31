use super::*;
use crate::bookmarks::{
    Bookmark,
    reference::{self, Reference},
    web,
};

const NAME: &str = r"(?:[青清][野叶也](?:的)?(?:书签|标签)|(?:浏览器)?书签|bookmarks?)";

fn name_match(text: &str) -> Option<regex::Match<'_>> {
    static NAMES: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(&format!("(?i){NAME}")).unwrap());
    NAMES
        .find_iter(text)
        .find(|m| !m.as_str().ends_with("标签") || !text[m.end()..].starts_with('页'))
}

pub(super) fn mentions(text: &str) -> bool {
    name_match(text).is_some()
}

pub(super) fn mention_query(q: &str) -> Option<&str> {
    let name = name_match(q)?;
    (name.start() == 0).then(|| q[name.end()..].trim_start_matches([':', '：', '/']))
}

// 只拦截独立的清单问题，复合任务和普通的标签页问题仍交给模型处理。
pub(super) fn listing(request: &str) -> Option<&'static str> {
    static LIST: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(&format!(concat!(
            r"^(?:请问|请|麻烦|能否|可以|帮我|给我|告诉我|看看|查看|列出|列一下|展示|显示|查询|查一下|看一下|我|的|当前|现在|目前|所有|全部|都|收藏了|收藏|有|哪些|什么|多少|几|个|条|一共|总共|在|系统|本地|里面|里|中)*",
            r"{}",
            r"(?:库|中|里|下|面|的|当前|现在|目前|一共|总共|都|有|是|哪些|什么|多少|几|个|条|网站|网址|链接|收藏|书签|列表|清单|数量|目录|文件夹|分类|呢|吗|呀|啊|列出来|列一下|给我|看看|所有|全部)*$"
        ), NAME)).unwrap()
    });
    let text = request
        .to_lowercase()
        .split_whitespace()
        .collect::<String>();
    let text = text.trim_end_matches(['。', '？', '?', '!', '！', '.']);
    if !LIST.is_match(text) {
        return None;
    }
    if ["目录", "文件夹", "分类"].iter().any(|s| text.contains(s)) {
        Some(":folders")
    } else if ["多少", "几个", "几条", "数量"]
        .iter()
        .any(|s| text.contains(s))
    {
        Some(":count")
    } else {
        Some("*")
    }
}

pub(super) fn restricted(text: &str) -> bool {
    [
        "不要",
        "不用",
        "别查",
        "别发",
        "禁止",
        "无需",
        "不许",
        "不读",
        "不发",
        "不看",
        "不查",
        "不分享",
        "不上传",
        "仅本地",
        "仅在本地",
        "只在本地",
        "怎么用",
        "如何使用",
    ]
    .iter()
    .any(|s| text.contains(s))
}

pub(super) fn requested(text: &str) -> bool {
    mentions(text)
        && !restricted(text)
        && !text.contains("标签页")
        && [
            "参考",
            "查询",
            "搜索",
            "查找",
            "找出",
            "找一下",
            "帮我找",
            "筛选",
            "推荐",
            "整理",
            "分析",
            "总结",
            "根据",
            "基于",
            "哪些",
            "有没有",
            "列出",
            "看看",
            "查看",
            "读取",
        ]
        .iter()
        .any(|s| text.contains(s))
}

pub(super) fn follows_list(request: &str, history: &[ChatMessage]) -> bool {
    let [.., question, answer] = history else {
        return false;
    };
    question.from_user
        && !answer.from_user
        && answer.endpoint.is_empty()
        && listing(&question.content) == Some("*")
        && answer.content.starts_with("青野书签共 ")
        && ["这些", "这批", "其中", "上面这些", "刚才这些", "它们"]
            .iter()
            .any(|s| request.starts_with(s))
}

pub(super) fn topic(request: &str) -> Option<&str> {
    static TERM: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(concat!(
            r#"(?i)[「“"]([^"”」\n]{2,80})[」”"]|"#,
            r"(?:书签|标签)(?:库|中|里|的|有|哪些|关于|包含|搜索|查找|和|与|\s|：|:)*([a-z0-9][a-z0-9./+_-]{1,79})|",
            r"(?:关于|包含|(?:书签|标签)(?:里|中)?(?:和|与))([\p{Han}]{2,12}?)(?:相关|有关|的)"
        )).unwrap()
    });
    if !requested(request) {
        return None;
    }
    if let Some(captures) = TERM.captures(request) {
        let term = captures.iter().skip(1).flatten().next()?.as_str().trim();
        if term.chars().count() >= 2 && !term.contains('*') {
            return Some(term);
        }
    }
    ["动效", "组件库", "排版", "配色", "交互", "设计"]
        .into_iter()
        .find(|word| request.contains(word))
}

pub(super) fn can_share_search(request: &str, input: &str) -> bool {
    let input = input.trim();
    if !requested(request) {
        return false;
    }
    if input == "*" {
        return [
            "全部书签",
            "所有书签",
            "全部青野书签",
            "所有青野书签",
            "整个书签库",
        ]
        .iter()
        .any(|s| request.contains(s));
    }
    if let Some(term) = topic(request) {
        return term.eq_ignore_ascii_case(input);
    }
    input.chars().count() >= 2
        && !input.contains('*')
        && !matches!(input, "书签" | "标签" | "青野" | "收藏" | "网站" | "网址")
        && request.to_lowercase().contains(&input.to_lowercase())
}

impl Resource {
    pub(super) fn bookmark(link: &Reference) -> Self {
        let mut r = Self::new(5, "bookmark", &digest(&link.url), &link.title);
        r.excerpt = Some(link.data());
        r
    }

    pub(super) fn bookmark_data(&self) -> Option<Reference> {
        if self.kind != "bookmark" {
            return None;
        }
        serde_json::from_str(self.excerpt.as_deref()?).ok()
    }
}

impl GxboardApp {
    pub(super) fn bookmark_choices(&self, query: &str) -> Vec<Resource> {
        let Some(entries) = self.bookmarks.entries.as_ref() else {
            return vec![];
        };
        reference::search(entries, query, 44)
            .iter()
            .map(Resource::bookmark)
            .filter(|r| {
                !self
                    .features
                    .assistant
                    .refs
                    .iter()
                    .any(|item| item.kind == "bookmark" && item.id == r.id)
            })
            .take(32)
            .collect()
    }

    pub(super) fn add_bookmark_refs(&mut self, refs: Vec<Resource>, cx: &mut Context<Self>) {
        let a = &mut self.features.assistant;
        let mut count = 0;
        for r in refs {
            if a.refs.len() >= 12 {
                break;
            }
            if !a
                .refs
                .iter()
                .any(|item| item.kind == "bookmark" && item.id == r.id)
            {
                a.refs.push(r);
                count += 1;
            }
        }
        a.menu = "";
        a.error = if count > 0 {
            String::new()
        } else if a.refs.len() >= 12 {
            "最多可引用 12 项，请先移除部分引用".into()
        } else {
            "这条书签已经加入本次对话".into()
        };
        a.dismissed = true;
        a.cursor = 0;
        self.features.assistant.history = false;
        self.show_assistant(cx);
    }

    pub(in crate::app) fn attach_bookmark(&mut self, link: &Bookmark, cx: &mut Context<Self>) {
        self.add_bookmark_refs(vec![Resource::bookmark(&link.reference())], cx);
    }

    pub(super) fn fetch_bookmark_summary(&mut self, id: String, cx: &mut Context<Self>) {
        let a = &mut self.features.assistant;
        if a.bookmark_loading.is_some() {
            return;
        }
        let Some(mut data) = a
            .refs
            .iter()
            .find(|r| r.id == id)
            .and_then(Resource::bookmark_data)
        else {
            return;
        };
        let request = uuid::Uuid::new_v4();
        a.bookmark_loading = Some((id.clone(), request));
        a.error.clear();
        cx.notify();
        let url = data.url.clone();
        let job = cx.background_spawn(async move { web::summary(&url) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, move |app, cx| {
                let a = &mut app.features.assistant;
                if a.bookmark_loading.as_ref().map(|(_, seq)| *seq) != Some(request) {
                    return;
                }
                a.bookmark_loading = None;
                if let Some(r) = a
                    .refs
                    .iter_mut()
                    .find(|r| r.kind == "bookmark" && r.id == id)
                {
                    match result {
                        Ok(summary) => {
                            data.summary = Some(summary);
                            r.excerpt = Some(data.data());
                        }
                        Err(error) => a.error = format!("{error}。仍可发送书签链接。"),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn bookmark_tag(
        &self,
        index: usize,
        r: &Resource,
        link: Reference,
        cx: &mut Context<Self>,
    ) -> Div {
        let included = link.summary.is_some();
        let supported = web::supported(&link.url);
        let id = r.id.clone();
        let loading = self.features.assistant.bookmark_loading.is_some();
        let host = link.host();
        let label = if included {
            format!("{} · 含摘要", link.title)
        } else {
            link.title
        };
        let mut chip = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .bg(primary_soft())
            .rounded(px(7.))
            .pl(px(6.))
            .child(kit_icon("bookmark", 13., accent_color()))
            .child(
                div()
                    .min_w_0()
                    .max_w(px(145.))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(accent_color())
                    .child(label),
            );
        if supported {
            use gpui_component::Disableable;
            let (icon, tip) = if included {
                ("file-check", "移除网页摘要，保留书签")
            } else {
                ("globe", "访问此公开网址并附上网页文字摘要")
            };
            chip = chip.child(
                crate::ui::mini(("bookmark-read", index), icon, tip)
                    .size(px(25.))
                    .tooltip(format!("{tip} · {host}"))
                    .disabled(loading)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if included {
                            if let Some(r) = app.features.assistant.refs.get_mut(index)
                                && let Some(mut link) = r.bookmark_data()
                            {
                                link.summary = None;
                                r.excerpt = Some(link.data());
                                cx.notify();
                            }
                        } else {
                            app.fetch_bookmark_summary(id.clone(), cx);
                        }
                    })),
            );
        }
        chip.child(
            crate::ui::mini(("bookmark-detach", index), "x", "移除书签引用")
                .size(px(25.))
                .on_click(cx.listener(move |app, _, _, cx| {
                    let a = &mut app.features.assistant;
                    let removed = a.refs.remove(index);
                    if a.bookmark_loading
                        .as_ref()
                        .is_some_and(|(id, _)| *id == removed.id)
                    {
                        a.bookmark_loading = None;
                    }
                    cx.notify();
                })),
        )
    }
}
