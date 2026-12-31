use super::views::{copy_link, tint, title};
use super::*;
use crate::app::menus::command;
use crate::ui::form::select_base;
use douyin_brige::{PublishTime, Sort};
use gpui_component::menu::DropdownMenu;

pub(super) fn sort_item(sort: Sort) -> (&'static str, &'static str) {
    match sort {
        Sort::Relevance => ("综合排序", "list-filter"),
        Sort::Latest => ("最新发布", "clock"),
        Sort::MostLiked => ("最多点赞", "heart"),
    }
}

fn time_label(time: PublishTime) -> &'static str {
    match time {
        PublishTime::Any => "不限时间",
        PublishTime::Day => "近一天",
        PublishTime::Week => "近一周",
        PublishTime::HalfYear => "近半年",
    }
}

impl GxboardApp {
    pub(super) fn douyin_channels(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let p = &self.features.entertainment;
        let opts = p.options;
        let input = &self.features.forms.douyin_query;
        let terms = words(input);
        let account = p.source == Source::Account;
        let public = p.source == Source::Public;
        let busy = p.task.is_some();
        let owner = cx.weak_entity();
        let sort_label = move |sort| {
            if public && sort == Sort::Latest {
                ("网页日期", "clock")
            } else {
                sort_item(sort)
            }
        };
        let (label, icon) = sort_label(opts.sort);
        let order = select_base("dy-sort")
            .h(px(32.))
            .w(px(130.))
            .accessibility_label("视频排序")
            .child(kit_icon(icon, 15., fg_secondary()))
            .child(label)
            .child(kit_icon("chevron-down", 14., fg_secondary()))
            .dropdown_menu(move |mut m, _, _| {
                for sort in [Sort::Relevance, Sort::Latest, Sort::MostLiked] {
                    if !account && sort == Sort::MostLiked {
                        continue;
                    }
                    let (label, icon) = sort_label(sort);
                    m = m.item(
                        command(&owner, icon, label, move |a, _| {
                            a.features.entertainment.stop();
                            a.features.entertainment.options.sort = sort
                        })
                        .checked(sort == opts.sort),
                    );
                }
                m
            });
        let owner = cx.weak_entity();
        let time = select_base("dy-time")
            .h(px(32.))
            .w(px(134.))
            .accessibility_label(if public {
                "网页日期范围"
            } else {
                "发布时间"
            })
            .child(kit_icon("calendar", 15., fg_secondary()))
            .child(time_label(opts.published))
            .child(kit_icon("chevron-down", 14., fg_secondary()))
            .dropdown_menu(move |mut m, _, _| {
                for time in [
                    PublishTime::Any,
                    PublishTime::Day,
                    PublishTime::Week,
                    PublishTime::HalfYear,
                ] {
                    let label = time_label(time);
                    m = m.item(
                        command(&owner, "calendar", label, move |a, _| {
                            a.features.entertainment.stop();
                            a.features.entertainment.options.published = time
                        })
                        .checked(time == opts.published),
                    );
                }
                m
            });
        let mut sources = row()
            .flex_wrap()
            .child(heading("搜索范围").text_size(px(14.)));
        for (id, name, icon, scope) in [
            ("dy-local", "本地", "list-video", Source::Local),
            ("dy-public", "联网", "globe", Source::Public),
            ("dy-account", "抖音账号", "user-round", Source::Account),
        ] {
            if scope == Source::Account && p.profile().web.is_none() {
                continue;
            }
            let selected = scope == p.source;
            sources = sources.child(
                self.icon_action(id, icon, name, false, cx, move |a, c| {
                    a.set_channel_source(scope, c)
                })
                .when(selected, |b| b.bg(tint(0x9377ff)).text_color(accent_ink())),
            );
        }
        let mut view = col()
            .flex_none()
            .gap(px(16.))
            .child(self.channel_tiles(width, cx))
            .child(sources)
            .when(public, |v| v.child(self.public_search_settings(cx)))
            .child(
                row()
                    .child(div().flex_1().min_w_0().child(self.input_box_enabled(
                        InputId::DouyinQuery,
                        "输入主题或多个关键词，用逗号分隔",
                        !busy,
                        cx,
                    )))
                    .child(
                        self.icon_action(
                            "dy-suggest",
                            "wand-sparkles",
                            "扩展关键词",
                            false,
                            cx,
                            |a, c| {
                                if let Some(word) =
                                    words(&a.features.forms.douyin_query).into_iter().next()
                                {
                                    a.request_douyin(Request::Suggest(word), c);
                                }
                            },
                        )
                        .disabled(terms.is_empty() || busy),
                    ),
            );
        if !terms.is_empty() {
            let mut chips = row().flex_wrap();
            for (i, term) in terms.iter().take(8).enumerate() {
                chips = chips.child(
                    ui::command_button(("dy-term", i), false)
                        .gap(px(6.))
                        .rounded_full()
                        .bg(tint(0xa994ff))
                        .accessibility_label(format!("移除关键词 {term}"))
                        .child(div().truncate().max_w(px(160.)).child(term.clone()))
                        .child(kit_icon("x", 14., fg_secondary()))
                        .disabled(busy)
                        .on_click(cx.listener(move |a, _, _, c| {
                            let mut values = words(&a.features.forms.douyin_query);
                            if i < values.len() {
                                values.remove(i);
                            }
                            a.features.forms.douyin_query = values.join("，");
                            c.notify();
                        })),
                );
            }
            view = view.child(chips);
            if terms.len() > 8 {
                view = view.child(
                    muted("每次最多检索 8 个词，请删减后再搜索。").text_color(warning_text()),
                );
            }
        }
        let mut suggestions = row().flex_wrap();
        let mut count = 0;
        for (i, term) in p.suggestions.iter().take(12).enumerate() {
            if terms.iter().any(|s| s.eq_ignore_ascii_case(term)) {
                continue;
            }
            count += 1;
            let word = term.clone();
            suggestions = suggestions.child(
                ui::command_button(("dy-sug", i), false)
                    .gap(px(4.))
                    .child(kit_icon("plus", 14., fg_secondary()))
                    .child(div().truncate().max_w(px(180.)).child(word.clone()))
                    .disabled(busy || terms.len() >= 8)
                    .on_click(cx.listener(move |a, _, _, c| {
                        let mut values = words(&a.features.forms.douyin_query);
                        values.push(word.clone());
                        a.features.forms.douyin_query = values.join("，");
                        c.notify();
                    })),
            );
        }
        if count > 0 {
            view = view.child(muted("相关搜索 · 点击加入")).child(suggestions);
        }
        let disabled = busy
            || terms.is_empty()
            || terms.len() > 8
            || (public && p.library.search_key.is_empty());
        let action = if public {
            "联网搜索"
        } else if account {
            "搜索视频"
        } else {
            "搜索本地"
        };
        view = view.child(
            row()
                .flex_wrap()
                .when(public || account, |s| s.child(order).child(time))
                .when(!public && !account, |s| {
                    s.child(muted(format!(
                        "精选 {} 条 · 本地导入 {} 条 · 最近联网 {} 条",
                        douyin_brige::Discovery::featured_count(),
                        p.profile().discovery.import_count(),
                        p.playback.public_hits.len()
                    )))
                })
                .child(div().flex_1())
                .child(
                    self.icon_action("dy-search", "search", action, true, cx, Self::search_douyin)
                        .disabled(disabled),
                ),
        );
        let hint = if public {
            format!(
                "仅向 Tavily 发送搜索词和筛选条件。本次最多 {} 次基础查询，消耗服务额度。网页日期可能与发布时间不同。",
                terms.len().min(8)
            )
        } else if account {
            "使用当前抖音号逐词搜索，下滚加载更多。每批单独排序，限制时间时排除日期未知的作品。"
                .into()
        } else {
            "免登录，按标题和标签匹配任一关键词。找到视频后替换待看清单。".into()
        };
        view.child(muted(hint))
    }

    fn public_search_settings(&self, cx: &mut Context<Self>) -> Div {
        let p = &self.features.entertainment;
        let busy = p.task.is_some();
        let mut panel = col().p(px(12.)).bg(tint(0x65c6b7)).rounded(px(10.));
        if p.library.search_key.is_empty() {
            panel = panel
                .child(muted(
                    "使用 Tavily 检索公开网页。密钥在本机加密保存，所有本机档案共用。",
                ))
                .child(
                    row()
                        .child(div().flex_1().min_w_0().child(self.input_box(
                            InputId::DouyinSearchKey,
                            "Tavily API Key",
                            cx,
                        )))
                        .child(self.icon_action(
                            "dy-store-key",
                            "save",
                            "保存",
                            false,
                            cx,
                            Self::save_public_search_key,
                        ))
                        .child(
                            mini("dy-key-help", "external-link", "打开 Tavily 获取密钥")
                                .on_click(|_, _, cx| cx.open_url("https://app.tavily.com/")),
                        ),
                );
        } else {
            panel = panel.child(
                row()
                    .child(kit_icon("key-round", 16., fg_secondary()))
                    .child(muted("Tavily · 已保存本机密钥").flex_1())
                    .child(
                        self.icon_action(
                            "dy-clear-key",
                            "trash",
                            "移除密钥",
                            false,
                            cx,
                            Self::forget_public_search_key,
                        )
                        .ghost()
                        .disabled(busy),
                    ),
            );
        }
        panel
    }

    pub(super) fn douyin_rules(&self, cx: &mut Context<Self>) -> Div {
        let p = &self.features.entertainment;
        let profile = p.profile();
        let enable = profile.enabled;
        let forms = &self.features.forms;
        let trial = douyin_brige::Rules {
            version: profile.rules.version,
            block: words(&forms.douyin_block),
            allow: words(&forms.douyin_allow),
        };
        let total = p.playback.queue.remaining();
        let hidden = total - p.playback.queue.visible(&trial).count();
        col()
            .flex_none()
            .gap(px(16.))
            .child(
                row()
                    .p(px(14.))
                    .bg(tint(0x60cdbc))
                    .rounded(px(12.))
                    .child(kit_icon("shield-check", 23., success_text_color()))
                    .child(
                        col()
                            .gap(px(4.))
                            .child(heading(if enable {
                                "自动跳过已开启"
                            } else {
                                "自动跳过已关闭"
                            }))
                            .child(
                                muted(format!("仅作用于「{}」的青野待看清单", profile.name))
                                    .truncate(),
                            ),
                    ),
            )
            .child(
                col()
                    .gap(px(6.))
                    .child(heading("不想看的内容"))
                    .child(self.input_box(InputId::DouyinBlock, "例如 限时招生，付费训练营", cx))
                    .child(muted("用逗号分隔。标题包含任一词就跳过，缺少标题时放行。")),
            )
            .child(
                col()
                    .gap(px(6.))
                    .child(heading("始终放行"))
                    .child(self.input_box(InputId::DouyinAllow, "例如 避坑评测，反诈", cx))
                    .child(muted("例外词优先。更改规则不会修改已产生的拦截记录。")),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(muted(format!(
                        "试算 · 当前 {total} 条，预计跳过 {hidden} 条"
                    )))
                    .child(div().flex_1())
                    .child(
                        self.icon_action(
                            "dy-reset-rules",
                            "undo-2",
                            "还原",
                            false,
                            cx,
                            |a, c| {
                                a.load_douyin_rules();
                                c.notify();
                            },
                        )
                        .ghost(),
                    )
                    .when(enable, |s| {
                        s.child(self.icon_action(
                            "dy-off",
                            "pause",
                            "保存并关闭",
                            false,
                            cx,
                            |a, c| a.save_douyin_rules(false, c),
                        ))
                    })
                    .child(self.icon_action(
                        "dy-save-rules",
                        "check",
                        if enable {
                            "保存更改"
                        } else {
                            "保存并开启"
                        },
                        true,
                        cx,
                        |a, c| a.save_douyin_rules(true, c),
                    )),
            )
            .child(self.discovery_controls(cx))
    }

    fn discovery_controls(&self, cx: &mut Context<Self>) -> Div {
        let confirming = self.features.entertainment.confirming_clear;
        let buttons = if confirming {
            row()
                .child(
                    self.icon_action("dy-keep-discovery", "x", "取消", false, cx, |a, c| {
                        a.features.entertainment.confirming_clear = false;
                        c.notify();
                    }),
                )
                .child(
                    self.icon_action(
                        "dy-confirm-reset",
                        "trash",
                        "确认清除",
                        false,
                        cx,
                        Self::clear_douyin_discovery,
                    )
                    .danger(),
                )
        } else {
            row().child(self.icon_action(
                "dy-reset-discovery",
                "trash",
                "清除本地推荐数据",
                false,
                cx,
                |a, c| {
                    a.features.entertainment.confirming_clear = true;
                    c.notify();
                },
            ))
        };
        col()
            .border_t_1()
            .border_color(border_soft())
            .pt(px(14.))
            .child(heading("青野推荐"))
            .child(muted(if confirming {
                "将清除当前档案的导入、待看、反馈与打开记录，保留规则和拦截记录。"
            } else {
                "多看和少看影响下次推荐，已打开的链接排在后面。不会向抖音发送这些反馈。"
            }))
            .child(buttons)
    }

    pub(super) fn douyin_records(&self, cx: &mut Context<Self>) -> Div {
        let p = &self.features.entertainment;
        let history = &p.profile().history;
        if history.is_empty() {
            return col()
                .flex_none()
                .items_center()
                .py(px(26.))
                .child(ui::art::PLAYER.image().w(px(205.)).h(px(104.)))
                .child(heading("还没有拦截记录"))
                .child(muted("播放下一条时，跳过的视频会出现在这里。"))
                .child(self.icon_action(
                    "dy-configure",
                    "sliders-horizontal",
                    "设置偏好规则",
                    false,
                    cx,
                    |a, c| a.show_entertainment(Tab::Rules, c),
                ));
        }
        let mut list = col().flex_none().gap(px(10.)).child(
            row()
                .flex_wrap()
                .child(muted(format!(
                    "{} 条记录 · 仅本机保留最近 30 天，最多 200 条",
                    history.len()
                )))
                .child(div().flex_1())
                .when(!p.clearing, |s| {
                    s.child(
                        self.icon_action("dy-clear", "trash", "清空", false, cx, |a, c| {
                            a.features.entertainment.clearing = true;
                            c.notify();
                        })
                        .ghost(),
                    )
                })
                .when(p.clearing, |s| {
                    s.child(
                        self.icon_action("dy-no-clear", "x", "取消", false, cx, |a, c| {
                            a.features.entertainment.clearing = false;
                            c.notify();
                        }),
                    )
                    .child(
                        self.icon_action(
                            "dy-yes-clear",
                            "trash",
                            "确认清空",
                            false,
                            cx,
                            |a, c| {
                                let p = &mut a.features.entertainment;
                                let mut next = p.library.clone();
                                next.profiles[next.active].history.clear();
                                if p.commit(next) {
                                    p.clearing = false;
                                }
                                c.notify();
                            },
                        )
                        .danger(),
                    )
                }),
        );
        for (i, r) in history.iter().enumerate() {
            let date: chrono::DateTime<chrono::Local> = r.blocked_at.into();
            let link = r.video.url();
            list = list.child(
                col()
                    .gap(px(5.))
                    .pb(px(10.))
                    .border_b_1()
                    .border_color(border_soft())
                    .child(
                        row()
                            .child(heading(title(&r.video)).flex_1().text_size(px(14.)))
                            .child(copy_link(("dy-record-url", i), link.clone()))
                            .child(
                                mini(("dy-record-open", i), "external-link", "打开原视频")
                                    .on_click(move |_, _, cx| cx.open_url(&link)),
                            )
                            .child(
                                self.icon_action(
                                    ("dy-restore", i),
                                    "undo-2",
                                    if r.restored {
                                        "已放回"
                                    } else {
                                        "误拦，放回"
                                    },
                                    false,
                                    cx,
                                    move |a, c| a.restore_douyin(i, c),
                                )
                                .disabled(r.restored),
                            ),
                    )
                    .child(muted(format!(
                        "{}  ·  标题含「{}」  ·  规则 v{}",
                        date.format("%m-%d %H:%M"),
                        r.matched,
                        r.rule_version
                    )))
                    .child(muted(r.video.url()).truncate().text_size(px(12.))),
            );
        }
        list
    }
}
