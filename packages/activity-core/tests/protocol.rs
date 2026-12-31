use chrono::NaiveDate;
use qingye_activity_core::{
    day::Day,
    learning::{BehaviorModel, write_dataset},
    model::{Action, Activity, Category, Device, Session, Source, Status},
    report::{Profile, compress, markdown},
};
use serde_json::{Value, json};
use std::sync::Arc;

const PHONE: &[u8] = include_bytes!("../../../docs/activity/phone.session.json");

fn sequence(day: u32, apps: &[&str]) -> Session {
    let mut s = Session::for_device(Device::new("computer", "Test"));
    s.started_at = format!("2026-12-{day:02}T10:00:00+08:00");
    for app in apps {
        let i = s.push(
            s.elapsed_ms,
            Activity::new(Action::App, Category::Tools, Source::Adapter, app),
        );
        s.nodes[i].duration_ms = 60_000;
        s.elapsed_ms += 60_000;
    }
    s.status = Status::Completed;
    s.validate().unwrap();
    s
}

fn rows(sessions: &[Arc<Session>]) -> Vec<Value> {
    let mut out = Vec::new();
    let count = write_dataset(sessions, &mut out).unwrap();
    assert_eq!(out.last(), Some(&b'\n'));
    let records: Vec<_> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(count, records.len());
    records
}

#[test]
fn phone_adapter_keeps_operations_in_original_order_and_resolves_tags() {
    let s = Session::from_json(PHONE).unwrap();
    assert_eq!(s.focus_ms(), 156_000);
    assert_eq!(s.device.kind, "phone");
    let md = compress(PHONE).unwrap();
    assert!(md.contains("Android · 手机"));
    assert_eq!(md.matches("查看日程").count(), 2);
    assert!(md.contains("收藏路线 · 步行路线 · 已收藏"));
    assert!(md.find("查看日程").unwrap() < md.find("比较路线").unwrap());
    assert!(md.find("收藏路线").unwrap() < md.rfind("查看日程").unwrap());
    assert_eq!(
        markdown(&Session::from_json(&serde_json::to_vec(&s).unwrap()).unwrap()),
        md
    );
    let profile = Profile::build(&[Arc::new(s)]);
    assert_eq!(profile.tag_index["主题/出行"].count, 2);
    assert_eq!(profile.tag_index["内容/社区读书会"].count, 2);
    assert_eq!(profile.tag_index["动作/收藏路线"].nodes[0].seq, 3);
    assert_eq!(
        profile.tag_index["设备/Android · 手机"].foreground_ms,
        156_000
    );
}

#[test]
fn malformed_payloads_cannot_be_silently_reordered_or_mislabelled() {
    for (pointer, value) in [
        ("/schema_version", json!(2)),
        ("/id", json!("../path")),
        ("/device/kind", json!("")),
        ("/started_at", json!("2026-12-28T17:00:00.1234+09:00")),
        ("/nodes/1/offset_ms", json!(11)),
        ("/nodes/2/duration_ms", json!(100)),
        ("/nodes/0/operation/verb", json!("a\nb")),
        ("/nodes/0/labels", json!(["same", "same"])),
        ("/nodes/0/seq", json!(0)),
        ("/nodes/0/action", json!("arbitrary")),
        ("/nodes/0/operation", Value::Null),
        ("/nodes/0/duration_ms", json!(u64::MAX)),
    ] {
        let mut data: Value = serde_json::from_slice(PHONE).unwrap();
        *data.pointer_mut(pointer).unwrap() = value;
        assert!(
            Session::from_json(&serde_json::to_vec(&data).unwrap()).is_err(),
            "{pointer}"
        );
    }
    let mut data: Value = serde_json::from_slice(PHONE).unwrap();
    data["nodes"][0]["tags"] = json!(["伪造标签"]);
    assert!(Session::from_json(&serde_json::to_vec(&data).unwrap()).is_err());
    let mut data: Value = serde_json::from_slice(PHONE).unwrap();
    data["nodes"][0]["unexpected"] = json!(true);
    assert!(Session::from_json(&serde_json::to_vec(&data).unwrap()).is_err());
}

#[test]
fn local_midnight_clips_spans_keeps_markers_and_points_to_the_source() {
    let mut s = sequence(5, &["A", "B"]);
    s.started_at = "2026-12-05T23:59:30-07:00".into();
    s.push(120_000, Activity::point(Action::Mark));
    let sessions = [Arc::new(s)];
    let d1 = Day::build(&sessions, NaiveDate::from_ymd_opt(2026, 12, 5).unwrap());
    let d2 = Day::build(&sessions, d1.date.succ_opt().unwrap());
    assert_eq!((d1.entries.len(), d1.foreground_ms), (1, 30_000));
    assert_eq!((d2.entries.len(), d2.foreground_ms), (3, 90_000));
    assert!(d2.entries[0].continued);
    assert_eq!(d2.entries[2].origin.seq, 3);
    assert!(d2.markdown(&sessions).contains("接续前一天"));
    assert_eq!(BehaviorModel::train(&sessions).active_days(), 2);
}

#[test]
fn a_marker_during_a_span_does_not_hide_the_following_day_or_its_evidence() {
    let mut s = sequence(7, &["Reader"]);
    s.started_at = "2026-12-07T23:59:30.123+05:30".into();
    s.nodes[0].activity.visible_text = vec!["路线 <A>".into(), "其他内容".into()];
    s.push(1000, Activity::point(Action::Mark));
    s.validate().unwrap();
    let (first, last) = Day::date_range(&s).unwrap();
    assert_eq!(first.succ_opt(), Some(last));
    let sessions = [Arc::new(s)];
    let day = Day::build(&sessions, last);
    assert_eq!((day.foreground_ms, day.entries.len()), (30_123, 1));
    let text = day.markdown(&sessions);
    assert!(text.contains("路线 &lt;A&gt;"));
    assert!(!text.contains("其他内容"));
    assert_eq!(Day::build(&sessions, first).entries.len(), 2);
}

#[test]
fn only_prior_predictions_are_scored_and_live_snapshots_are_idempotent() {
    let full = sequence(1, &["A", "B", "A", "B", "A", "B", "A"]);
    let mut m = BehaviorModel::default();
    let mut active = full.clone();
    active.nodes.clear();
    for node in &full.nodes {
        active.nodes.push(node.clone());
        m.update_live(&[], &active);
        m.update_live(&[], &active);
        assert_eq!(m.metrics().observations, active.nodes.len());
        if node.seq <= 4 {
            assert_eq!(m.metrics().evaluated, 0);
        }
    }
    let reference = BehaviorModel::train(&[Arc::new(full)]);
    assert_eq!(m.metrics(), reference.metrics());
    assert_eq!(m.next(), reference.next());
    assert_eq!(m.metrics().transitions, 6);
    assert_eq!((m.metrics().evaluated, m.metrics().correct), (2, 2));
    assert_eq!(m.next().items[0].feature.app, "B");
    assert_eq!(m.next().items[0].occurrences, 2);
}

#[test]
fn revised_browser_context_replaces_the_same_live_example() {
    let mut s = sequence(1, &["A", "Browser"]);
    let mut m = BehaviorModel::default();
    m.update_live(&[], &s);
    let mut a = s.nodes[1].activity.clone();
    a.action = Action::Site;
    a.domain = Some("docs.example".into());
    s.nodes[1].identify(a);
    m.update_live(&[], &s);
    assert_eq!(m.metrics().transitions, 1);
    assert_eq!(m.context().unwrap().object.as_deref(), Some("docs.example"));
}

#[test]
fn interruptions_and_hidden_intervals_never_invent_transitions() {
    let mut s = sequence(1, &["A"]);
    for action in [Action::Pause, Action::Resume, Action::Idle, Action::Return] {
        s.push(s.elapsed_ms, Activity::point(action));
        s.elapsed_ms += 1000;
    }
    for app in ["B", "C"] {
        let i = s.push(
            s.elapsed_ms,
            Activity::new(Action::App, Category::Tools, Source::Foreground, app),
        );
        s.nodes[i].duration_ms = 2000;
        s.elapsed_ms += 2001;
    }
    s.validate().unwrap();
    let m = BehaviorModel::train(&[Arc::new(s.clone()), Arc::new(sequence(2, &["D"]))]);
    assert_eq!(m.metrics().transitions, 0);
    assert!(m.next().items.is_empty());
    s.nodes[0].duration_ms += 1;
    assert!(s.validate().is_err());
}

#[test]
fn repeated_positions_use_two_step_context_with_backoff_and_wrong_guesses_do_count() {
    let mut input: Vec<_> = (1..=3)
        .map(|day| Arc::new(sequence(day, &["A", "Browser", "Docs"])))
        .collect();
    input.extend((4..=7).map(|day| Arc::new(sequence(day, &["B", "Browser", "Art"]))));
    let prior = BehaviorModel::train(&input);
    let mut m = BehaviorModel::train(&input);
    let mut s = sequence(8, &["A", "Browser", "Other"]);
    let last = s.nodes.pop().unwrap();
    m.update_live(&input, &s);
    assert_eq!(m.next().items[0].feature.app, "Docs");
    s.nodes.push(last);
    m.update_live(&input, &s);
    assert_eq!(m.metrics().correct, prior.metrics().correct + 1);
    assert_eq!(m.metrics().evaluated, prior.metrics().evaluated + 2);
    let mut m = BehaviorModel::train(&input);
    m.update_live(&input, &sequence(9, &["Browser"]));
    assert_eq!(m.next().items[0].feature.app, "Art");
}

#[test]
fn daily_estimates_count_distinct_past_active_dates_and_can_prefer_the_same_weekday() {
    let input = [
        (1, "A"),
        (1, "A"),
        (2, "B"),
        (3, "B"),
        (8, "A"),
        (15, "A"),
        (22, "TODAY"),
        (23, "FUTURE"),
    ]
    .map(|(day, app)| Arc::new(sequence(day, &[app, app])));
    let m = BehaviorModel::train(&input);
    let day = |n| NaiveDate::from_ymd_opt(2026, 12, n).unwrap();
    assert!(m.for_day(day(2)).items.is_empty());
    assert_eq!(m.for_day(day(4)).items[0].samples, 3);
    let result = m.for_day(day(22));
    assert_eq!(result.items.len(), 1);
    assert_eq!(result.items[0].feature.app, "A");
    assert_eq!(
        (result.items[0].occurrences, result.items[0].samples),
        (3, 3)
    );
}

#[test]
fn datasets_use_the_same_pairs_as_training_and_exclude_future_or_raw_context() {
    let mut yesterday = sequence(11, &["Alpha", "Beta", "Gamma"]);
    yesterday.nodes[0].activity.title = Some("private-title".into());
    yesterday.nodes[0].activity.visible_text = vec!["private-ocr".into()];
    yesterday.nodes[0].activity.location = Some("https://example.com/private-page".into());
    yesterday.device.id = Some("private-device".into());
    let sessions = [
        Arc::new(sequence(12, &["Delta", "Echo"])),
        Arc::new(yesterday),
    ];
    let data = rows(&sessions);
    let m = BehaviorModel::train(&sessions);
    assert_eq!(data.len(), m.metrics().transitions + m.active_days());
    assert_eq!(data[0]["input"]["current"]["app"], "Alpha");
    assert_eq!(data[0]["target"]["app"], "Beta");
    assert!(data[0]["input"]["previous"].is_null());
    assert_eq!(data[1]["input"]["previous"]["app"], "Alpha");
    assert_eq!(data[2]["input"]["current"]["app"], "Delta");
    assert_eq!(data[3]["input"]["recent_days"], json!([]));
    assert!(!data[4]["input"].to_string().contains("Delta"));
    assert!(data.iter().all(|r| !r.to_string().contains("private-")));
    let mut reverse = sessions;
    reverse.reverse();
    assert_eq!(rows(&reverse), data);
}

#[test]
fn interleaved_devices_are_replayed_by_observation_time_without_cross_session_pairs() {
    let mut a = sequence(1, &["A", "B", "C"]);
    a.device = Device::new("tv", "Example");
    let mut b = sequence(1, &["D", "E"]);
    b.started_at = "2026-12-01T02:00:30Z".into();
    let input = [Arc::new(a), Arc::new(b)];
    let data = rows(&input);
    let targets: Vec<_> = data
        .iter()
        .filter_map(|v| v["target"]["app"].as_str())
        .collect();
    assert_eq!(targets, ["B", "E", "C"]);
    assert_eq!(BehaviorModel::train(&input).metrics().transitions, 3);
}

#[cfg(feature = "files")]
#[test]
fn file_outputs_never_replace_sources_or_duplicate_sessions() {
    use qingye_activity_core::files;
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("记录.json");
    std::fs::write(&input, PHONE).unwrap();
    let output = dir.path().join("训练.jsonl");
    let s = Arc::new(files::read_session(&input).unwrap());
    assert!(files::export_dataset(&output, &[s.clone(), s.clone()]).is_err());
    assert!(!output.exists());
    assert_eq!(files::export_dataset(&output, &[s]).unwrap(), 5);
    assert!(files::compress_file(&input, &input).is_err());
    assert!(files::compress_file(&input, &output).is_err());
    assert_eq!(std::fs::read(&input).unwrap(), PHONE);
}

#[test]
fn controls_after_a_long_sampling_gap_do_not_reuse_stale_context() {
    use qingye_activity_core::timeline::{Observation, SamplingPolicy, Timeline};
    for command in ["stop", "pause", "mark", "event"] {
        let policy = SamplingPolicy {
            stable_ms: 0,
            ..Default::default()
        };
        let mut t = Timeline::with_policy(Device::new("tablet", "test"), policy);
        let sample = Observation {
            key: 7,
            activity: Activity::new(Action::App, Category::Tools, Source::Adapter, "A"),
            scene_changed: false,
        };
        t.sample(0, sample.clone().into());
        t.sample(1200, sample.into());
        match command {
            "mark" => t.mark(50_000),
            "pause" => t.pause(50_000, true),
            "event" => t.event(
                50_000,
                Session::from_json(PHONE).unwrap().nodes[2].activity.clone(),
            ),
            _ => {}
        }
        let session = t.finish(51_000);
        session.validate().unwrap();
        assert_eq!(session.focus_ms(), 1200);
        if command == "mark" {
            assert!(session.nodes[1].activity.app.is_empty());
        }
    }
}

#[cfg(feature = "files")]
#[test]
fn portable_commands_share_chronology_and_model_counts_with_the_library() {
    use qingye_activity_core::files::command;
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    let a = sequence(11, &["A", "B", "A", "B", "A"]);
    let b = sequence(12, &["A", "B", "A"]);
    fs::write(path("甲.json"), serde_json::to_vec(&a).unwrap()).unwrap();
    fs::write(path("乙.json"), serde_json::to_vec(&b).unwrap()).unwrap();
    let actions = [
        ("profile", "画像.json"),
        ("predict", "预测.json"),
        ("review", "回顾.md"),
    ];
    for (mode, output) in actions {
        let mut args = vec![mode.into()];
        if mode == "review" {
            args.push("2026-12-11".into());
        }
        args.extend([
            path(output).into_os_string(),
            path("甲.json").into_os_string(),
            path("乙.json").into_os_string(),
        ]);
        command(&args).unwrap();
        assert!(command(&args).is_err());
    }
    let read =
        |name: &str| serde_json::from_slice::<Value>(&fs::read(path(name)).unwrap()).unwrap();
    let profile = read("画像.json");
    assert_eq!(profile["session_ids"], json!([b.id, a.id]));
    assert_eq!(profile["tag_index"]["应用/A"]["count"], 5);
    let predictions = read("预测.json");
    assert_eq!(predictions["metrics"]["transitions"], 6);
    assert_eq!(predictions["context"]["app"], "A");
    assert_eq!(
        predictions["next_activity"]["items"][0]["feature"]["app"],
        "B"
    );
    assert!(
        fs::read_to_string(path("回顾.md"))
            .unwrap()
            .contains("1 次记录")
    );
    assert!(
        command(&[
            "profile".into(),
            path("重复.json").into_os_string(),
            path("乙.json").into_os_string(),
            path("乙.json").into_os_string()
        ])
        .is_err()
    );
    assert!(!path("重复.json").exists());
}

#[test]
fn event_driven_adapter_can_emit_first_frame_immediately_and_reuse_a_context_key() {
    use qingye_activity_core::timeline::{Observation, Sample, SamplingPolicy, Timeline};
    let phone = Session::from_json(PHONE).unwrap();
    let policy = SamplingPolicy {
        stable_ms: 0,
        gap_ms: 120_000,
        ..SamplingPolicy::default()
    };
    let mut timeline = Timeline::with_policy(phone.device.clone(), policy);
    let operation = |target: &str| {
        let mut a = phone.nodes[0].activity.clone();
        a.operation.as_mut().unwrap().target = Some(target.into());
        Sample::from(Observation {
            key: 1,
            activity: a,
            scene_changed: false,
        })
    };
    assert!(timeline.sample(0, operation("甲")));
    assert!(!timeline.sample(1_000, operation("甲")));
    timeline.mark(2_000);
    assert!(timeline.sample(14_000, operation("乙")));
    let s = timeline.finish(26_000);
    s.validate().unwrap();
    assert_eq!(s.nodes.len(), 3);
    assert_eq!(s.focus_ms(), 26_000);
    assert_eq!(s.nodes[1].activity.subject(), "甲");
    assert_eq!(s.nodes[2].activity.subject(), "乙");
}
