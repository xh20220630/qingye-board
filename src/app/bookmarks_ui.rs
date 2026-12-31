mod bar;
mod icons;
mod import;

use super::{GxboardApp, Route, state::InputId};
use crate::{
    bookmarks::{
        self, Bookmark, Change,
        library::{Item, Library, Row},
    },
    theme::*,
    ui::{self, kit_icon, mini, workspace as ws},
};
use gpui::{prelude::*, *};
use gpui_component::Disableable;

#[derive(Default)]
pub(super) struct Panel {
    pub(super) entries: Option<Vec<Bookmark>>,
    library: Library,
    toggled: std::collections::HashSet<Vec<String>>,
    pub(super) load_error: Option<&'static str>,
    busy: bool,
    removing: Option<String>,
    importer: Option<import::ImportSession>,
    request: u64,
    skill_panel: bool,
    installing: bool,
    opening: bool,
    bar: Option<AnyWindowHandle>,
}

enum Source {
    Load,
    Manual,
    Remove,
    Import(usize),
    Bar(WeakEntity<bar::Bar>),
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

fn title(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(px(14.))
        .font_weight(WEIGHT_MEDIUM)
        .text_color(fg_color())
        .child(text.into())
}

fn empty(name: &'static str, detail: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .items_center()
        .justify_center()
        .child(ws::empty(&ui::art::FOLDER, name, detail))
}

impl GxboardApp {
    pub(super) fn load_bookmarks(&mut self, cx: &mut Context<Self>) {
        if self.bookmarks.entries.is_none() && !self.bookmarks.busy {
            self.update_bookmarks(Change::Load, Source::Load, cx);
        }
    }

    fn update_bookmarks(&mut self, change: Change, source: Source, cx: &mut Context<Self>) {
        if self.bookmarks.busy {
            if let Source::Bar(bar) = source {
                let _ = bar.update(cx, |bar, cx| bar.finish("正在保存，请重试", false, cx));
            }
            return;
        }
        self.bookmarks.busy = true;
        self.bookmarks.removing = None;
        cx.notify();
        let task = cx.background_spawn(async move { bookmarks::apply(change) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, move |app, cx| {
                app.bookmarks.busy = false;
                let (message, ok) = match result {
                    Ok(snapshot) => {
                        let n = snapshot.changed;
                        app.bookmarks.library = Library::new(&snapshot.entries);
                        app.bookmarks.entries = Some(snapshot.entries);
                        app.bookmarks.load_error = None;
                        let text = match source {
                            Source::Load => String::new(),
                            Source::Remove => "已从青野移除书签".to_string(),
                            Source::Import(count) => {
                                app.end_import(cx);
                                app.features.forms.bookmark_search.clear();
                                format!(
                                    "已导入 {n} 条书签，跳过 {} 条重复链接",
                                    count.saturating_sub(n)
                                )
                            }
                            Source::Manual | Source::Bar(_) => {
                                if matches!(source, Source::Manual) {
                                    app.features.forms.bookmark_search.clear();
                                }
                                if n == 0 {
                                    "已在书签中"
                                } else {
                                    "已收藏"
                                }
                                .into()
                            }
                        };
                        (text, true)
                    }
                    Err(error) => {
                        if matches!(source, Source::Load) {
                            app.bookmarks.load_error = Some(error);
                        }
                        (error.to_string(), false)
                    }
                };
                if let Source::Bar(bar) = source {
                    let _ = bar.update(cx, |bar, cx| {
                        bar.finish(
                            if ok {
                                &message
                            } else {
                                "保存失败，请检查书签库"
                            },
                            ok,
                            cx,
                        )
                    });
                    if !ok {
                        app.set_toast(message, cx);
                    }
                } else if !message.is_empty() && !matches!(source, Source::Load) {
                    app.set_toast(message, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn save_bookmark_input(&mut self, cx: &mut Context<Self>) {
        if self.bookmarks.importer.is_some()
            || self.bookmarks.entries.is_none()
            || self.bookmarks.busy
        {
            return;
        }
        let Some(link) = Bookmark::new("", &self.features.forms.bookmark_search, "") else {
            self.set_toast("请粘贴完整的 http 或 https 网页地址", cx);
            return;
        };
        self.update_bookmarks(Change::Add(vec![link]), Source::Manual, cx);
    }

    fn install_bookmark_skill(&mut self, host: bookmarks::skill::Host, cx: &mut Context<Self>) {
        if self.bookmarks.installing {
            return;
        }
        self.bookmarks.installing = true;
        cx.notify();
        let task = cx.background_spawn(async move { host.install() });
        cx.spawn(async move |this, cx| {
            let message = task.await.unwrap_or_else(|e| e);
            let _ = this.update(cx, |app, cx| {
                app.bookmarks.installing = false;
                app.set_toast(format!("{} · {message}", host.label()), cx);
            });
        })
        .detach();
    }

    fn bookmark_skill_panel(&self, cx: &mut Context<Self>) -> Div {
        let mut actions = line().flex_wrap();
        for (index, host) in [
            bookmarks::skill::Host::Codex,
            bookmarks::skill::Host::Claude,
        ]
        .into_iter()
        .enumerate()
        {
            actions = actions.child(
                self.icon_action(
                    ("install-bookmark-skill", index),
                    "download",
                    format!("安装到 {}", host.label()),
                    false,
                    cx,
                    move |app, cx| app.install_bookmark_skill(host, cx),
                )
                .disabled(self.bookmarks.installing),
            );
        }
        let note = "安装到当前用户的技能目录，供所选助手跨项目使用。需要 PowerShell 7。仅在调用时读取书签，不复制书签库。";
        div()
            .flex()
            .flex_col()
            .flex_none()
            .min_w_0()
            .p(px(14.))
            .gap(px(7.))
            .bg(inset_color())
            .border_b_1()
            .border_color(border_soft())
            .child(title("全局技能 · qingye-bookmarks"))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(fg_secondary())
                    .child(note),
            )
            .child(actions)
            .child(caption(
                "试着说「参考我的青野书签里的 UI/UX 网站，设计一个工作台」",
            ))
    }

    pub(super) fn bookmarks_page(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let panel = &self.bookmarks;
        let shown = panel.bar.is_some();
        let toggle = ui::command_button("bookmark-toggle", !shown)
            .icon(gpui_component::Icon::default().path("icons/panel-top.svg"))
            .label(if shown {
                "关闭悬浮栏"
            } else {
                "开启悬浮栏"
            })
            .disabled(panel.opening || panel.entries.is_none())
            .on_click(cx.listener(|app, _, window, cx| app.toggle_bar(window, cx)));
        let count = panel.entries.as_ref().map_or(0, Vec::len);
        let header = ws::toolbar()
            .when(width >= 580., |s| {
                s.child(
                    line()
                        .pl(px(5.))
                        .flex_none()
                        .child(icons::bookmark(21.))
                        .child(
                            title("青野书签")
                                .text_size(px(16.))
                                .font_weight(WEIGHT_SEMIBOLD),
                        ),
                )
                .child(ws::count(count))
            })
            .child(div().flex_1())
            .when(shown && width >= 810., |s| {
                s.child(caption("悬浮栏已置顶").text_color(success_text_color()))
            })
            .child(if width >= 580. {
                self.icon_action(
                    "bookmark-skill",
                    "puzzle",
                    if panel.skill_panel {
                        "收起技能"
                    } else {
                        "全局技能"
                    },
                    false,
                    cx,
                    |app, cx| {
                        app.bookmarks.skill_panel = !app.bookmarks.skill_panel;
                        cx.notify();
                    },
                )
            } else {
                mini("bookmark-skill-icon", "puzzle", "全局技能").on_click(cx.listener(
                    |app, _, _, cx| {
                        app.bookmarks.skill_panel = !app.bookmarks.skill_panel;
                        cx.notify();
                    },
                ))
            })
            .child(
                self.icon_action(
                    "bookmark-import",
                    "download",
                    "导入书签",
                    false,
                    cx,
                    |app, cx| app.start_import(cx),
                )
                .disabled(panel.busy || panel.entries.is_none()),
            )
            .child(toggle);
        let mut page = ws::document().child(header).when(panel.skill_panel, |s| {
            s.child(self.bookmark_skill_panel(cx))
        });
        if let Some(entries) = &panel.entries {
            let query = self.features.forms.bookmark_search.trim().to_lowercase();
            let (rows, matches) = panel.library.rows(entries, &query, &panel.toggled);
            let filtering = !query.is_empty();
            let can_add = Bookmark::new("", &self.features.forms.bookmark_search, "").is_some();
            let n = rows.len();
            page = page.child(
                ws::toolbar()
                    .child(div().flex_1().min_w_0().child(self.input_box_enabled(
                        InputId::BookmarkSearch,
                        "搜索标题、网址或文件夹，也可粘贴网址收藏",
                        !panel.busy,
                        cx,
                    )))
                    .child(
                        self.icon_action(
                            "bookmark-add",
                            "star",
                            "收藏网址",
                            false,
                            cx,
                            |app, cx| app.save_bookmark_input(cx),
                        )
                        .disabled(!can_add || panel.busy),
                    ),
            );
            if n == 0 {
                let state = if can_add {
                    empty("收藏这个网址", "点击「收藏网址」或按回车保存到青野书签。")
                } else if !query.is_empty() {
                    empty("没有匹配的书签", "试试网页标题、域名或文件夹名称。")
                } else {
                    empty(
                        "在青野收藏网页",
                        "开启悬浮栏，切换到浏览器并点击「收藏此页」。也可以从 Chrome、Edge 导入已有书签。",
                    )
                };
                page = page.child(state);
            } else {
                page = page.child(
                    uniform_list(
                        "bookmark-list",
                        n,
                        cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                            range
                                .filter_map(|i| rows.get(i))
                                .filter_map(|row| match row.item {
                                    Item::Link(i) => {
                                        app.bookmarks.entries.as_ref()?.get(i).map(|b| {
                                            app.bookmark_row(i, b, row.depth, width, cx)
                                                .into_any_element()
                                        })
                                    }
                                    Item::Folder(i) => app.folder_row(i, row, filtering, cx),
                                })
                                .collect()
                        }),
                    )
                    .flex_1()
                    .min_h_0()
                    .w_full(),
                );
            }
            page = page.child(
                line()
                    .h(px(32.))
                    .flex_none()
                    .px(px(14.))
                    .border_t_1()
                    .border_color(border_soft())
                    .child(caption(if panel.busy {
                        "正在保存…".to_string()
                    } else {
                        format!("{matches} / {count} 条书签")
                    }))
                    .child(div().flex_1())
                    .child(caption(if shown {
                        "仅在点击收藏时读取当前网页"
                    } else {
                        "书签仅保存在本机"
                    })),
            );
        } else if let Some(error) = panel.load_error {
            page = page.child(empty("无法打开书签库", error)).child(
                line().justify_center().pb(px(18.)).child(
                    self.icon_action(
                        "bookmark-reload",
                        "refresh-cw",
                        "重新加载",
                        false,
                        cx,
                        |app, cx| app.load_bookmarks(cx),
                    )
                    .disabled(panel.busy),
                ),
            );
        } else {
            page = page.child(empty("正在加载书签", "正在读取本机书签库…"));
        }
        ws::split(true).child(page).into_any_element()
    }

    fn folder_row(
        &self,
        i: usize,
        row: &Row,
        filtering: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let folder = self.bookmarks.library.folders.get(i)?;
        let path = folder.path.clone();
        let root = folder.browser.is_some();
        let icon = if row.expanded {
            "chevron-down"
        } else {
            "chevron-right"
        };
        let line = line()
            .id(("library-folder", i))
            .debug_selector(move || format!("library-folder-{i}"))
            .w_full()
            .h(px(52.))
            .pl(px(14. + row.depth.min(8) as f32 * 20.))
            .pr(px(18.))
            .border_b_1()
            .border_color(border_soft())
            .when(root, |s| s.bg(inset_color()))
            .when(!filtering, |s| {
                s.cursor_pointer()
                    .hover(|s| s.bg(hover_fill()))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let toggled = &mut app.bookmarks.toggled;
                        if !toggled.remove(&path) {
                            toggled.insert(path.clone());
                        }
                        app.bookmarks.removing = None;
                        cx.notify();
                    }))
            })
            .child(kit_icon(icon, 15., fg_muted()))
            .child(if let Some(browser) = &folder.browser {
                icons::browser(browser, 23.).into_any_element()
            } else {
                icons::folder(row.expanded).into_any_element()
            })
            .child(
                title(folder.name.clone())
                    .flex_1()
                    .font_weight(WEIGHT_SEMIBOLD),
            )
            .child(caption(format!("{} 条书签", row.count)).flex_none());
        Some(line.into_any_element())
    }

    fn bookmark_row(
        &self,
        i: usize,
        b: &Bookmark,
        depth: usize,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = b.url.clone();
        let copy = b.url.clone();
        let remove = b.url.clone();
        let confirming = self.bookmarks.removing.as_ref() == Some(&b.url);
        let row = line()
            .debug_selector(move || format!("library-link-{i}"))
            .w_full()
            .h(px(52.))
            .pl(px(
                17. + depth.min(if width > 620. { 8 } else { 3 }) as f32 * 20.
            ))
            .pr(px(12.))
            .border_b_1()
            .border_color(border_soft())
            .hover(|s| s.bg(hover_fill()))
            .child(icons::site(b, 22.))
            .child(
                div()
                    .id(("bookmark-open", i))
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .flex_1()
                    .gap(px(1.))
                    .overflow_hidden()
                    .cursor_pointer()
                    .child(title(b.title.clone()).w_full().line_height(px(20.)))
                    .child(caption(b.url.clone()).w_full().line_height(px(17.)))
                    .on_click(move |_, _, cx| cx.open_url(&open)),
            );
        if confirming {
            row.child(self.icon_action(
                ("bookmark-cancel", i),
                "x",
                "取消",
                false,
                cx,
                |app, cx| {
                    app.bookmarks.removing = None;
                    cx.notify();
                },
            ))
            .child(
                self.icon_action(
                    ("bookmark-confirm", i),
                    "trash-2",
                    "确认移除",
                    false,
                    cx,
                    move |app, cx| {
                        app.update_bookmarks(Change::Remove(remove.clone()), Source::Remove, cx)
                    },
                )
                .disabled(self.bookmarks.busy),
            )
        } else {
            row.child(
                mini(("bookmark-ai", i), "sparkles", "引用到 AI 对话").on_click(cx.listener({
                    let link = b.clone();
                    move |app, _, _, cx| app.attach_bookmark(&link, cx)
                })),
            )
            .child(
                mini(("bookmark-copy", i), "copy", "复制网址").on_click(cx.listener(
                    move |app, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                        app.set_toast("已复制网址", cx);
                    },
                )),
            )
            .child(
                mini(("bookmark-go", i), "external-link", "在默认浏览器中打开").on_click({
                    let url = b.url.clone();
                    move |_, _, cx| cx.open_url(&url)
                }),
            )
            .child(
                mini(("bookmark-remove", i), "trash-2", "从青野书签移除")
                    .disabled(self.bookmarks.busy)
                    .on_click(cx.listener({
                        let url = b.url.clone();
                        move |app, _, _, cx| {
                            app.bookmarks.removing = Some(url.clone());
                            cx.notify();
                        }
                    })),
            )
        }
    }
}
