mod prediction;
mod profile;
mod review;
mod track;

use super::{
    app::{Journal, Page, ReadMode},
    controls::*,
};
use crate::{
    theme::*,
    ui::{
        self,
        desktop::{DesktopApp, app_icon},
        form, kit_icon, mini, motion,
    },
};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, TitleBar, button::ButtonVariants};

const PAGES: [(Page, &str, &str); 4] = [
    (Page::Track, "route", "时间线"),
    (Page::Review, "calendar-days", "每日回顾"),
    (Page::Profile, "chart-column", "行为画像"),
    (Page::Prediction, "chart-no-axes-combined", "行为预测"),
];

impl Journal {
    fn titlebar(&self, width: f32, cx: &mut Context<Self>) -> TitleBar {
        let active = PAGES.iter().position(|(p, _, _)| *p == self.page).unwrap();
        let tabs = PAGES.iter().enumerate().map(|(i, (_, icon, text))| {
            tab(
                icon,
                if width < 820. {
                    ["时间线", "回顾", "画像", "预测"][i]
                } else {
                    text
                },
                i == active,
            )
        });
        TitleBar::new()
            .h(px(48.))
            .pl(px(16.))
            .bg(rail_color())
            .border_color(border_soft())
            .child(
                row()
                    .w(px(if width < 820. { 104. } else { 128. }))
                    .child(app_icon(DesktopApp::Activity, 25.))
                    .child(label("青野足迹")),
            )
            .child(div().flex_1())
            .child(
                ui::segments("activity-pages", active, tabs)
                    .w(px(if width < 820. { 322. } else { 434. }))
                    .on_click(cx.listener(|app, i: &usize, window, cx| {
                        app.change_page(PAGES[*i].0, cx);
                        window.focus(&app.focus, cx);
                    })),
            )
            .child(div().flex_1())
            .child(
                row()
                    .gap_0()
                    .occlude()
                    .flex_none()
                    .child(
                        mini("recording-info", "info", "记录说明").on_click(cx.listener(
                            |app, _, window, cx| {
                                app.information = !app.information;
                                window.focus(&app.focus, cx);
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        mini(
                            "theme",
                            if is_dark() { "sun" } else { "moon" },
                            if is_dark() {
                                "切换浅色"
                            } else {
                                "切换深色"
                            },
                        )
                        .mr(px(8.))
                        .on_click(cx.listener(|app, _, _, cx| {
                            let mut prefs = app.prefs.clone();
                            prefs.dark = Some(!is_dark());
                            if app.configure(prefs, cx) {
                                apply_theme(if is_dark() { "light" } else { "dark" }, "ink");
                                sync_components(cx);
                                cx.refresh_windows();
                            }
                        })),
                    ),
            )
    }

    fn footer(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let mut line = row()
            .h(px(34.))
            .px(px(18.))
            .flex_none()
            .bg(rail_color())
            .border_t_1()
            .border_color(border_soft());
        if let Some(text) = self.busy {
            line = line.child(ui::Loading::inline(text));
        } else if self.indexing {
            line = line.child(ui::Loading::inline("正在更新画像和预测"));
        } else if let Some((text, error)) = &self.message {
            let color = if *error {
                danger_text()
            } else {
                success_text_color()
            };
            line = line
                .child(kit_icon(
                    if *error {
                        "circle-alert"
                    } else {
                        "circle-check"
                    },
                    15.,
                    color,
                ))
                .child(muted(text.clone()).text_color(color));
        } else if self.history.unreadable > 0 || self.load_error {
            let text = if self.load_error {
                "无法读取记录目录，请检查账户和权限".to_string()
            } else {
                format!("{} 份记录无法读取，已保留原文件", self.history.unreadable)
            };
            line = line
                .child(kit_icon("shield-alert", 15., warning_text()))
                .child(muted(text).text_color(warning_text()))
                .child(
                    action("reload", "refresh-cw", "重新载入", false)
                        .ghost()
                        .h(px(26.))
                        .disabled(self.live.is_some())
                        .on_click(cx.listener(|app, _, _, cx| app.load(cx))),
                );
        } else {
            line = line
                .child(kit_icon("shield-check", 15., tone(1)))
                .child(muted(if width < 840. {
                    "本机加密保存"
                } else {
                    "仅保存在本机 · 当前 Windows 账户加密"
                }));
        }
        let hint = match self.page {
            Page::Track => {
                if self.live.is_some() {
                    "暂停即停止采集"
                } else {
                    "导出的文件为明文"
                }
            }
            Page::Profile => "仅统计已保存的会话",
            Page::Review => "按设备本地日期回顾已保存的记录",
            Page::Prediction => "预测仅供参考，不会自动执行操作",
        };
        line.child(div().flex_1())
            .child(muted(hint).flex_none())
            .when(self.page == Page::Track && self.can_start(), |s| {
                s.child(
                    action("import-json", "file-up", "导入记录", false)
                        .ghost()
                        .h(px(26.))
                        .tooltip("导入其他设备的会话 JSON，加入本机画像和学习记录")
                        .on_click(cx.listener(|app, _, _, cx| app.read_json(ReadMode::Import, cx))),
                )
                .child(
                    action("compress-json", "file-text", "JSON 转 MD", false)
                        .ghost()
                        .h(px(26.))
                        .tooltip("选择已导出的记录 JSON，按原顺序另存为 Markdown，不导入历史")
                        .on_click(
                            cx.listener(|app, _, _, cx| app.read_json(ReadMode::Compress, cx)),
                        ),
                )
            })
    }

    fn recovery(&self, cx: &mut Context<Self>) -> Div {
        row()
            .h(px(50.))
            .flex_none()
            .px(px(18.))
            .bg(danger_text().opacity(0.08))
            .child(kit_icon("circle-alert", 16., danger_text()))
            .child(
                muted("本次记录尚未保存，退出会丢失未写入的节点。")
                    .flex_1()
                    .text_color(danger_text()),
            )
            .when(self.quitting, |s| {
                s.child(
                    action("discard", "log-out", "放弃并退出", false)
                        .on_click(|_, _, cx| cx.quit()),
                )
            })
            .child(
                action("retry-save", "refresh-cw", "重试保存", true)
                    .on_click(cx.listener(|app, _, _, cx| app.retry_save(cx))),
            )
    }

    fn information(&self, cx: &mut Context<Self>) -> Div {
        row().w_full().flex_none().px(px(22.)).py(px(11.)).bg(rail_color())
            .border_b_1().border_color(border_soft()).gap(px(15.))
            .child(column().flex_1().gap(px(4.))
                .child(label("自动识别这段时间里的关键活动"))
                .child(note("手动开始后，在本机识别前台窗口、页面位置和少量可见文字。原图、按键和剪贴板内容不入库。识别可能遗漏或出错，查看敏感信息前请暂停。")))
            .child(column().gap(px(5.)).items_center().child(muted("减少动效"))
                .child(form::switch("less-motion").accessibility_label("减少动效")
                    .checked(self.prefs.reduced_motion || cx.reduce_motion())
                    .on_change(cx.listener(|app, on: &bool, _, cx| {
                        let mut prefs = app.prefs.clone();
                        prefs.reduced_motion = *on;
                        if app.configure(prefs,cx) {cx.set_reduce_motion(*on);cx.refresh_windows();}
                    }))))
            .child(mini("dismiss-info","x","关闭记录说明").on_click(cx.listener(|app,_,_,cx| {
                app.information=false;
                cx.notify();
            })))
    }

    fn keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.modifiers.control && !key.modifiers.shift && !key.modifiers.alt {
            if key.key == "f"
                && self.page == Page::Profile
                && self.tag.is_none()
                && !self.history.sessions.is_empty()
            {
                window.focus(&self.search.focus_handle(cx), cx);
                cx.stop_propagation();
                return;
            }
            if let Some(page) = match key.key.as_str() {
                "1" => Some(Page::Track),
                "2" => Some(Page::Review),
                "3" => Some(Page::Profile),
                "4" => Some(Page::Prediction),
                _ => None,
            } {
                self.change_page(page, cx);
                window.focus(&self.focus, cx);
                cx.stop_propagation();
            }
            return;
        }
        if self.search.focus_handle(cx).is_focused(window) {
            if key.key == "escape" {
                self.search
                    .update(cx, |input, cx| input.set_value("", window, cx));
                window.focus(&self.focus, cx);
                cx.stop_propagation();
            }
            return;
        }
        if self.page == Page::Review && matches!(key.key.as_str(), "left" | "right") {
            let today = chrono::Local::now().date_naive();
            let date = self.date.unwrap_or(today);
            let next = if key.key == "left" {
                date.pred_opt()
            } else {
                date.succ_opt().filter(|date| *date <= self.last_day(today))
            };
            if let Some(day) = next {
                self.show_day(Some(day), cx);
            }
            cx.stop_propagation();
            return;
        }
        if key.key == "escape" {
            if self.information {
                self.information = false;
            } else if self.deleting {
                self.deleting = false;
            } else if self.tag.is_some() {
                self.tag = None;
            } else if self.page != Page::Track {
                self.change_page(Page::Track, cx);
            } else if self.summary {
                self.summary = false;
            } else if self.session_list {
                self.session_list = false;
            } else {
                self.selected_node = None;
            }
            window.focus(&self.focus, cx);
            cx.notify();
            cx.stop_propagation();
        } else if self.page == Page::Track
            && !self.summary
            && !self.session_list
            && !self.deleting
            && self.focus.is_focused(window)
            && matches!(key.key.as_str(), "up" | "down")
            && let Some(session) = self.current()
            && !session.nodes.is_empty()
        {
            let last = session.nodes.len() - 1;
            let next = match (key.key.as_str(), self.selected_node) {
                ("up", Some(i)) => i.saturating_sub(1),
                ("up", None) => last,
                (_, Some(i)) => (i + 1).min(last),
                (_, None) => 0,
            };
            self.selected_node = Some(next);
            self.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
            cx.notify();
            cx.stop_propagation();
        }
    }
}

fn heading(text: impl Into<SharedString>) -> Div {
    label(text).text_size(px(21.)).line_height(px(31.))
}

fn note(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .text_size(px(13.))
        .line_height(px(21.))
        .text_color(fg_secondary())
        .child(text.into())
}

impl Render for Journal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.viewport_size().width.as_f32();
        let loading = if self.busy == Some("正在载入记录") {
            Some("正在载入记录")
        } else if self.indexing && matches!(self.page, Page::Profile | Page::Prediction) {
            Some("正在更新画像和预测")
        } else {
            None
        };
        let content = if let Some(text) = loading {
            row()
                .size_full()
                .justify_center()
                .child(ui::Loading::panel(text, &ui::art::ACTIVITY))
                .into_any_element()
        } else {
            match self.page {
                Page::Track => self.track(width, cx),
                Page::Profile => self.profile(width, window.viewport_size().height.as_f32(), cx),
                Page::Review => self.review(width, cx),
                Page::Prediction => self.prediction(width, cx),
            }
        };
        let enabled = motion::enabled(window, cx);
        column()
            .size_full()
            .bg(surface_color())
            .text_color(fg_color())
            .text_size(px(13.))
            .font_family(ui_font(cx))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::keys))
            .child(self.titlebar(width, cx))
            .child(self.control_strip(window, cx))
            .when(self.information, |s| s.child(self.information(cx)))
            .when(self.unsaved.is_some(), |s| s.child(self.recovery(cx)))
            .child(
                column()
                    .flex_1()
                    .overflow_hidden()
                    .child(content)
                    .with_animation(
                        ("journal-view", self.page as usize),
                        motion::ease(motion::REVEAL, enabled),
                        |s, t| s.opacity(0.75 + 0.25 * t),
                    ),
            )
            .child(self.footer(width, cx))
    }
}
