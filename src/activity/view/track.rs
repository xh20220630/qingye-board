use super::*;
use crate::{
    activity::{
        app::Format,
        model::{Action, Category, Node, Session, Status, duration},
        report::markdown,
        worker::Progress,
    },
    ui::workspace as ws,
};
use std::sync::Arc;

pub(super) fn category_color(category: Category) -> Rgba {
    tone(match category {
        Category::Browsing => 0,
        Category::Documents => 3,
        Category::Development => 1,
        Category::Communication => 4,
        Category::Creation => 2,
        Category::Media => 5,
        Category::Timeline => 2,
        _ => return fg_secondary(),
    })
}

pub(super) fn icon(node: &Node) -> &'static str {
    match node.activity.action {
        Action::Operation | Action::Event => "mouse-pointer-click",
        Action::Site => "globe",
        Action::Document => "file-text",
        Action::Workspace => "folder-code",
        Action::ContentChanged => "monitor-dot",
        Action::ProjectStarted => "rocket",
        Action::Idle => "moon",
        Action::Mark => "bookmark",
        Action::Pause => "pause",
        Action::Return | Action::Resume => "play",
        Action::App => "app-window",
    }
}

fn ribbon(session: &Session, selected: Option<usize>, progress: Option<Progress>) -> Div {
    let total = progress.map_or(session.elapsed_ms, |p| p.elapsed_ms).max(1) as f32;
    let marks = session
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(index, n)| {
            let point = !n.activity.action.foreground();
            let (length, _) = Progress::metrics(n, progress);
            (length > 0 || point).then(|| {
                let color = if point {
                    tone(2)
                } else {
                    category_color(n.activity.category)
                };
                (
                    n.offset_ms as f32 / total,
                    length as f32 / total,
                    color,
                    point,
                    selected == Some(index),
                )
            })
        })
        .collect::<Vec<_>>();
    row().w_full().flex_none().h(px(13.)).mb(px(3.)).child(
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let width = bounds.size.width.as_f32();
                let paint = |x: f32, y: f32, w: f32, h: f32, color: Rgba, window: &mut Window| {
                    let rect = Bounds::new(
                        point(bounds.left() + px(x), bounds.top() + px(y)),
                        size(px(w), px(h)),
                    );
                    window.paint_quad(fill(rect, color).corner_radii(px(2.)));
                };
                paint(0., 3., width, 6., fg_muted().opacity(0.13), window);
                for &(x, len, color, point, focus) in &marks {
                    if point {
                        continue;
                    }
                    let w = (width * len - 1.).max(1.5).min(width);
                    paint(
                        (x * width).min(width - w),
                        if focus { 1. } else { 3. },
                        w,
                        if focus { 10. } else { 6. },
                        color.opacity(if focus { 1. } else { 0.68 }),
                        window,
                    );
                }
                for &(x, _, color, point, _) in &marks {
                    if point {
                        paint((x * width).min(width - 2.), 0., 2., 12., color, window);
                    }
                }
            },
        )
        .size_full(),
    )
}

impl Journal {
    fn progress(&self) -> Option<Progress> {
        self.live
            .as_ref()
            .filter(|_| self.selected.is_none())
            .and_then(|w| w.progress)
    }

    pub(super) fn empty_track(&self, profile: bool, cx: &mut Context<Self>) -> AnyElement {
        let recording = self.live.is_some();
        let (title, help) = if self.load_error {
            (
                "无法打开本机记录",
                "请检查当前 Windows 账户和目录读取权限，重试不会覆盖原文件。",
            )
        } else if profile {
            (
                "还没有可统计的足迹",
                "保存记录后，这里会显示常用应用、网站、项目和活跃时段。",
            )
        } else if recording {
            (
                "等待第一个节点",
                "照常使用电脑，稳定的上下文变化会自动出现在这里。\n需要特别记下某一刻时，可点置顶栏的书签。",
            )
        } else {
            (
                "还没有足迹",
                "点击「开始记录」后照常使用电脑。\n窗口和内容变化会按发生顺序留下关键节点。",
            )
        };
        let art = ui::art::ACTIVITY.image().size_full();
        column()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .px(px(24.))
            .child(
                div()
                    .w(px(300.))
                    .max_w_full()
                    .h(px(156.))
                    .min_h(px(65.))
                    .child(art),
            )
            .child(heading(title).text_size(px(23.)))
            .child(
                note(help)
                    .max_w(px(390.))
                    .text_center()
                    .line_height(px(22.)),
            )
            .child(row().mt(px(8.)).child(if self.load_error {
                action("retry-load", "refresh-cw", "重试", false)
                    .on_click(cx.listener(|app, _, _, cx| app.load(cx)))
            } else if profile {
                action("back-to-track", "route", "查看时间线", false).on_click(cx.listener(
                    |app, _, window, cx| {
                        app.change_page(Page::Track, cx);
                        window.focus(&app.focus, cx);
                    },
                ))
            } else {
                action(
                    "how-it-works",
                    "info",
                    if self.information {
                        "收起说明"
                    } else {
                        "了解记录方式"
                    },
                    false,
                )
                .on_click(cx.listener(|app, _, window, cx| {
                    app.information = !app.information;
                    window.focus(&app.focus, cx);
                    cx.notify();
                }))
            }))
            .pb(px(25.))
            .into_any_element()
    }

    fn side_item(&self, session: &Session, current: bool, cx: &mut Context<Self>) -> AnyElement {
        let id = (!current).then(|| session.id.clone());
        let active = self.selected == id;
        let date = session.start().format("%m 月 %d 日　%H:%M").to_string();
        let name = if current {
            if self.live.is_some() {
                "本次记录"
            } else {
                "尚未保存"
            }
            .to_owned()
        } else {
            date
        };
        let extra = if current {
            self.progress_delta(session)
        } else {
            0
        };
        let sub = if session.status == Status::Interrupted {
            format!("意外中断 · {} 个节点", session.nodes.len())
        } else {
            format!(
                "{} 个节点 · {}",
                session.nodes.len(),
                duration(session.focus_ms() + extra)
            )
        };
        ws::item(format!("session-{}", session.id), active)
            .role(gpui::accesskit::Role::Button)
            .aria_label(format!("{name}，{sub}"))
            .focusable()
            .tab_stop(true)
            .focus_visible(|s| s.bg(picked_color()).border_1().border_color(accent_ink()))
            .w_full()
            .h(px(68.))
            .px(px(11.))
            .child(
                column()
                    .flex_1()
                    .gap(px(5.))
                    .child(label(name).text_size(px(13.)))
                    .child(muted(sub)),
            )
            .when(current, |s| {
                s.child(div().size(px(7.)).rounded_full().bg(
                    if self.live.as_ref().is_some_and(|w| w.paused()) {
                        warning_text()
                    } else {
                        danger_text()
                    },
                ))
            })
            .on_click(cx.listener(move |app, _, window, cx| {
                app.select(id.clone(), cx);
                window.focus(&app.focus, cx);
            }))
            .into_any_element()
    }

    fn history_list(&self, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let mut head = row()
            .w_full()
            .px(px(8.))
            .h(px(45.))
            .flex_none()
            .child(kit_icon("rotate-ccw-clock", 17., fg_secondary()))
            .child(label("记录历史"))
            .child(div().flex_1())
            .child(ws::count(self.history.sessions.len()));
        if narrow {
            head = head.child(
                mini("history-back", "x", "返回时间线").on_click(cx.listener(|app, _, _, cx| {
                    app.session_list = false;
                    cx.notify();
                })),
            );
        }
        let mut rail = column()
            .flex_none()
            .h_full()
            .bg(rail_color())
            .border_r_1()
            .border_color(border_soft())
            .pt(px(8.))
            .px(px(10.))
            .when(narrow, |s| s.w_full())
            .when(!narrow, |s| s.w(px(218.)))
            .child(head);
        if let Some(s) = self
            .live
            .as_ref()
            .map(|w| &w.snapshot)
            .or(self.unsaved.as_ref())
        {
            rail = rail.child(self.side_item(s, true, cx));
        }
        rail.child(
            uniform_list(
                "recordings",
                self.history.sessions.len(),
                cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|i| app.side_item(&app.history.sessions[i], false, cx))
                        .collect()
                }),
            )
            .flex_1()
            .min_h_0()
            .w_full(),
        )
        .into_any_element()
    }

    fn node_row(&self, session: &Session, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let node = &session.nodes[index];
        let a = &node.activity;
        let instant = session.at(node.offset_ms);
        let time = instant.format("%H:%M:%S").to_string();
        let next_day = instant.date_naive() != session.start().date_naive();
        let selected = self.selected_node == Some(index);
        let color = category_color(a.category);
        let (length, changes) = Progress::metrics(node, self.progress());
        let mut detail = if a.app.is_empty() || a.app == a.subject() {
            a.source.label().into()
        } else {
            format!("{} · {}", a.app, a.source.label())
        };
        if changes > 0 {
            detail.push_str(&format!(" · 画面变化 {changes} 次"));
        }
        if let Some(site) = &a.domain
            && a.title.is_some()
        {
            detail = format!("{} · {site}", a.app);
        }
        if let Some(text) = a.visible_text.first() {
            detail.push_str(&format!(" · {text}"));
        }
        let name = a.description();
        div()
            .h(px(68.))
            .w_full()
            .px(px(10.))
            .child(
                ws::item(("node", index), selected)
                    .w_full()
                    .h_full()
                    .gap(px(13.))
                    .role(gpui::accesskit::Role::Button)
                    .aria_label(format!("{time}，{name}，{detail}"))
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(|s| s.bg(picked_color()).border_1().border_color(accent_ink()))
                    .child(
                        column()
                            .w(px(64.))
                            .flex_none()
                            .when(next_day, |s| {
                                s.child(
                                    muted(instant.format("%m-%d").to_string()).font_family(MONO),
                                )
                            })
                            .child(muted(time).font_family(MONO).text_size(px(13.))),
                    )
                    .child(
                        row()
                            .relative()
                            .w(px(34.))
                            .h_full()
                            .justify_center()
                            .flex_none()
                            .child(
                                div()
                                    .absolute()
                                    .top(px(if index == 0 { 34. } else { 0. }))
                                    .bottom(px(if index + 1 == session.nodes.len() {
                                        34.
                                    } else {
                                        0.
                                    }))
                                    .w(px(1.))
                                    .bg(border()),
                            )
                            .child(
                                row()
                                    .size(px(32.))
                                    .rounded_full()
                                    .justify_center()
                                    .bg(surface_color().blend(color.opacity(0.11)))
                                    .child(kit_icon(icon(node), 17., color)),
                            ),
                    )
                    .child(
                        column()
                            .flex_1()
                            .gap(px(4.))
                            .child(label(name))
                            .child(muted(detail)),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(color)
                            .child(a.category.label())
                            .flex_none(),
                    )
                    .child(
                        muted(if length > 0 {
                            duration(length)
                        } else {
                            String::new()
                        })
                        .w(px(92.))
                        .flex_none()
                        .text_right(),
                    )
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.selected_node = (!selected).then_some(index);
                        window.focus(&app.focus, cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn node_detail(&self, node: &Node, cx: &mut Context<Self>) -> AnyElement {
        let mut tags = row().flex_wrap().w_full().gap(px(6.));
        for (i, tag) in node.tags.iter().enumerate() {
            let key = tag.clone();
            tags = tags.child(
                ui::command_button(("jump-tag", i), false)
                    .h(px(28.))
                    .max_w(px(245.))
                    .flex_none()
                    .accessibility_label(format!("查看标签 {tag}"))
                    .tooltip(key.clone())
                    .child(muted(key.clone()).text_color(fg_color()))
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.page = Page::Profile;
                        app.tag = Some(key.clone());
                        window.focus(&app.focus, cx);
                        cx.notify();
                    })),
            );
        }
        column()
            .flex_none()
            .py(px(10.))
            .px(px(18.))
            .gap(px(7.))
            .bg(rail_color())
            .border_t_1()
            .border_color(border_soft())
            .child(
                row()
                    .child(muted(format!("节点 {:02}", node.seq)))
                    .child(
                        muted(node.activity.description())
                            .flex_1()
                            .text_color(fg_color()),
                    )
                    .child(mini("hide-node", "x", "关闭节点详情").on_click(cx.listener(
                        |app, _, _, cx| {
                            app.selected_node = None;
                            cx.notify();
                        },
                    ))),
            )
            .when_some(node.activity.location.clone(), |s, text| {
                s.child(muted(text))
            })
            .when(!node.activity.visible_text.is_empty(), |s| {
                s.child(
                    muted(format!(
                        "画面线索　{}",
                        node.activity.visible_text.join(" · ")
                    ))
                    .id("screen-clue")
                    .tooltip({
                        let text = node.activity.visible_text.join("\n");
                        move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(text.clone()).build(window, cx)
                        }
                    }),
                )
            })
            .child(
                div()
                    .id("node-tags")
                    .max_h(px(68.))
                    .overflow_y_scroll()
                    .child(tags),
            )
            .into_any_element()
    }

    fn progress_delta(&self, session: &Session) -> u64 {
        self.live
            .as_ref()
            .filter(|w| w.snapshot.id == session.id)
            .and_then(|w| w.progress)
            .map_or(0, |p| {
                p.duration_ms
                    .saturating_sub(session.nodes[p.seq - 1].duration_ms)
            })
    }

    fn session_header(&self, session: &Session, narrow: bool, cx: &mut Context<Self>) -> Div {
        let title = session
            .start()
            .format("%Y 年 %m 月 %d 日  %H:%M")
            .to_string();
        let extra = self.progress_delta(session);
        let total = format!(
            "{} 个节点 · {} · {}",
            session.nodes.len(),
            duration(session.focus_ms() + extra),
            session.device.label()
        );
        let mut bar = row().px(px(19.)).h(px(74.)).flex_none();
        if narrow {
            bar = bar.child(
                action("show-history", "rotate-ccw-clock", "历史", false).on_click(cx.listener(
                    |app, _, _, cx| {
                        app.session_list = true;
                        cx.notify();
                    },
                )),
            );
        }
        if self.deleting {
            return bar
                .child(
                    column()
                        .flex_1()
                        .gap(px(4.))
                        .child(label(format!("删除 {title} 的记录？")).text_color(danger_text()))
                        .child(muted("同步更新画像和预测，无法撤销。导出文件不受影响。")),
                )
                .child(
                    action("cancel-delete", "x", "取消", false).on_click(cx.listener(
                        |app, _, _, cx| {
                            app.deleting = false;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    action("confirm-delete", "trash", "确认删除", true)
                        .on_click(cx.listener(|app, _, _, cx| app.delete(cx))),
                );
        }
        let exporting = self.busy.is_some();
        let recording = self.live.is_some() && self.selected.is_none();
        bar = bar.child(
            column()
                .flex_1()
                .gap(px(4.))
                .child(
                    label(if recording {
                        "本次记录".into()
                    } else {
                        title
                    })
                    .text_size(px(17.)),
                )
                .child(muted(total)),
        );
        if !recording {
            bar = bar
                .child(
                    action(
                        "toggle-md",
                        if self.summary { "list" } else { "file-text" },
                        if self.summary {
                            "看时间线"
                        } else {
                            "看摘要"
                        },
                        false,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.summary = !app.summary;
                        cx.notify();
                    })),
                )
                .child(
                    action("export-json", "file-braces", "JSON", false)
                        .disabled(exporting)
                        .tooltip("导出本次记录为明文 JSON")
                        .on_click(cx.listener(|app, _, _, cx| app.export(Format::Json, cx))),
                )
                .child(
                    action("export-md", "file-down", "导出 MD", false)
                        .disabled(exporting)
                        .tooltip("导出按原顺序压缩的 Markdown")
                        .on_click(cx.listener(|app, _, _, cx| app.export(Format::Markdown, cx))),
                );
        }
        if self.live.is_none() && self.unsaved.is_none() {
            bar = bar.child(
                action("delete-session", "trash", "删除", false)
                    .ghost()
                    .disabled(!self.can_start())
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.deleting = true;
                        cx.notify();
                    })),
            );
        }
        bar
    }

    fn session_body(&self, session: Arc<Session>, narrow: bool, cx: &mut Context<Self>) -> Div {
        let mut body = column()
            .flex_1()
            .child(self.session_header(&session, narrow, cx))
            .child(div().px(px(20.)).flex_none().child(ribbon(
                &session,
                self.selected_node,
                self.progress(),
            )));
        if self.summary {
            let text = markdown(&session);
            return body.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .id("summary")
                    .overflow_y_scroll()
                    .p(px(20.))
                    .child(ws::code_block().child(text)),
            );
        }
        if session.nodes.is_empty() {
            return body.child(self.empty_track(false, cx));
        }
        let list = uniform_list(
            "time-nodes",
            session.nodes.len(),
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                let Some(nodes) = app.current() else {
                    return vec![];
                };
                range
                    .take_while(|i| *i < nodes.nodes.len())
                    .map(|i| app.node_row(nodes, i, cx))
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0()
        .w_full();
        body = body.child(list);
        if let Some(node) = self
            .selected_node
            .and_then(|index| session.nodes.get(index))
        {
            body = body.child(self.node_detail(node, cx));
        }
        body
    }

    pub(super) fn track(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(session) = self.current() else {
            return self.empty_track(false, cx);
        };
        let narrow = width < 900.;
        if narrow && self.session_list {
            return self.history_list(true, cx);
        }
        row()
            .flex_1()
            .min_h_0()
            .gap_0()
            .items_stretch()
            .when(!narrow, |s| s.child(self.history_list(false, cx)))
            .child(self.session_body(session.clone(), narrow, cx))
            .into_any_element()
    }
}
