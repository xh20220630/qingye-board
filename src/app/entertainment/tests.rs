use super::{
    GxboardApp, Library, Pairing, Panel, Profile, Tab,
    profiles::{Binding, Draft},
};
use crate::store::PersistentState;
use gpui::{AppContext, TestAppContext, VisualTestContext, px, size};

fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, app| window.simulate_next_frame(app));
    cx.run_until_parked();
    cx.update(|window, app| window.draw(app).clear(app));
}

#[gpui::test]
fn entertainment_navigation_and_reversible_blocks(cx: &mut TestAppContext) {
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
        let mut data = PersistentState::default();
        data.settings.reduced_motion = true;
        data.quick_tools = vec!["douyin".into(), "live".into()];
        GxboardApp::from_workspace(data, Default::default(), cx)
    });
    let (_, cx) = cx.add_window_view(|w, c| gpui_component::Root::new(board.clone(), w, c));
    cx.simulate_resize(size(px(1320.), px(850.)));
    frame(cx);
    cx.simulate_keystrokes("ctrl-0");
    frame(cx);
    assert_eq!(board.read_with(cx, |a, _| a.page_index()), 9);
    #[cfg(debug_assertions)]
    {
        let cover = cx.debug_bounds("dy-cover").unwrap();
        let ai = cx.debug_bounds("dy-preset-0").unwrap();
        let trip = cx.debug_bounds("dy-preset-2").unwrap();
        assert!(ai.top() >= cover.bottom() && trip.right() <= cover.right() + px(1.));
        cx.simulate_click(ai.center(), Default::default());
        frame(cx);
        board.read_with(cx, |a, _| {
            assert_eq!(a.features.entertainment.tab, Tab::Channels);
            assert!(a.features.forms.douyin_query.contains("Gemini"));
            assert!(a.features.entertainment.task.is_none());
        });
    }
    for (layout, width, height) in [
        ("top", 780., 590.),
        ("bottom", 980., 680.),
        ("side", 1320., 850.),
    ] {
        cx.simulate_resize(size(px(width), px(height)));
        for tab in [
            Tab::Home,
            Tab::Channels,
            Tab::Records,
            Tab::Rules,
            Tab::Live,
        ] {
            board.update(cx, |app, c| {
                app.state.settings.layout = layout.into();
                app.show_entertainment(tab, c);
            });
            frame(cx);
            #[cfg(debug_assertions)]
            if tab != Tab::Live {
                let bounds = cx.debug_bounds("dy-document").unwrap();
                assert!(
                    bounds.left() >= px(0.)
                        && bounds.right() <= px(width)
                        && bounds.bottom() <= px(height),
                    "{layout} {tab:?} {bounds:?}"
                );
            }
        }
        board.update(cx, |a, c| a.open_douyin_accounts(c));
        frame(cx);
        #[cfg(debug_assertions)]
        assert!(cx.debug_bounds("douyin-accounts").unwrap().right() <= px(width));
    }
    board.update(cx, |a, c| {
        a.show_entertainment(Tab::Home, c);
        a.features.forms.douyin_link =
            "https://www.douyin.com/video/100?tracking=1 限时招生".into();
        a.add_douyin_link(c);
        a.features.forms.douyin_block = "招生".into();
        a.save_douyin_rules(true, c);
        let p = &a.features.entertainment;
        assert!(p.playback.queue.preview(&p.profile().rules).is_none());
        assert!(p.profile().history.is_empty());
        a.advance_douyin(c);
        assert_eq!(
            Library::load().unwrap().profile().history[0].video.url(),
            "https://www.douyin.com/video/100"
        );
        a.features.entertainment = Panel::default();
        a.show_entertainment(Tab::Records, c);
    });
    frame(cx);
    board.update(cx, |a, c| {
        assert_eq!(
            a.features.entertainment.profile().history[0].matched,
            "招生"
        );
        a.restore_douyin(0, c);
        assert!(Library::load().unwrap().profile().history[0].restored);
        let p = &mut a.features.entertainment;
        assert_eq!(
            p.playback.queue.preview(&p.profile().rules).unwrap().id,
            "100"
        );
        let mut data = p.library.clone();
        let mut account = Profile::new("日常".into());
        account.uid = "42".into();
        data.profiles.push(account);
        assert!(p.commit(data));
        a.switch_douyin(1, c);
        assert_eq!(a.features.entertainment.playback.queue.remaining(), 0);
        assert!(a.features.entertainment.profile().history.is_empty());
        assert!(a.features.forms.douyin_block.is_empty());
        a.switch_douyin(0, c);
        assert_eq!(a.features.entertainment.playback.queue.remaining(), 1);
        assert_eq!(a.features.forms.douyin_block, "招生");
        a.show_entertainment(Tab::Channels, c);
        a.features.forms.douyin_query = "GPT，Claude".into();
        a.search_douyin(c);
        assert_eq!(a.features.entertainment.tab, Tab::Home);
        assert!(a.features.entertainment.playback.queue.remaining() >= 3);
        assert!(a.features.entertainment.task.is_none());
        a.show_entertainment(Tab::Channels, c);
        a.features.entertainment.options.sort = douyin_brige::Sort::Latest;
        a.open_douyin_accounts(c);
        assert_eq!(a.features.settings.section, 6);
        let p = &mut a.features.entertainment;
        p.pair = Some(Pairing {
            index: None,
            name: "晚间".into(),
            status: "已扫码",
            login: None,
        });
        p.accept_login("test-52".into(), draft());
        assert_eq!(p.pair.as_ref().unwrap().status, "请核对抖音号后确认绑定");
        assert_eq!(Library::load().unwrap().profiles.len(), 2);
    });
    frame(cx);
    board.update(cx, |a, c| {
        a.confirm_pairing(c);
        let p = &a.features.entertainment;
        assert_eq!(p.library.active, 2);
        assert_eq!(
            Library::load()
                .unwrap()
                .profile()
                .web
                .as_ref()
                .unwrap()
                .handle,
            "test-52"
        );
        assert_eq!(p.tab, Tab::Channels);
        assert!(p.source == super::Source::Account);
        assert_eq!(p.options.sort, douyin_brige::Sort::Latest);
        assert_eq!(super::channels::sort_item(p.options.sort).0, "最新发布");
        assert_eq!(
            super::channels::sort_item(douyin_brige::Sort::MostLiked).0,
            "最多点赞"
        );
        assert_eq!(a.features.forms.douyin_query, "GPT，Claude");
        assert!(p.task.is_none());
        a.open_douyin_accounts(c);
        a.features.entertainment.removing = Some(2);
        a.remove_profile(2, c);
        let p = &a.features.entertainment;
        assert_eq!(p.library.active, 0);
        assert_eq!(p.library.profiles.len(), 2);
        assert!(p.playback.queue.remaining() >= 3);
        assert_eq!(a.features.forms.douyin_block, "招生");
    });
    frame(cx);
    cx.simulate_keystrokes("ctrl-k");
    frame(cx);
    cx.simulate_input("抖音");
    frame(cx);
    cx.simulate_keystrokes("enter");
    frame(cx);
    board.read_with(cx, |a, _| {
        assert_eq!(a.page_index(), 9);
        assert_eq!(a.features.entertainment.tab, Tab::Home);
        assert!(a.features.entertainment.task.is_none());
    });
}

fn draft() -> Draft {
    let draft = Draft::prepare(false).unwrap();
    std::fs::create_dir(draft.path.join("BrowserData")).unwrap();
    draft
}

#[test]
fn duplicate_or_wrong_identity_keeps_previous_account() {
    let mut p = Panel::default();
    let mut existing = Profile::new("原账号".into());
    existing.uid = existing.id.clone();
    existing.web = Some(Binding {
        handle: "42".into(),
        folder: uuid::Uuid::new_v4().to_string(),
    });
    p.library.profiles.push(existing);
    for (index, uid) in [(None, "42"), (Some(1), "52")] {
        p.pair = Some(Pairing {
            index,
            name: "账号".into(),
            status: "已扫码",
            login: None,
        });
        p.accept_login(uid.to_string(), draft());
        assert!(p.pair.is_none());
        assert!(p.error.is_some());
        assert_eq!(p.library.profiles[1].web.as_ref().unwrap().handle, "42");
    }
}

#[gpui::test]
fn discovery_without_login_is_local_and_resettable(cx: &mut TestAppContext) {
    cx.update(|app| {
        gpui_component::init(app);
        quiet_md_editor::embed::init(
            quiet_md_editor::embed::library_root(PersistentState::store_dir()),
            app,
        );
        crate::theme::sync_components(app);
        app.set_reduce_motion(true);
    });
    let board =
        cx.new(|cx| GxboardApp::from_workspace(PersistentState::default(), Default::default(), cx));
    let (_, cx) = cx.add_window_view(|w, c| gpui_component::Root::new(board.clone(), w, c));
    cx.simulate_resize(size(px(780.), px(590.)));
    board.update(cx, |a, c| {
        a.show_entertainment(Tab::Home, c);
        a.recommend_douyin(c);
        let p = &a.features.entertainment;
        assert_eq!(p.playback.queue.remaining(), 12);
        assert!(p.task.is_none());
        assert!(p.pair.is_none());
        let first = p
            .playback
            .queue
            .preview(&Default::default())
            .unwrap()
            .clone();
        a.rate_douyin(&first, douyin_brige::Preference::Less, c);
        a.recommend_douyin(c);
        assert!(
            a.features
                .entertainment
                .playback
                .queue
                .visible(&Default::default())
                .all(|v| v.id != first.id)
        );
        assert_eq!(
            Library::load()
                .unwrap()
                .profile()
                .discovery
                .preference(&first.id),
            Some(douyin_brige::Preference::Less)
        );
    });
    frame(cx);
    board.update(cx, |a, c| {
        a.import_douyin_links(
            concat!(
                "https://www.douyin.com/video/102?x=tracker 手作编织\n",
                "https://douyin.com/video/102 重复\n",
                "https://www.douyin.com/video/103 手作木工\n",
                "https://invalid.test/video/104 跳过",
            ),
            c,
        );
        assert_eq!(
            Library::load().unwrap().profile().discovery.import_count(),
            2
        );
        a.show_entertainment(Tab::Channels, c);
        a.features.forms.douyin_query = "手作".into();
        a.search_douyin(c);
        assert_eq!(a.features.entertainment.playback.queue.remaining(), 2);
        a.show_entertainment(Tab::Channels, c);
        a.features.forms.douyin_query = "本地查无此词".into();
        a.search_douyin(c);
        assert!(a.features.entertainment.error.is_some());
        assert_eq!(a.features.entertainment.playback.queue.remaining(), 2);
        a.set_channel_source(super::Source::Public, c);
        a.search_douyin(c);
        assert!(a.features.entertainment.task.is_none());
    });
    frame(cx);
    board.update(cx, |a, c| {
        a.features.forms.douyin_search_key = "fake-for-unit-test".into();
        a.save_public_search_key(c);
        assert!(a.features.forms.douyin_search_key.is_empty());
        assert_eq!(Library::load().unwrap().search_key, "fake-for-unit-test");
    });
    frame(cx);
    board.update(cx, |a, c| {
        a.forget_public_search_key(c);
        a.show_entertainment(Tab::Rules, c);
        a.features.entertainment.confirming_clear = true;
    });
    frame(cx);
    cx.simulate_keystrokes("escape");
    board.update(cx, |a, c| {
        assert!(!a.features.entertainment.confirming_clear);
        assert_eq!(a.features.entertainment.playback.queue.remaining(), 2);
        a.features.entertainment.confirming_clear = true;
        a.clear_douyin_discovery(c);
        let state = Library::load().unwrap();
        assert!(state.search_key.is_empty());
        assert_eq!(state.profile().discovery.import_count(), 0);
        assert_eq!(a.features.entertainment.playback.queue.remaining(), 0);
    });
    frame(cx);
}
#[test]
fn continuation_deduplicates_consumed_and_queued_items_and_stops_at_the_end() {
    let mut list = super::Playback::new("A");
    let batch = |uid: &str, ids: &[usize]| douyin_brige::VideoBatch {
        uid: uid.to_owned(),
        videos: ids
            .iter()
            .map(|id| {
                douyin_brige::Video::public_link(
                    &format!("https://www.douyin.com/video/{id}"),
                    "视频",
                )
                .unwrap()
            })
            .collect(),
    };
    list.append_page(batch("A", &[1, 2]), vec!["预览".into()], super::Next::Local);
    list.queue.take_next(&Default::default());
    list.append_page(
        batch("B", &[4]),
        vec!["其他账号".into()],
        super::Next::Local,
    );
    list.append_page(
        batch("A", &[1, 2, 3]),
        vec!["预览".into()],
        super::Next::Local,
    );
    assert_eq!(list.queue.remaining(), 2);
    assert_eq!(list.previews, ["预览"]);
    assert!(list.next.is_some());
    list.append_page(batch("A", &[2, 3]), vec![], super::Next::Local);
    assert!(list.next.is_none());
    assert_eq!(list.queue.preview(&Default::default()).unwrap().id, "2");
}

#[gpui::test]
fn loading_states_and_scroll_pagination(cx: &mut TestAppContext) {
    cx.update(|app| {
        gpui_component::init(app);
        quiet_md_editor::embed::init(
            quiet_md_editor::embed::library_root(PersistentState::store_dir()),
            app,
        );
        crate::theme::sync_components(app);
    });
    let board = cx.new(|cx| {
        let mut data = PersistentState::default();
        data.settings.reduced_motion = true;
        GxboardApp::from_workspace(data, Default::default(), cx)
    });
    let (_, cx) = cx.add_window_view(|w, c| gpui_component::Root::new(board.clone(), w, c));
    cx.simulate_resize(size(px(780.), px(590.)));
    board.update(cx, |app, cx| {
        app.show_entertainment(Tab::Home, cx);
        let p = &mut app.features.entertainment;
        p.busy = "正在获取当前账号的推荐";
        p.task = Some(cx.spawn(async |_, _| std::future::pending().await));
    });
    frame(cx);
    #[cfg(debug_assertions)]
    {
        assert!(cx.debug_bounds("dy-first-loading").unwrap().size.height > px(140.));
        assert!(cx.debug_bounds("dy-cover").is_none());
    }
    cx.simulate_keystrokes("escape");
    board.update(cx, |app, cx| {
        assert!(app.features.entertainment.task.is_none());
        app.show_entertainment(Tab::Channels, cx);
        let p = &mut app.features.entertainment;
        p.busy = "正在搜索视频";
        p.reading = Some((2, 4));
        assert!(p.progress_label().contains("2 / 4"));
        p.task = Some(cx.spawn(async |_, _| std::future::pending().await));
    });
    frame(cx);
    #[cfg(debug_assertions)]
    assert!(cx.debug_bounds("dy-query-loading").unwrap().size.height > px(30.));
    board.update(cx, |app, cx| {
        app.show_entertainment(Tab::Home, cx);
        app.recommend_douyin(cx);
        assert_eq!(app.features.entertainment.playback.queue.remaining(), 12);
    });
    frame(cx);
    let handle = board.read_with(cx, |app, _| {
        app.features
            .entertainment
            .playback
            .scroll
            .0
            .borrow()
            .base_handle
            .clone()
    });
    let wheel = |delta| gpui::ScrollEvent {
        position: handle.bounds().center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), delta)),
        touch_phase: gpui::TouchPhase::Moved,
        ..Default::default()
    };
    assert!(handle.bounds().size.height > px(60.));
    assert!(handle.max_offset().y > px(230.));
    cx.simulate_event(wheel(px(-15.)));
    frame(cx);
    assert_eq!(
        board.read_with(cx, |app, _| app
            .features
            .entertainment
            .playback
            .queue
            .remaining()),
        12
    );
    let previous_end = handle.max_offset().y;
    cx.simulate_event(wheel(-previous_end + px(15.)));
    frame(cx);
    board.read_with(cx, |app, _| {
        let list = &app.features.entertainment.playback;
        assert_eq!(list.queue.remaining(), 24);
        assert!((handle.offset().y + previous_end).abs() <= px(2.));
        assert!(handle.max_offset().y > previous_end);
    });
    board.update(cx, |app, cx| {
        let p = &mut app.features.entertainment;
        p.appending = true;
        p.busy = "正在加载更多视频";
        p.task = Some(cx.spawn(async |_, _| std::future::pending().await));
        cx.notify();
    });
    frame(cx);
    #[cfg(debug_assertions)]
    assert!(cx.debug_bounds("dy-more-loading").unwrap().size.height >= px(30.));
    cx.simulate_event(wheel(px(-1800.)));
    frame(cx);
    board.update(cx, |app, cx| {
        let p = &mut app.features.entertainment;
        assert!(p.playback.next.is_some());
        p.stop();
        p.playback.more_error = Some("网络中断".into());
        cx.notify();
    });
    frame(cx);
    cx.simulate_event(wheel(px(-50.)));
    frame(cx);
    board.update(cx, |app, cx| {
        assert!(app.features.entertainment.playback.more_error.is_some());
        app.more_douyin(cx);
        let list = &app.features.entertainment.playback;
        assert!(list.next.is_none() && list.more_error.is_none());
        assert_eq!(list.queue.remaining(), 24);
        app.recommend_douyin(cx);
    });
    cx.simulate_resize(size(px(1320.), px(1600.)));
    frame(cx);
    let refreshed = board.read_with(cx, |app, _| {
        let list = &app.features.entertainment.playback;
        assert_eq!(list.queue.remaining(), 12);
        list.scroll.0.borrow().base_handle.clone()
    });
    assert_eq!(refreshed.offset().y, px(0.));
    assert!(refreshed.max_offset().y > px(0.));
    let restored_height = refreshed.bounds().size.height;
    board.update(cx, |app, cx| app.toggle_desktop_zoom(cx));
    frame(cx);
    assert!(refreshed.bounds().size.height > restored_height);
    assert_eq!(refreshed.max_offset().y, px(0.));
    cx.simulate_event(gpui::ScrollEvent {
        position: refreshed.bounds().center(),
        ..wheel(px(-36.))
    });
    frame(cx);
    board.update(cx, |app, cx| {
        assert_eq!(app.features.entertainment.playback.queue.remaining(), 24);
        let videos = (1..=56)
            .map(|id| {
                douyin_brige::Video::public_link(
                    &format!("https://www.douyin.com/video/{id}"),
                    "视频",
                )
                .unwrap()
            })
            .collect();
        app.show_discovery(videos, "测试搜索".into(), cx);
    });
    cx.simulate_resize(size(px(780.), px(590.)));
    frame(cx);
    cx.simulate_keystrokes("end");
    frame(cx);
    let long_list = board.read_with(cx, |app, _| {
        app.features
            .entertainment
            .playback
            .scroll
            .0
            .borrow()
            .base_handle
            .clone()
    });
    assert!(long_list.max_offset().y > px(30. * 68.));
    assert_eq!(long_list.offset().y, -long_list.max_offset().y);
    #[cfg(debug_assertions)]
    assert!(cx.debug_bounds("dy-list-end").is_some());
    cx.simulate_keystrokes("home");
    frame(cx);
    assert_eq!(long_list.offset().y, px(0.));
}

#[test]
fn account_isolation_survives_restart_and_invalidates_late_results() {
    let mut panel = Panel::default();
    let mut next = panel.library.clone();
    let mut a = draft();
    let mut b = draft();
    assert_ne!(a.path, b.path);
    for (i, folder) in [&a.folder, &b.folder].into_iter().enumerate() {
        let mut profile = Profile::new(format!("绑定账号 {i}"));
        profile.uid = profile.id.clone();
        profile.web = Some(Binding {
            handle: format!("account-{i}"),
            folder: folder.clone(),
        });
        next.profiles.push(profile);
    }
    next.active = 1;
    assert!(panel.commit(next));
    a.commit();
    b.commit();
    let id = panel.profile().id.clone();
    let stamp = panel.generation;
    assert!(panel.current(stamp, &id));
    panel.stop();
    assert!(!panel.current(stamp, &id));
    let mut other = panel.library.clone();
    other.active = 2;
    assert!(panel.commit(other));
    assert!(!panel.current(panel.generation, &id));
    let loaded = Library::load().unwrap();
    assert_eq!(
        loaded.profiles[1].web.as_ref().unwrap().path().unwrap(),
        a.path
    );
    assert_eq!(
        loaded.profile().web.as_ref().unwrap().path().unwrap(),
        b.path
    );
    assert_eq!(loaded.profile().web.as_ref().unwrap().handle, "account-1");
    let store = std::fs::read_to_string(super::library::root().join("library.json")).unwrap();
    assert!(!store.contains("account-1"));
    assert!(!store.contains(&b.folder));
    for invalid in ["..", "C:/Windows", "first-../../", "foo"] {
        let web = Binding {
            folder: invalid.into(),
            handle: "test".into(),
        };
        assert!(!web.valid());
        assert!(web.path().is_err());
    }
}
