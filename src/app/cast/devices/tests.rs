use super::{Panel, Receiver};
use gpui::{AppContext, TestAppContext, VisualTestContext, px, size};
use gpui_component::Root;

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, app| window.simulate_next_frame(app));
    cx.run_until_parked();
    cx.update(|window, app| window.draw(app).clear(app));
}

#[gpui::test]
fn separate_drafts_and_send_to_selected_device(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let receiver = Receiver::test_pair(dir.path().join("devices")).unwrap();
    let view = receiver.snapshot();
    let first = view.devices[0].id.clone();
    let second = view.devices[1].id.clone();
    cx.update(|app| {
        gpui_component::init(app);
        crate::theme::sync_components(app);
        app.set_reduce_motion(true);
    });
    let panel = cx.new(|cx| {
        let mut panel = Panel::default();
        panel.receiver = Some(receiver);
        panel.view = view;
        panel.visible = true;
        panel.focus = Some(cx.focus_handle());
        panel
    });
    let (_, cx) = cx.add_window_view(|w, cx| Root::new(panel.clone(), w, cx));
    for (theme, width, height) in [("light", 1060., 690.), ("dark", 640., 404.)] {
        let extent = size(px(width), px(height));
        cx.simulate_resize(extent);
        panel.update(cx, |panel, cx| {
            crate::theme::apply_theme(theme, "teal");
            crate::theme::sync_components(cx);
            panel.viewport = extent;
            cx.notify();
        });
        draw(cx);
        let list = cx.debug_bounds("device-messages").unwrap();
        let entry = cx.debug_bounds("device-entry").unwrap();
        let compose = cx.debug_bounds("device-compose").unwrap();
        assert!(
            list.size.height > px(90.) && list.bottom() <= compose.top() + px(1.),
            "{list:?} {compose:?}"
        );
        assert!(
            entry.size.width > px(180.) && entry.right() <= extent.width,
            "{entry:?}"
        );
    }
    let input = cx.debug_bounds("device-entry").unwrap();
    cx.simulate_click(input.center(), Default::default());
    cx.simulate_keystrokes("a b c");
    draw(cx);
    panel.update(cx, |panel, _| panel.inbox.revealed = true);
    let other = cx.debug_bounds("device-1").unwrap();
    cx.simulate_click(other.center(), Default::default());
    draw(cx);
    panel.read_with(cx, |panel, cx| {
        assert!(!panel.inbox.revealed);
        assert!(panel.inbox.selected.as_ref() == Some(&second));
        assert_eq!(panel.inbox.drafts[&first].read(cx).value().as_ref(), "abc");
        assert!(panel.inbox.drafts[&second].read(cx).value().is_empty());
    });
    cx.simulate_click(input.center(), Default::default());
    cx.simulate_keystrokes("x shift-enter y z enter");
    draw(cx);
    panel.read_with(cx, |panel, cx| {
        let receiver = panel.receiver.as_ref().unwrap();
        assert!(receiver.messages(&first).is_empty());
        assert_eq!(&*receiver.messages(&second)[0].body, "x\nyz");
        assert!(panel.inbox.drafts[&second].read(cx).value().is_empty());
    });
}
