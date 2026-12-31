use super::*;
use serde_json::json;

#[test]
fn local_streams_reject_remote_hosts_and_credentials_before_launch() {
    assert!(local_url(BILI_ENDPOINT, "http").is_ok());
    assert!(local_url("ws://[::1]:9000/live", "ws").is_ok());
    assert!(local_url("ws://127.0.0.1.evil.test/live", "ws").is_err());
    assert!(local_url("ws://name@127.0.0.1/live", "ws").is_err());
    assert!(local_url("http://127.0.0.1/session?token=secret", "http").is_err());
}

fn state(room: &str) -> Update {
    serde_json::from_value(json!({
        "kind": "state", "status": "reading", "gaps": 0,
        "room": {"id": room, "title": "测试房间", "online": 0}
    }))
    .unwrap()
}

fn chat(room: &str, id: usize, history: bool) -> Update {
    serde_json::from_value(json!({
        "kind": "message", "category": "chat", "id": id.to_string(), "room": room,
        "author": "青野", "text": "同一条内容", "time": "2026-10-14T14:00:00.000Z",
        "history": history, "synthetic": true, "incomplete": false
    }))
    .unwrap()
}

#[test]
fn keeps_repeated_text_but_rejects_duplicates_and_late_messages() {
    let mut feed = Feed::default();
    feed.apply(state("a"));
    feed.apply(chat("a", 1, true));
    feed.apply(chat("a", 1, false));
    feed.apply(chat("a", 2, false));
    feed.apply(chat("b", 3, false));
    assert_eq!(feed.received, 1);
    assert_eq!(feed.messages().len(), 2);
    assert_eq!(feed.messages()[0].id, "2");
    assert!(feed.messages()[1].history);
    feed.toggle_pause();
    feed.apply(state("b"));
    feed.apply(chat("a", 4, false));
    assert!(feed.messages().is_empty());
    assert_eq!(feed.pending(), None);
    assert_eq!(feed.received, 0);
    feed.apply(chat("b", 1, false));
    assert_eq!(feed.received, 1);
}

#[test]
fn pause_freezes_visible_rows_without_unbounded_backlog() {
    let mut feed = Feed::default();
    feed.apply(state("a"));
    feed.apply(chat("a", 0, true));
    feed.toggle_pause();
    for i in 1..=LIMIT + 5 {
        feed.apply(chat("a", i, false));
    }
    assert_eq!(feed.messages().len(), 1);
    assert_eq!(feed.pending(), Some(LIMIT as u64 + 5));
    feed.toggle_pause();
    assert_eq!(feed.messages().len(), LIMIT);
    assert_eq!(feed.messages().back().unwrap().id, "6");
    feed.clear();
    assert!(feed.messages().is_empty());
    assert_eq!(feed.received, LIMIT as u64 + 5);
    assert_eq!(feed.status, Status::Reading);
}

#[test]
fn failure_keeps_local_messages_but_retires_live_statistics() {
    let mut feed = Feed::default();
    feed.apply(state("a"));
    feed.apply(chat("a", 1, false));
    assert_eq!(feed.room.as_ref().unwrap().online, Some(0));
    feed.apply(Update::Error {
        reason: "连接中断".into(),
    });
    assert_eq!(feed.status, Status::Failed);
    assert_eq!(feed.room.unwrap().online, None);
    assert_eq!(feed.messages.len(), 1);
}

#[test]
#[ignore = "需要本机 Node.js 24 与 douyin-live-sdk"]
fn bridge_reads_the_sdk_without_putting_credentials_in_errors() {
    let dir = tempfile::tempdir().unwrap();
    let session = dir.path().join("模拟 会话.json");
    std::fs::write(
        &session,
        r#"{"apiUrl":"https://example.invalid","apiKey":"secret-key-must-never-appear"}"#,
    )
    .unwrap();
    let mut updates = Source::DouyinSdk {
        session,
        room: "测试".into(),
    }
    .subscribe();
    let Some(Update::Error { reason }) = updates.blocking_recv() else {
        panic!("非回环 API 应在发出请求前被拒绝");
    };
    assert!(reason.contains("127.0.0.1"), "{reason}");
    assert!(!reason.contains("secret"));
    assert!(updates.blocking_recv().is_none());
}
