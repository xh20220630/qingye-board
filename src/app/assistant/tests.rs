use super::{
    Mode, Preferences, Run, Step, recover, redact,
    registry::{Action, KEYS, Resource, TOOLS, tool},
    settings,
};
use crate::store::ChatMessage;
use serde_json::{Value, json};
use std::{collections::HashSet, time::Instant};

fn action(name: &str) -> Action {
    Action {
        spec: tool(name).unwrap(),
        call: "op1".into(),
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
    assert_eq!(pages.len(), KEYS.len());
    assert_eq!(super::runtime::routes("测试服务器上有哪些容器"), vec![2]);
    let mut t = Run::default();
    t.loaded.insert(2);
    let schemas = t.schemas();
    assert!(schemas.iter().any(|v| v["function"]["name"] == "docker"));
    assert!(!schemas.iter().any(|v| v["function"]["name"] == "sql"));
    assert!(schemas.iter().any(|v| v["function"]["name"] == "discover"));
}
#[test]
fn only_first_batch_can_open_a_modal() {
    let mut t = Run::default();
    let mut p = Preferences::default();
    t.queue.push_back(action("container"));
    t.queue.push_back(action("sql"));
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
    let mut r = Resource::new(3, "suite", "id", "接口测试");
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
    assert_eq!(steps[0].target.page, 3);
    assert_eq!(steps[1].target.page, 0);
    assert_eq!(steps[2].target.page, 6);
    assert_eq!(steps[3].target.page, 7);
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
