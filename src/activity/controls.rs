use super::app::Journal;
use super::capture::Signal;
use crate::{
    overlay,
    theme::*,
    ui::{self, kit_icon, mini, motion},
};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, Icon, Root, button::Button, tab::Tab};

pub(super) fn row() -> Div {
    div().flex().items_center().min_w_0().gap(px(8.))
}

pub(super) fn column() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}

pub(super) fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .text_size(px(12.))
        .text_color(fg_secondary())
        .truncate()
        .child(text.into())
}

pub(super) fn label(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .text_size(px(14.))
        .font_weight(WEIGHT_SEMIBOLD)
        .truncate()
        .child(text.into())
}

pub(super) fn action(
    id: impl Into<ElementId>,
    icon: &'static str,
    label: &'static str,
    primary: bool,
) -> Button {
    ui::command_button(id, primary)
        .flex_none()
        .gap(px(6.))
        .accessibility_label(label)
        .icon(Icon::default().path(format!("icons/{icon}.svg")))
        .label(label)
}

pub(super) fn tab(icon: &'static str, title: &'static str, active: bool) -> Tab {
    Tab::new().aria_label(title).child(
        row()
            .gap(px(6.))
            .text_size(px(13.))
            .text_color(if active { fg_color() } else { fg_secondary() })
            .font_weight(if active {
                WEIGHT_SEMIBOLD
            } else {
                WEIGHT_REGULAR
            })
            .when(!icon.is_empty(), |view| {
                view.child(kit_icon(
                    icon,
                    15.,
                    if active { fg_color() } else { fg_secondary() },
                ))
            })
            .child(title),
    )
}

fn status_light(active: bool, paused: bool, window: &mut Window, cx: &mut App) -> Div {
    let running = active && !paused;
    let color = if running {
        danger_text()
    } else if active {
        warning_text()
    } else {
        fg_muted()
    };
    let strength = gpui_base::motion::transition(
        "activity-ring",
        if running { 1_f32 } else { 0. },
        motion::transition(motion::FEEDBACK, motion::enabled(window, cx)),
        window,
        cx,
    );
    row()
        .justify_center()
        .size(px(20.))
        .rounded_full()
        .flex_none()
        .bg(color.opacity(0.06 + 0.11 * strength))
        .child(if paused {
            kit_icon("pause", 13., color).into_any_element()
        } else {
            div()
                .size(px(9.))
                .rounded_full()
                .bg(color)
                .into_any_element()
        })
}

fn transport(app: &Journal, owner: WeakEntity<Journal>, compact: bool) -> Div {
    let Some(live) = &app.live else {
        return row();
    };
    let paused = live.paused();
    let icon = if paused { "play" } else { "pause" };
    let name = if paused { "继续" } else { "暂停" };
    let mark = if app.marked {
        "bookmark-check"
    } else {
        "bookmark-plus"
    };
    let mark_name = if app.marked { "已标记" } else { "标记" };
    let control = |id, icon, label, tip| {
        if compact {
            mini(id, icon, tip)
        } else {
            action(id, icon, label, false).tooltip(tip)
        }
    };
    let button = |button: Button, call: fn(&mut Journal, &mut Context<Journal>)| {
        let handle = owner.clone();
        button.on_click(move |_, _, cx| {
            let _ = handle.update(cx, call);
        })
    };
    row()
        .flex_none()
        .gap(px(if compact { 4. } else { 8. }))
        .child(button(
            control("mark", mark, mark_name, "标记当前节点").disabled(paused || live.stopping),
            Journal::mark,
        ))
        .child(button(
            control(
                "pause",
                icon,
                name,
                if paused {
                    "继续记录"
                } else {
                    "暂停记录"
                },
            )
            .disabled(live.stopping),
            Journal::pause,
        ))
        .child(button(
            action("stop", "square", "结束", true)
                .tooltip("结束并保存")
                .disabled(live.stopping),
            Journal::stop,
        ))
}

impl Journal {
    pub fn control_strip(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let narrow = window.viewport_size().width < px(950.);
        let live = self.live.as_ref();
        let (title, hint) = self.status();
        let summary = self.live.is_some();
        let pin = self.bar.is_some();
        row()
            .w_full()
            .flex_none()
            .h(px(72.))
            .px(px(22.))
            .gap(px(12.))
            .border_b_1()
            .border_color(border_soft())
            .bg(surface_color())
            .child(status_light(
                live.is_some(),
                live.is_some_and(|w| w.paused()),
                window,
                cx,
            ))
            .child(
                div()
                    .flex_none()
                    .font_family(MONO)
                    .text_size(px(24.))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .child(self.clock_text.clone()),
            )
            .child(div().w(px(1.)).h(px(28.)).bg(border()).mx(px(3.)))
            .child(
                column()
                    .flex_1()
                    .gap(px(3.))
                    .child(label(title))
                    .child(muted(hint)),
            )
            .when(summary, |s| {
                s.child(
                    mini("collapse", "minimize-2", "只留置顶栏")
                        .on_click(|_, window, _| window.minimize_window()),
                )
            })
            .when(!summary, |s| {
                s.child(
                    action(
                        "float",
                        if pin { "pin-off" } else { "pin" },
                        if pin { "收起置顶栏" } else { "置顶栏" },
                        false,
                    )
                    .disabled(self.opening)
                    .on_click(cx.listener(|app, _, window, cx| app.open_bar(false, window, cx))),
                )
            })
            .child(if live.is_some() {
                transport(self, cx.weak_entity(), narrow).into_any_element()
            } else {
                action("start", "circle-dot", "开始记录", true)
                    .h(px(36.))
                    .px(px(15.))
                    .disabled(!self.can_start())
                    .on_click(cx.listener(|app, _, window, cx| app.open_bar(true, window, cx)))
                    .into_any_element()
            })
    }

    fn status(&self) -> (&'static str, &'static str) {
        match &self.live {
            Some(w) if w.stopping => ("正在结束", "正在保存最后一个节点"),
            Some(w) if w.paused() => ("已暂停", "暂停期间不采集，继续后另起一段"),
            Some(w) => ("记录中", w.signal.label()),
            None if self.unsaved.is_some() => ("未保存", "记录已停止，请重试或导出"),
            None if self.opening => ("正在打开置顶栏", "置顶栏就绪后才能开始记录"),
            None => ("未开始", "本机识别窗口和画面文字，只保存关键节点"),
        }
    }

    fn open_bar(&mut self, start: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening || self.live.is_some() || (start && !self.can_start()) {
            return;
        }
        if let Some(bar) = self.bar {
            if start {
                self.begin(cx);
            } else {
                self.bar = None;
                let _ = bar.update(cx, |_, bar, _| bar.remove_window());
            }
            cx.notify();
            return;
        }
        self.opening = true;
        let main = Window::window_handle(window);
        let extent = size(px(366.), px(54.));
        let top = window.display(cx).map_or(216., |display| {
            (display.visible_bounds().size.height - extent.height - px(48.))
                .max(px(0.))
                .as_f32()
        });
        let options = overlay::options(window, extent, top, cx);
        let owner = cx.weak_entity();
        let pending = cx.open_window(options, move |window, cx| {
            window.set_window_title("青野足迹 · 置顶栏");
            let id = Window::window_handle(window);
            let bar = cx.new(|cx: &mut Context<Bar>| {
                if let Some(entity) = owner.upgrade() {
                    cx.observe(&entity, |_, _, cx| cx.notify()).detach();
                }
                cx.on_release(move |bar, cx| {
                    let owner = bar.owner.clone();
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |app, cx| {
                            if app.bar == Some(id) {
                                app.bar = None;
                                app.stop(cx);
                                cx.notify();
                            }
                        });
                    });
                })
                .detach();
                Bar { owner, main }
            });
            cx.new(|cx| Root::new(bar, window, cx))
        });
        cx.spawn(async move |this, cx| {
            let handle = pending.await.ok().map(AnyWindowHandle::from).filter(|h| {
                h.update(cx, |_, window, _| {
                    if overlay::keep_focus(window) && overlay::pin(window) {
                        true
                    } else {
                        window.remove_window();
                        false
                    }
                })
                .unwrap_or(false)
            });
            let _ = this.update(cx, |app, cx| {
                app.opening = false;
                app.bar = handle;
                if handle.is_none() {
                    app.notify("未能打开置顶栏，尚未开始记录", true, cx);
                } else if start {
                    app.begin(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

struct Bar {
    owner: WeakEntity<Journal>,
    main: AnyWindowHandle,
}

impl Render for Bar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(owner) = self.owner.upgrade() else {
            window.remove_window();
            return row();
        };
        let (recording, paused) = {
            let app = owner.read(cx);
            (
                app.live.is_some(),
                app.live.as_ref().is_some_and(|w| w.paused()),
            )
        };
        let dot = status_light(recording, paused, window, cx);
        let app = owner.read(cx);
        let controls = transport(app, self.owner.clone(), true);
        let status = if let Some(w) = &app.live {
            match w.signal {
                _ if w.paused() || w.stopping => app.status().0,
                Signal::Idle => "记录中 · 空闲",
                Signal::Private | Signal::Unavailable => "记录中 · 跳过",
                Signal::Waiting => "记录中 · 等待",
                _ if app.marked => "记录中 · 已标记",
                _ => "记录中",
            }
            .to_string()
        } else if app.unsaved.is_some() {
            "未保存 · 请重试".into()
        } else if let Some(count) = app.completed {
            if count == 0 {
                "已结束 · 无节点".into()
            } else {
                format!("已保存 {count} 个节点")
            }
        } else {
            "青野足迹".into()
        };
        let grip = row()
            .flex_1()
            .gap(px(4.))
            .h_full()
            .window_control_area(WindowControlArea::Drag)
            .child(kit_icon("grip-vertical", 15., fg_muted()))
            .child(dot)
            .child(
                column()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(if recording { 12. } else { 13. }))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .child(status),
                    )
                    .when(recording, |s| {
                        s.child(
                            div()
                                .font_family(MONO)
                                .text_size(px(16.))
                                .child(app.clock_text.clone()),
                        )
                    }),
            );
        let main = self.main;
        let start = self.owner.clone();
        row()
            .size_full()
            .px(px(8.))
            .gap(px(4.))
            .bg(surface_color())
            .font_family(ui_font(cx))
            .text_color(fg_color())
            .border_1()
            .border_color(border())
            .child(grip)
            .when(recording, |s| s.child(controls))
            .when(!recording, |s| {
                s.child(
                    action("bar-start", "circle-dot", "开始记录", true)
                        .disabled(!owner.read(cx).can_start())
                        .on_click(move |_, _, cx| {
                            let _ = start.update(cx, |a, cx| a.begin(cx));
                        }),
                )
            })
            .child(
                mini("open-track", "panel-top-open", "打开青野足迹")
                    .on_click(move |_, _, cx| overlay::show_main(main, cx)),
            )
            .when(!recording, |s| {
                s.child(
                    mini("close-bar", "x", "关闭置顶栏")
                        .on_click(|_, window, _| window.remove_window()),
                )
            })
    }
}
