use super::*;

#[derive(Default)]
pub(super) struct Panes {
    pub api_height: f32,
    pub sql_height: f32,
    pub compact: Option<bool>,
    pub short: bool,
    pub saved: (bool, bool, bool),
    pub api_hidden: bool,
    pub db_hidden: bool,
    pub expanded: bool,
    pub api_history: bool,
    pub sort: Option<(usize, bool)>,
    dragging: Option<(bool, f32, f32)>,
}

impl Panes {
    pub fn height(&self, api: bool, window: &Window, side: bool) -> f32 {
        let h = window.viewport_size().height.as_f32() - if side { 0. } else { 42. };
        if api {
            let value = if self.api_height > 0. {
                self.api_height
            } else {
                (h - 246.) * 0.45
            };
            value.clamp(96., (h - 430.).max(96.))
        } else {
            let value = if self.sql_height > 0. {
                self.sql_height
            } else {
                (h - 245.) * 0.34
            };
            value.clamp(76., (h - 430.).max(76.))
        }
    }
}

impl GxboardApp {
    pub(super) fn splitter(&self, api: bool, height: f32, cx: &mut Context<Self>) -> AnyElement {
        use gpui_component::tooltip::Tooltip;
        let active = self.features.panes.dragging.is_some();
        div()
            .id(if api { "resize-http" } else { "resize-sql" })
            .w_full()
            .h(px(15.))
            .tooltip(|w, cx| Tooltip::new("上下拖动调整高度 · 双击恢复默认").build(w, cx))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .bg(if active {
                picked_color()
            } else {
                inset_color()
            })
            .cursor(CursorStyle::ResizeUpDown)
            .hover(|s| s.bg(picked_color()))
            .child(
                div()
                    .w(px(54.))
                    .h(px(3.))
                    .rounded_full()
                    .bg(fg_muted().opacity(0.5)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |a, e: &MouseDownEvent, _, cx| {
                    let panes = &mut a.features.panes;
                    if e.click_count > 1 {
                        if api {
                            panes.api_height = 0.;
                        } else {
                            panes.sql_height = 0.;
                        }
                    } else {
                        panes.dragging = Some((api, e.position.y.as_f32(), height));
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .into_any_element()
    }
    pub(super) fn drag_surface(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (api, origin, start) = self.features.panes.dragging?;
        Some(
            div()
                .id("resize-overlay")
                .absolute()
                .inset_0()
                .occlude()
                .cursor(CursorStyle::ResizeUpDown)
                .on_mouse_move(cx.listener(move |a, e: &MouseMoveEvent, w, cx| {
                    let panes = &mut a.features.panes;
                    if e.pressed_button != Some(MouseButton::Left) {
                        panes.dragging = None;
                    } else {
                        let height = (start + e.position.y.as_f32() - origin).max(1.);
                        let side = a.state.settings.layout == "side";
                        if api {
                            panes.api_height = height;
                            panes.api_height = panes.height(true, w, side);
                        } else {
                            panes.sql_height = height;
                            panes.sql_height = panes.height(false, w, side);
                        }
                    }
                    cx.notify();
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|a, _, _, cx| {
                        a.features.panes.dragging = None;
                        cx.notify();
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|a, _, _, cx| {
                        a.features.panes.dragging = None;
                        cx.notify();
                    }),
                )
                .into_any_element(),
        )
    }
}
