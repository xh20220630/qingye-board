use gpui::*;
use gpui_component::WindowExt;
pub(super) use crate::overlay::{keep_focus, options, show_main};

// 原生子控件不参与 GPUI 裁剪。用绘制后的实际区域定位，浮层遮挡时暂时隐藏。
pub(super) fn native_surface<V: 'static>(
    cx: &Context<V>,
    mount: fn(&V, Bounds<DevicePixels>),
) -> impl IntoElement + use<V> {
    let view = cx.weak_entity();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            if let Some(view) = view.upgrade() {
                let clipped = if gpui_base::GlobalState::is_in_deferred_context(cx)
                    || window.has_active_dialog(cx)
                {
                    Bounds::default()
                } else {
                    bounds.intersect(&window.content_mask().bounds)
                };
                mount(
                    view.read(cx),
                    clipped.to_device_pixels(window.scale_factor()),
                );
            }
        },
    )
    .absolute()
    .inset_0()
}

pub(super) fn hidden_surface(app: super::DesktopApp) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .bg(crate::theme::surface_color())
        .text_color(crate::theme::fg_secondary())
        .text_size(px(13.))
        .child(crate::ui::desk_texture())
        .child(crate::ui::desktop::app_icon(app, 56.))
        .child("画面已暂时隐藏")
}

#[cfg(all(test, feature = "workspace-tests"))]
mod tests {
    use super::native_surface;
    use gpui::{
        Bounds, Context, DevicePixels, TestAppContext, Window, div, point, prelude::*, px, size,
    };
    use std::{cell::Cell, rc::Rc};

    struct Probe(Rc<Cell<Bounds<DevicePixels>>>);

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().relative().size_full().child(
                div()
                    .absolute()
                    .left(px(60.))
                    .top(px(30.))
                    .w(px(300.))
                    .h(px(180.))
                    .overflow_hidden()
                    .child(
                        div()
                            .relative()
                            .w(px(500.))
                            .h(px(250.))
                            .child(native_surface(cx, |probe, bounds| probe.0.set(bounds))),
                    ),
            )
        }
    }

    #[gpui::test]
    fn native_surface_uses_clipped_content_and_yields_to_popovers(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let area = Rc::new(Cell::new(Bounds::default()));
        let (_, cx) = cx.add_window_view(|window, cx| {
            let probe = cx.new(|_| Probe(area.clone()));
            gpui_component::Root::new(probe, window, cx)
        });
        cx.simulate_resize(size(px(900.), px(620.)));
        let actual = cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            area.get().to_pixels(window.scale_factor())
        });
        assert_eq!(
            actual,
            Bounds::new(point(px(60.), px(30.)), size(px(300.), px(180.)))
        );
        let popup = cx.update(|window, cx| {
            let popup = gpui_base::GlobalState::register_deferred_popover(cx);
            window.draw(cx).clear(cx);
            popup
        });
        assert!(area.get().is_empty());
        drop(popup);
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert_eq!(area.get().to_pixels(window.scale_factor()), actual);
        });
    }
}
