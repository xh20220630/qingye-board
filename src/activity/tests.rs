use super::{
    classify::{blocked, classify},
    model::{Action, Activity, Category, Session, Source, Status},
    report::{Profile, compress, markdown},
    storage::{Preferences, Vault},
    timeline::{Observation, Sample, Timeline},
};
use qingye_activity_core::files::compress_file;
use std::{fs, sync::Arc};

fn focus(key: u64, app: &str) -> Sample {
    Sample::from(Observation {
        key,
        activity: classify(app, "", None),
        scene_changed: false,
    })
}

fn visit(t: &mut Timeline, at: u64, key: u64, app: &str) {
    t.sample(at, focus(key, app));
    t.sample(at + 500, focus(key, app));
    assert!(t.sample(at + 1500, focus(key, app)));
}

fn recorded() -> Session {
    let mut t = Timeline::new();
    visit(&mut t, 0, 1, "figma");
    assert!(!t.sample(1600, focus(4, "brief")));
    assert!(!t.sample(1800, focus(1, "figma")));
    visit(&mut t, 2000, 2, "spotify");
    t.mark(3900);
    visit(&mut t, 4000, 1, "figma");
    let mut session = t.finish(7000);
    session.started_at = "2026-12-29T23:59:59.500+08:00".into();
    session
}

#[test]
fn fleeting_windows_disappear_while_returns_and_markers_remain_in_order() {
    let session = recorded();
    session.validate().unwrap();
    assert_eq!(
        session
            .nodes
            .iter()
            .map(|n| n.activity.app.as_str())
            .collect::<Vec<_>>(),
        ["figma", "spotify", "spotify", "figma"]
    );
    assert_eq!(
        session
            .nodes
            .iter()
            .map(|n| n.duration_ms)
            .collect::<Vec<_>>(),
        [2000, 2000, 0, 3000]
    );
    let json = serde_json::to_vec_pretty(&session).unwrap();
    let md = compress(&json).unwrap();
    assert_eq!(md, markdown(&session));
    assert!(md.len() < json.len() / 2);
    assert_eq!(md.matches("figma").count(), 2);
    assert!(md.find("figma").unwrap() < md.find("spotify").unwrap());
    assert!(md.find("标记重点").unwrap() < md.rfind("figma").unwrap());
    assert!(md.contains("12-30 00:00:01"));
    assert!(!md.contains("brief"));
}

#[test]
fn only_boundaries_request_checkpoints_and_unobserved_gaps_are_not_counted() {
    let mut t = Timeline::new();
    visit(&mut t, 0, 9, "code");
    for i in 4..=400 {
        assert!(!t.sample(i * 500, focus(9, "code")));
    }
    assert!(t.sample(201000, Sample::Skip));
    assert!(!t.sample(202000, Sample::Skip));
    visit(&mut t, 203000, 9, "code");
    t.pause(206000, true);
    assert!(!t.sample(302000, focus(3, "private")));
    t.mark(310000);
    t.pause(320000, false);
    visit(&mut t, 321000, 9, "code");
    assert!(t.sample(324000, Sample::Idle));
    assert!(!t.sample(352000, Sample::Idle));
    visit(&mut t, 360000, 9, "code");
    let result = t.finish(362000);
    result.validate().unwrap();
    assert_eq!(result.focus_ms(), 209000);
    assert_eq!(result.nodes.len(), 8);
    assert!(!markdown(&result).contains("private"));
}

#[test]
fn duplicate_pause_and_sleep_do_not_join_or_inflate_intervals() {
    let mut t = Timeline::new();
    visit(&mut t, 0, 1, "notes");
    t.sample(1600, focus(1, "notes"));
    visit(&mut t, 60_000, 1, "notes");
    t.pause(62_000, true);
    t.pause(63_000, true);
    let s = t.finish(100_000);
    assert_eq!(s.focus_ms(), 3600);
    assert_eq!(s.nodes.len(), 3);
    s.validate().unwrap();
}

#[test]
fn domain_resolution_enriches_a_pending_or_existing_node() {
    let mut t = Timeline::new();
    visit(&mut t, 0, 8, "chrome");
    let observe = |host| {
        Sample::from(Observation {
            key: 8,
            activity: classify("chrome", "参考资料", Some(host)),
            scene_changed: false,
        })
    };
    assert!(t.sample(1800, observe("docs.rs")));
    assert!(!t.sample(2000, focus(8, "chrome")));
    assert!(!t.sample(2400, observe("example.org")));
    assert!(t.sample(4100, observe("example.org")));
    let s = t.finish(5000);
    assert_eq!(s.nodes.len(), 2);
    assert_eq!(s.nodes[0].activity.source, Source::Browser);
    assert!(s.nodes[0].tags.contains(&"网站/docs.rs".into()));
    assert!(s.nodes[1].tags.contains(&"网站/example.org".into()));
    assert_eq!(s.nodes[0].activity.title.as_deref(), Some("参考资料"));
    s.validate().unwrap();
}

#[test]
fn document_and_project_extraction_omit_directories_and_untrusted_titles() {
    let a = classify(
        "code",
        r"● src\main.rs - qingye_board - Visual Studio Code",
        None,
    );
    assert_eq!(a.action, Action::Workspace);
    assert_eq!(a.document.as_deref(), Some("main.rs"));
    assert_eq!(a.project.as_deref(), Some("qingye_board"));
    let a = classify(
        "pycharm64",
        "青野 [C:\\secretpath] – index.py – PyCharm",
        None,
    );
    assert_eq!(a.project.as_deref(), Some("青野"));
    let file = classify(
        "acrord32",
        r"D:\team\客户\方案.pdf - Adobe Acrobat Reader",
        None,
    );
    assert_eq!(file.document.as_deref(), Some("方案.pdf"));
    for (exe, title) in [
        ("windowsterminal", "curl --header password"),
        ("wechat", "私聊"),
    ] {
        let a = classify(exe, title, None);
        assert_eq!(a.action, Action::App);
        assert!(!serde_json::to_string(&a).unwrap().contains(title));
    }
    assert_eq!(
        classify("other", "每日复盘", None).title.as_deref(),
        Some("每日复盘")
    );
}

#[test]
fn built_in_sensitive_filters_do_not_require_manual_setup() {
    for (app, name) in [
        ("keepassxc", ""),
        ("chrome", "InPrivate"),
        ("code", ".env - project"),
        ("code", "secret.txt"),
        ("msedge", "登录"),
    ] {
        assert!(blocked(app, name));
    }
    for app in ["code", "msedge", "figma", "custom"] {
        assert!(!blocked(app, "常规使用"));
    }
}

#[test]
fn settled_changes_are_counters_only_and_missing_hosts_do_not_inherit_a_previous_site() {
    let mut t = Timeline::new();
    visit(&mut t, 0, 1, "chrome");
    let page = |changed| {
        Sample::from(Observation {
            key: 1,
            scene_changed: changed,
            activity: classify("chrome", "", Some("docs.rs")),
        })
    };
    assert!(t.sample(1750, page(false)));
    for i in 2..=14 {
        assert!(!t.sample(i * 1000, page(true)));
    }
    assert_eq!(t.active_node().unwrap().scene_changes, 2);
    assert!(!t.sample(15_000, focus(1, "chrome")));
    assert!(t.sample(16_500, focus(1, "chrome")));
    let s = t.finish(17_000);
    s.validate().unwrap();
    assert_eq!(s.nodes.len(), 2);
    assert_eq!(s.nodes[0].duration_ms, 15_000);
    assert_eq!(s.nodes[1].activity.domain, None);
    assert_eq!(s.nodes[1].scene_changes, 0);
    assert_eq!(
        compress(&serde_json::to_vec(&s).unwrap()).unwrap(),
        markdown(&s)
    );
}

fn run_short_worker(vault: Vault) -> (Arc<Session>, bool) {
    use super::worker::{Update, Worker};
    #[derive(Default)]
    struct NoInput;
    impl super::worker::Input for NoInput {
        fn poll(
            &mut self,
            _: &super::capture::Permit,
        ) -> (Sample, super::capture::Signal, Vec<Activity>) {
            (Sample::Skip, super::capture::Signal::Waiting, vec![])
        }
    }
    let mut w = Worker::with_input::<NoInput>(vault).unwrap();
    w.mark();
    w.toggle_pause();
    assert!(w.paused());
    let at = w.elapsed_ms();
    w.mark();
    assert_eq!(w.elapsed_ms(), at);
    w.toggle_pause();
    assert!(!w.paused());
    w.mark();
    w.stop();
    w.mark();
    w.stop();
    loop {
        if let Update::Finished { session, saved } = w
            .updates
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
        {
            return (session, saved);
        }
    }
}

#[test]
fn rapid_pause_resume_stop_keeps_queued_marks_and_saves_exactly_once() {
    let temp = tempfile::tempdir().unwrap();
    let vault = Vault(temp.path().to_owned());
    let (session, saved) = run_short_worker(vault.clone());
    assert!(saved);
    session.validate().unwrap();
    assert_eq!(session.status, Status::Completed);
    assert_eq!(
        session
            .nodes
            .iter()
            .map(|n| n.activity.action)
            .collect::<Vec<_>>(),
        [Action::Mark, Action::Pause, Action::Resume, Action::Mark]
    );
    let history = vault.load().unwrap();
    assert_eq!(history.sessions.len(), 1);
    assert_eq!(history.sessions[0].id, session.id);
    assert_eq!(history.profile.tag_index["动作/标记重点"].count, 2);
}

#[test]
fn failed_checkpoint_stops_capture_and_the_same_session_can_be_retried() {
    let temp = tempfile::tempdir().unwrap();
    let blocked = temp.path().join("not-a-directory");
    fs::write(&blocked, b"existing").unwrap();
    let (session, saved) = run_short_worker(Vault(blocked.clone()));
    assert!(!saved);
    assert_eq!(session.nodes.len(), 1);
    assert_eq!(fs::read(blocked).unwrap(), b"existing");
    let retry = Vault(temp.path().join("recovered"));
    retry.save(&session).unwrap();
    assert_eq!(retry.load().unwrap().sessions[0].id, session.id);
}

#[test]
fn profile_splits_hours_and_references_each_original_node() {
    let session = Arc::new(recorded());
    let other = Arc::new(recorded());
    let profile = Profile::build(&[session, other]);
    assert_eq!(profile.foreground_ms, 14000);
    assert_eq!(profile.hourly_ms[23], 1000);
    assert_eq!(profile.hourly_ms[0], 13000);
    assert_eq!(profile.active_days, 2);
    assert_eq!(profile.tag_index["应用/figma"].active_days, 2);
    assert_eq!(profile.tag_index["应用/spotify"].active_days, 1);
    assert_eq!(profile.transitions["创作 → 影音"], 2);
    assert_eq!(profile.transitions["影音 → 创作"], 2);
    let tag = &profile.tag_index["应用/figma"];
    assert_eq!(tag.count, 4);
    assert_eq!(tag.foreground_ms, 10000);
    assert_eq!(tag.nodes[2].session_index, 1);
    assert_eq!(tag.nodes[3].seq, 4);
    assert_eq!(profile.ranked("应用/")[0].0, "应用/figma");
}

#[test]
fn profile_counts_new_services_as_points_without_adding_foreground_time() {
    let mut t = Timeline::new();
    visit(&mut t, 0, 3, "code");
    t.sample(1800, focus(4, "other"));
    let mut project = Activity::new(
        Action::ProjectStarted,
        Category::Development,
        Source::TcpListener,
        "node",
    );
    project.project = Some("green".into());
    project.port = Some(3434);
    t.event(2000, project);
    t.sample(3700, focus(4, "other"));
    let s = t.finish(4000);
    s.validate().unwrap();
    assert!(markdown(&s).contains("green · :3434"));
    let profile = Profile::build(&[Arc::new(s)]);
    assert_eq!(profile.tag_index["项目/green"].foreground_ms, 0);
}

#[test]
fn compressor_escapes_markdown_and_rejects_invalid_order_and_schema() {
    let mut s = recorded();
    let mut a = s.nodes[0].activity.clone();
    a.app = "<b>! [tracking](image)".into();
    s.nodes[0].identify(a);
    let md = compress(&serde_json::to_vec(&s).unwrap()).unwrap();
    assert!(!md.contains("<b>"));
    assert!(!md.contains("[tracking]"));
    assert!(md.contains("&lt;b&gt;"));
    s.nodes[1].seq = 6;
    assert!(compress(&serde_json::to_vec(&s).unwrap()).is_err());
    s.nodes[1].seq = 2;
    s.nodes[1].offset_ms = 10;
    assert!(s.validate().is_err());
    s.nodes[1].offset_ms = 2000;
    s.started_at = "2016-12-31T23:59:60.500+00:00".into();
    assert!(s.validate().is_err());
    s.started_at = "2026-12-29T12:00:00.000+08:00".into();
    s.schema_version += 1;
    assert!(s.validate().is_err());
}

#[test]
fn encrypted_storage_recovers_partial_sessions_preserves_corruption_and_rebuilds_index() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault(dir.path().to_owned());
    let mut s = recorded();
    s.status = Status::Recording;
    vault.save(&s).unwrap();
    let path = vault.0.join(format!("{}.qya", s.id));
    let bytes = fs::read(&path).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("spotify"));
    let broken = vault.0.join("damaged.qya");
    fs::write(&broken, b"unreadable").unwrap();
    let history = vault.load().unwrap();
    assert_eq!(history.unreadable, 1);
    assert_eq!(history.sessions[0].status, Status::Interrupted);
    assert_eq!(history.profile.foreground_ms, 7000);
    vault.delete(&s.id).unwrap();
    assert!(vault.delete("../damaged").is_err());
    assert_eq!(vault.load().unwrap().profile.foreground_ms, 0);
    assert_eq!(fs::read(broken).unwrap(), b"unreadable");
    let prefs = Preferences {
        reduced_motion: true,
        ..Preferences::default()
    };
    vault.configure(&prefs).unwrap();
    assert!(vault.preferences().unwrap().reduced_motion);
}

#[test]
fn file_compressor_never_overwrites_a_source_or_existing_destination() {
    let temp = tempfile::tempdir().unwrap();
    let s = recorded();
    let input = temp.path().join("record.json");
    let output = temp.path().join("summary.md");
    fs::write(&input, serde_json::to_vec_pretty(&s).unwrap()).unwrap();
    compress_file(&input, &output).unwrap();
    assert_eq!(fs::read_to_string(&output).unwrap(), markdown(&s));
    assert!(compress_file(&input, &input).is_err());
    assert!(compress_file(&input, &output).is_err());
}

#[test]
#[ignore = "向指定的新目录生成手动验收用的隔离数据"]
fn preview_journal() {
    let root = std::path::PathBuf::from(
        std::env::var_os("QINGYE_ACTIVITY_REVIEW").expect("请指定全新的验收目录"),
    );
    fs::create_dir(&root).unwrap();
    let vault = Vault(root.join("GXboard").join("activity"));
    for (ago, hour) in [(4, 17), (2, 11), (1, 15), (0, 10)] {
        let day = chrono::Local::now().date_naive() - chrono::TimeDelta::days(ago);
        let mut s = Session::for_device(super::model::Device::new("computer", "Windows"));
        s.started_at = format!("{day}T{hour}:05:00+08:00");
        s.status = Status::Completed;
        let mut service = Activity::new(
            Action::ProjectStarted,
            Category::Development,
            Source::TcpListener,
            "node",
        );
        service.project = Some("greenhouse".into());
        service.port = Some(5173);
        let minutes = [
            (4, classify("msedge", "", Some("developer.mozilla.org"))),
            (
                8,
                classify("acrord32", "组件交互说明.pdf - Adobe Acrobat", None),
            ),
            (
                13,
                classify("code", "index.ts - greenhouse - Visual Studio Code", None),
            ),
            (0, service),
            (2, classify("msedge", "", Some("localhost"))),
            (0, Activity::point(Action::Mark)),
            (4, classify("figma", "", None)),
            (5, classify("msedge", "", Some("developer.mozilla.org"))),
            (
                12,
                classify(
                    "code",
                    "src/deck/card.ts - greenhouse - Visual Studio Code",
                    None,
                ),
            ),
            (
                3,
                classify(
                    "winword",
                    "季度回顾与下一阶段产品交互的测试记录.docx - Word",
                    None,
                ),
            ),
            (4, classify("msedge", "", Some("docs.rs"))),
            (5, classify("typora", "开发记录.md - Typora", None)),
            (
                3,
                classify(
                    "msedge",
                    "Web 开发文档 - Microsoft Edge",
                    Some("developer.mozilla.org"),
                ),
            ),
        ];
        for (length, item) in minutes {
            let i = s.push(s.elapsed_ms, item);
            s.nodes[i].duration_ms = length * 60_000;
            s.elapsed_ms += length * 60_000;
        }
        vault.save(&s).unwrap();
    }
    let prefs = Preferences {
        dark: Some(false),
        ..Preferences::default()
    };
    vault.configure(&prefs).unwrap();
    let history = vault.load().unwrap();
    let latest = &history.sessions[0];
    fs::write(
        root.join("record.json"),
        serde_json::to_vec_pretty(latest).unwrap(),
    )
    .unwrap();
    fs::write(root.join("summary.md"), markdown(latest)).unwrap();
    fs::write(
        root.join("profile.json"),
        serde_json::to_vec_pretty(history.profile.as_ref()).unwrap(),
    )
    .unwrap();
}

#[test]
fn address_and_excerpt_remove_sensitive_data_without_dropping_normal_context() {
    use super::evidence::*;
    let url =
        url::Url::parse("https://docs.example/guide/start/users/hidden?session=test#info").unwrap();
    assert_eq!(location(&url).unwrap(), "https://docs.example/guide/start");
    assert_eq!(
        title("(7) 工作计划 - Microsoft Edge", "Edge").as_deref(),
        Some("工作计划")
    );
    for input in [
        "password: sample",
        "bearer abc",
        "work@example.org",
        r"C:\internal\work",
        "https://a.test/x?token=abc",
        "1234 5678 9999",
    ] {
        assert!(selection(input).is_none(), "{input}");
    }
    let text = excerpt(
        ["日 程 安 排", "日程安排", "work@example.org", "会议记录"].map(String::from),
        "工作计划",
    );
    assert_eq!(text, ["日程安排", "会议记录"]);
    assert!(
        excerpt(
            ["日程安排", "会议记录", "用户资料", "登录验证码"].map(String::from),
            ""
        )
        .is_empty()
    );
    assert!(!different(
        &["Monthly Report 25".into()],
        &["Monthly Report 35".into()]
    ));
    assert!(different(
        &["Monthly Report".into()],
        &["Garden planning".into()]
    ));
}

#[test]
fn rebuilding_keeps_browsable_source_order_and_replaces_all_derived_data() {
    let mut history = super::storage::History::default();
    let phone = Arc::new(
        Session::from_json(include_bytes!("../../docs/activity/phone.session.json")).unwrap(),
    );
    let desktop = Arc::new(recorded());
    history.insert(desktop.clone());
    history.insert(phone.clone());
    history.insert(desktop.clone());
    let job = history.take_rebuild();
    let result = std::thread::spawn(job).join().unwrap();
    assert_eq!(history.sessions.len(), 2);
    for (snapshot, rebuilt) in history.sessions.iter().zip(&result.sessions) {
        assert!(Arc::ptr_eq(snapshot, rebuilt));
    }
    assert_eq!(result.model.metrics().transitions, 6);
    let source = result.profile.tag_index["主题/出行"].nodes[0];
    assert_eq!(history.sessions[source.session_index].id, phone.id);
    history = result;
    history.sessions.retain(|s| s.id != phone.id);
    let result = history.take_rebuild()();
    assert_eq!(result.model.metrics().transitions, 2);
    assert!(result.profile.ranked("主题/").is_empty());
}

#[test]
fn import_is_exclusive_and_delete_replays_learning_without_the_removed_session() {
    let temp = tempfile::tempdir().unwrap();
    let vault = Vault(temp.path().to_owned());
    let mut phone =
        Session::from_json(include_bytes!("../../docs/activity/phone.session.json")).unwrap();
    vault.import(&phone).unwrap();
    assert!(vault.import(&phone).is_err());
    let desktop = recorded();
    vault.save(&desktop).unwrap();
    let history = vault.load().unwrap();
    assert_eq!(history.sessions.len(), 2);
    assert_eq!(history.model.metrics().transitions, 6);
    vault.delete(&phone.id).unwrap();
    let history = vault.load().unwrap();
    assert!(history.profile.ranked("主题/").is_empty());
    assert_eq!(history.model.metrics().transitions, 2);
    phone.status = Status::Recording;
    assert!(vault.import(&phone).is_err());
}

#[test]
fn journal_recovers_only_complete_frames_and_compacts_on_finish() {
    use super::checkpoint::{Checkpoint, Cursor};
    let temp = tempfile::tempdir().unwrap();
    let vault = Vault(temp.path().to_owned());
    let mut t = Timeline::new();
    let mut view = t.session.clone();
    let path = temp.path().join(format!("{}.qya", view.id));
    let mut checkpoint = Checkpoint::default();
    let mut apply = |cursor: Cursor, t: &Timeline| {
        let change = cursor.changes(&t.session);
        checkpoint.persist(&vault, &t.session, &change).unwrap();
        change.apply(&mut view).unwrap();
        assert_eq!(
            serde_json::to_value(&view).unwrap(),
            serde_json::to_value(&t.session).unwrap()
        );
    };
    let before = Cursor::before(&t);
    visit(&mut t, 0, 1, "figma");
    apply(before, &t);
    let before = Cursor::before(&t);
    t.mark(2500);
    apply(before, &t);
    let marker = fs::read(&path).unwrap();
    let before = Cursor::before(&t);
    visit(&mut t, 3200, 2, "spotify");
    apply(before, &t);
    drop(checkpoint);
    let file = fs::read(&path).unwrap();
    assert!(file.starts_with(&marker));
    assert!(!String::from_utf8_lossy(&file).contains("spotify"));
    let recovered = vault.load().unwrap();
    assert_eq!(recovered.sessions[0].status, Status::Interrupted);
    assert_eq!(recovered.sessions[0].nodes[0].duration_ms, 3200);
    assert_eq!(recovered.sessions[0].nodes.len(), 3);
    for cut in [1, 2, 3, 4, 6, file.len() - marker.len() - 1] {
        fs::write(&path, &file[..marker.len() + cut]).unwrap();
        let recovered = vault.load().unwrap();
        assert_eq!(recovered.sessions[0].nodes.len(), 2);
        assert_eq!(recovered.sessions[0].nodes[0].duration_ms, 2500);
    }
    let mut corrupt = file.clone();
    *corrupt.last_mut().unwrap() ^= 0x01;
    fs::write(&path, &corrupt).unwrap();
    assert_eq!(vault.load().unwrap().unreadable, 1);
    assert_eq!(fs::read(&path).unwrap(), corrupt);
    vault.save(&t.finish(5000)).unwrap();
    assert!(fs::metadata(&path).unwrap().len() < file.len() as u64);
    let final_history = vault.load().unwrap();
    assert_eq!(final_history.sessions[0].status, Status::Completed);
    assert_eq!(final_history.sessions[0].nodes.len(), 3);
}
