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
    // 可分配高度已去除系统标题和 Dock。预留页脚、工具条、分隔条及最小结果区。
    pub fn height(&self, api: bool, available: f32) -> f32 {
        let (saved, minimum, ratio) = if api {
            (self.api_height, 96., 0.45)
        } else {
            (self.sql_height, 76., 0.34)
        };
        let preferred = if saved > 0. {
            saved
        } else {
            (available - 184.) * ratio
        };
        // 这里只裁剪显示值，切回较大的工作区时恢复原拖动高度。
        preferred.clamp(minimum, (available - 368.).max(minimum))
    }
}

impl GxboardApp {
    pub(super) fn splitter(&self, api: bool, height: f32, cx: &mut Context<Self>) -> AnyElement {
        use gpui_component::tooltip::Tooltip;
        let active = self.features.panes.dragging.is_some();
        // 整个 12 px 区域可拖动，业务事件只绑定在实际可调整的分隔条上。
        ws::separator(active)
            .id(if api { "resize-http" } else { "resize-sql" })
            .tooltip(|w, cx| Tooltip::new("上下拖动调整高度 · 双击恢复默认").build(w, cx))
            .cursor(CursorStyle::ResizeUpDown)
            .hover(|s| s.bg(hover_fill()))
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
                    let available = a.frame(w).height;
                    let panes = &mut a.features.panes;
                    if e.pressed_button != Some(MouseButton::Left) {
                        panes.dragging = None;
                    } else {
                        let height = (start + e.position.y.as_f32() - origin).max(1.);
                        if api {
                            panes.api_height = height;
                            panes.api_height = panes.height(true, available);
                        } else {
                            panes.sql_height = height;
                            panes.sql_height = panes.height(false, available);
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

#[cfg(test)]
mod tests {
    use super::Panes;
    #[test]
    fn splitters_survive_docking_and_resizing() {
        let p = Panes {
            api_height: 245.,
            sql_height: 291.,
            ..Default::default()
        };
        for api in [true, false] {
            let initial = p.height(api, 752.);
            assert!(p.height(api, 480.) <= 112.);
            assert_eq!(p.height(api, 752.), initial);
            assert!(p.height(api, 0.).is_finite());
        }
    }
}
