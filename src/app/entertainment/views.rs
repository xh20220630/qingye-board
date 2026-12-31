use super::*;
use crate::app::menus::command;
use crate::ui::{art, form::select_base, motion};
use douyin_brige::{Preference, Video};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};

const VIDEO_HEIGHT: f32 = 68.;

const CHANNELS: [(&str, &str, &str, u32); 3] = [
    (
        "AI 资讯",
        "模型与应用",
        "GPT，Claude，Gemini，DeepSeek",
        0xa994ff,
    ),
    (
        "数码评测",
        "新品与实测",
        "数码新品，手机评测，影像实测",
        0xffaa50,
    ),
    (
        "旅行灵感",
        "城市与自然",
        "城市漫游，徒步路线，旅行攻略",
        0x53d3bc,
    ),
];

fn brand() -> Div {
    row()
        .flex_none()
        .gap(px(10.))
        .child(logo(32.))
        .child(heading("抖音").text_size(px(20.)))
}

pub(super) fn tint(value: u32) -> Rgba {
    surface_color().blend(rgb(value).opacity(if is_dark() { 0.15 } else { 0.22 }))
}

pub(super) fn title(video: &Video) -> String {
    if video.title.is_empty() {
        format!("视频 {} · 暂无标题", video.id)
    } else {
        video.title.clone()
    }
}

pub(super) fn copy_link(id: impl Into<ElementId>, link: String) -> impl IntoElement {
    mini(id, "link", "复制原视频链接")
        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(link.clone())))
}

impl GxboardApp {
    pub(in crate::app) fn render_entertainment(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = window.viewport_size().width.as_f32()
            - self.rail_width(window);
        let wide = width >= 900.;
        let p = &self.features.entertainment;
        let active = TABS.iter().position(|(t, _, _)| *t == p.tab).unwrap_or(0);
        let mut frame = col().gap_0().size_full().min_h_0().bg(surface_color());
        let mut split = ws::split(!wide);
        if wide {
            let mut rail = ws::rail(186.).child(brand().pl(px(7.)).mb(px(10.)));
            let accents = [0xff5f84, 0x9285ff, 0xf4a446, 0x29bbab, 0x759ceb];
            for (i, &(tab, label, icon)) in TABS.iter().enumerate() {
                if i == 3 {
                    rail = rail.child(div().h(px(1.)).mx(px(7.)).bg(border_soft()));
                }
                rail = rail.child(
                    ws::item(("dy-section", i), active == i)
                        .h(px(42.))
                        .debug_selector(move || format!("dy-tab-{i}"))
                        .aria_label(label)
                        .child(kit_icon(
                            icon,
                            17.,
                            if is_dark() {
                                rgb(accents[i])
                            } else {
                                rgb(accents[i]).blend(rgb(0x151525).opacity(0.34))
                            },
                        ))
                        .child(div().flex_1().truncate().child(label))
                        .when(i == active, |s| s.font_weight(WEIGHT_SEMIBOLD))
                        .when(
                            tab == Tab::Records && !p.profile().history.is_empty(),
                            |s| s.child(muted(p.profile().history.len().to_string())),
                        )
                        .on_click(cx.listener(move |a, _, _, c| a.show_entertainment(tab, c))),
                );
            }
            rail = rail.child(div().flex_1()).child(
                ws::item("dy-manage", false)
                    .h(px(38.))
                    .aria_label("多账号管理")
                    .child(kit_icon("users", 16., fg_secondary()))
                    .child("多账号管理")
                    .on_click(cx.listener(|a, _, _, c| a.open_douyin_accounts(c))),
            );
            split = split.child(rail);
        } else {
            let tabs = ui::text_tabs(
                "dy-tabs",
                active,
                &["推荐", "频道", "青野直播间", "拦截记录", "偏好规则"],
            )
            .menu(true)
            .on_click(cx.listener(|a, i: &usize, _, c| a.show_entertainment(TABS[*i].0, c)));
            frame = frame.child(
                ws::header()
                    .gap(px(14.))
                    .when(width > 600., |s| s.child(brand()))
                    .when(width <= 600., |s| s.child(logo(26.)))
                    .child(div().flex_1().min_w_0().child(tabs))
                    .child(
                        mini("dy-accounts-narrow", "users", "多账号管理")
                            .on_click(cx.listener(|a, _, _, c| a.open_douyin_accounts(c))),
                    ),
            );
        }
        let inner = width - if wide { 210. } else { 16. };
        let body = if p.tab == Tab::Live {
            self.live_page(inner, cx)
        } else {
            let pad = if inner >= 760. { 24. } else { 14. };
            let content = inner - 2. * pad;
            let mut page = ws::document()
                .debug_selector(|| "dy-document".into())
                .child(
                    row()
                        .h(px(58.))
                        .flex_none()
                        .px(px(pad))
                        .border_b_1()
                        .border_color(border_soft())
                        .child(
                            heading(match p.tab {
                                Tab::Home => "为你推荐",
                                Tab::Channels => "频道搜索",
                                Tab::Rules => "偏好规则",
                                Tab::Records => "拦截记录",
                                Tab::Live => unreachable!(),
                            })
                            .text_size(px(19.)),
                        )
                        .child(div().flex_1())
                        .child(self.douyin_profile_menu(cx))
                        .child(self.douyin_float_toggle(inner, cx)),
                );
            let mut area = col()
                .id(format!("douyin-{:?}", p.tab))
                .flex_1()
                .min_h_0()
                .when(p.tab != Tab::Home || !p.playback.has_list(), |s| {
                    s.overflow_y_scroll()
                })
                .p(px(pad))
                .gap(px(16.));
            if let Some(reason) = p.read_error {
                area = area.child(muted(reason).text_color(danger_text()));
            } else if p.tab == Tab::Home && p.task.is_some() && !p.playback.has_list() {
                area = area.child(
                    col()
                        .flex_1()
                        .min_h_0()
                        .items_center()
                        .justify_center()
                        .debug_selector(|| "dy-first-loading".into())
                        .child(ui::Loading::panel(p.progress_label(), &art::PLAYER))
                        .child(self.cancel_douyin_button(cx)),
                );
            } else {
                if let Some(error) = &p.error {
                    area = area.child(
                        row()
                            .flex_none()
                            .p(px(9.))
                            .rounded(px(9.))
                            .bg(tint(0xff617b))
                            .child(kit_icon("circle-alert", 17., danger_text()))
                            .child(muted(error.clone()).flex_1().text_color(danger_text()))
                            .child(mini("dy-dismiss", "x", "关闭提示").on_click(cx.listener(
                                |a, _, _, c| {
                                    a.features.entertainment.error = None;
                                    c.notify();
                                },
                            ))),
                    );
                }
                if p.task.is_some() && !p.appending {
                    page = page.child(
                        self.douyin_progress(cx)
                            .px(px(pad))
                            .py(px(5.))
                            .bg(tint(0x6a9ff2))
                            .debug_selector(|| "dy-query-loading".into()),
                    );
                }
                let content = match p.tab {
                    Tab::Home => self.douyin_home(content, window, cx),
                    Tab::Channels => self.douyin_channels(content, cx),
                    Tab::Rules => self.douyin_rules(cx),
                    Tab::Records => self.douyin_records(cx),
                    Tab::Live => unreachable!(),
                };
                area = area.child(content);
            }
            page = page.child(area);
            page.into_any_element()
        };
        let animate = motion::enabled(window, cx);
        frame
            .child(
                split.child(
                    div()
                        .flex_1()
                        .flex()
                        .min_w_0()
                        .min_h_0()
                        .child(body)
                        .with_animation(
                            ("dy-view", active),
                            ui::ease(motion::REVEAL, animate),
                            |s, t| s.opacity(0.68 + t * 0.32),
                        ),
                ),
            )
            .into_any_element()
    }

    fn douyin_profile_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.features.entertainment;
        let current = p.library.active;
        let items: Vec<_> = p
            .library
            .profiles
            .iter()
            .enumerate()
            .filter(|(_, a)| !a.uid.is_empty())
            .map(|(i, a)| (i, a.name.clone()))
            .collect();
        let owner = cx.weak_entity();
        select_base("dy-profile")
            .h(px(32.))
            .w(px(154.))
            .max_w(px(154.))
            .accessibility_label("切换抖音账号")
            .child(kit_icon(
                if current == 0 {
                    "list-video"
                } else {
                    "user-round"
                },
                16.,
                fg_secondary(),
            ))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .child(p.profile().name.clone()),
            )
            .child(kit_icon("chevron-down", 14., fg_muted()))
            .dropdown_menu(move |mut m, _, _| {
                m = m.min_w(px(180.));
                for (i, name) in &items {
                    let i = *i;
                    let weak = owner.clone();
                    m = m.item(
                        PopupMenuItem::new(name.clone())
                            .checked(i == current)
                            .on_click(move |_, _, c| {
                                let _ = weak.update(c, |a, c| a.switch_douyin(i, c));
                            }),
                    );
                }
                m.separator().item(command(
                    &owner,
                    "users",
                    "多账号管理",
                    Self::open_douyin_accounts,
                ))
            })
    }

    fn cancel_douyin_button(&self, cx: &mut Context<Self>) -> gpui_component::button::Button {
        self.icon_action("dy-cancel", "x", "取消", false, cx, |a, c| {
            a.features.entertainment.stop();
            c.notify();
        })
    }

    pub(super) fn douyin_progress(&self, cx: &mut Context<Self>) -> Div {
        let p = &self.features.entertainment;
        let indicator = if p.appending {
            ui::Loading::inline(p.progress_label())
        } else {
            ui::Loading::banner(p.progress_label(), &art::FLIGHT)
        };
        row()
            .flex_none()
            .child(div().min_w_0().flex_1().child(indicator))
            .child(self.cancel_douyin_button(cx))
    }

    pub(super) fn channel_tiles(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let mut tiles = row().w_full().gap(px(12.)).flex_none();
        for (i, &(name, hint, terms, color)) in CHANNELS.iter().enumerate() {
            let art_width = (width / 3. * 0.34).clamp(44., 104.);
            tiles = tiles.child(
                div()
                    .id(("dy-preset", i))
                    .debug_selector(move || format!("dy-preset-{i}"))
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .items_center()
                    .relative()
                    .h(px(if width >= 670. { 106. } else { 84. }))
                    .pl(px(if width >= 670. { 17. } else { 10. }))
                    .pr(px(6.))
                    .aria_label(format!("选择{name}频道"))
                    .cursor_pointer()
                    .rounded(px(14.))
                    .bg(linear_gradient(
                        112.,
                        linear_color_stop(tint(color), 0.),
                        linear_color_stop(surface_color().blend(rgb(color).opacity(0.08)), 1.),
                    ))
                    .border_1()
                    .border_color(rgb(color).opacity(0.32))
                    .hover(move |s| s.border_color(rgb(color)).bg(tint(color)))
                    .active(|s| s.opacity(0.82))
                    .child(
                        col()
                            .gap(px(5.))
                            .flex_1()
                            .child(heading(name).text_size(px(if width < 600. {
                                14.
                            } else {
                                16.
                            })))
                            .when(width > 500., |s| {
                                s.child(muted(hint).truncate().text_size(px(12.)))
                            }),
                    )
                    .when(width >= 470., |s| {
                        s.child(
                            art::CHANNELS[i]
                                .image()
                                .w(px(art_width))
                                .h(px(art_width * 0.92))
                                .flex_none(),
                        )
                    })
                    .on_click(cx.listener(move |a, _, _, c| {
                        a.features.forms.douyin_query = terms.into();
                        a.features.entertainment.stop();
                        a.features.entertainment.suggestions.clear();
                        a.show_entertainment(Tab::Channels, c);
                    })),
            );
        }
        tiles
    }

    fn douyin_cover(&self, width: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let p = &self.features.entertainment;
        let account = p.source == Source::Account && p.profile().web.is_some();
        let tall = width >= 710. && self.frame(window).height > 550.;
        let illustration_width = (width * 0.45).min(if tall { 430. } else { 316. });
        let mut action = ui::command_button("dy-start", false)
            .h(px(34.))
            .px(px(12.))
            .rounded(px(9.))
            .gap(px(6.))
            .bg(rgb(0xebfffa))
            .text_color(rgb(0x102930))
            .child(kit_icon(
                if account { "refresh-cw" } else { "sparkles" },
                16.,
                rgb(0x102930),
            ))
            .child(if account {
                "抖音推荐"
            } else {
                "青野推荐"
            })
            .disabled(p.task.is_some());
        action = action.on_click(cx.listener(|a, _, _, c| a.recommend_douyin(c)));
        row()
            .relative()
            .w_full()
            .flex_none()
            .overflow_hidden()
            .rounded(px(17.))
            .h(px(if tall { 200. } else { 158. }))
            .debug_selector(|| "dy-cover".into())
            .bg(linear_gradient(
                108.,
                linear_color_stop(rgb(0x202039), 0.),
                linear_color_stop(rgb(0x493d85), 1.),
            ))
            .pl(px(if tall { 30. } else { 18. }))
            .child(
                col()
                    .gap(px(if tall { 12. } else { 7. }))
                    .flex_1()
                    .text_color(rgb(0xffffff))
                    .child(
                        div()
                            .text_size(px(if tall { 27. } else { 21. }))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .child(if account {
                                "看看今天的推荐"
                            } else {
                                "下一条，先看再选"
                            }),
                    )
                    .child(
                        muted(if account {
                            "按当前抖音号获取官网推荐，应用本机过滤规则。"
                        } else {
                            "从精选和导入的视频开始，按你的偏好推荐。"
                        })
                        .text_size(px(if width < 650. { 12. } else { 13. }))
                        .text_color(rgb(0xd9daf7)),
                    )
                    .child(row().mt(px(4.)).child(action).when(width > 570., |s| {
                        s.child(
                            ui::command_button("dy-hero-link", false)
                                .ghost()
                                .gap(px(5.))
                                .text_color(rgb(0xe8e9ff))
                                .child(kit_icon("link", 16., rgb(0xe8e9ff)))
                                .child("添加链接")
                                .on_click(cx.listener(|a, _, _, c| a.show_link_input(c))),
                        )
                    })),
            )
            .when(width > 460., |s| {
                s.child(
                    art::PLAYER
                        .image()
                        .w(px(illustration_width))
                        .h_full()
                        .flex_none()
                        .with_animation(
                            "dy-player-art",
                            ui::ease(motion::SETTLE, motion::enabled(window, cx)),
                            |s, t| s.relative().top(px((1. - t) * 10.)),
                        ),
                )
            })
    }

    fn show_link_input(&mut self, cx: &mut Context<Self>) {
        self.features.entertainment.adding_link = true;
        self.features.active_input = Some(InputId::DouyinLink);
        cx.notify();
    }

    fn douyin_home(&self, width: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let p = &self.features.entertainment;
        let list = &p.playback;
        let rules = p.profile().active_rules();
        let remaining = list.queue.remaining();
        let visible = list.queue.visible(&rules).count();
        let hidden = remaining - visible;
        let account = p.source == Source::Account && p.profile().web.is_some();
        let mut view = col()
            .gap(px(16.))
            .when(list.has_list(), |s| s.flex_1().min_h_0().gap(px(10.)))
            .when(!list.has_list(), |s| s.flex_none());
        if !list.has_list() && list.source.is_empty() {
            view = view.child(self.douyin_cover(width, window, cx));
        }
        if p.adding_link {
            view = view.child(
                col()
                    .gap(px(4.))
                    .child(
                        row()
                            .child(div().min_w_0().flex_1().child(self.input_box(
                                InputId::DouyinLink,
                                "抖音视频原链接，空格后可附标题",
                                cx,
                            )))
                            .child(
                                self.icon_action(
                                    "dy-add-link",
                                    "plus",
                                    "加入清单",
                                    true,
                                    cx,
                                    Self::add_douyin_link,
                                )
                                .disabled(p.task.is_some()),
                            )
                            .child(
                                mini(
                                    "dy-paste-links",
                                    "clipboard-paste",
                                    "从剪贴板批量导入，每行一条",
                                )
                                .disabled(p.task.is_some())
                                .on_click(cx.listener(|a, _, _, c| a.paste_douyin_links(c))),
                            )
                            .child(
                                mini("dy-hide-link", "x", "收起输入框").on_click(cx.listener(
                                    |a, _, _, c| {
                                        a.features.entertainment.adding_link = false;
                                        c.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        muted(
                            "原链接后可附标题。点击粘贴图标可按行批量导入，本机保留最近 500 条。",
                        )
                        .text_size(px(12.)),
                    ),
            );
        }
        if !list.has_list() {
            view = view
                .child(
                    row()
                        .child(heading("发现频道"))
                        .child(div().flex_1())
                        .child(
                            self.icon_action(
                                "dy-custom",
                                "search",
                                "自定义搜索",
                                false,
                                cx,
                                |a, c| a.show_entertainment(Tab::Channels, c),
                            )
                            .ghost(),
                        ),
                )
                .child(self.channel_tiles(width, cx));
        }
        let mut controls = row()
            .flex_wrap()
            .child(heading(if remaining > 0 {
                format!("待看清单  ·  {remaining}")
            } else {
                "待看清单".into()
            }))
            .child(div().flex_1())
            .when(remaining > 0 || !list.source.is_empty(), |s| {
                s.child(
                    self.icon_action(
                        "dy-refresh",
                        "refresh-cw",
                        if account {
                            "抖音推荐"
                        } else {
                            "换一批推荐"
                        },
                        false,
                        cx,
                        Self::recommend_douyin,
                    )
                    .ghost()
                    .disabled(p.task.is_some()),
                )
            });
        if width <= 570. || !list.source.is_empty() {
            controls = controls.child(
                self.icon_action(
                    "dy-link-button",
                    "link",
                    "添加链接",
                    false,
                    cx,
                    |a, c| a.show_link_input(c),
                )
                .ghost(),
            );
        }
        view = view.child(
            controls.child(
                self.icon_action(
                    "dy-rule-status",
                    "shield-check",
                    if p.profile().enabled {
                        "自动跳过已开启"
                    } else {
                        "设置过滤规则"
                    },
                    false,
                    cx,
                    |a, c| a.show_entertainment(Tab::Rules, c),
                )
                .ghost(),
            ),
        );
        if !list.has_list() {
            return view.child(muted(if list.source.is_empty() {
                "还没有待看视频。选择一个频道，或添加原视频链接。"
            } else {
                "清单已空，可以重新获取推荐或搜索其他内容。"
            }));
        }
        if remaining > 0 {
            let upcoming = list.queue.preview(&rules);
            let headline = upcoming
                .map(title)
                .unwrap_or_else(|| "余下的视频均命中拦截规则".into());
            let info = if hidden > 0 {
                format!("预计跳过 {hidden} 条  ·  {}", list.source)
            } else {
                list.source.clone()
            };
            view = view.child(
                row()
                    .rounded(px(13.))
                    .bg(tint(0x5ecdc0))
                    .p(px(14.))
                    .gap(px(12.))
                    .child(kit_icon("circle-play", 25., success_text_color()))
                    .child(
                        col()
                            .flex_1()
                            .gap(px(3.))
                            .child(muted(format!("下一条  /  {info}")).truncate())
                            .child(heading(headline).with_animation(
                                format!("dy-next-title-{}", upcoming.map_or("skip", |v| &v.id)),
                                ui::ease(motion::REVEAL, motion::enabled(window, cx)),
                                |s, t| s.opacity(0.5 + t * 0.5).relative().top(px(4. * (1. - t))),
                            )),
                    )
                    .child(self.icon_action(
                        "dy-advance",
                        "skip-forward",
                        if visible == 0 {
                            "全部跳过"
                        } else {
                            "打开下一条"
                        },
                        true,
                        cx,
                        Self::advance_douyin,
                    )),
            );
        }
        let filtered = p.profile().enabled;
        let previews = if filtered {
            list.previews.len().min(1)
        } else {
            list.previews.len()
        };
        let count = visible + previews;
        let rows = uniform_list(
            "dy-videos",
            count + 1,
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                let list = &app.features.entertainment.playback;
                let mut videos = list.queue.visible(&rules).skip(range.start);
                range
                    .map(|i| {
                        let item = if i < visible {
                            videos
                                .next()
                                .map(|v| app.video_row(v, cx))
                                .unwrap_or_else(div)
                        } else if i < count {
                            if filtered {
                                muted("过滤已开启，隐藏了无链接的预览。")
                            } else {
                                col()
                                    .gap(px(3.))
                                    .justify_center()
                                    .child(muted("仅供预览 · 官网未显示作品链接"))
                                    .child(
                                        heading(list.previews[i - visible].clone())
                                            .text_size(px(14.)),
                                    )
                            }
                        } else {
                            app.douyin_tail(cx)
                        };
                        item.h(px(VIDEO_HEIGHT)).w_full().overflow_hidden()
                    })
                    .collect()
            }),
        )
        .track_scroll(&list.scroll)
        .on_scroll(cx.listener(|a, event: &ScrollEvent, w, c| {
            if event.delta.pixel_delta(w.line_height()).y < px(0.) {
                a.maybe_more_douyin(c);
            }
        }))
        .flex_1()
        .min_h_0()
        .w_full();
        view = view.child(
            div()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .flex()
                .debug_selector(|| "dy-list".into())
                .child(rows),
        );
        if p.appending {
            view = view.child(
                self.douyin_progress(cx)
                    .debug_selector(|| "dy-more-loading".into()),
            );
        }
        view
    }

    fn douyin_tail(&self, cx: &mut Context<Self>) -> Div {
        let p = &self.features.entertainment;
        let base = row()
            .justify_center()
            .debug_selector(|| "dy-list-end".into());
        if p.task.is_some() {
            return base;
        }
        if let Some(reason) = &p.playback.more_error {
            base.child(muted(reason.clone()).text_color(danger_text()).flex_1())
                .child(self.icon_action(
                    "dy-retry-more",
                    "refresh-cw",
                    "重试",
                    false,
                    cx,
                    Self::more_douyin,
                ))
        } else if p.playback.next.is_some() {
            base.child(
                self.icon_action(
                    "dy-more",
                    "chevrons-down",
                    "加载更多",
                    false,
                    cx,
                    Self::more_douyin,
                )
                .ghost(),
            )
        } else {
            base.child(muted("没有更多视频了"))
        }
    }

    pub(super) fn maybe_more_douyin(&mut self, cx: &mut Context<Self>) {
        let list = &self.features.entertainment.playback;
        let scroll = list.scroll.0.borrow().base_handle.clone();
        if list.more_error.is_none()
            && scroll.max_offset().y + scroll.offset().y <= px(VIDEO_HEIGHT * 3.)
        {
            self.more_douyin(cx);
        }
    }

    fn video_row(&self, video: &Video, cx: &mut Context<Self>) -> Div {
        let url = video.url();
        let video = (*video).clone();
        let p = &self.features.entertainment;
        let feedback = p.profile().discovery.preference(&video.id);
        let rate = |kind: Preference, cx: &mut Context<Self>| {
            let (icon, label) = match kind {
                Preference::More => ("thumbs-up", "多看这类内容"),
                Preference::Less => ("thumbs-down", "少看这类内容"),
            };
            let selected = feedback == Some(kind);
            let v = video.clone();
            mini(
                format!("dy-{icon}-{}", v.id),
                icon,
                if selected { "撤销反馈" } else { label },
            )
            .when(selected, |b| {
                b.bg(tint(if kind == Preference::More {
                    0x4bc4a9
                } else {
                    0xfa8989
                }))
            })
            .on_click(cx.listener(move |a, _, _, c| a.rate_douyin(&v, kind, c)))
        };
        let mut info = video.keywords.clone();
        if !video.author.is_empty() {
            info.insert(0, video.author.clone());
        }
        if let Some(likes) = video.likes {
            info.push(format!("{likes} 赞"));
        }
        if let Some(timestamp) = video
            .published_at
            .and_then(|t| chrono::DateTime::from_timestamp(t as i64, 0))
        {
            info.push(
                timestamp
                    .with_timezone(&chrono::Local)
                    .format("%Y-%m-%d")
                    .to_string(),
            );
        }
        row()
            .border_b_1()
            .border_color(border_soft())
            .py(px(9.))
            .child(
                col()
                    .flex_1()
                    .gap(px(3.))
                    .child(heading(title(&video)).text_size(px(14.)))
                    .child(
                        muted(if info.is_empty() {
                            url.clone()
                        } else {
                            info.join("  ·  ")
                        })
                        .truncate()
                        .text_size(px(12.)),
                    ),
            )
            .child(rate(Preference::More, cx))
            .child(rate(Preference::Less, cx))
            .child(copy_link(format!("dy-copy-{}", video.id), url.clone()))
            .child(
                mini(
                    format!("dy-view-{}", video.id),
                    "external-link",
                    "打开原视频",
                )
                .on_click(cx.listener(move |a, _, _, c| a.open_douyin_video(&video, c))),
            )
    }
}
