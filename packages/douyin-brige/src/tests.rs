use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use crate::{
    Account, Bridge, Error, LoginState, PublishTime, Rules, SavedSession, SearchOptions, Sort,
    WatchQueue,
};
use reqwest::header::{COOKIE, SET_COOKIE};
use serde_json::{Value, json};

const GUIDANCE: &str = "/passport/general/login_guiding_strategy/";
const QR: &str = "/passport/web/get_qrcode/";
const POLL: &str = "/passport/web/check_qrconnect/";
const ME: &str = "/aweme/v1/web/query/user/";
const SUGGEST: &str = "/aweme/v1/web/search/sug/";
const SEARCH: &str = "/aweme/v1/web/search/item/";
const FEED: &str = "/aweme/v2/web/module/feed/";
const SESSION: &str = "sessionid=test-session; Domain=.douyin.com; Secure; HttpOnly; Path=/";
const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

struct Step {
    path: &'static str,
    query: Value,
    headers: Vec<(&'static str, &'static str)>,
    status: u16,
    response: Value,
}

fn ok(path: &'static str, response: Value) -> Step {
    Step {
        path,
        response,
        status: 200,
        query: Value::Null,
        headers: vec![],
    }
}

fn status(uid: &str) -> Step {
    ok(ME, json!({"status_code": 0, "user_uid":uid}))
}

fn landing() -> Step {
    ok("/", json!({}))
}

fn guidance() -> Step {
    Step {
        headers: vec![
            (
                "set-cookie",
                "passport_csrf_token_default=initial; Domain=.douyin.com; Secure; Path=/passport/",
            ),
            (
                "set-cookie",
                "passport_csrf_token=www-only; Secure; Path=/passport/",
            ),
        ],
        ..ok(
            GUIDANCE,
            json!({"message":"success","data":{"login_methods":{}}}),
        )
    }
}

fn qr() -> Step {
    Step {
        headers: vec![
            ("set-cookie", "qr=sample; Secure; HttpOnly; Path=/passport/"),
            (
                "set-cookie",
                "passport_csrf_token=rotated; Secure; Path=/passport/",
            ),
        ],
        ..ok(
            QR,
            json!({"message":"success","data":{"token":"scan+token","qrcode":PNG}}),
        )
    }
}

fn poll(state: &str) -> Step {
    ok(POLL, json!({"data":{"status":state}}))
}

fn confirmed() -> Step {
    ok(
        POLL,
        json!({"data":{"status":"confirmed","redirect_url":"https://login.douyin.com/final"}}),
    )
}

fn search(term: &str, data: Value) -> Step {
    Step {
        query: json!({"keyword":term}),
        ..ok(SEARCH, data)
    }
}

fn mock(bridge: &mut Bridge, steps: Vec<Step>) -> Arc<Mutex<VecDeque<Step>>> {
    let remaining = Arc::new(Mutex::new(VecDeque::from(steps)));
    let queue = remaining.clone();
    bridge.http.responder = Some(Box::new(move |req| {
        let step = queue
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected request");
        let url = req.url();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.path(), step.path);
        assert_eq!(
            url.host_str().unwrap(),
            if step.path.starts_with("/aweme/") || matches!(step.path, "/" | "/finish" | GUIDANCE) {
                "www.douyin.com"
            } else {
                "login.douyin.com"
            }
        );
        let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
        if let Some(expected) = step.query.as_object() {
            for (key, value) in expected {
                assert_eq!(query.get(key).map(String::as_str), value.as_str(), "{key}");
            }
        }
        if step.path.starts_with("/aweme/") || step.path.starts_with("/passport/") {
            assert_eq!(query["aid"], "6383");
        }
        if matches!(step.path, QR | POLL) {
            assert_eq!(query["request_host"], "https://www.douyin.com");
            let csrf = &req.headers()["x-tt-passport-csrf-token"];
            assert!(csrf.is_sensitive());
            assert_eq!(
                csrf,
                if step.path == QR {
                    "initial"
                } else {
                    "rotated"
                }
            );
            let cookie = req.headers()[COOKIE].to_str().unwrap();
            assert!(cookie.contains("passport_csrf_token_default=initial"));
            assert!(!cookie.contains("www-only"));
        } else if step.path != GUIDANCE {
            assert!(!req.headers().contains_key("x-tt-passport-csrf-token"));
        }
        if step.path.starts_with("/aweme/") {
            let cookie = &req.headers()[COOKIE];
            assert!(cookie.is_sensitive());
            assert!(cookie.to_str().unwrap().contains("sessionid=test-session"));
            assert!(!cookie.to_str().unwrap().contains("qr=sample"));
        }
        match step.path {
            POLL => {
                assert_eq!(req.method(), "POST");
                assert!(
                    req.headers()[COOKIE]
                        .to_str()
                        .unwrap()
                        .contains("qr=sample")
                );
                let body = std::str::from_utf8(req.body().unwrap().as_bytes().unwrap()).unwrap();
                assert_eq!(
                    req.headers()["content-type"],
                    "application/x-www-form-urlencoded"
                );
                assert_eq!(
                    body,
                    concat!(
                        "need_logo=false&is_frontier=true&token=scan%2Btoken",
                        "&is_new_login=1&next=https%3A%2F%2Fwww.douyin.com&need_short_url=true"
                    )
                );
                assert!(!url.as_str().contains("token"));
            }
            FEED => {
                assert_eq!(req.method(), "POST");
                assert_eq!(query["module_id"], "3003101");
                assert_eq!(query["use_lite_type"], "1");
                assert_eq!(
                    req.body().unwrap().as_bytes().unwrap(),
                    b"encoded_pre_item_ids=&encoded_pre_room_ids="
                );
            }
            QR => {
                assert_eq!(req.method(), "GET");
                assert!(
                    !req.headers()[COOKIE]
                        .to_str()
                        .unwrap()
                        .contains("qr=sample")
                );
            }
            _ => assert_eq!(req.method(), "GET"),
        }
        let mut response = ::http::Response::builder().status(step.status);
        for (key, value) in step.headers {
            response = response.header(key, value);
        }
        reqwest::Response::from(response.body(step.response.to_string()).unwrap())
    }));
    remaining
}

async fn authenticated(mut steps: Vec<Step>) -> Bridge {
    let mut bridge = Bridge::new().unwrap();
    let mut script = vec![
        landing(),
        guidance(),
        qr(),
        poll("new"),
        confirmed(),
        Step {
            headers: vec![(SET_COOKIE.as_str(), SESSION)],
            ..ok("/final", json!({}))
        },
        status("42"),
    ];
    script.append(&mut steps);
    mock(&mut bridge, script);
    let mut login = bridge.begin_login().await.unwrap();
    assert_eq!(
        login.poll().await,
        Ok(LoginState::SignedIn(Account { uid: "42".into() }))
    );
    bridge
}

#[tokio::test]
async fn login_redirects_and_restored_session_are_scoped_and_verified() {
    let mut bridge = Bridge::new().unwrap();
    let requests = mock(
        &mut bridge,
        vec![
            landing(),
            guidance(),
            qr(),
            poll("new"),
            poll("waiting"),
            poll("scanned"),
            confirmed(),
            Step {
                status: 302,
                headers: vec![("location", "https://www.douyin.com/finish")],
                ..ok("/final", json!({}))
            },
            Step {
                headers: vec![("set-cookie", SESSION)],
                ..ok("/finish", json!({}))
            },
            status("0"),
            status("42"),
        ],
    );
    let mut login = bridge.begin_login().await.unwrap();
    assert!(login.png().starts_with(b"\x89PNG"));
    assert_eq!(login.poll().await, Ok(LoginState::Waiting));
    assert_eq!(login.poll().await, Ok(LoginState::Scanned));
    assert_eq!(login.poll().await, Ok(LoginState::Confirmed));
    for _ in 0..2 {
        assert_eq!(
            login.poll().await,
            Ok(LoginState::SignedIn(Account { uid: "42".into() }))
        );
    }
    assert!(requests.lock().unwrap().is_empty());
    let snapshot = serde_json::to_vec(&bridge.saved_session().unwrap()).unwrap();
    assert!(!String::from_utf8_lossy(&snapshot).contains("qr=sample"));
    let state: SavedSession = serde_json::from_slice(&snapshot).unwrap();
    let mut restored = Bridge::restore(&state).unwrap();
    assert!(restored.saved_session().is_err());
    let requests = mock(&mut restored, vec![status("42")]);
    assert!(matches!(
        restored.session("43").await,
        Err(Error::AccountMismatch)
    ));
    restored.session("42").await.unwrap().logout().unwrap();
    assert!(requests.lock().unwrap().is_empty());
    assert_eq!(restored.login_status().await, Ok(None));
    assert!(restored.saved_session().is_err());
}

#[tokio::test]
async fn qr_url_is_rendered_locally_and_cancel_does_not_create_a_session() {
    let mut bridge = Bridge::new().unwrap();
    mock(
        &mut bridge,
        vec![
            landing(),
            guidance(),
            Step {
                response: json!({"data":{"token":"scan+token","qrcode_index_url":"https://www.douyin.com/example"}}),
                ..qr()
            },
            poll("new"),
        ],
    );
    {
        let login = bridge.begin_login().await.unwrap();
        assert!(login.png().starts_with(b"\x89PNG"));
    }
    assert!(bridge.saved_session().is_err());
}

#[tokio::test]
async fn blocked_qr_and_expiry_never_start_another_login() {
    let mut bridge = Bridge::new().unwrap();
    let calls = mock(
        &mut bridge,
        vec![
            landing(),
            guidance(),
            ok(
                QR,
                json!({"message":"error","data":{"error_code":4031,"description":"hidden-value"}}),
            ),
            landing(),
            guidance(),
            ok(QR, json!({"data":{"error_code":7}})),
            landing(),
            guidance(),
            qr(),
            poll("new"),
            poll("expired"),
        ],
    );
    assert!(matches!(
        bridge.begin_login().await,
        Err(Error::LoginBlocked)
    ));
    assert!(matches!(
        bridge.begin_login().await,
        Err(Error::RateLimited)
    ));
    let mut login = bridge.begin_login().await.unwrap();
    assert_eq!(login.poll().await, Ok(LoginState::Expired));
    assert_eq!(login.poll().await, Ok(LoginState::Expired));
    assert!(calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn qr_is_only_shown_after_a_waiting_status() {
    for (step, expected) in [
        (
            ok(
                POLL,
                json!({"message":"error","data":{"error_code":"4031","description":"private"}}),
            ),
            Error::QrInitialCheckBlocked,
        ),
        (
            ok(
                POLL,
                json!({"message":"error","error_code":4031,"description":"需要验证"}),
            ),
            Error::QrInitialCheckBlocked,
        ),
        (
            ok(
                POLL,
                json!({"message":"error","data":{"error_code":42,"description":"需要验证"}}),
            ),
            Error::VerificationRequired,
        ),
        (poll("expired"), Error::QrExpired),
        (poll("scanned"), Error::InvalidResponse),
        (confirmed(), Error::InvalidResponse),
    ] {
        let mut bridge = Bridge::new().unwrap();
        let calls = mock(&mut bridge, vec![landing(), guidance(), qr(), step]);
        assert_eq!(bridge.begin_login().await.err(), Some(expected));
        assert!(calls.lock().unwrap().is_empty());
        assert!(bridge.saved_session().is_err());
    }
}

#[tokio::test]
async fn qr_initial_check_block_is_reported_without_exposing_the_response() {
    let mut bridge = Bridge::new().unwrap();
    let blocked = ok(
        POLL,
        json!({
            "message": "error",
            "data": {
                "error_code": 4031,
                "description": "网站存在安全风险 private-detail",
                "captcha": "",
                "desc_url": ""
            }
        }),
    );
    let calls = mock(&mut bridge, vec![landing(), guidance(), qr(), blocked]);
    let error = bridge.begin_login().await.err().unwrap();
    assert_eq!(error, Error::QrInitialCheckBlocked);
    let text = error.to_string();
    assert!(text.contains("4031") && text.contains("未显示二维码"));
    assert!(!text.contains("private-detail") && !text.contains("scan+token"));
    assert!(calls.lock().unwrap().is_empty());
    assert!(bridge.saved_session().is_err());
}

#[tokio::test]
async fn qr_poll_rejection_is_terminal_even_after_scan() {
    let mut bridge = Bridge::new().unwrap();
    let calls = mock(
        &mut bridge,
        vec![
            landing(),
            guidance(),
            qr(),
            poll("new"),
            poll("scanned"),
            ok(POLL, json!({"data":{"error_code":4031}})),
        ],
    );
    let mut login = bridge.begin_login().await.unwrap();
    assert_eq!(login.poll().await, Ok(LoginState::Scanned));
    for _ in 0..2 {
        assert_eq!(login.poll().await, Err(Error::QrCheckBlocked));
    }
    assert!(calls.lock().unwrap().is_empty());
    assert!(bridge.saved_session().is_err());
}

#[tokio::test]
async fn login_strategy_must_succeed_before_requesting_a_qr() {
    let mut bridge = Bridge::new().unwrap();
    let calls = mock(
        &mut bridge,
        vec![
            landing(),
            ok(
                GUIDANCE,
                json!({"message":"error","data":{"error_code":4031}}),
            ),
        ],
    );
    assert_eq!(
        bridge.begin_login().await.err(),
        Some(Error::LoginSetupBlocked)
    );
    assert!(calls.lock().unwrap().is_empty());
    assert!(bridge.saved_session().is_err());
}

#[tokio::test]
async fn login_initialization_stops_on_verification_or_redirect() {
    for (status, expected) in [
        (403, Error::VerificationRequired),
        (302, Error::UnsafeRedirect),
    ] {
        let mut bridge = Bridge::new().unwrap();
        let calls = mock(
            &mut bridge,
            vec![Step {
                status,
                ..landing()
            }],
        );
        assert_eq!(bridge.begin_login().await.err(), Some(expected));
        assert!(calls.lock().unwrap().is_empty());
        assert!(bridge.saved_session().is_err());
    }
}

#[tokio::test]
async fn untrusted_redirects_and_non_login_redirects_are_stopped() {
    for location in [
        "http://www.douyin.com/",
        "https://www.douyin.com.invalid/",
        "https://www.douyin.com:444/",
        "https://other@www.douyin.com/",
        "//127.0.0.1/",
    ] {
        let mut bridge = Bridge::new().unwrap();
        mock(
            &mut bridge,
            vec![
                landing(),
                guidance(),
                qr(),
                poll("new"),
                confirmed(),
                Step {
                    status: 302,
                    headers: vec![("location", location)],
                    ..ok("/final", json!({}))
                },
            ],
        );
        let mut login = bridge.begin_login().await.unwrap();
        assert_eq!(login.poll().await, Err(Error::UnsafeRedirect));
        assert!(bridge.saved_session().is_err());
    }
    let mut bridge = authenticated(vec![Step {
        status: 302,
        headers: vec![("location", "https://www.douyin.com/")],
        ..status("42")
    }])
    .await;
    assert!(matches!(
        bridge.session("42").await,
        Err(Error::UnsafeRedirect)
    ));
}

#[tokio::test]
async fn wrong_or_uncertain_identity_never_replaces_a_binding() {
    let bridge = authenticated(vec![]).await;
    let mut restored = Bridge::restore(&bridge.saved_session().unwrap()).unwrap();
    mock(
        &mut restored,
        vec![status("43"), ok(ME, json!({"status_code":0})), status("0")],
    );
    assert!(matches!(
        restored.session("42").await,
        Err(Error::AccountMismatch)
    ));
    assert!(restored.saved_session().is_err());
    assert!(matches!(
        restored.session("42").await,
        Err(Error::StatusUnknown)
    ));
    assert!(matches!(
        restored.session("42").await,
        Err(Error::NotSignedIn)
    ));
}

#[tokio::test]
async fn suggestions_and_video_paging_use_the_same_search_context() {
    let mut bridge = authenticated(vec![status("42"),
        Step { query:json!({"keyword":"AI","count":"10"}),..ok(SUGGEST,json!({"sug_list":[{"content":"AI 新闻"},{"word":"AI 新闻"}]})) },
        Step {query:json!({"channel":"channel_pc_web","search_channel":"aweme_video_web","keyword":"AI 新闻","offset":"0","sort_type":"2","publish_time":"7"}),headers:vec![("x-tt-logid","search-1")],
        ..ok(SEARCH,json!({"data":[{"aweme_info":{"aweme_id":"7690200882625006867","desc":"新闻","author":{"nickname":"青野"},"statistics":{"digg_count":"3"},"create_time":123}}],"has_more":1,"cursor":"32"}))},
        Step{query:json!({"offset":"32","search_id":"search-1"}),..ok(SEARCH,json!({"data":[],"has_more":false}))},
        search("AI",json!({"data":[{"aweme_id":2}],"has_more":1,"cursor":0})),
        search("AI",json!({"data":[],"has_more":1})),
        search("AI",json!({"data":[{"missing":"id"}]})),
    ]).await;
    let session = bridge.session("42").await.unwrap();
    assert_eq!(session.suggestions(" AI ").await.unwrap(), ["AI 新闻"]);
    let options = SearchOptions {
        sort: Sort::Latest,
        published: PublishTime::Week,
    };
    let page = session.search("AI 新闻", options, 0).await.unwrap();
    assert_eq!(page.next_offset, Some(32));
    let video = &page.batch.videos[0];
    assert_eq!(
        video.url(),
        "https://www.douyin.com/video/7690200882625006867"
    );
    assert_eq!(video.author, "青野");
    assert_eq!(video.likes, Some(3));
    assert_eq!(video.published_at, Some(123));
    assert!(
        session
            .search_with_id("AI 新闻", options, 32, page.next_search_id.as_deref())
            .await
            .unwrap()
            .batch
            .videos
            .is_empty()
    );
    for _ in 0..3 {
        assert!(matches!(
            session.search("AI", Default::default(), 0).await,
            Err(Error::InvalidResponse)
        ));
    }
}

#[tokio::test]
async fn empty_response_is_distinct_from_empty_results() {
    let mut bridge = authenticated(vec![status("42")]).await;
    bridge.session("42").await.unwrap();
    bridge.http.responder = Some(Box::new(|_| {
        reqwest::Response::from(::http::Response::new(String::new()))
    }));
    assert_eq!(bridge.login_status().await, Err(Error::EmptyResponse));
    assert!(bridge.saved_session().is_err());
}

#[tokio::test]
async fn verification_limits_and_redacted_errors() {
    let mut bridge = authenticated(vec![
        status("42"),
        Step {
            status: 429,
            ..ok(FEED, json!({}))
        },
        Step {
            headers: vec![("x-vc-bdturing-parameters", "secret")],
            ..ok(FEED, json!({}))
        },
        ok(FEED, json!({"status_code":1,"status_msg":"secret"})),
        ok(FEED, json!({"status_code":0,"aweme_list":[]})),
    ])
    .await;
    let session = bridge.session("42").await.unwrap();
    assert!(matches!(
        session.recommendations().await,
        Err(Error::RateLimited)
    ));
    assert!(matches!(
        session.recommendations().await,
        Err(Error::VerificationRequired)
    ));
    assert_eq!(
        session.recommendations().await.unwrap_err(),
        Error::Rejected
    );
    assert!(session.recommendations().await.unwrap().videos.is_empty());
}

#[tokio::test]
async fn channel_interleaves_results_preserving_keyword_provenance() {
    let mut bridge = authenticated(vec![
        status("42"),
        search("GPT", json!({"data":[{"aweme_id":"1"},{"aweme_id":"2"}]})),
        search(
            "Claude",
            json!({"data":[{"aweme_id":"3"},{"aweme_id":"1"}]}),
        ),
        Step {
            status: 500,
            response: json!({"status_msg":"二次身份验证"}),
            ..search("AI", json!({}))
        },
    ])
    .await;
    let session = bridge.session("42").await.unwrap();
    assert!(matches!(
        session
            .search_channel(&["GPT", " "], Default::default())
            .await,
        Err(Error::EmptyKeyword)
    ));
    let batch = session
        .search_channel(&["GPT", "gpt", "Claude"], Default::default())
        .await
        .unwrap();
    assert_eq!(
        batch
            .videos
            .iter()
            .map(|v| v.id.as_str())
            .collect::<Vec<_>>(),
        ["1", "3", "2"]
    );
    assert_eq!(batch.videos[0].keywords, ["GPT", "Claude"]);
    assert!(matches!(
        session
            .search_channel(&["AI", "GPT"], Default::default())
            .await,
        Err(Error::VerificationRequired)
    ));
}

#[tokio::test]
async fn queue_only_records_skips_on_advance_and_restores_once() {
    let mut bridge = authenticated(vec![
        status("42"),
        ok(
            FEED,
            json!({"aweme_list":[
                {"aweme_id":"1","desc":"AI 限时招生","share_url":"https://invalid.test/?secret"},
                {"aweme_id":"1","desc":"重复"},
                {"aweme_id":"2","desc":"限时招生避坑评测"},
                {"aweme_id":"3"}
            ]}),
        ),
        ok(FEED, json!({"aweme_list":[{"aweme_id":"3"}]})),
        ok(FEED, json!({"aweme_list":[]})),
    ])
    .await;
    let session = bridge.session("42").await.unwrap();
    let mut queue = WatchQueue::new("42");
    queue
        .append(session.recommendations().await.unwrap())
        .unwrap();
    queue
        .append(session.recommendations().await.unwrap())
        .unwrap();
    assert_eq!(
        WatchQueue::new("43").append(session.recommendations().await.unwrap()),
        Err(Error::AccountMismatch)
    );
    let rules = Rules {
        version: 4,
        block: vec!["限时招生".into()],
        allow: vec!["避坑".into()],
    };
    assert_eq!(queue.preview(&Rules::default()).unwrap().id, "1");
    assert_eq!(queue.preview(&rules).unwrap().id, "2");
    assert!(queue.blocked().is_empty());
    assert_eq!(queue.take_next(&rules).unwrap().id, "2");
    let blocked = &queue.blocked()[0];
    assert_eq!(blocked.rule_version, 4);
    assert_eq!(blocked.matched, "限时招生");
    assert_eq!(blocked.video.url(), "https://www.douyin.com/video/1");
    assert!(!serde_json::to_string(blocked).unwrap().contains("secret"));
    assert!(queue.restore("1"));
    assert!(!queue.restore("1"));
    assert_eq!(queue.take_next(&rules).unwrap().id, "1");
    assert_eq!(queue.take_next(&rules).unwrap().id, "3");
    assert!(queue.take_next(&rules).is_none());
    assert_eq!(queue.blocked().len(), 1);
    assert!(queue.blocked()[0].restored);
}
