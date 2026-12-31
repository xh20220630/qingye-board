use super::*;
use crate::bookmarks::browser;
use crate::app::floating;
use std::time::Duration;

pub(super) struct Bar {
    owner: WeakEntity<GxboardApp>,
    main: AnyWindowHandle,
    busy: bool,
    feedback: Option<(String, bool)>,
    generation: u64,
}

impl GxboardApp {
    pub(super) fn toggle_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bookmarks.opening {
            return;
        }
        if let Some(handle) = self.bookmarks.bar.take() {
            let _ = handle.update(cx, |_, bar, _| bar.remove_window());
            cx.notify();
            return;
        }
        self.bookmarks.opening = true;
        cx.notify();
        let main = Window::window_handle(window);
        let options = floating::options(window, size(px(346.),px(50.)),104.,cx);
        let owner = cx.weak_entity();
        let pending = cx.open_window(
            options,
            move |window, cx| {
                let id = Window::window_handle(window);
                let view = cx.new(|cx| {
                    cx.on_release(move |bar: &mut Bar, cx| {
                        let owner = bar.owner.clone();
                        cx.defer(move |cx| {
                            let _ = owner.update(cx, |app, cx| {
                                if app.bookmarks.bar == Some(id) {
                                    app.bookmarks.bar = None;
                                    cx.notify();
                                }
                            });
                        });
                    })
                    .detach();
                    Bar {
                        owner,
                        main,
                        busy: false,
                        feedback: None,
                        generation: 0,
                    }
                });
                cx.new(|cx| gpui_component::Root::new(view, window, cx))
            },
        );
        cx.spawn(async move |this, cx| {
            let handle = pending.await.ok().map(AnyWindowHandle::from).filter(|h| {
                h.update(cx, |_, window, _| {
                    if floating::keep_focus(window) {
                        true
                    } else {
                        window.remove_window();
                        false
                    }
                })
                .unwrap_or(false)
            });
            let _ = this.update(cx, |app, cx| {
                app.bookmarks.opening = false;
                app.bookmarks.bar = handle;
                if handle.is_none() {
                    app.set_toast("未能创建置顶书签栏，请重试", cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Bar {
    pub(super) fn finish(&mut self, text: &str, ok: bool, cx: &mut Context<Self>) {
        self.busy = false;
        self.feedback = Some((text.to_string(), ok));
        self.generation += 1;
        let current = self.generation;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(3400))
                .await;
            let _ = this.update(cx, |bar, cx| {
                if bar.generation == current {
                    bar.feedback = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn capture(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(target) = browser::foreground() else {
            self.finish("请切换到浏览器网页", false, cx);
            return;
        };
        self.busy = true;
        self.feedback = None;
        cx.notify();
        let pending = cx.background_spawn(async move {
            let (title, url) = browser::capture(target)?;
            crate::bookmarks::Bookmark::new(&title, url.as_str(), "")
                .ok_or("未识别网址，可在书签页粘贴")
        });
        let owner = self.owner.clone();
        cx.spawn(async move |bar, cx| match pending.await {
            Ok(link) => {
                if bar.upgrade().is_none() {
                    return;
                }
                let _ = owner.update(cx, |app, cx| {
                    app.update_bookmarks(Change::Add(vec![link]), Source::Bar(bar), cx)
                });
            }
            Err(message) => {
                let _ = bar.update(cx, |bar, cx| bar.finish(message, false, cx));
            }
        })
        .detach();
    }

    fn show_library(&self, cx: &mut Context<Self>) {
        let _ = self.owner.update(cx, |app, cx| {
            if !app.nav_locked() && app.dialog.is_none() {
                app.go(Route::Tools, cx);
                app.pick_tool(3, cx);
            } else {
                app.set_toast("请先完成当前操作，再打开书签", cx);
            }
        });
        floating::show_main(self.main,cx);
    }
}

impl Render for Bar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut grip = line()
            .flex_1()
            .h_full()
            .gap(px(4.))
            .window_control_area(WindowControlArea::Drag)
            .child(kit_icon("grip-vertical", 16., fg_muted()));
        if let Some((message, ok)) = &self.feedback {
            grip = grip.child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(if *ok {
                        success_text_color()
                    } else {
                        warning_text()
                    })
                    .child(message.clone()),
            );
        } else {
            grip = grip.child(title(if self.busy {
                "正在识别网页…"
            } else {
                "青野书签"
            }));
        }
        line()
            .size_full()
            .bg(surface_color())
            .border_1()
            .border_color(border())
            .px(px(7.))
            .gap(px(4.))
            .text_color(fg_color())
            .font_family(ui_font(cx))
            .child(grip)
            .child(
                ui::command_button("bookmark-this-page", true)
                    .label("收藏此页")
                    .icon(gpui_component::Icon::default().path("icons/star.svg"))
                    .disabled(self.busy)
                    .on_click(cx.listener(|bar, _, _, cx| bar.capture(cx))),
            )
            .child(
                mini("show-bookmarks", "bookmark", "打开青野书签")
                    .on_click(cx.listener(|bar, _, _, cx| bar.show_library(cx))),
            )
            .child(
                mini("close-bookmark-bar", "x", "关闭悬浮栏")
                    .on_click(|_, window, _| window.remove_window()),
            )
    }
}
