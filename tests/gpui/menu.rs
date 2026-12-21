use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, Pixels, Point, Render, Styled,
    TestAppContext, VisualTestContext, Window, div, point, px,
};
use gpui_component::{
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
};
use std::{cell::Cell, rc::Rc, time::Duration};

struct Host {
    runs: Rc<Cell<u32>>,
    bottom: bool,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let runs = self.runs.clone();
        let trigger = Button::new("trigger")
            .label("Open")
            .w(px(90.))
            .h(px(32.))
            .dropdown_menu(move |menu, window, cx| {
                let selected = runs.clone();
                menu.item(PopupMenuItem::new("Unavailable").disabled(true))
                    .item(
                        PopupMenuItem::element(|_, _| {
                            div()
                                .debug_selector(|| "command".into())
                                .size(px(16.))
                                .child("A")
                        })
                        .accessibility_label("Run")
                        .on_click(move |_, _, _| selected.set(selected.get() + 1)),
                    )
                    .separator()
                    .submenu("Export", window, cx, |nested, _, _| {
                        nested.item(
                            PopupMenuItem::element(|_, _| {
                                div()
                                    .debug_selector(|| "format".into())
                                    .size(px(16.))
                                    .child("CSV")
                            })
                            .accessibility_label("CSV")
                            .on_click(|_, _, _| {}),
                        )
                    })
            });
        let row = div().absolute().left(px(24.));
        let row = if self.bottom {
            row.bottom(px(20.))
        } else {
            row.top(px(20.))
        };
        div().size_full().child(row.child(trigger))
    }
}

fn frame(cx: &mut VisualTestContext, millis: u64) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    cx.update(|window, app| window.simulate_next_frame(app));
    cx.run_until_parked();
    cx.update(|window, app| window.draw(app).clear(app));
}

fn setup(
    cx: &mut TestAppContext,
    bottom: bool,
    reduce: bool,
) -> (&mut VisualTestContext, Point<Pixels>, Rc<Cell<u32>>) {
    cx.update(|app| {
        gpui_component::init(app);
        app.set_reduce_motion(reduce);
    });
    let runs = Rc::new(Cell::new(0));
    let (_, cx) = cx.add_window_view(|_, _| Host {
        runs: runs.clone(),
        bottom,
    });
    let height = cx.update(|window, app| {
        window.draw(app).clear(app);
        window.viewport_size().height
    });
    (
        cx,
        point(px(55.), if bottom { height - px(36.) } else { px(36.) }),
        runs,
    )
}

#[gpui::test]
fn menu_flips_above_low_trigger(cx: &mut TestAppContext) {
    let (cx, trigger, _) = setup(cx, true, false);
    cx.simulate_click(trigger, Default::default());
    frame(cx, 180);
    let row = cx.debug_bounds("command").expect("visible menu");
    assert!(
        row.bottom() < trigger.y - px(16.),
        "{row:?} should be above {trigger:?}"
    );
    cx.simulate_keystrokes("escape");
    frame(cx, 0);
    assert!(cx.debug_bounds("command").is_none());
}

#[gpui::test]
fn keyboard_skips_disabled_and_separator(cx: &mut TestAppContext) {
    let (cx, trigger, runs) = setup(cx, false, true);
    cx.simulate_click(trigger, Default::default());
    assert!(cx.debug_bounds("command").unwrap().top() > trigger.y + px(16.));
    cx.simulate_keystrokes("down down right");
    frame(cx, 0);
    assert!(cx.debug_bounds("format").is_some());
    cx.simulate_keystrokes("escape");
    frame(cx, 0);
    assert!(cx.debug_bounds("command").is_none());
    cx.simulate_click(trigger, Default::default());
    cx.simulate_keystrokes("down enter");
    frame(cx, 0);
    assert_eq!(runs.get(), 1);
    assert!(cx.debug_bounds("command").is_none());
}

#[gpui::test]
fn exit_reverses_and_command_only_runs_once(cx: &mut TestAppContext) {
    let (cx, trigger, runs) = setup(cx, false, false);
    cx.simulate_click(trigger, Default::default());
    frame(cx, 180);
    cx.simulate_click(trigger, Default::default());
    frame(cx, 30);
    assert!(
        cx.debug_bounds("command").is_some(),
        "exit should still be visible"
    );
    cx.simulate_click(trigger, Default::default());
    frame(cx, 180);
    let command = cx.debug_bounds("command").expect("menu reopened").center();
    cx.simulate_click(command, Default::default());
    cx.simulate_click(command, Default::default());
    frame(cx, 160);
    assert_eq!(runs.get(), 1);
    assert!(cx.debug_bounds("command").is_none());
}

#[gpui::test]
fn reduced_motion_closes_on_the_outside_press(cx: &mut TestAppContext) {
    let (cx, trigger, _) = setup(cx, false, true);
    cx.simulate_click(trigger, Default::default());
    assert!(cx.debug_bounds("command").is_some());
    cx.simulate_click(point(px(500.), px(400.)), Default::default());
    frame(cx, 0);
    assert!(cx.debug_bounds("command").is_none());
}

#[gpui::test]
fn submenu_opens_on_hover_and_closes_with_its_parent(cx: &mut TestAppContext) {
    let (cx, trigger, _) = setup(cx, false, false);
    cx.simulate_click(trigger, Default::default());
    frame(cx, 180);
    let row = cx.debug_bounds("command").unwrap();
    // Skip the 32 px row and the 9 px separator.
    let export = row.center() + point(px(0.), px(41.));
    cx.simulate_mouse_move(export, None, Default::default());
    frame(cx, 180);
    let format = cx.debug_bounds("format").expect("nested menu");
    assert!(format.left() > row.right());
    cx.simulate_click(format.center(), Default::default());
    frame(cx, 180);
    assert!(cx.debug_bounds("command").is_none());
    assert!(cx.debug_bounds("format").is_none());
}

#[cfg(test)]
mod dialog;
