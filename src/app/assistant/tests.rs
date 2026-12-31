use super::{
    Mode, Preferences, Run, Step, recover, redact,
    registry::{Action, KEYS, Resource, TOOLS, page, page_name, tool},
    settings,
};
use crate::store::ChatMessage;
use serde_json::{Value, json};
use std::{collections::HashSet, time::Instant};

fn action(name: &str) -> Action {
    Action {
        spec: tool(name).unwrap(),
        call: "op1".into(),
        navigation: false,
        target: Resource::new(2, "server", "ssh1", "测试服务器"),
        stamp: "server-v1".into(),
        input: "restart orders".into(),
    }
}

#[test]
fn schemas_are_unique_and_loaded_on_demand() {
    let mut names = HashSet::new();
    let mut pages = HashSet::new();
    for t in TOOLS {
        assert!(names.insert(t.name));
        assert_eq!(t.schema()["function"]["name"], t.name);
        assert_eq!(
            t.schema()["function"]["parameters"]["additionalProperties"],
            false
        );
        pages.insert(t.page);
    }
    assert_eq!(pages, HashSet::from([0, 2, 5, 6, 7, 8, 9, 10]));
    for (index, key) in KEYS.iter().enumerate() {
        assert_eq!(page(key), Some(index));
        assert_eq!(page(page_name(index)), Some(index));
        assert!(Resource::new(index, "page", "", page_name(index)).can_open());
    }
    assert_eq!(
        TOOLS
            .iter()
            .filter(|t| t.page == 9)
            .map(|t| t.name)
            .collect::<Vec<_>>(),
        ["live_status"]
    );
    assert_eq!(super::runtime::routes("抖音直播间"), vec![9]);
    assert_eq!(super::runtime::routes("测试服务器上有哪些容器"), vec![2]);
    let mut t = Run::default();
    let global = t.schemas();
    for name in [
        "catalog",
        "bookmarks",
        "note",
        "resources",
        "connections",
        "docker",
        "image_link",
        "preferences",
        "palette",
        "live_status",
    ] {
        assert!(
            global.iter().any(|v| v["function"]["name"] == name),
            "{name}"
        );
    }
    assert!(!global.iter().any(|v| v["function"]["name"] == "ssh"));
    t.loaded.insert(2);
    let schemas = t.schemas();
    assert!(schemas.iter().any(|v| v["function"]["name"] == "docker"));
    assert!(schemas.iter().any(|v| v["function"]["name"] == "ssh"));
    assert!(
        !schemas
            .iter()
            .any(|v| v["function"]["name"] == "delete_note")
    );
    assert!(schemas.iter().any(|v| v["function"]["name"] == "discover"));
}

#[test]
fn retired_commands_and_pages_are_unavailable_even_with_old_history() {
    for name in [
        "tables",
        "sql",
        "services",
        "install",
        "request",
        "http",
        "api_history",
        "tools",
        "favorite",
        "open_tool",
    ] {
        assert!(tool(name).is_none(), "{name}");
    }
    for (index, key, label) in [
        (1, "database", "数据库"),
        (3, "api", "接口测试"),
        (4, "software", "软件"),
    ] {
        assert_eq!(page(key), None);
        assert_eq!(page(label), None);
        assert!(!Resource::new(index, "page", "", label).can_open());
    }
    assert!(!Resource::new(5, "tool", "old", "旧工具").can_open());
    assert!(!Resource::new(7, "section", "2", "数据库").can_open());
    assert_eq!(
        super::runtime::routes("逻辑画布 语音工作室 青野投屏 图床"),
        vec![1, 3, 4, 10]
    );
}

#[test]
fn model_opening_a_local_receiver_or_service_still_needs_approval() {
    let prefs = Preferences {
        mode: Mode::Auto,
        ..Default::default()
    };
    for (key, approval) in [
        ("notes", false),
        ("canvas", false),
        ("cast", true),
        ("voice", true),
    ] {
        let mut a = action("open");
        let p = page(key).unwrap();
        a.target = Resource::new(p, "page", "", page_name(p));
        a.input = key.into();
        assert_eq!(a.needs_approval(&prefs, ""), approval);
    }
}

#[test]
fn legacy_tool_detection_migrates_only_for_a_single_matching_provider() {
    use crate::store::{AiProfile, PersistentState};
    let mut original = PersistentState::default();
    let s = &mut original.settings;
    s.ai_active = "profile-1".into();
    s.ai_configured = true;
    s.ai_base_url = "https://example.org/api".into();
    s.ai_model = "demo".into();
    s.ai_profiles.push(AiProfile {
        id: s.ai_active.clone(),
        base: s.ai_base_url.clone(),
        model: s.ai_model.clone(),
        ..Default::default()
    });
    let old = super::digest("https://example.org/api\ndemo");
    let current = super::model_endpoint(s);
    original.assistant.verified = old.clone();
    original.assistant.grants.insert("old-data-grant".into());
    original.messages.push(ChatMessage {
        endpoint: old.clone(),
        from_user: true,
        content: "旧消息".into(),
        trace: String::new(),
    });
    let mut state = original.clone();
    recover(&mut state);
    recover(&mut state);
    assert_ne!(old, current);
    assert_eq!(state.assistant.verified, current);
    assert_eq!(state.messages[0].endpoint, old);
    assert_eq!(state.assistant.grants, original.assistant.grants);

    for change in [
        (|s: &mut PersistentState| s.assistant.verified.clear()) as fn(&mut PersistentState),
        |s| s.settings.ai_profiles.push(AiProfile::default()),
        |s| s.settings.ai_profiles[0].key = "changed".into(),
        |s| s.settings.ai_profiles[0].model = "other".into(),
        |s| s.settings.ai_active = "another".into(),
        |s| s.settings.ai_acp = "cli".into(),
        |s| s.settings.ai_configured = false,
        |s| {
            s.settings.ai_base_url = "https://new.example.org".into();
            s.settings.ai_profiles[0].base = s.settings.ai_base_url.clone();
        },
    ] {
        let mut state = original.clone();
        change(&mut state);
        let before = state.assistant.verified.clone();
        recover(&mut state);
        assert_eq!(state.assistant.verified, before);
        assert_ne!(
            state.assistant.verified,
            super::model_endpoint(&state.settings)
        );
    }
}

#[test]
fn local_catalog_only_handles_unambiguous_inventory_questions() {
    use super::catalog::listing;
    for (question, input) in [
        ("我有哪些服务器？", "服务器"),
        ("我有哪些桌面应用", "应用"),
        ("帮我列出所有本地笔记", "已保存笔记"),
        ("当前系统有哪些功能？", "功能"),
        ("有哪些监控项", "监控项"),
        ("我有几台主机", "服务器 数量"),
    ] {
        assert_eq!(listing(question).as_deref(), Some(input), "{question}");
    }
    for question in [
        "不要列出服务器",
        "列出服务器并重启第一台",
        "服务器上有哪些容器",
        "书签有哪些",
        "删除笔记",
        "我有哪些笔记和数据库",
        "当前打开了哪些标签页",
        "帮我分析笔记内容",
        "我有多少个数据库连接",
        "测试套件总共有多少个？",
        "目前的接口用例列表",
        "请查看 AI 工具集",
        "列出正在运行的软件",
    ] {
        assert_eq!(listing(question), None, "{question}");
    }
}
#[test]
fn standalone_live_checks_accept_the_entertainment_reference_only() {
    use super::catalog::live_question;
    let refs = [Resource::new(9, "page", "", "娱乐")];
    for request in [
        "当前是否在直播？",
        "我现在有没有在直播",
        "请帮我看看，我的抖音开播了吗？",
        "现在是不是正在直播",
        "查一下直播间当前的开播状态",
        "我在直播吗",
        "帮忙看下我现在在不在直播",
        "现在在播吗",
        "B 站直播中吗",
    ] {
        assert!(live_question(request, &[]), "{request}");
        assert!(live_question(request, &refs), "{request}");
    }
    for request in [
        "不要检查是否在直播",
        "昨天我在直播吗",
        "某某现在开播了吗",
        "打开直播间",
        "检查是否在直播并整理弹幕",
        "帮我开直播",
        "我想知道怎么开播",
    ] {
        assert!(!live_question(request, &refs), "{request}");
    }
    assert!(!live_question(
        "当前是否在直播",
        &[Resource::new(6, "notes", "1", "笔记")]
    ));
}

#[test]
fn automatic_lookups_do_not_prompt_for_results_or_error_details() {
    let prefs = Preferences {
        mode: Mode::Auto,
        ..Default::default()
    };
    let mut run = Run::default();
    for name in [
        "palette",
        "catalog",
        "page_actions",
        "resources",
        "live_status",
    ] {
        let mut a = action(name);
        a.call = name.into();
        a.target = Resource::new(a.spec.page, "page", "", "模块");
        run.remember_step(&a, Ok("匹配的命令".into()), Instant::now(), &prefs);
        assert_eq!(run.messages.last().unwrap()["tool_call_id"], name);
        assert!(!a.follows_page());
    }
    run.remember_step(
        &action("catalog"),
        Err("请指定要查看的资源类型".into()),
        Instant::now(),
        &prefs,
    );
    assert_eq!(
        run.messages.last().unwrap()["content"],
        "请指定要查看的资源类型"
    );
    run.remember_step(
        &action("logs"),
        Err("private.log".into()),
        Instant::now(),
        &prefs,
    );
    assert!(
        !run.messages
            .last()
            .unwrap()
            .to_string()
            .contains("private.log")
    );
    assert!(run.sharing.is_empty());
    run.remember_step(&action("note"), Ok("正文".into()), Instant::now(), &prefs);
    assert_eq!(run.sharing.len(), 1);
    for mode in [Mode::Ask, Mode::ReadOnly] {
        let mut task = Run::default();
        task.remember_step(
            &action("palette"),
            Ok("入口".into()),
            Instant::now(),
            &Preferences {
                mode,
                ..Default::default()
            },
        );
        assert_eq!(task.sharing.len(), 1);
    }
}

#[cfg(feature = "workspace-tests")]
#[gpui::test]
fn desktop_targets_and_recents_ignore_retired_resources(cx: &mut gpui::TestAppContext) {
    use crate::app::GxboardApp;
    use crate::store::{Note, PersistentState};
    use gpui::AppContext;
    let _board = cx.new(|cx| {
        let mut state = PersistentState::default();
        state.notes.push(Note {
            id: "n1".into(),
            title: "文档".into(),
            ..Default::default()
        });
        state.recent_items = vec![("api:old".into(), 2), ("note:n1".into(), 1)];
        state.pinned_connections = HashSet::from(["removed".into(), "note:n1".into()]);
        let mut app = GxboardApp::from_workspace(state, Default::default(), cx);
        let prepare = |app: &GxboardApp, name: &str, input: &str| {
            app.prepare(
                tool(name).unwrap(),
                super::Args {
                    input: input.into(),
                    ..Default::default()
                },
                String::new(),
                &[],
            )
        };
        for index in 0..KEYS.len() {
            let title = page_name(index);
            assert_eq!(prepare(&app, "open", title).unwrap().target.page, index);
        }
        for retired in ["database", "api", "software"] {
            assert!(prepare(&app, "open", retired).is_err());
        }
        for p in [8, 7, 11, 0] {
            let action = prepare(&app, "open", KEYS[p]).unwrap();
            app.page_job(&action, cx).unwrap();
            assert_eq!(app.current_resource().page, p);
        }
        let recent = prepare(&app, "recent", "").unwrap();
        let work = app.work(&recent, "", Default::default(), cx).unwrap();
        assert_eq!(work().unwrap(), "最近使用\nnote:n1\n收藏\nnote:n1");
        app
    });
}

#[cfg(feature = "workspace-tests")]
#[gpui::test]
fn live_status_is_one_local_step_without_a_model_or_navigation(cx: &mut gpui::TestAppContext) {
    use crate::app::{GxboardApp, Route, live_ui::Provider};
    use gpui::AppContext;
    let board = cx.new(|cx| {
        let mut app = GxboardApp::from_workspace(Default::default(), Default::default(), cx);
        app.go(Route::LocalProjects, cx);
        app.features.assistant.hint_off = true;
        app.features.assistant.follow = true;
        app.choose_live_provider(Provider::Local, cx);
        app.state.assistant.mode = Mode::Auto;
        for (label, approval) in [
            ("娱乐 · 抖音 / 青野直播间", false),
            ("外观 / 切换浅色 / 深色", true),
        ] {
            let action = app
                .prepare(
                    tool("navigate").unwrap(),
                    super::Args {
                        input: label.into(),
                        ..Default::default()
                    },
                    "call".into(),
                    &[],
                )
                .unwrap();
            assert_eq!(action.needs_approval(&app.state.assistant, ""), approval);
        }
        app
    });
    for request in ["当前是否在直播？", "/live_status"] {
        board.update(cx, |app, cx| {
            app.features.assistant.refs = vec![Resource::new(9, "page", "", "娱乐")];
            app.features.forms.chat_input = request.into();
            app.send_ai_message(cx);
        });
        cx.run_until_parked();
        board.read_with(cx, |app, _| {
            assert!(app.route == Route::LocalProjects && app.features.assistant.task.is_none());
            let reply = app.state.messages.last().unwrap();
            assert!(reply.endpoint.is_empty() && reply.content.contains("无法确认"));
            let steps: Vec<Step> = serde_json::from_str(&reply.trace).unwrap();
            assert_eq!(steps.len(), 1);
            assert!(steps[0].ok && steps[0].target.page == 9);
        });
    }
}

#[test]
fn only_first_batch_can_open_a_modal() {
    let mut t = Run::default();
    let mut p = Preferences::default();
    t.queue.push_back(action("container"));
    t.queue.push_back(action("sftp"));
    t.stage(&p).unwrap();
    assert!(t.review && t.modal && t.dialog_shown);
    t.queue.clear();
    t.queue.push_back(action("ssh"));
    t.stage(&p).unwrap();
    assert!(t.review && !t.modal);
    p.mode = Mode::ReadOnly;
    assert!(t.stage(&p).is_err());
    t.queue.clear();
    t.queue.push_back(action("docker"));
    t.stage(&p).unwrap();
    assert!(!t.review);
}
#[test]
fn auto_permission_is_scoped_to_intent_host_and_arguments() {
    let mut a = action("container");
    let s = "重启测试服务器上的orders容器";
    let mut prefs = Preferences {
        mode: Mode::Auto,
        ..Default::default()
    };
    assert!(a.needs_approval(&prefs, s));
    prefs.rules.insert(a.rule().unwrap(), a.preview());
    let p: Preferences = serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
    assert!(!a.needs_approval(&p, s));
    for ambiguous in [
        "恢复订单接口",
        "不要重启测试服务器上的orders容器",
        "重启测试服务器上的orders容器会怎样？",
    ] {
        assert!(a.needs_approval(&p, ambiguous))
    }
    a.stamp = "new-host".into();
    assert!(a.needs_approval(&p, s));
    a.stamp = "server-v1".into();
    a.input = "restart gateway".into();
    assert!(a.needs_approval(&p, "重启测试服务器上的gateway容器"));
    assert!(action("shell").needs_approval(&p, "任意执行"));
}
#[test]
fn protected_metadata_never_embeds_selection() {
    let mut r = Resource::new(6, "notes", "id", "笔记");
    r.excerpt = Some("private bytes".into());
    assert!(!json!(r).to_string().contains("private bytes"));
    let message = redact("password = abc\nAuthorization: Bearer ddd\napi_key=xyz\nsk-12345");
    for v in ["abc", "ddd", "xyz", "12345"] {
        assert!(!message.contains(v))
    }
    assert!(
        settings::path(&Resource::new(2, "server", "../../example", "user"))
            .starts_with(crate::store::PersistentState::store_dir().join("instructions/server"))
    );
}
#[test]
fn old_trace_targets_follow_new_page_indices() {
    let mut state = crate::store::PersistentState::default();
    let step = |title: &str, target: Resource| Step {
        title: title.into(),
        detail: String::new(),
        ok: true,
        ms: 0,
        target,
        time: String::new(),
    };
    let steps = vec![
        step("interface", Resource::new(4, "suite", "s", "接口")),
        step("terminal", Resource::new(3, "terminal", "t", "终端")),
        step("notes", Resource::new(7, "notes", "n", "笔记")),
        step("settings", Resource::new(8, "section", "1", "通用")),
    ];
    state.messages.push(ChatMessage {
        from_user: false,
        content: String::new(),
        trace: serde_json::to_string(&steps).unwrap(),
        endpoint: String::new(),
    });
    recover(&mut state);
    recover(&mut state);
    let steps: Vec<Step> = serde_json::from_str(&state.messages[0].trace).unwrap();
    assert!(!steps[0].target.can_open());
    assert_eq!(steps[1].target.page, 0);
    assert_eq!(steps[2].target.page, 6);
    assert_eq!(steps[3].target.page, 7);
}
#[test]
fn auto_only_reuses_the_same_approved_preview_in_one_task() {
    let mut a = action("note");
    let p = Preferences {
        mode: Mode::Auto,
        ..Default::default()
    };
    let mut t = Run::default();
    t.remember_step(&a, Ok("已授权内容".into()), Instant::now(), &p);
    let approved = t.sharing.pop().unwrap();
    t.append_share(&approved, true);
    a.call = "second".into();
    t.remember_step(&a, Ok("已授权内容".into()), Instant::now(), &p);
    assert!(t.sharing.is_empty());
    assert_eq!(t.messages.last().unwrap()["tool_call_id"], "second");
    t.remember_step(&a, Ok("新内容".into()), Instant::now(), &p);
    a.target.id = "other".into();
    t.remember_step(&a, Ok("已授权内容".into()), Instant::now(), &p);
    assert_eq!(t.sharing.len(), 2);
    assert!(p.grants.is_empty());
    let mut next = Run::default();
    next.remember_step(&action("note"), Ok("已授权内容".into()), Instant::now(), &p);
    assert_eq!(next.sharing.len(), 1);
}

#[test]
fn tool_sharing_is_bound_to_destination_and_identity() {
    let a = action("docker");
    let mut p = Preferences::default();
    let mut t = Run {
        endpoint: "url1".into(),
        ..Default::default()
    };
    t.remember_step(&a, Ok("internal data".into()), Instant::now(), &p);
    assert!(t.messages.is_empty());
    assert_eq!(t.sharing.len(), 1);
    p.grants.insert(t.sharing.pop().unwrap().grant);
    t.remember_step(&a, Ok("approved".into()), Instant::now(), &p);
    assert_eq!(t.messages[0]["content"], "approved");
    t.endpoint = "url2".into();
    t.remember_step(&a, Ok("private".into()), Instant::now(), &p);
    assert_eq!(t.sharing.len(), 1);
    assert_eq!(t.messages.len(), 1);
}

fn mock_model(supports_tools: bool) {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/v1/chat/completions",
        server.local_addr().unwrap()
    );
    let handle = std::thread::spawn(move || {
        for i in 0..2 {
            let (mut socket, _) = server.accept().unwrap();
            let mut input = BufReader::new(&socket);
            let mut size = 0;
            for line in input.by_ref().lines() {
                let l = line.unwrap();
                if l.is_empty() {
                    break;
                }
                if let Some((_, n)) = l.to_lowercase().split_once("content-length: ") {
                    size = n.parse().unwrap()
                }
            }
            let mut bytes = vec![0; size];
            input.read_exact(&mut bytes).unwrap();
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["model"], "mock");
            assert_eq!(body["tools"][0]["function"]["name"], "capability_check");
            assert_eq!(body["tools"].as_array().unwrap().len(), 1);
            let message = if supports_tools && i == 0 {
                json!({"tool_calls":[{"id":"c1","type":"function","function":{"name":"capability_check","arguments":"{}"}}]})
            } else {
                if supports_tools {
                    assert_eq!(body["messages"][2]["role"], "tool");
                    assert_eq!(body["messages"][2]["tool_call_id"], "c1")
                }
                json!({"content":"OK"})
            };
            let content = json!({"choices":[{"message":message}]}).to_string();
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                content.len(),
                content
            )
            .unwrap()
        }
    });
    assert_eq!(
        settings::probe(url, String::new(), "mock".into()).is_ok(),
        supports_tools
    );
    handle.join().unwrap()
}
#[test]
fn interrupted_write_is_recovered_once_and_encrypted() {
    let mut state = crate::store::PersistentState::default();
    state.assistant.pending = "fixture-write-intent".into();
    let disk = serde_json::to_string(&state).unwrap();
    assert!(!disk.contains("fixture-write-intent"));
    let mut state = serde_json::from_str(&disk).unwrap();
    super::recover(&mut state);
    super::recover(&mut state);
    assert_eq!(state.messages.len(), 1);
    assert!(state.messages[0].content.contains("fixture-write-intent"));
    assert!(state.assistant.pending.is_empty());
    assert!(state.messages[0].endpoint.is_empty());
    assert!(
        !serde_json::to_string(&state)
            .unwrap()
            .contains("fixture-write-intent")
    );
}
#[test]
fn old_chat_data_loads_without_authorizing_a_model() {
    let state: crate::store::PersistentState =
        serde_json::from_str(r#"{"messages":[{"from_user":true,"content":"old message"}]}"#)
            .unwrap();
    assert_eq!(state.assistant.mode, Mode::Ask);
    assert!(
        state.assistant.verified.is_empty()
            && state.assistant.rules.is_empty()
            && state.assistant.grants.is_empty()
    );
    assert!(state.messages[0].endpoint.is_empty() && state.messages[0].trace.is_empty())
}
#[test]
fn only_declared_arguments_are_accepted() {
    for args in [
        r#"{"input":"abc","approved":true}"#,
        r#"{"target":42}"#,
        r#"{"target":"a","target":"b"}"#,
    ] {
        assert!(serde_json::from_str::<super::registry::Args>(args).is_err())
    }
}
#[test]
fn isolated_powershell_has_a_real_completion_status() {
    let result = crate::remote::powershell("Write-Output 'gx-ok'", &Default::default());
    assert_eq!(result.code, Some(0), "{:?}", result.error);
    assert_eq!(result.stdout.trim(), "gx-ok");
}
#[test]
fn verifies_tool_and_result_round_trip() {
    mock_model(true)
}
#[test]
fn probe_errors_keep_status_and_hide_credentials() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1/chat/completions", server.server_addr());
    let worker = std::thread::spawn(move || {
        let req = server.recv().unwrap();
        req.respond(
            tiny_http::Response::from_string(r#"{"error":{"message":"bad testing_secret"}}"#)
                .with_status_code(401),
        )
        .unwrap();
    });
    let error = settings::probe(url, "testing_secret".into(), "mock".into()).unwrap_err();
    worker.join().unwrap();
    assert!(
        error.contains("HTTP 401")
            && error.contains("接口服务")
            && !error.contains("testing_secret"),
        "{error}"
    );
    let mut body = json!({});
    assert!(settings::tool_mode(
        "https://api.deepseek.com/chat/completions",
        &mut body
    ));
    assert_eq!(body["thinking"]["type"], "disabled");
    assert!(!settings::tool_mode(
        "https://api.deepseek.com.example.org/",
        &mut json!({})
    ))
}

#[test]
fn text_only_model_does_not_gain_tools() {
    mock_model(false)
}

#[test]
fn bookmark_ref_requires_consent_even_for_title_and_identity() {
    let b = crate::bookmarks::Bookmark::new(
        "私人参考",
        "https://example.org/mood?token=secret#fragment",
        "UI 设计",
    )
    .unwrap();
    let r = Resource::bookmark(&b.reference());
    let refs = [r.clone(), Resource::new(6, "notes", "note-id", "原有笔记")];
    let body = super::runtime::user_prompt("参考这些内容", &refs, None).to_string();
    assert!(body.contains("原有笔记"));
    for field in ["私人参考", "UI 设计", "example.org", r.id.as_str()] {
        assert!(!body.contains(field));
    }
    let share = super::Share {
        title: r.label.clone(),
        data: r.excerpt.unwrap(),
        call: String::new(),
        grant: String::new(),
        checked: true,
    };
    let denied = share.message(false).to_string();
    assert!(!denied.contains("私人参考") && !denied.contains("example.org"));
    let accepted = share.message(true).to_string();
    assert!(accepted.contains("https://example.org/mood") && accepted.contains("UI 设计"));
    assert!(!accepted.contains("secret") && !accepted.contains("fragment"));
}

#[test]
fn bookmark_search_is_read_only_and_asks_before_sharing_by_default() {
    assert_eq!(
        super::runtime::routes("参考我青野书签里的 UI 设计"),
        vec![5]
    );
    assert_eq!(super::bookmarks::mention_query("书签:设计"), Some("设计"));
    assert_eq!(
        super::bookmarks::mention_query("青野书签：组件"),
        Some("组件")
    );
    let mut a = action("bookmarks");
    a.target = Resource::new(5, "page", "", "浏览器书签");
    a.input = "设计".into();
    assert_eq!(a.spec.risk, super::registry::Risk::Read);
    let mut t = Run::default();
    t.remember_step(
        &a,
        Ok("internal.example".to_string()),
        Instant::now(),
        &Preferences::default(),
    );
    assert!(t.searched_bookmarks && t.messages.is_empty());
    assert_eq!(t.sharing.len(), 1);
    let item = &t.sharing[0];
    assert!(item.grant.is_empty());
    assert!(!item.message(false).to_string().contains("internal.example"));
    assert_eq!(item.message(true)["tool_call_id"], "op1");
}

#[test]
fn natural_bookmark_requests_are_distinct_from_browser_tabs_and_edits() {
    use super::bookmarks::{listing, topic};
    for q in [
        "当前青野标签有哪些？",
        "当前青也标签有哪些",
        "请问当前清也的标签有哪些？",
        "请列出我的青野书签",
        "我有哪些书签",
        "现在青叶标签有哪些",
    ] {
        assert_eq!(listing(q), Some("*"), "{q}");
        assert_eq!(super::runtime::routes(q), vec![5]);
    }
    assert_eq!(listing("我的书签一共有多少条？"), Some(":count"));
    assert_eq!(listing("青野书签有哪些文件夹"), Some(":folders"));
    assert_eq!(listing("青也书签总共有几条？"), Some(":count"));
    assert_eq!(
        super::bookmarks::mention_query("青也标签：动效"),
        Some("动效")
    );
    assert_eq!(topic("参考我的青也标签中的 React 网站"), Some("React"));
    for q in [
        "当前浏览器标签页有哪些",
        "删除青野书签",
        "青野标签页有哪些",
        "当前青也标签页有哪些",
        "不要读取青也标签",
        "删除青也标签里的收藏",
        "不要读取青野书签",
        "青野书签怎么用",
    ] {
        assert_eq!(listing(q), None, "{q}");
        assert_eq!(topic(q), None, "{q}");
    }
    assert_eq!(topic("参考我的青野书签里的 UI/UX 网站"), Some("UI/UX"));
    assert_eq!(topic("查找青野标签里的 React 组件"), Some("React"));
    assert_eq!(topic("青野书签中有哪些关于旅行的网站"), Some("旅行"));
    assert_eq!(topic("请不要读取我的设计书签"), None);
}

#[test]
fn auto_bookmark_scope_does_not_authorize_other_searches_or_data() {
    let prefs = Preferences {
        mode: Mode::Auto,
        ..Default::default()
    };
    for (request, input, allow) in [
        ("参考我的青野书签里的设计网站", "设计", true),
        ("参考我的青野书签里的设计网站", "*", false),
        ("参考我的青野书签里的设计网站", "财务", false),
        ("参考我的青野书签里的设计网站", "书签", false),
        ("不要查看青野书签中的设计资料", "设计", false),
        ("推荐一个设计方案", "设计", false),
    ] {
        let mut t = Run {
            request: request.into(),
            tools: true,
            ..Default::default()
        };
        let mut a = action("bookmarks");
        a.target = Resource::new(5, "page", "", "浏览器书签");
        a.input = input.into();
        t.remember_step(&a, Ok("private-url".into()), Instant::now(), &prefs);
        assert_eq!(t.sharing.is_empty(), allow, "{request} {input}");
        assert_eq!(t.messages.iter().any(|m| m["tool_call_id"] == "op1"), allow);
    }
}

#[cfg(feature = "workspace-tests")]
#[gpui::test]
fn local_catalog_is_independent_of_page_model_and_visible_selection(cx: &mut gpui::TestAppContext) {
    use crate::app::{GxboardApp, Route};
    use crate::store::{Note, SiteProfile, SshProfile};
    use gpui::AppContext;
    let board = cx.new(|cx| {
        let mut app = GxboardApp::from_workspace(Default::default(), Default::default(), cx);
        app.go(Route::LocalProjects, cx);
        app.state.assistant.mode = Mode::ReadOnly;
        app.features.assistant.hint_off = true;
        app.features.assistant.follow = true;
        app.state.notes = (1..=48)
            .map(|i| Note {
                id: i.to_string(),
                title: format!("文档 {i}"),
                body: "不要把正文放入清单".into(),
                ..Default::default()
            })
            .collect();
        app.state.ssh_profiles.push(SshProfile {
            id: "test-host".into(),
            name: "测试主机".into(),
            password: "fixture-hidden".into(),
            ..Default::default()
        });
        app.state.sites.push(SiteProfile {
            id: "site-1".into(),
            name: "单独站点".into(),
            ..Default::default()
        });
        app
    });
    for (request, expected, excluded) in [
        ("我有哪些服务器？", "测试主机", "单独站点"),
        ("我有哪些桌面应用", "逻辑画布", "数据库"),
        ("目前有多少条笔记", "**48**", "文档 1"),
        ("列出我的笔记", "文档 48", "正文"),
        ("当前有哪些功能", "搜索青野书签", "测试主机"),
        ("有哪些监控项", "**0**", "测试主机"),
    ] {
        board.update(cx, |app, cx| {
            app.features.forms.chat_input = request.into();
            app.send_ai_message(cx);
        });
        cx.run_until_parked();
        board.read_with(cx, |app, _| {
            assert!(app.route == Route::LocalProjects);
            assert!(app.features.assistant.task.is_none());
            let reply = app.state.messages.last().unwrap();
            assert!(!reply.from_user && reply.endpoint.is_empty());
            assert!(
                reply.content.contains(expected),
                "{request}: {}",
                reply.content
            );
            assert!(!reply.content.contains(excluded) && !reply.trace.contains("fixture-hidden"));
        });
    }
}

#[cfg(feature = "workspace-tests")]
#[gpui::test]
fn bookmark_question_without_page_hint_reads_library_and_uses_only_requested_data(
    cx: &mut gpui::TestAppContext,
) {
    use crate::{
        app::GxboardApp,
        bookmarks::{Bookmark, Change, apply},
    };
    use gpui::AppContext;
    use std::time::Duration;
    let links = (0..17)
        .map(|i| {
            Bookmark::new(
                &format!("样例{i}"),
                &format!("https://example.org/{i}?token=hidden#part"),
                if i == 0 {
                    "书签栏 / 动效设计"
                } else {
                    "书签栏 / 其他分类"
                },
            )
            .unwrap()
        })
        .collect();
    apply(Change::Add(links)).unwrap();
    let board = cx.new(|cx| {
        let mut app = GxboardApp::from_workspace(Default::default(), Default::default(), cx);
        app.route = crate::app::Route::Entertainment;
        app.features.entertainment.tab = crate::app::entertainment::Tab::Live;
        app.features.assistant.hint_off = true;
        app.features.assistant.follow = true;
        app.state.assistant.mode = Mode::Auto;
        app.features.forms.chat_input = "当前青也标签有哪些".into();
        app.send_ai_message(cx);
        app
    });
    cx.run_until_parked();
    board.read_with(cx, |app, _| {
        assert!(app.features.assistant.task.is_none());
        assert!(app.in_live_room());
        assert!(app.bookmarks.entries.is_none());
        let reply = app.state.messages.last().unwrap();
        assert!(reply.endpoint.is_empty() && !reply.from_user);
        assert!(
            reply.content.contains("17")
                && reply.content.contains("样例16")
                && reply.content.contains("谷歌（导入） / 动效设计"),
            "{}",
            reply.content
        );
        assert!(!reply.content.contains("hidden") && !reply.content.contains("#part"));
    });
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", server.server_addr());
    let worker = std::thread::spawn(move || {
        let mut req = server
            .recv_timeout(Duration::from_secs(6))
            .unwrap()
            .unwrap();
        let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
        req.respond(tiny_http::Response::from_string(
            r#"{"choices":[{"message":{"content":"已参考选定资料"}}]}"#,
        ))
        .unwrap();
        body
    });
    board.update(cx, |app, cx| {
        app.state.settings.ai_configured = true;
        app.state.settings.ai_model = "mock".into();
        app.state.settings.ai_base_url = url;
        app.state.assistant.plain = true;
        app.features.forms.chat_input = "这些里面哪些是动效设计网站？".into();
        app.send_ai_message(cx);
    });
    cx.run_until_parked();
    cx.background_executor
        .advance_clock(Duration::from_millis(120));
    cx.run_until_parked();
    board.read_with(cx, |app, _| {
        assert!(app.features.assistant.task.is_none());
        assert_eq!(app.state.messages.last().unwrap().content, "已参考选定资料");
    });
    let body = worker.join().unwrap();
    assert!(body.get("tools").is_none());
    let message = body["messages"].as_array().unwrap().last().unwrap()["content"]
        .as_str()
        .unwrap();
    assert!(
        message.contains("样例0")
            && message.contains("青野书签")
            && message.contains("这些里面哪些是动效设计网站？")
    );
    assert!(!message.contains("样例16") && !message.contains("hidden"));
}

#[cfg(feature = "workspace-tests")]
#[gpui::test]
fn verified_model_can_call_other_modules_without_page_or_keyword_hints(
    cx: &mut gpui::TestAppContext,
) {
    use crate::app::{GxboardApp, Route};
    use crate::store::{AiProfile, Note, PersistentState};
    use gpui::AppContext;
    use std::time::Duration;

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", server.server_addr());
    let worker = std::thread::spawn(move || {
        let mut bodies = Vec::new();
        for response in [
            json!({"tool_calls":[
                {"id":"view","type":"function","function":{"name":"preferences","arguments":"{}"}},
                {"id":"detail","type":"function","function":{"name":"note","arguments":r#"{"target":"n1"}"#}}
            ]}),
            json!({"content":"已保留在本地"}),
        ] {
            let mut req = server
                .recv_timeout(Duration::from_secs(6))
                .unwrap()
                .unwrap();
            bodies.push(serde_json::from_reader::<_, Value>(req.as_reader()).unwrap());
            req.respond(tiny_http::Response::from_string(
                json!({"choices":[{"message":response}]}).to_string(),
            ))
            .unwrap();
        }
        bodies
    });
    let board = cx.new(|cx| {
        let mut state = PersistentState::default();
        state.notes.push(Note {
            id: "n1".into(),
            title: "示例文档".into(),
            body: "未授权正文".into(),
            ..Default::default()
        });
        let s = &mut state.settings;
        s.ai_configured = true;
        s.ai_active = "single-profile".into();
        s.ai_model = "mock".into();
        s.ai_base_url = base.clone();
        s.ai_profiles.push(AiProfile {
            id: s.ai_active.clone(),
            base,
            model: s.ai_model.clone(),
            ..Default::default()
        });
        state.assistant.verified = super::legacy_endpoint(s);
        state.assistant.mode = Mode::ReadOnly;
        state.assistant.plain = true;
        recover(&mut state);
        let mut app = GxboardApp::from_workspace(state, Default::default(), cx);
        app.go(Route::Ops, cx);
        app.features.assistant.hint_off = true;
        app.features.forms.chat_input = "查查我用的配色，再看看 n1 里写了什么".into();
        assert!(super::runtime::routes(&app.features.forms.chat_input).is_empty());
        app.send_ai_message(cx);
        app
    });
    let tick = |cx: &mut gpui::TestAppContext| {
        cx.run_until_parked();
        cx.background_executor
            .advance_clock(Duration::from_millis(120));
        cx.run_until_parked();
    };
    tick(cx);
    board.update(cx, |app, cx| {
        let task = app.features.assistant.task.as_ref().unwrap();
        assert!(task.waiting);
        assert_eq!(task.steps.len(), 2);
        assert_eq!(task.sharing.len(), 1);
        assert!(task.sharing[0].data.contains("未授权正文"));
        assert!(app.route == Route::Ops);
        app.send_results(false, false, cx);
    });
    tick(cx);
    let bodies = worker.join().unwrap();
    let tools = bodies[0]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["function"]["name"] == "note"));
    assert!(tools.iter().any(|t| t["function"]["name"] == "preferences"));
    assert!(!tools.iter().any(|t| t["function"]["name"] == "delete_note"));
    assert!(!bodies[0].to_string().contains("示例文档"));
    assert!(!bodies[1].to_string().contains("未授权正文"));
    assert!(bodies[1].get("tools").is_none());
    let replies = bodies[1]["messages"].as_array().unwrap();
    assert!(replies.iter().any(|m| m["tool_call_id"] == "view" && m["content"].as_str().unwrap().contains("布局")));
    assert!(
        replies.iter().any(|m| m["tool_call_id"] == "detail"
            && m["content"].as_str().unwrap().contains("拒绝分享"))
    );
    board.read_with(cx, |app, _| {
        assert!(app.features.assistant.task.is_none());
        assert!(app.route == Route::Ops);
    });
}

#[cfg(feature = "workspace-tests")]
#[gpui::test]
fn auto_lookups_finish_a_model_turn_even_after_a_bad_catalog_key(cx: &mut gpui::TestAppContext) {
    use crate::app::{GxboardApp, Route, live_ui::Provider};
    use gpui::AppContext;
    use std::time::Duration;
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", server.server_addr());
    let worker = std::thread::spawn(move || {
        let mut body = Value::Null;
        for reply in [
            json!({"tool_calls":[
                {"id":"entry","type":"function","function":{"name":"palette","arguments":r#"{"input":"青野直播间"}"#}},
                {"id":"help","type":"function","function":{"name":"catalog","arguments":r#"{"input":"娱乐"}"#}},
                {"id":"bad","type":"function","function":{"name":"catalog","arguments":r#"{"input":"未知类型"}"#}},
                {"id":"buttons","type":"function","function":{"name":"page_actions","arguments":"{}"}},
                {"id":"status","type":"function","function":{"name":"live_status","arguments":"{}"}}
            ]}),
            json!({"content":"本次查询已完成"}),
        ] {
            let mut request = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            body = serde_json::from_reader(request.as_reader()).unwrap();
            request
                .respond(tiny_http::Response::from_string(
                    json!({"choices":[{"message":reply}]}).to_string(),
                ))
                .unwrap();
        }
        body
    });
    let board = cx.new(|cx| {
        let mut app = GxboardApp::from_workspace(Default::default(), Default::default(), cx);
        app.go(Route::LocalProjects, cx);
        app.choose_live_provider(Provider::Local, cx);
        app.state.settings.ai_configured = true;
        app.state.settings.ai_model = "mock".into();
        app.state.settings.ai_base_url = url;
        app.state.assistant.plain = true;
        app.state.assistant.verified = app.endpoint();
        app.state.assistant.mode = Mode::Auto;
        app.features.assistant.follow = true;
        app.features.forms.chat_input = "找一下直播间入口并说明现在的状态".into();
        app.send_ai_message(cx);
        app
    });
    for _ in 0..3 {
        cx.run_until_parked();
        cx.background_executor
            .advance_clock(Duration::from_millis(120));
    }
    cx.run_until_parked();
    board.read_with(cx, |app, _| {
        assert!(app.features.assistant.task.is_none() && app.route == Route::LocalProjects);
        assert_eq!(app.state.messages.last().unwrap().content, "本次查询已完成");
    });
    let body = worker.join().unwrap();
    let replies = body["messages"].as_array().unwrap();
    for (id, text) in [
        ("entry", "青野直播间"),
        ("help", "live_status"),
        ("bad", "资源类型"),
        ("buttons", ""),
        ("status", "无法确认"),
    ] {
        assert!(
            replies
                .iter()
                .any(|r| r["tool_call_id"] == id && r["content"].as_str().unwrap().contains(text)),
            "{id}"
        );
    }
}

#[cfg(feature = "workspace-tests")]
#[gpui::test]
fn auto_bookmark_tool_returns_to_model_without_another_user_turn(cx: &mut gpui::TestAppContext) {
    use crate::{
        app::GxboardApp,
        bookmarks::{Bookmark, Change, apply},
    };
    use gpui::AppContext;
    use std::time::Duration;
    apply(Change::Add(vec![
        Bookmark::new("旅行攻略", "https://example.org/travel?key=hidden", "").unwrap(),
        Bookmark::new("其他资料", "https://example.org/misc", "").unwrap(),
    ]))
    .unwrap();
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", server.server_addr());
    let worker = std::thread::spawn(move || {
        let mut bodies = Vec::new();
        for message in [
            json!({"tool_calls":[{"id":"b1","type":"function","function":{"name":"bookmarks","arguments":r#"{"input":"旅行"}"#}}]}),
            json!({"content":"已查到旅行攻略"}),
        ] {
            let mut req = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            bodies.push(serde_json::from_reader::<_, Value>(req.as_reader()).unwrap());
            req.respond(tiny_http::Response::from_string(
                json!({"choices":[{"message":message}]}).to_string(),
            ))
            .unwrap();
        }
        bodies
    });
    let board = cx.new(|cx| {
        let mut app = GxboardApp::from_workspace(Default::default(), Default::default(), cx);
        app.state.settings.ai_configured = true;
        app.state.settings.ai_model = "mock".into();
        app.state.settings.ai_base_url = url;
        app.state.assistant.plain = true;
        app.state.assistant.verified = app.endpoint();
        app.state.assistant.mode = Mode::Auto;
        app.features.assistant.hint_off = true;
        app.features.forms.chat_input = "帮我找旅行相关的青野标签".into();
        app.send_ai_message(cx);
        app
    });
    for _ in 0..3 {
        cx.run_until_parked();
        cx.background_executor
            .advance_clock(Duration::from_millis(120));
    }
    cx.run_until_parked();
    board.read_with(cx, |app, _| {
        assert!(app.features.assistant.task.is_none(), "不应等待再次确认");
        assert_eq!(app.state.messages.last().unwrap().content, "已查到旅行攻略");
    });
    let bodies = worker.join().unwrap();
    assert!(
        bodies[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["function"]["name"] == "bookmarks")
    );
    assert!(!bodies[0].to_string().contains("旅行攻略"));
    let result = bodies[1]["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(result["role"], "tool");
    assert_eq!(result["tool_call_id"], "b1");
    let content = result["content"].as_str().unwrap();
    assert!(
        content.contains("旅行攻略")
            && !content.contains("hidden")
            && !content.contains("其他资料")
    );
}

#[cfg(feature = "workspace-tests")]
#[gpui::test]
fn auto_bookmark_reference_shares_metadata_but_waits_for_web_excerpt(
    cx: &mut gpui::TestAppContext,
) {
    use crate::{app::GxboardApp, bookmarks::Bookmark};
    use gpui::AppContext;
    let board = cx.new(|cx| {
        let mut app = GxboardApp::from_workspace(Default::default(), Default::default(), cx);
        app.state.settings.ai_configured = true;
        app.state.settings.ai_model = "mock".into();
        app.state.settings.ai_base_url = "http://127.0.0.1:1/v1".into();
        app.state.assistant.mode = Mode::Auto;
        let link = Bookmark::new("选中的案例", "https://example.org/demo?key=hidden", "案例")
            .unwrap()
            .reference();
        let mut web = Bookmark::new("网页案例", "https://example.org/web", "案例")
            .unwrap()
            .reference();
        web.summary = Some("待确认网页原文".into());
        app.features.assistant.refs = vec![Resource::bookmark(&link), Resource::bookmark(&web)];
        app.features.forms.chat_input = "识别".into();
        app.send_ai_message(cx);
        app
    });
    board.update(cx, |app, cx| {
        let task = app.features.assistant.task.as_ref().unwrap();
        assert!(task.waiting && task.sharing.len() == 1);
        assert!(task.sharing[0].data.contains("待确认网页原文"));
        let message = task.messages.last().unwrap()["content"].as_str().unwrap();
        assert!(message.contains("识别") && message.contains("选中的案例"));
        assert!(
            !message.contains("hidden")
                && !message.contains("网页案例")
                && !message.contains("待确认网页原文")
        );
        app.stop_task(cx);
    });
}

#[test]
fn bookmark_context_keeps_the_original_prompt_and_only_selected_summaries() {
    let mut task = Run::default();
    task.messages
        .push(super::runtime::user_prompt("改进侧边栏", &[], None));
    let mut link =
        crate::bookmarks::Bookmark::new("案例", "https://example.org/design?code=demo", "灵感")
            .unwrap()
            .reference();
    link.summary = Some("导航 · 产品与文档".into());
    let mut share = super::Share {
        title: "青野书签 · 案例".into(),
        data: link.preview(),
        call: String::new(),
        grant: String::new(),
        checked: true,
    };
    task.append_share(&share, true);
    share.title = "不分享的网站".into();
    share.data = "https://private.example".into();
    task.append_share(&share, false);
    assert_eq!(task.messages.len(), 1);
    let prompt = task.messages[0]["content"].as_str().unwrap();
    assert!(
        prompt.contains("改进侧边栏")
            && prompt.contains("https://example.org/design")
            && prompt.contains("产品与文档")
    );
    assert!(
        !prompt.contains("不分享的网站")
            && !prompt.contains("code=demo")
            && !prompt.contains("private.example")
    );
}
