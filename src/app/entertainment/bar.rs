use super::*;
use crate::app::floating;

struct Bar {
    owner: WeakEntity<GxboardApp>,
    main: AnyWindowHandle,
}

impl GxboardApp {
    pub(super) fn douyin_float_toggle(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.features.entertainment;
        let shown = p.bar.is_some();
        let label = if shown {
            "关闭悬浮栏"
        } else {
            "悬浮预览"
        };
        let icon = if shown {
            "panel-top-close"
        } else {
            "picture-in-picture-2"
        };
        let button = if width < 545. {
            mini("dy-float", icon, label)
        } else {
            ui::command_button("dy-float", shown)
                .icon(crate::app::menus::icon(icon))
                .label(label)
        };
        button
            .disabled(p.opening || p.read_error.is_some())
            .on_click(cx.listener(|a, _, window, c| a.toggle_douyin_bar(window, c)))
            .into_any_element()
    }

    fn toggle_douyin_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        if let Some(handle) = p.bar.take() {
            let _ = handle.update(cx, |_, w, _| w.remove_window());
            cx.notify();
            return;
        }
        if p.opening {
            return;
        }
        p.opening = true;
        cx.notify();
        let main = Window::window_handle(window);
        let options = floating::options(window, size(px(414.), px(58.)), 168., cx);
        let owner = cx.weak_entity();
        let pending = cx.open_window(options, move |window, cx| {
            let id = Window::window_handle(window);
            let view = cx.new(|cx| {
                if let Some(app) = owner.upgrade() {
                    cx.observe(&app, |_, _, cx| cx.notify()).detach();
                }
                cx.on_release(move |bar: &mut Bar, cx| {
                    let owner = bar.owner.clone();
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |app, cx| {
                            let p = &mut app.features.entertainment;
                            if p.bar == Some(id) {
                                p.bar = None;
                                cx.notify();
                            }
                        });
                    });
                })
                .detach();
                Bar { owner, main }
            });
            cx.new(|cx| gpui_component::Root::new(view, window, cx))
        });
        cx.spawn(async move |this, cx| {
            let handle = pending.await.ok().map(AnyWindowHandle::from).filter(|h| {
                h.update(cx, |_, w, _| {
                    if floating::keep_focus(w) {
                        true
                    } else {
                        w.remove_window();
                        false
                    }
                })
                .unwrap_or(false)
            });
            let _ = this.update(cx, |a, cx| {
                a.features.entertainment.opening = false;
                a.features.entertainment.bar = handle;
                if handle.is_none() {
                    a.set_toast("未能打开悬浮栏，请重试", cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Bar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(app) = self.owner.upgrade() else {
            return div();
        };
        let p = &app.read(cx).features.entertainment;
        let queue = &p.playback.queue;
        let profile = p.profile();
        let remaining = queue.remaining();
        let next = queue
            .preview(&profile.active_rules())
            .map(views::title)
            .unwrap_or_else(|| {
                if remaining > 0 {
                    "剩余视频均命中规则".into()
                } else {
                    "待看清单已空".into()
                }
            });
        let records = profile.history.len();
        let status = format!("{} · 下一条", profile.name);
        row()
            .size_full()
            .gap(px(4.))
            .border_1()
            .border_color(border())
            .bg(surface_color())
            .font_family(ui_font(cx))
            .text_color(fg_color())
            .px(px(7.))
            .child(
                row()
                    .window_control_area(WindowControlArea::Drag)
                    .h_full()
                    .flex_1()
                    .gap(px(6.))
                    .child(kit_icon("grip-vertical", 15., fg_muted()))
                    .child(logo(26.))
                    .child(
                        col()
                            .gap_0()
                            .flex_1()
                            .child(muted(status).truncate().text_size(px(11.)))
                            .child(heading(next).text_size(px(13.))),
                    ),
            )
            .child(
                ui::command_button("dy-float-next", true)
                    .icon(crate::app::menus::icon("skip-forward"))
                    .label("下一条")
                    .disabled(remaining == 0)
                    .on_click(cx.listener(|bar, _, _, c| {
                        let _ = bar.owner.update(c, |a, c| a.advance_douyin(c));
                    })),
            )
            .child(
                ui::command_button("dy-float-history", false)
                    .ghost()
                    .icon(crate::app::menus::icon("list-clock"))
                    .label(records.to_string())
                    .tooltip("查看拦截记录")
                    .accessibility_label("查看拦截记录")
                    .on_click(cx.listener(|bar, _, _, c| {
                        let _ = bar.owner.update(c, |a, c| {
                            if !a.nav_locked() && a.dialog.is_none() {
                                a.show_entertainment(Tab::Records, c);
                            } else {
                                a.set_toast("请先完成当前操作", c);
                            }
                        });
                        floating::show_main(bar.main, c);
                    })),
            )
            .child(mini("dy-float-close", "x", "关闭悬浮栏").on_click(|_, w, _| w.remove_window()))
    }
}
