use super::*;
use crate::bookmarks::import::{Browser, Preview, Profile, discover};
use gpui_component::{
    Icon,
    dialog::{Dialog, DialogFooter},
};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashSet},
    ops::Range,
    rc::Rc,
};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Step {
    #[default]
    Browsers,
    Profiles,
    Links,
}

pub(super) type ImportSession = Rc<RefCell<Picker>>;

#[derive(Default)]
pub(super) struct Picker {
    step: Step,
    browsers: Vec<Browser>,
    chosen_browsers: BTreeSet<usize>,
    profiles: Vec<Profile>,
    chosen_profiles: BTreeSet<usize>,
    preview: Option<Preview>,
    selected: HashSet<usize>,
    loading: bool,
    error: Option<&'static str>,
}

enum Scan {
    Browsers(Vec<Browser>),
    Profiles(Vec<Profile>),
    Links(Result<Preview, &'static str>),
}

impl Picker {
    fn source_count(&self) -> usize {
        if self.step == Step::Browsers {
            self.browsers.len()
        } else {
            self.profiles.len()
        }
    }

    fn chosen_sources(&self) -> &BTreeSet<usize> {
        if self.step == Step::Browsers {
            &self.chosen_browsers
        } else {
            &self.chosen_profiles
        }
    }

    fn advance(&mut self) -> bool {
        self.step = match self.step {
            Step::Browsers if !self.chosen_browsers.is_empty() => Step::Profiles,
            Step::Profiles if !self.chosen_profiles.is_empty() => Step::Links,
            _ => return false,
        };
        true
    }

    fn back(&mut self) {
        match self.step {
            Step::Links => {
                self.step = Step::Profiles;
                self.preview = None;
                self.selected.clear();
            }
            Step::Profiles => {
                self.step = Step::Browsers;
                self.profiles.clear();
                self.chosen_profiles.clear();
            }
            Step::Browsers => {}
        }
        self.loading = false;
        self.error = None;
    }

    fn summary(&self) -> String {
        match self.step {
            Step::Browsers => "选择要导入的浏览器，可多选。仅检查本机默认目录。".into(),
            Step::Profiles => "选择个人资料，可多选。下一步会读取所选资料中的书签。".into(),
            Step::Links if self.chosen_profiles.len() == 1 => self
                .chosen_profiles
                .first()
                .and_then(|i| self.profiles.get(*i))
                .map(Profile::label)
                .unwrap_or_default(),
            Step::Links => format!("{} 份个人资料", self.chosen_profiles.len()),
        }
    }

    fn select(&mut self, items: impl Iterator<Item = usize>, on: bool) {
        for i in items {
            if on {
                self.selected.insert(i);
            } else {
                self.selected.remove(&i);
            }
        }
    }
}

fn import_steps(current: Step) -> Div {
    let mut steps = line().w_full().flex_none().gap(px(10.));
    for (index, label) in ["选择浏览器", "个人资料", "选择书签"]
        .into_iter()
        .enumerate()
    {
        let active = index == current as usize;
        let done = index < current as usize;
        if index != 0 {
            steps = steps.child(div().flex_1().h(px(1.)).bg(if active || done {
                primary_ring()
            } else {
                border()
            }));
        }
        let marker = line()
            .size(px(22.))
            .justify_center()
            .rounded_full()
            .text_size(px(12.))
            .when_else(
                active,
                |s| s.bg(accent_color()).text_color(on_accent()),
                |s| {
                    s.bg(if done { primary_soft() } else { inset_color() })
                        .text_color(fg_muted())
                },
            )
            .when_else(
                done,
                |s| s.child(kit_icon("check", 14., accent_color())),
                |s| s.child((index + 1).to_string()),
            );
        steps = steps.child(
            line()
                .gap(px(6.))
                .text_size(px(13.))
                .text_color(if active { fg_color() } else { fg_muted() })
                .when(active, |s| s.font_weight(WEIGHT_MEDIUM))
                .child(marker)
                .child(label),
        );
    }
    steps
}

fn existing(preview: &Preview, entries: &[Bookmark]) -> HashSet<usize> {
    let known: HashSet<_> = entries.iter().map(|b| &b.url).collect();
    preview
        .links
        .iter()
        .enumerate()
        .filter_map(|(i, b)| known.contains(&b.url).then_some(i))
        .collect()
}

impl GxboardApp {
    pub(in crate::app) fn importing_bookmarks(&self) -> bool {
        self.route == Route::Tools
            && self.features.toolbox.category == 3
            && self.bookmarks.importer.is_some()
    }

    pub(super) fn start_import(&mut self, cx: &mut Context<Self>) {
        self.bookmarks.importer = Some(Default::default());
        self.bookmarks.removing = None;
        self.scan_source(cx);
    }

    pub(in crate::app) fn end_import(&mut self, cx: &mut Context<Self>) {
        self.bookmarks.request += 1;
        self.bookmarks.importer = None;
        self.features.forms.bookmark_filter.clear();
        self.features.active_input = None;
        cx.notify();
    }

    pub(in crate::app) fn bookmark_back(&mut self, cx: &mut Context<Self>) -> bool {
        if self.route != Route::Tools
            || self.features.toolbox.category != 3
            || self.dialog.is_some()
        {
            return false;
        }
        if self.bookmarks.removing.take().is_some() {
            cx.notify();
            return true;
        }
        false
    }

    fn previous_source(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = &self.bookmarks.importer {
            self.bookmarks.request += 1;
            p.borrow_mut().back();
            self.features.forms.bookmark_filter.clear();
            self.features.active_input = None;
            cx.notify();
        }
    }

    fn scan_source(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = &self.bookmarks.importer else {
            return;
        };
        let mut picker = picker.borrow_mut();
        let step = picker.step;
        let browsers = picker
            .chosen_browsers
            .iter()
            .filter_map(|&i| picker.browsers.get(i).cloned())
            .collect::<Vec<_>>();
        let profiles = picker
            .chosen_profiles
            .iter()
            .filter_map(|&i| picker.profiles.get(i).cloned())
            .collect::<Vec<_>>();
        picker.loading = true;
        picker.error = None;
        self.bookmarks.request += 1;
        let request = self.bookmarks.request;
        self.features.active_input = None;
        self.features.forms.bookmark_filter.clear();
        cx.notify();
        let task = cx.background_spawn(async move {
            match step {
                Step::Browsers => Scan::Browsers(discover()),
                Step::Profiles => {
                    Scan::Profiles(browsers.into_iter().flat_map(|b| b.profiles()).collect())
                }
                Step::Links => Scan::Links(Preview::from_profiles(&profiles)),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, move |app, cx| {
                if request != app.bookmarks.request {
                    return;
                }
                let Some(picker) = &app.bookmarks.importer else {
                    return;
                };
                let mut picker = picker.borrow_mut();
                picker.loading = false;
                match result {
                    Scan::Browsers(items) => picker.browsers = items,
                    Scan::Profiles(items) => picker.profiles = items,
                    Scan::Links(Ok(preview)) => picker.preview = Some(preview),
                    Scan::Links(Err(error)) => picker.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn import_selected(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = &self.bookmarks.importer else {
            return;
        };
        let picker = picker.borrow();
        let Some(preview) = &picker.preview else {
            return;
        };
        let known = existing(
            preview,
            self.bookmarks.entries.as_deref().unwrap_or_default(),
        );
        let links: Vec<_> = preview
            .links
            .iter()
            .enumerate()
            .filter(|(i, _)| picker.selected.contains(i) && !known.contains(i))
            .map(|(_, b)| b.clone())
            .collect();
        drop(picker);
        if !links.is_empty() {
            let count = links.len();
            self.update_bookmarks(Change::Add(links), Source::Import(count), cx);
        }
    }

    pub(in crate::app) fn bookmark_import_body(&self) -> crate::app::dialogs::DialogBody {
        // 退场动画期间仍绘制这次选择，避免清空书签树或闪现下一次导入的内容。
        let picker = self.bookmarks.importer.clone().unwrap();
        Box::new(move |app, dialog, window, cx| app.import_dialog(dialog, &picker, window, cx))
    }

    fn import_dialog(
        &self,
        dialog: Dialog,
        session: &ImportSession,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let p = session.borrow();
        let busy = self.bookmarks.busy;
        let first = p.step == Step::Browsers;
        let links = p.step == Step::Links;
        let width = if links { 740. } else { 506. };
        let available = (window.viewport_size().height - px(254.)).max(px(180.));
        let owner = cx.weak_entity();
        let dialog = dialog
            .w(px(width))
            .overlay_closable(false)
            .close_button(false)
            .on_cancel(move |_, _, cx| {
                if busy {
                    return false;
                }
                if first {
                    return true;
                }
                let _ = owner.update(cx, |app, cx| app.previous_source(cx));
                false
            })
            .title(
                line()
                    .w_full()
                    .child(kit_icon("download", 18., fg_color()))
                    .child("导入书签")
                    .child(div().flex_1())
                    .child(
                        mini("close-bookmark-import", "x", "取消导入")
                            .disabled(busy)
                            .on_click(cx.listener(|app, _, _, cx| app.end_import(cx))),
                    ),
            )
            .child(import_steps(p.step));
        let mut footer = DialogFooter::new()
            .items_center()
            .child(
                self.dialog_action(
                    "bookmark-back",
                    if first { "取消" } else { "上一步" },
                    false,
                    cx,
                    move |app, cx| {
                        if first {
                            app.end_import(cx);
                        } else {
                            app.previous_source(cx);
                        }
                    },
                )
                .icon(Icon::default().path(if first {
                    "icons/x.svg"
                } else {
                    "icons/arrow-left.svg"
                }))
                .disabled(busy),
            )
            .child(div().flex_1());
        if p.loading {
            let message = match p.step {
                Step::Browsers => "正在查找本机浏览器…",
                Step::Profiles => "正在查找个人资料…",
                Step::Links => "正在读取书签…",
            };
            return dialog
                .child(
                    line()
                        .h(px(130.))
                        .justify_center()
                        .child(kit_icon("search", 16., fg_muted()))
                        .child(caption(message)),
                )
                .footer(footer);
        }
        let mut body = div().flex().flex_col().min_w_0().gap(px(10.));
        if let Some(preview) = p.preview.as_ref().filter(|v| !v.links.is_empty()) {
            let known = Rc::new(existing(
                preview,
                self.bookmarks.entries.as_deref().unwrap_or_default(),
            ));
            let added = p.selected.difference(&known).count();
            let summary = line()
                .flex_none()
                .when(p.chosen_profiles.len() == 1, |s| {
                    s.when_some(
                        p.chosen_profiles.first().and_then(|i| p.profiles.get(*i)),
                        |s, profile| s.child(icons::browser(profile.browser, 18.)),
                    )
                })
                .child(caption(p.summary()));
            body = body.h(available.min(px(454.))).child(summary);
            body = self.preview_list(body, session, preview, known, cx);
            footer = footer.child(
                self.dialog_action(
                    "bookmark-save-import",
                    if busy {
                        "正在保存…".to_string()
                    } else {
                        format!("导入所选 ({added})")
                    },
                    true,
                    cx,
                    |app, cx| app.import_selected(cx),
                )
                .icon(Icon::default().path("icons/download.svg"))
                .disabled(busy || added == 0),
            );
        } else if links || p.source_count() == 0 {
            let (name, note) = match p.step {
                Step::Browsers => (
                    "没有找到浏览器资料",
                    "请确认当前 Windows 用户的默认浏览器目录中有本地资料。",
                ),
                Step::Profiles => (
                    "没有可导入的个人资料",
                    "所选浏览器中没有找到书签文件，请返回选择其他浏览器。",
                ),
                Step::Links => (
                    "没有可导入的书签",
                    p.error
                        .unwrap_or("所选资料中没有可导入的 HTTP 或 HTTPS 网页。"),
                ),
            };
            body = body.h(available.min(px(210.))).child(empty(name, note));
            footer = footer.child(
                self.dialog_action("bookmark-retry", "重新扫描", true, cx, |app, cx| {
                    app.scan_source(cx)
                })
                .icon(Icon::default().path("icons/refresh-cw.svg")),
            );
        } else {
            let chosen = p.chosen_sources();
            body = body
                .child(caption(p.summary()).flex_none())
                .child(self.source_list(&p, available, cx));
            footer = footer
                .child(caption(format!("已选 {} 项", chosen.len())))
                .child(
                    self.dialog_action("bookmark-next", "下一步", true, cx, |app, cx| {
                        if app
                            .bookmarks
                            .importer
                            .as_ref()
                            .is_some_and(|p| p.borrow_mut().advance())
                        {
                            app.scan_source(cx);
                        }
                    })
                    .icon(Icon::default().path("icons/arrow-right.svg"))
                    .disabled(chosen.is_empty() || busy),
                );
        }
        dialog.child(body).footer(footer)
    }

    fn source_list(
        &self,
        p: &Picker,
        available: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let first = p.step == Step::Browsers;
        let n = p.source_count();
        let chosen = p.chosen_sources();
        let row_height = if first { 54. } else { 66. };
        let mut list = div()
            .id(if first {
                "bookmark-browsers"
            } else {
                "bookmark-profiles"
            })
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(2.))
            .max_h((available - px(30.)).min(px(354.)))
            .overflow_y_scroll();
        for i in 0..n {
            let (name, detail) = if first {
                (p.browsers[i].name.to_string(), None)
            } else {
                let item = &p.profiles[i];
                let account = if item.account.is_empty() {
                    "本地个人资料"
                } else {
                    &item.account
                };
                (
                    format!("{}  ·  {}", item.browser, item.name),
                    Some(format!("{account}  ·  {}", item.directory)),
                )
            };
            let selected = chosen.contains(&i);
            let content = line()
                .debug_selector(move || format!("bookmark-source-content-{i}"))
                .w_full()
                .gap(px(10.))
                .child(icons::browser(
                    if first {
                        p.browsers[i].name
                    } else {
                        p.profiles[i].browser
                    },
                    26.,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(title(name.clone()).line_height(px(20.)))
                        .when_some(detail, |s, text| {
                            s.child(caption(text).line_height(px(17.)))
                        }),
                );
            let check = ui::form::checkbox((
                if first {
                    "bookmark-browser"
                } else {
                    "bookmark-profile"
                },
                i,
            ))
            .accessibility_label(name)
            .checked(selected)
            .w_full()
            .h_full()
            .items_center()
            .px(px(14.))
            .gap(px(12.))
            .child(content)
            .on_click(cx.listener(move |app, on, _, cx| {
                if let Some(p) = &app.bookmarks.importer {
                    let mut p = p.borrow_mut();
                    let target = if first {
                        &mut p.chosen_browsers
                    } else {
                        &mut p.chosen_profiles
                    };
                    if *on {
                        target.insert(i);
                    } else {
                        target.remove(&i);
                    }
                    cx.notify();
                }
            }));
            list = list.child(
                line()
                    .flex_none()
                    .w_full()
                    .h(px(row_height))
                    .debug_selector(move || format!("bookmark-source-{i}"))
                    .rounded(px(10.))
                    .border_1()
                    .when_else(
                        selected,
                        |s| s.bg(primary_soft()).border_color(primary_ring()),
                        |s| {
                            s.bg(inset_color())
                                .border_color(border())
                                .hover(|s| s.bg(hover_fill()))
                        },
                    )
                    .child(check),
            );
        }
        list
    }

    fn preview_list(
        &self,
        body: Div,
        session: &ImportSession,
        preview: &Preview,
        known: Rc<HashSet<usize>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let filter = self.features.forms.bookmark_filter.trim().to_lowercase();
        let filtered = !filter.is_empty();
        let visible = preview.visible(&filter);
        let selectable: Vec<_> = if filtered {
            visible
                .iter()
                .map(|&n| preview.nodes[n].leaves.start)
                .filter(|i| !known.contains(i))
                .collect()
        } else {
            (0..preview.links.len())
                .filter(|i| !known.contains(i))
                .collect()
        };
        let checked = {
            let p = session.borrow();
            selectable.iter().filter(|i| p.selected.contains(i)).count()
        };
        let total = selectable.len();
        let n = visible.len();
        let busy = self.bookmarks.busy;
        let mut page = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .rounded(px(10.))
            .border_1()
            .border_color(border())
            .child(
                ws::toolbar()
                    .child(
                        ui::form::checkbox("bookmark-all")
                            .label(if filtered { "全选结果" } else { "全选" })
                            .checked(checked > 0 && checked == total)
                            .indeterminate(checked > 0 && checked < total)
                            .disabled(busy || total == 0)
                            .on_click(cx.listener(move |app, on, _, cx| {
                                if let Some(p) = &app.bookmarks.importer {
                                    p.borrow_mut().select(selectable.iter().copied(), *on);
                                }
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1().min_w_0().child(self.input_box_enabled(
                        InputId::BookmarkFilter,
                        "搜索标题、网址或文件夹",
                        !busy,
                        cx,
                    ))),
            );
        let status = format!(
            "共 {} 条  ·  已收藏 {} 条  ·  跳过 {} 条无效链接",
            preview.links.len(),
            known.len(),
            preview.skipped
        );
        if n == 0 {
            page = page.child(
                line()
                    .flex_1()
                    .justify_center()
                    .child(kit_icon("search", 16., fg_muted()))
                    .child(caption("没有匹配的书签，试试其他关键词。")),
            );
        } else {
            let session = session.clone();
            page = page.child(
                uniform_list(
                    "bookmark-import-list",
                    n,
                    cx.processor(move |app, range: Range<usize>, _, cx| {
                        let p = session.borrow();
                        range
                            .filter_map(|i| visible.get(i))
                            .filter_map(|&node| {
                                app.preview_row(&p, node, known.clone(), filtered, cx)
                            })
                            .collect()
                    }),
                )
                .flex_1()
                .min_h_0()
                .w_full(),
            );
        }
        body.child(
            page.child(
                line()
                    .h(px(34.))
                    .flex_none()
                    .border_t_1()
                    .border_color(border_soft())
                    .px(px(14.))
                    .child(caption(status))
                    .child(div().flex_1())
                    .when_else(
                        preview.failed_files > 0,
                        |s| s.child(caption("部分书签文件读取失败").text_color(warning_text())),
                        |s| s.child(caption("相同网址只保留一条")),
                    ),
            ),
        )
    }

    fn preview_row(
        &self,
        p: &Picker,
        index: usize,
        known: Rc<HashSet<usize>>,
        filtered: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let preview = p.preview.as_ref()?;
        let node = preview.nodes.get(index)?;
        let range = node.leaves.clone();
        let eligible = range.clone().filter(|i| !known.contains(i));
        let total = eligible.clone().count();
        let count = eligible.filter(|i| p.selected.contains(i)).count();
        let check = ui::form::checkbox(("bookmark-choose", index))
            .accessibility_label(
                node.folder
                    .clone()
                    .unwrap_or_else(|| preview.links[range.start].title.clone()),
            )
            .checked(count > 0 && count == total)
            .indeterminate(count > 0 && count < total)
            .disabled(total == 0 || self.bookmarks.busy)
            .on_click(cx.listener(move |app, on, _, cx| {
                if let Some(p) = &app.bookmarks.importer {
                    p.borrow_mut()
                        .select(range.clone().filter(|i| !known.contains(i)), *on);
                }
                cx.notify();
            }));
        let inset = if filtered { 0 } else { node.depth.min(6) };
        let row = line()
            .debug_selector(move || format!("bookmark-preview-{index}"))
            .w_full()
            .h(px(50.))
            .pl(px(12. + inset as f32 * 20.))
            .pr(px(14.))
            .border_b_1()
            .border_color(border_soft())
            .hover(|s| s.bg(hover_fill()));
        if let Some(folder) = &node.folder {
            let icon = if node.expanded {
                "chevron-down"
            } else {
                "chevron-right"
            };
            let status = if total == 0 {
                format!("{} 条已收藏", node.leaves.len())
            } else if count == 0 {
                format!("{total} 条可选")
            } else {
                format!("已选 {count} / {total}")
            };
            let group = node.depth == 0 && p.chosen_profiles.len() > 1;
            Some(
                row.when(node.depth == 0, |s| s.bg(inset_color()))
                    .child(check)
                    .child(
                        line()
                            .id(("bookmark-folder", index))
                            .flex_1()
                            .h_full()
                            .cursor_pointer()
                            .child(kit_icon(icon, 15., fg_muted()))
                            .child(
                                if group
                                    && let Some(origin) = &preview.links[node.leaves.start].origin
                                {
                                    icons::browser(&origin.browser, 21.).into_any_element()
                                } else {
                                    icons::folder(node.expanded).into_any_element()
                                },
                            )
                            .child(title(folder.clone()).flex_1())
                            .child(caption(status).flex_none())
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if let Some(p) = &app.bookmarks.importer
                                    && let Some(v) = &mut p.borrow_mut().preview
                                    && let Some(node) = v.nodes.get_mut(index)
                                {
                                    node.expanded = !node.expanded;
                                }
                                cx.notify();
                            })),
                    ),
            )
        } else {
            let link = &preview.links[node.leaves.start];
            Some(
                row.when(count > 0, |row| row.bg(primary_soft()))
                    .child(
                        check.flex_1().min_w_0().items_center().child(
                            line().w_full().child(icons::site(link, 21.)).child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .gap(px(1.))
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(title(link.title.clone()).w_full().line_height(px(19.)))
                                    .child(caption(link.url.clone()).w_full().line_height(px(16.))),
                            ),
                        ),
                    )
                    .when(filtered, |s| {
                        s.child(caption(link.folder.clone()).max_w(px(190.)))
                    })
                    .when(total == 0, |s| s.child(caption("已收藏"))),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Bookmark, Picker, Preview, Step, existing};
    use std::collections::HashSet;

    #[cfg(all(feature = "workspace-tests", debug_assertions))]
    #[gpui::test]
    fn bookmarks_modal_keeps_context_and_steps_back(cx: &mut gpui::TestAppContext) {
        use crate::app::{DesktopApp, GxboardApp, PersistentState};
        use gpui::{AppContext, VisualTestContext, point, px, size};
        let mock = tempfile::tempdir().unwrap();
        for browser in ["Google/Chrome", "Microsoft/Edge"] {
            let dir = mock.path().join(browser).join("User Data/Default");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("Bookmarks"), r#"{"roots":{"bookmark_bar":{"children":[{"name":"示例","url":"https://example.org"}]}}}"#).unwrap();
        }
        cx.update(|app| {
            gpui_component::init(app);
            quiet_md_editor::embed::init(
                quiet_md_editor::embed::library_root(PersistentState::store_dir()),
                app,
            );
            crate::theme::sync_components(app);
            app.set_reduce_motion(true);
        });
        let board = cx.new(|cx| {
            let mut state = PersistentState::default();
            state.settings.reduced_motion = true;
            let mut app = GxboardApp::from_workspace(state, Default::default(), cx);
            app.features.forms.bookmark_search = "保留搜索".into();
            app.bookmarks.entries = Some(vec![]);
            app.open_desktop_app(DesktopApp::Bookmarks, cx);
            app.bookmarks.importer = Some(std::rc::Rc::new(std::cell::RefCell::new(Picker {
                browsers: crate::bookmarks::import::discover_at(mock.path()),
                ..Default::default()
            })));
            app
        });
        let (_, cx) = cx.add_window_view(|w, cx| gpui_component::Root::new(board.clone(), w, cx));
        let draw = |cx: &mut VisualTestContext| {
            cx.update(|w, app| w.simulate_next_frame(app));
            cx.run_until_parked();
            cx.update(|w, app| w.draw(app).clear(app));
        };
        let picker = board.read_with(cx, |app, _| app.bookmarks.importer.clone().unwrap());
        for (width, height) in [(1320., 850.), (780., 590.)] {
            cx.simulate_resize(size(px(width), px(height)));
            draw(cx);
            let dialog = cx.debug_bounds("dialog-0").unwrap();
            assert!(
                dialog.size.height < px(410.) && dialog.top() > px(0.),
                "{dialog:?}"
            );
            assert!((dialog.center().x - px(width / 2.)).abs() < px(2.));
        }
        cx.simulate_keystrokes("ctrl-k");
        draw(cx);
        assert!(!board.read_with(cx, |app, _| app.features.studio.palette));
        cx.simulate_click(point(px(50.), px(300.)), Default::default());
        draw(cx);
        assert!(board.read_with(cx, |app, _| app.importing_bookmarks()));
        for step in [Step::Browsers, Step::Profiles] {
            assert!(picker.borrow().step == step);
            let row = cx.debug_bounds("bookmark-source-0").unwrap();
            let content = cx.debug_bounds("bookmark-source-content-0").unwrap();
            assert!(
                (row.center().y - content.center().y).abs() < px(2.),
                "{row:?} {content:?}"
            );
            assert!(content.size.height <= row.size.height - px(8.));
            cx.simulate_click(row.center(), Default::default());
            draw(cx);
            let footer = cx.debug_bounds("dialog-footer-0").unwrap();
            cx.simulate_click(
                point(footer.right() - px(65.), footer.center().y),
                Default::default(),
            );
            draw(cx);
        }
        assert!(picker.borrow().step == Step::Links);
        assert_eq!(picker.borrow().preview.as_ref().unwrap().links.len(), 1);
        assert!(cx.debug_bounds("dialog-footer-0").unwrap().bottom() <= px(590.));
        let link = cx.debug_bounds("bookmark-preview-1").unwrap();
        let folder = cx.debug_bounds("bookmark-preview-0").unwrap();
        assert!(
            link.size.width > px(600.) && link.size.width == folder.size.width,
            "{link:?} {folder:?}"
        );
        cx.simulate_click(link.center(), Default::default());
        draw(cx);
        assert!(picker.borrow().selected.contains(&0));
        board.update(cx, |app, cx| {
            app.bookmarks.busy = true;
            cx.notify();
        });
        draw(cx);
        cx.simulate_keystrokes("escape");
        draw(cx);
        assert!(picker.borrow().step == Step::Links && picker.borrow().selected.contains(&0));
        board.update(cx, |app, cx| {
            app.bookmarks.busy = false;
            cx.notify();
        });
        draw(cx);
        for step in [Step::Profiles, Step::Browsers] {
            cx.simulate_keystrokes("escape");
            draw(cx);
            assert!(picker.borrow().step == step && picker.borrow().chosen_browsers.contains(&0));
        }
        cx.simulate_keystrokes("escape");
        draw(cx);
        board.read_with(cx, |app, _| {
            assert!(!app.importing_bookmarks() && app.dialog.is_none());
            assert_eq!(app.features.forms.bookmark_search, "保留搜索");
        });
        board.update(cx, |app, cx| {
            app.features.forms.bookmark_search.clear();
            let mut link = Bookmark::new("示例", "https://example.org/", "书签栏 / 设计").unwrap();
            link.origin = crate::bookmarks::import::Origin::legacy(&link.folder);
            let long =
                Bookmark::new(&"很长的标题".repeat(60), "https://other.example/", "").unwrap();
            let entries = vec![link, long];
            app.bookmarks.library = crate::bookmarks::library::Library::new(&entries);
            app.bookmarks.entries = Some(entries);
            cx.notify();
        });
        cx.simulate_resize(size(px(1320.), px(850.)));
        draw(cx);
        let folder = cx.debug_bounds("library-folder-1").unwrap();
        cx.simulate_click(folder.center(), Default::default());
        draw(cx);
        let window = cx.debug_bounds("app-window").unwrap();
        let short = cx.debug_bounds("library-link-0").unwrap();
        let long = cx.debug_bounds("library-link-1").unwrap();
        assert!(
            (px(0.)..px(40.)).contains(&(short.left() - window.left()))
                && (px(0.)..px(40.)).contains(&(window.right() - short.right()))
                && short.size.width == long.size.width,
            "{window:?} {short:?} {long:?}"
        );
        assert_eq!(folder.size.width, short.size.width);
        cx.simulate_click(folder.center(), Default::default());
        draw(cx);
        assert!(cx.debug_bounds("library-link-0").is_none());
    }

    #[test]
    fn previous_step_retains_source_and_clears_stale_selections() {
        let mut picker = Picker::default();
        assert!(!picker.advance());
        picker.chosen_browsers.insert(0);
        assert!(picker.advance());
        picker.chosen_profiles.insert(1);
        assert!(picker.advance());
        picker.selected.insert(2);
        picker.loading = true;
        picker.back();
        assert!(picker.step == Step::Profiles && !picker.loading && picker.selected.is_empty());
        assert!(picker.chosen_profiles.contains(&1));
        picker.back();
        assert!(picker.step == Step::Browsers && picker.chosen_profiles.is_empty());
        assert!(picker.chosen_browsers.contains(&0));
    }

    #[test]
    fn partial_selection_and_existing_items_are_independent() {
        let links = [
            "https://a.example",
            "https://b.example",
            "https://c.example",
        ]
        .map(|url| Bookmark::new("", url, "").unwrap())
        .to_vec();
        let preview = Preview {
            links,
            ..Default::default()
        };
        let known = existing(&preview, &preview.links[1..2]);
        let mut p = Picker::default();
        p.select((0..3).filter(|i| !known.contains(i)), true);
        assert_eq!(p.selected, HashSet::from([0, 2]));
        p.select(2..3, false);
        assert_eq!(p.selected, HashSet::from([0]));
    }
}
