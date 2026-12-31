use super::{DesktopApp, GxboardApp, PersistentState, state};
use gpui::{AppContext, TestAppContext, VisualTestContext, px, size};
use gpui_component::Root;

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, app| window.simulate_next_frame(app));
    cx.run_until_parked();
    cx.update(|window, app| window.draw(app).clear(app));
}

#[gpui::test]
fn ime_preedit_survives_redraw_in_search_and_chat_fields(cx: &mut TestAppContext) {
    use gpui::{Entity, EntityInputHandler};
    use gpui_base::input::{InputBaseState, InputModeKind};
    use gpui_component::WindowExt;

    const ORIGINAL: &str = "📦待改完成";
    fn replace_word<M: InputModeKind>(
        input: &Entity<InputBaseState<M>>,
        board: &Entity<GxboardApp>,
        cx: &mut VisualTestContext,
    ) {
        cx.update(|w, cx| {
            input.update(cx, |s, cx| {
                assert_eq!(s.value().as_ref(), ORIGINAL);
                s.set_selections(vec![("📦".len().."📦待改".len(), false)], cx);
                s.replace_and_mark_text_in_range(None, "ding", Some(4..4), w, cx);
            });
            board.update(cx, |_, cx| cx.notify());
        });
        draw(cx);
        cx.update(|w, cx| {
            input.update(cx, |s, cx| {
                assert_eq!(s.value().as_ref(), "📦ding完成");
                assert_eq!(s.marked_text_range(w, cx), Some(2..6));
                s.replace_text_in_range(None, "订单", w, cx);
            });
        });
        draw(cx);
        assert_eq!(input.read_with(cx, |s, _| s.cursor()), "📦订单".len());
    }

    cx.update(|app| {
        gpui_component::init(app);
        crate::theme::sync_components(app);
        app.set_reduce_motion(true);
    });
    let board = cx.new(|cx| {
        let mut app =
            GxboardApp::from_workspace(PersistentState::default(), Default::default(), cx);
        app.open_desktop_app(DesktopApp::Library, cx);
        app.features.forms.home_search = ORIGINAL.into();
        app.features.active_input = Some(state::InputId::HomeSearch);
        app
    });
    let (_, cx) = cx.add_window_view(|w, cx| Root::new(board.clone(), w, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    draw(cx);
    let search = cx.update(|w, cx| w.focused_input(cx).unwrap().as_input().unwrap().clone());
    replace_word(&search, &board, cx);
    board.update(cx, |app, cx| {
        assert_eq!(app.features.forms.home_search, "📦订单完成");
        app.features.forms.chat_input = ORIGINAL.into();
        app.toggle_assistant(cx);
    });
    draw(cx);
    let chat = cx.update(|w, cx| w.focused_input(cx).unwrap().as_textarea().unwrap().clone());
    replace_word(&chat, &board, cx);
    board.update(cx, |app, cx| {
        assert_eq!(app.features.forms.chat_input, "📦订单完成");
        app.features.forms.chat_input.clear();
        cx.notify();
    });
    draw(cx);
    assert!(chat.read_with(cx, |s, _| s.value().is_empty()));
}

#[gpui::test]
fn note_title_click_inside_final_parentheses_inserts_before_closing_mark(cx: &mut TestAppContext) {
    use gpui_component::WindowExt;

    const TITLE: &str = "检索工具的证据强度备忘（）";
    cx.update(|app| {
        gpui_component::init(app);
        quiet_md_editor::embed::init(
            quiet_md_editor::embed::library_root(PersistentState::store_dir()),
            app,
        );
        crate::theme::sync_components(app);
        app.set_reduce_motion(true);
    });
    let board = cx.new(|cx| {
        let mut app =
            GxboardApp::from_workspace(PersistentState::default(), Default::default(), cx);
        app.open_notebook_window(cx);
        app.features.forms.note_title = TITLE.into();
        app.features.notes.desktop.focus = Some(state::InputId::NoteTitle);
        app
    });
    let (_, cx) = cx.add_window_view(|window, cx| Root::new(board.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(800.)));
    draw(cx);
    let input = cx.update(|window, app| {
        window
            .focused_input(app)
            .unwrap()
            .as_input()
            .unwrap()
            .clone()
    });
    let closing = TITLE.find('）').unwrap();
    let glyph = input.read_with(cx, |state, _| {
        assert_eq!(state.value().as_ref(), TITLE);
        state.range_to_bounds(&(closing..TITLE.len())).unwrap()
    });
    assert!(glyph.size.width > px(0.));
    let click = gpui::point(glyph.left() + glyph.size.width * 0.15, glyph.center().y);
    cx.simulate_mouse_move(click, None, Default::default());
    cx.simulate_click(click, Default::default());
    draw(cx);
    let cursor = input.read_with(cx, |state, _| state.cursor());
    cx.simulate_input("补充");
    draw(cx);
    let updated = board.read_with(cx, |app, _| app.features.forms.note_title.clone());
    assert_eq!(
        updated, "检索工具的证据强度备忘（补充）",
        "点击位置 {click:?}，右括号 {glyph:?}，光标 {cursor}"
    );
    assert_eq!(cursor, closing);
}

#[cfg(debug_assertions)]
#[gpui::test]
fn note_panels_reverse_and_fit_the_narrow_workspace(cx: &mut TestAppContext) {
    use std::time::Duration;
    cx.update(|app| {
        gpui_component::init(app);
        quiet_md_editor::embed::init(
            quiet_md_editor::embed::library_root(PersistentState::store_dir()),
            app,
        );
        crate::theme::sync_components(app);
        app.set_reduce_motion(false);
    });
    let board = cx.new(|cx| {
        let mut state = PersistentState::default();
        state.settings.layout = "bottom".into();
        let mut app = GxboardApp::from_workspace(state, Default::default(), cx);
        app.open_notebook_window(cx);
        app.features.forms.note_body = "保留这份草稿".into();
        app
    });
    let (_, cx) = cx.add_window_view(|window, cx| Root::new(board.clone(), window, cx));
    cx.simulate_resize(size(px(1320.), px(850.)));
    draw(cx);
    let toggle = |cx: &mut VisualTestContext| {
        let header = cx.debug_bounds("notes-header").unwrap();
        cx.simulate_click(
            gpui::point(header.left() + px(16.), header.top() + px(16.)),
            Default::default(),
        );
        draw(cx);
    };
    let initial = cx.debug_bounds("notes-editor").unwrap();
    let single = cx.debug_bounds("note-format-bar").unwrap();
    toggle(cx);
    cx.executor().advance_clock(Duration::from_millis(50));
    draw(cx);
    let midway = cx.debug_bounds("notes-editor").unwrap();
    assert!(
        midway.left() < initial.left() && midway.left() > px(40.),
        "{midway:?}"
    );
    toggle(cx);
    cx.executor().advance_clock(Duration::from_millis(240));
    draw(cx);
    assert_eq!(cx.debug_bounds("notes-editor").unwrap(), initial);

    let body_top = cx.debug_bounds("note-body").unwrap().top();
    board.update(cx, |app, cx| {
        app.features.notes.format_hidden = true;
        cx.notify();
    });
    draw(cx);
    cx.executor().advance_clock(Duration::from_millis(50));
    draw(cx);
    let moving = cx.debug_bounds("note-body").unwrap().top();
    cx.executor().advance_clock(Duration::from_millis(200));
    draw(cx);
    assert!(cx.debug_bounds("note-body").unwrap().top() < moving && moving < body_top);
    cx.update(|_, app| app.set_reduce_motion(true));
    board.update(cx, |app, cx| {
        app.features.notes.format_hidden = false;
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("notes-sync").is_none());
    let switch = |cx: &mut VisualTestContext, tab: &'static str| {
        let target = cx.debug_bounds(tab).unwrap();
        cx.simulate_click(target.center(), Default::default());
        draw(cx);
        assert!(cx.debug_bounds("publish-body").is_none());
    };
    switch(cx, "notebook-nav-1");
    assert!(cx.debug_bounds("website-page").is_some());
    switch(cx, "notebook-nav-2");
    assert!(cx.debug_bounds("site-page").is_some());
    assert!(cx.debug_bounds("notes-editor").is_none());
    board.update(cx, |app, _| {
        app.features.forms.publish_url = "example.org".into()
    });
    switch(cx, "notebook-nav-0");
    switch(cx, "notebook-nav-2");
    assert_eq!(
        board.read_with(cx, |a, _| a.features.forms.publish_url.clone()),
        "example.org"
    );
    switch(cx, "notebook-nav-0");
    cx.simulate_resize(size(px(780.), px(590.)));
    draw(cx);
    assert!(cx.debug_bounds("notes-library").is_none());
    toggle(cx);
    let editor = cx.debug_bounds("notes-editor").unwrap();
    let library = cx.debug_bounds("notes-library").unwrap();
    let wrapped = cx.debug_bounds("note-format-bar").unwrap();
    assert!(library.right() <= editor.left() && editor.right() <= px(780.));
    assert!(wrapped.size.height > single.size.height && wrapped.right() <= editor.right());
    assert!(cx.debug_bounds("note-body").unwrap().size.height > px(32.));
    board.update(cx, |app, cx| {
        app.features.notes.format_hidden = true;
        app.schedule_drafts(cx);
        app.flush_drafts();
        assert!(!app.features.notes.draft_error);
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("note-format-bar").is_none());
    assert_eq!(
        board.read_with(cx, |app, _| app.features.forms.note_body.clone()),
        "保留这份草稿"
    );
}

#[gpui::test]
fn quit_preserves_note_drafts_and_blocks_unsaved_changes(cx: &mut TestAppContext) {
    let board = cx.new(|cx| {
        GxboardApp::from_workspace(
            PersistentState::default(),
            state::FeatureState::default(),
            cx,
        )
    });
    board.update(cx, |app, cx| {
        assert!(!app.review_quit(cx));
        app.features.notes.draft_load_error = true;
        app.features.notes.draft_error = true;
        app.features.forms.note_body = "本机未保存的修改".into();
        app.schedule_drafts(cx);
        assert!(app.review_quit(cx));
        assert!(app.recovery.exit_warning.take().unwrap().contains("笔记"));
        app.features.notes.draft_load_error = false;
        assert!(!app.review_quit(cx));
        assert_eq!(app.features.notes.written, app.features.notes.revision);
    });
}

#[gpui::test]
fn desktop_navigation_keeps_one_host_and_preserves_app_state(cx: &mut TestAppContext) {
    cx.update(|app| {
        gpui_component::init(app);
        quiet_md_editor::embed::init(
            quiet_md_editor::embed::library_root(PersistentState::store_dir()),
            app,
        );
        crate::theme::sync_components(app);
        app.set_reduce_motion(true);
    });
    let board = cx.new(|cx| {
        let mut state = PersistentState::default();
        state.settings.reduced_motion = true;
        state.quick_tools = vec!["live".into()];
        let mut features = state::FeatureState::default();
        features.notes.load_drafts(&state.notes);
        GxboardApp::from_workspace(state, features, cx)
    });
    let (_, cx) = cx.add_window_view(|window, cx| Root::new(board.clone(), window, cx));
    board.read_with(cx, |app, _| {
        for name in ["数据库", "新建请求", "接口测试", "软件服务", "AI 工具集"] {
            assert!(app.command_catalog(name).is_empty(), "已移除的入口 {name}");
        }
    });
    for (layout, width, height) in [
        ("side", 1320., 850.),
        ("top", 780., 590.),
        ("top", 1230., 740.),
        ("bottom", 980., 680.),
    ] {
        cx.simulate_resize(size(px(width), px(height)));
        for page in [0, 2, 6, 7, 8, 9, 10, 6, 0] {
            board.update(cx, |app, cx| {
                app.state.settings.layout = layout.into();
                if page == 8 {
                    app.use_empty_project_snapshot();
                }
                app.visit_page(page, cx);
            });
            draw(cx);
            assert_eq!(board.read_with(cx, |app, _| app.page_index()), page);
            cx.update(|_, app| assert_eq!(app.windows().len(), 1));
            #[cfg(debug_assertions)]
            {
                let close = cx.debug_bounds("titlebar-close").unwrap();
                assert!(
                    close.right() <= px(width + 1.),
                    "{layout} {width}: {close:?}"
                );
                if page == 6 {
                    let editor = cx.debug_bounds("notes-editor").unwrap();
                    assert!(editor.left() >= px(0.) && editor.right() <= px(width));
                    assert!(editor.top() >= px(0.) && editor.bottom() <= px(height));
                }
            }
        }
    }

    cx.simulate_keystrokes("ctrl-k");
    draw(cx);
    assert!(board.read_with(cx, |app, _| app.features.studio.palette));
    cx.simulate_keystrokes("pagedown");
    draw(cx);
    assert!(board.read_with(cx, |app, _| app.features.studio.cursor > 0));
    cx.simulate_keystrokes("pageup");
    draw(cx);
    assert_eq!(board.read_with(cx, |app, _| app.features.studio.cursor), 0);
    cx.simulate_keystrokes("down");
    draw(cx);
    assert_eq!(board.read_with(cx, |app, _| app.features.studio.cursor), 1);
    cx.simulate_keystrokes("up enter");
    draw(cx);
    assert_eq!(
        board.read_with(cx, |app, _| (
            app.features.studio.palette,
            app.page_index(),
            app.in_live_room()
        )),
        (false, 9, true)
    );

    board.update(cx, |app, cx| {
        app.visit_page(6, cx);
        app.note_new(cx);
        app.features.forms.note_title = "一份笔记".into();
        app.features.forms.note_body = "保存版本".into();
        app.note_save(cx);
        assert!(!app.note_dirty());
        let id = app.state.notes[0].id.clone();
        app.features.forms.note_body = "未保存的版本".into();
        app.note_new(cx);
        app.note_select(&id, cx);
        assert!(app.note_dirty());
        assert_eq!(app.features.forms.note_body, "未保存的版本");
        assert_eq!(app.state.notes[0].body, "保存版本");
        assert!(app.delete_saved_note(&id).is_err());
    });
    draw(cx);
    cx.simulate_keystrokes("ctrl-k");
    draw(cx);
    cx.simulate_keystrokes("escape");
    draw(cx);
    board.read_with(cx, |app, _| {
        assert!(!app.features.studio.palette);
        assert!(app.desktop.active() == Some(DesktopApp::Notes));
        assert_eq!(app.features.forms.note_body, "未保存的版本");
    });
    cx.simulate_keystrokes("ctrl-m");
    draw(cx);
    assert_eq!(
        board.read_with(cx, |app, _| app.desktop.active()),
        Some(DesktopApp::Entertainment)
    );
    cx.simulate_keystrokes("ctrl-7");
    draw(cx);
    board.read_with(cx, |app, _| {
        assert!(app.desktop.active() == Some(DesktopApp::Notes));
        assert_eq!(app.features.forms.note_body, "未保存的版本");
    });
    board.update(cx, |app, cx| app.visit_page(0, cx));
    draw(cx);
    cx.simulate_keystrokes("ctrl-f");
    draw(cx);
    cx.simulate_input("orders");
    draw(cx);
    assert_eq!(
        board.read_with(cx, |a, _| a.features.forms.home_search.clone()),
        "orders"
    );
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(board.read_with(cx, |a, _| a.features.forms.home_search.is_empty()));
    cx.simulate_keystrokes("ctrl-k");
    draw(cx);
    cx.simulate_input("B站弹幕");
    draw(cx);
    cx.simulate_keystrokes("enter");
    draw(cx);
    board.read_with(cx, |app, _| {
        assert!(app.in_live_room());
        assert_eq!(app.features.forms.live_bilibili, crate::live::BILI_ENDPOINT);
    });
}

#[cfg(debug_assertions)]
#[gpui::test]
fn app_window_drag_resize_zoom_minimize_and_close(cx: &mut TestAppContext) {
    use gpui::{MouseButton, point};

    cx.update(|app| {
        gpui_component::init(app);
        crate::theme::sync_components(app);
        app.set_reduce_motion(true);
    });
    let board = cx.new(|cx| {
        let mut state = PersistentState::default();
        state.settings.layout = "bottom".into();
        state.settings.reduced_motion = true;
        let mut app = GxboardApp::from_workspace(state, Default::default(), cx);
        app.visit_page(7, cx);
        app
    });
    let (_, cx) = cx.add_window_view(|window, cx| Root::new(board.clone(), window, cx));
    cx.simulate_resize(size(px(1440.), px(960.)));
    draw(cx);
    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        let center = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_click(center, Default::default());
        draw(cx);
    };
    let drag = |cx: &mut VisualTestContext, selector: &'static str, dx, dy| {
        let start = cx.debug_bounds(selector).unwrap().center();
        let end = start + point(px(dx), px(dy));
        cx.simulate_mouse_down(start, MouseButton::Left, Default::default());
        draw(cx);
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Default::default());
        cx.simulate_mouse_up(end, MouseButton::Left, Default::default());
        draw(cx);
    };
    let initial = cx.debug_bounds("app-window").unwrap();
    drag(cx, "app-title", 30., 15.);
    let moved = cx.debug_bounds("app-window").unwrap();
    assert_eq!(moved.origin, initial.origin + point(px(30.), px(15.)));
    drag(cx, "app-resize", -60., -40.);
    let resized = cx.debug_bounds("app-window").unwrap();
    assert_eq!(resized.size.width, moved.size.width - px(60.));
    assert_eq!(resized.size.height, moved.size.height - px(40.));
    click(cx, "window-zoom");
    assert!(cx.debug_bounds("app-window").unwrap().size.width > resized.size.width);
    assert!(cx.debug_bounds("app-resize").is_none());
    click(cx, "window-zoom");
    assert_eq!(cx.debug_bounds("app-window").unwrap(), resized);
    click(cx, "window-hide");
    assert!(cx.debug_bounds("app-window").is_none());
    board.read_with(cx, |app, _| assert!(app.desktop.open(DesktopApp::Settings)));
    click(cx, "workspace-7");
    assert_eq!(cx.debug_bounds("app-window").unwrap(), resized);
    click(cx, "window-close");
    assert!(cx.debug_bounds("app-window").is_none());
    board.read_with(cx, |app, _| {
        assert!(!app.desktop.open(DesktopApp::Settings))
    });
    assert!(cx.debug_bounds("workspace-2").is_none());
    click(cx, "launch-2");
    board.read_with(cx, |app, _| {
        assert!(app.desktop.active() == Some(DesktopApp::Servers));
    });
    click(cx, "workspace-0");
    assert!(cx.debug_bounds("app-window").is_none());
    click(cx, "workspace-2");
    click(cx, "window-close");
    assert!(cx.debug_bounds("workspace-2").is_none());
    cx.update(|_, app| assert_eq!(app.windows().len(), 1));
}

#[cfg(debug_assertions)]
#[gpui::test]
fn stacked_windows_raise_hide_and_retain_their_geometry(cx: &mut TestAppContext) {
    use DesktopApp::*;
    use gpui::point;
    cx.update(|app| {
        gpui_component::init(app);
        crate::theme::sync_components(app);
        app.set_reduce_motion(true);
    });
    let board = cx.new(|cx| {
        let mut s = PersistentState::default();
        s.settings.layout = "bottom".into();
        s.settings.reduced_motion = true;
        let mut app = GxboardApp::from_workspace(s, Default::default(), cx);
        app.open_desktop_app(Notes, cx);
        app.features.forms.note_title = "未提交的标题".into();
        app
    });
    let (_, cx) = cx.add_window_view(|w, cx| Root::new(board.clone(), w, cx));
    cx.simulate_resize(size(px(1440.), px(960.)));
    draw(cx);
    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        let position = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"))
            .center();
        cx.simulate_click(position, Default::default());
        draw(cx);
    };
    let first = cx.debug_bounds("app-window").unwrap();
    click(cx, "workspace-7");
    let second = cx.debug_bounds("app-window").unwrap();
    assert_eq!(cx.debug_bounds("app-window-6").unwrap(), first);
    assert_ne!(first.origin, second.origin);
    let exposed = first.origin + point(px(20.), px(160.));
    assert!(!second.contains(&exposed));
    cx.simulate_click(exposed, Default::default());
    draw(cx);
    assert_eq!(cx.debug_bounds("app-window").unwrap(), first);
    assert_eq!(cx.debug_bounds("app-window-7").unwrap(), second);
    board.read_with(cx, |app, _| {
        assert_eq!(app.desktop.active(), Some(Notes));
        assert_eq!(app.features.forms.note_title, "未提交的标题");
    });
    click(cx, "workspace-7");
    click(cx, "window-zoom");
    assert!(cx.debug_bounds("app-window-6").is_some());
    cx.simulate_keystrokes("ctrl-m");
    draw(cx);
    assert_eq!(cx.debug_bounds("app-window").unwrap(), first);
    assert!(cx.debug_bounds("app-window-7").is_none());
    click(cx, "workspace-0");
    click(cx, "launch-10");
    board.read_with(cx, |app, _| {
        assert_eq!(app.desktop.active(), Some(Images));
        assert!(app.desktop.visible(Notes) && !app.desktop.visible(Settings));
        assert!(app.desktop.open(Settings) && app.desktop.maximized(Settings));
    });
    click(cx, "window-close");
    assert_eq!(cx.debug_bounds("app-window").unwrap(), first);
    click(cx, "workspace-7");
    click(cx, "window-zoom");
    assert_eq!(cx.debug_bounds("app-window").unwrap(), second);
    click(cx, "window-close");
    board.read_with(cx, |app, _| {
        assert_eq!(app.desktop.active(), Some(Notes));
        assert!(!app.desktop.open(Settings));
        assert_eq!(app.features.forms.note_title, "未提交的标题");
    });
    cx.update(|_, app| assert_eq!(app.windows().len(), 1));
}

#[gpui::test]
fn assistant_floats_above_the_same_app_and_returns_focus(cx: &mut TestAppContext) {
    use super::DesktopApp;
    use gpui_component::WindowExt;
    cx.update(|app| {
        gpui_component::init(app);
        crate::theme::sync_components(app);
        app.set_reduce_motion(true);
    });
    let board = cx.new(|cx| {
        let mut app =
            GxboardApp::from_workspace(PersistentState::default(), Default::default(), cx);
        app.open_desktop_app(DesktopApp::Library, cx);
        app.features.active_input = Some(state::InputId::HomeSearch);
        app
    });
    let (_, cx) = cx.add_window_view(|w, cx| Root::new(board.clone(), w, cx));
    cx.simulate_resize(size(px(1320.), px(850.)));
    draw(cx);
    let field = cx.update(|w, app| w.focused_input(app).unwrap().as_input().unwrap().clone());
    let frame = cx.debug_bounds("app-window").unwrap();
    cx.simulate_keystrokes("ctrl-j");
    draw(cx);
    assert_eq!(frame, cx.debug_bounds("app-window").unwrap());
    assert!(cx.debug_bounds("agent-reply").is_none());
    let composer = cx.debug_bounds("agent-composer").unwrap();
    assert!(composer.size.height <= px(80.), "{composer:?}");
    assert!(cx.update(|w, app| w.focused_input(app).unwrap().as_textarea().is_some()));
    cx.simulate_keystrokes("a b c escape");
    draw(cx);
    assert!(cx.debug_bounds("agent-composer").is_none());
    assert_eq!(
        field,
        cx.update(|w, app| w.focused_input(app).unwrap().as_input().unwrap().clone())
    );
    cx.simulate_keystrokes("ctrl-j");
    draw(cx);
    board.read_with(cx, |app, _| {
        assert_eq!(app.features.forms.chat_input, "abc")
    });
    board.update(cx, |app, cx| {
        app.features.forms.chat_input = "/".into();
        app.composer_changed();
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("ai-options").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("ai-options").is_none());
    assert!(cx.debug_bounds("agent-composer").is_some());
    cx.simulate_keystrokes("ctrl-k");
    draw(cx);
    assert!(cx.debug_bounds("agent-composer").is_none());
    board.read_with(cx, |app, _| assert!(app.features.studio.palette));
}

#[gpui::test]
fn assistant_review_and_answers_fit_every_dock_position(cx: &mut TestAppContext) {
    use super::DesktopApp;
    cx.update(|app| {
        gpui_component::init(app);
        crate::theme::sync_components(app);
        app.set_reduce_motion(true);
    });
    let board = cx.new(|cx| {
        let mut app =
            GxboardApp::from_workspace(PersistentState::default(), Default::default(), cx);
        app.show_assistant(cx);
        app.features.forms.chat_input = "帮我打开设置".into();
        app
    });
    let (_, cx) = cx.add_window_view(|w, cx| Root::new(board.clone(), w, cx));
    cx.simulate_resize(size(px(780.), px(590.)));
    draw(cx);
    cx.simulate_keystrokes("enter");
    draw(cx);
    board.read_with(cx, |app, _| {
        assert!(app.dialog.is_none());
        assert_eq!(app.desktop.page(), DesktopApp::Home);
        assert!(app.features.assistant.task.as_ref().unwrap().review);
    });
    assert!(cx.debug_bounds("assistant-progress").is_some());
    board.update(cx, |app, cx| {
        app.dismiss_assistant();
        app.approve_batch(true, cx);
    });
    draw(cx);
    board.read_with(cx, |app, _| {
        assert_eq!(app.desktop.page(), DesktopApp::Settings);
        assert!(app.features.assistant.unread);
    });
    cx.simulate_keystrokes("ctrl-j");
    draw(cx);
    board.read_with(cx, |app, _| assert!(!app.features.assistant.unread));
    assert!(cx.debug_bounds("assistant-answer-1").is_some());
    board.update(cx, |app, cx| {
        app.features.forms.chat_input = "我有哪些桌面应用".into();
        app.send_ai_message(cx);
    });
    draw(cx);
    for (layout, width, height) in [
        ("bottom", 1320., 850.),
        ("top", 780., 590.),
        ("side", 780., 590.),
        ("side", 1440., 960.),
    ] {
        cx.simulate_resize(size(px(width), px(height)));
        board.update(cx, |app, cx| {
            app.state.settings.layout = layout.into();
            cx.notify();
        });
        draw(cx);
        let stage = cx.debug_bounds("agent-dismiss").unwrap();
        let stack = cx.debug_bounds("agent-stack").unwrap();
        let reply = cx.debug_bounds("agent-reply").unwrap();
        let composer = cx.debug_bounds("agent-composer").unwrap();
        assert!(
            stack.top() > stage.top() && stack.bottom() < stage.bottom(),
            "{stack:?} {stage:?}"
        );
        assert!(
            (stack.center().x - stage.center().x).as_f32().abs() <= 1.,
            "{stack:?} {stage:?}"
        );
        assert!(
            reply.bottom() < composer.top() && reply.size.height > px(120.),
            "{reply:?} {composer:?}"
        );
        let viewport = cx.debug_bounds("ai-messages").unwrap();
        assert!(viewport.bottom() <= reply.bottom());
        assert!(
            cx.debug_bounds("assistant-answer-3").unwrap().bottom() <= viewport.bottom() + px(1.)
        );
    }
    let outside = cx.debug_bounds("agent-dismiss").unwrap().origin + gpui::point(px(6.), px(16.));
    cx.simulate_click(outside, Default::default());
    draw(cx);
    assert!(cx.debug_bounds("agent-stack").is_none());
    cx.simulate_keystrokes("ctrl-j");
    draw(cx);
    assert!(cx.debug_bounds("agent-composer").is_some());
    assert!(cx.debug_bounds("agent-reply").is_none());
    cx.update(|_, cx| assert_eq!(cx.windows().len(), 1));
}
