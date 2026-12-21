use super::frame;
use gpui::{
    AppContext, Context, InteractiveElement, IntoElement, ParentElement, Render, Styled,
    TestAppContext, Window, div, px, size,
};
use gpui_component::{
    Root, WindowExt,
    button::Button,
    dialog::{DialogFooter, DialogId},
};

#[derive(Default)]
struct Host {
    selected: Option<&'static str>,
    dialog: Option<DialogId>,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match (self.selected, self.dialog) {
            (Some(title), None) => {
                let owner = cx.weak_entity();
                self.dialog = Some(window.open_dialog(cx, move |dialog, _, _| {
                    let owner = owner.clone();
                    dialog
                        .on_ok(|_, _, _| false)
                        .on_close(move |_, _, cx| {
                            let _ = owner.update(cx, |host, cx| {
                                host.selected = None;
                                host.dialog = None;
                                cx.notify();
                            });
                        })
                        .title(title)
                        .description("Connection details")
                        .child("Host")
                        .footer(
                            DialogFooter::new().child(
                                div()
                                    .debug_selector(|| "dialog-button".into())
                                    .child(Button::new("edit").label("Edit")),
                            ),
                        )
                }));
            }
            (None, Some(id)) => {
                window.close_dialog_by_id(id, cx);
                self.dialog = None;
            }
            _ => {}
        }
        div().size_full()
    }
}

#[gpui::test]
fn dialog_retains_its_surface_until_exit_finishes(cx: &mut TestAppContext) {
    cx.update(|app| {
        gpui_component::init(app);
        app.set_reduce_motion(false);
    });
    let host = cx.new(|_| Host::default());
    let (_, cx) = cx.add_window_view(|window, cx| Root::new(host.clone(), window, cx));
    cx.simulate_resize(size(px(1000.), px(800.)));
    frame(cx, 0);
    for escape in [true, false] {
        host.update(cx, |host, cx| {
            host.selected = Some("Connection");
            cx.notify();
        });
        frame(cx, 0);
        frame(cx, 100);
        let entering = cx.debug_bounds("dialog-0").unwrap();
        frame(cx, 200);
        let resting = cx.debug_bounds("dialog-0").unwrap();
        assert!(entering.top() < resting.top());
        assert!((resting.top() - px(80.)).abs() <= px(1.));
        let footer = cx.debug_bounds("dialog-footer-0").unwrap();
        assert!((resting.size.width - footer.size.width - px(2.)).abs() <= px(1.));
        assert!((resting.bottom() - footer.bottom() - px(1.)).abs() <= px(1.));
        assert!((footer.size.height - px(64.)).abs() <= px(1.), "{footer:?}");
        let button = cx.debug_bounds("dialog-button").unwrap();
        assert!(
            (resting.right() - button.right() - px(17.)).abs() <= px(1.),
            "{button:?} in {resting:?}"
        );
        assert!(
            (resting.bottom() - button.bottom() - px(17.)).abs() <= px(1.),
            "{button:?} in {resting:?}"
        );
        if escape {
            cx.simulate_keystrokes("escape");
        } else {
            host.update(cx, |host, cx| {
                host.selected = None;
                cx.notify();
            });
        }
        frame(cx, 0);
        frame(cx, 125);
        let leaving = cx.debug_bounds("dialog-0").unwrap();
        assert_eq!(leaving.size, resting.size);
        assert!(leaving.top() < resting.top());
        frame(cx, 150);
        assert!(cx.debug_bounds("dialog-0").is_none());
    }
}

#[gpui::test]
fn dialog_uses_one_popover_surface_in_both_modes(cx: &mut TestAppContext) {
    use gpui_component::{Theme, ThemeMode};

    cx.update(|app| {
        gpui_component::init(app);
        app.set_reduce_motion(true);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|_| Host::default());
        Root::new(view, window, cx)
    });
    cx.simulate_resize(size(px(1000.), px(800.)));
    frame(cx, 0);
    cx.update(|window, app| {
        window.open_dialog(app, |dialog, _, _| {
            dialog
                .title("Account")
                .footer(DialogFooter::new().child("Save"))
        });
    });
    // 保持弹窗打开并切换主题，检查实际绘制结果，避免仅验证调色板赋值。
    for (mode, color) in [(ThemeMode::Dark, 0x272828), (ThemeMode::Light, 0xffffff)] {
        let expected = gpui::Hsla::from(gpui::rgb(color));
        cx.update(|_, app| {
            Theme::change(mode, None, app);
            Theme::update(app, |theme| theme.popover = expected);
        });
        frame(cx, 0);
        let surface = cx.debug_bounds("dialog-0").unwrap();
        let footer = cx.debug_bounds("dialog-footer-0").unwrap();
        cx.update(|window, _| {
            // 仅检查与容器同尺寸的绘制层，排除按钮等子控件自己的底色。
            let scale = window.scale_factor();
            let quads = window.painted_quads();
            let fills = |bounds: gpui::Bounds<gpui::Pixels>| {
                let scaled = bounds.scale(scale);
                quads.iter().filter(move |quad| quad.bounds == scaled)
            };
            assert!(fills(surface).any(|q| q.background.as_solid() == Some(expected)));
            assert!(fills(footer).all(|q| q.background.as_solid().is_some_and(|c| c.a == 0.)));
        });
    }
}

#[gpui::test]
fn dialog_spacing_and_scroll_in_a_small_window(cx: &mut TestAppContext) {
    cx.update(|app| {
        gpui_component::init(app);
        app.set_reduce_motion(true);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|_| Host::default());
        Root::new(view, window, cx)
    });
    cx.simulate_resize(size(px(420.), px(360.)));
    frame(cx, 0);
    for long in [false, true] {
        cx.update(|window, cx| {
            window.open_dialog(cx, move |dialog, _, _| {
                let dialog = dialog
                    .title(div().debug_selector(|| "title".into()).h(px(20.)))
                    .description(div().debug_selector(|| "description".into()).h(px(20.)))
                    .child(
                        div()
                            .debug_selector(|| "body".into())
                            .flex_none()
                            .h(px(if long { 900. } else { 80. })),
                    );
                if long {
                    dialog.footer(DialogFooter::new().child(Button::new("save").label("Save")))
                } else {
                    dialog
                }
            })
        });
        frame(cx, 0);
        let surface = cx.debug_bounds("dialog-0").unwrap();
        let title = cx.debug_bounds("title").unwrap();
        let description = cx.debug_bounds("description").unwrap();
        let body = cx.debug_bounds("body").unwrap();
        assert!(
            (description.top() - title.bottom() - px(8.)).abs() <= px(1.),
            "{title:?} {description:?}"
        );
        assert!(
            (body.top() - description.bottom() - px(16.)).abs() <= px(1.),
            "{description:?} {body:?}"
        );
        assert!(surface.size.width < px(420.) && surface.bottom() <= px(360.));
        if long {
            let footer = cx.debug_bounds("dialog-footer-0").unwrap();
            assert!(footer.bottom() <= surface.bottom() && footer.top() > body.top());
            assert!(body.bottom() > surface.bottom());
        } else {
            assert!(cx.debug_bounds("dialog-footer-0").is_none());
            assert!(
                (surface.bottom() - body.bottom() - px(17.)).abs() <= px(1.),
                "{surface:?} {body:?}"
            );
        }
        cx.update(|w, app| w.close_dialog(app));
        frame(cx, 0);
    }
}
