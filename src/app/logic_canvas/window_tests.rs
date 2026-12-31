use super::{GxboardApp, LogicWindow, PersistentState, layout::Scene};
use gpui::{
    AppContext, Entity, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px, size,
};
use gpui_component::Root;
use serde_json::{Value, json};
use std::time::Duration;

#[gpui::test]
fn diagram_data_can_be_reviewed_after_streaming_without_editing_the_lesson(
    cx: &mut TestAppContext,
) {
    let (view, cx) = setup(cx, PersistentState::default());
    view.update(cx, |v, _| v.legacy_example = true);
    click(cx, "logic-study");
    click(cx, "study-example");
    let before = view.read_with(cx, |v, _| v.current().doc.markdown());
    click(cx, "study-data-0");
    assert!(cx.debug_bounds("study-json-0").is_some());
    assert!(cx.debug_bounds("study-figure-0").is_some());
    click(cx, "study-copy-0");
    let text = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap()["type"],
        "matrix"
    );
    click(cx, "study-data-0");
    assert!(cx.debug_bounds("study-json-0").is_none());
    assert_eq!(
        before,
        view.read_with(cx, |v, _| v.current().doc.markdown())
    );
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|w, cx| w.simulate_next_frame(cx));
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
}

pub(super) fn setup(
    cx: &mut TestAppContext,
    state: PersistentState,
) -> (Entity<LogicWindow>, &mut VisualTestContext) {
    cx.update(|app| {
        gpui_component::init(app);
        crate::theme::sync_components(app);
        app.set_reduce_motion(true);
    });
    let owner = cx.new(|cx| GxboardApp::from_workspace(state, Default::default(), cx));
    let mut view = None;
    let (_, cx) = cx.add_window_view(|w, cx| {
        let canvas = cx.new(|cx| {
            let canvas = LogicWindow::new(owner.clone(), w, cx);
            cx.on_release(move |_, _| drop(owner)).detach();
            canvas
        });
        view = Some(canvas.clone());
        Root::new(canvas, w, cx)
    });
    cx.simulate_resize(size(px(1260.), px(824.)));
    draw(cx);
    (view.unwrap(), cx)
}

pub(super) fn click(cx: &mut VisualTestContext, key: &'static str) {
    let rect = cx
        .debug_bounds(key)
        .unwrap_or_else(|| panic!("missing {key}"));
    cx.simulate_mouse_move(rect.center(), None, Default::default());
    cx.simulate_click(rect.center(), Default::default());
    draw(cx);
}

#[gpui::test]
fn interactive_canvas_insert_expand_focus_undo_and_drag(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.graph.nodes.len()),
        9
    );
    click(cx, "logic-expand");
    let parent = view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        assert!(d.view.expanded.contains(&d.view.selected));
        d.view.selected.clone()
    });
    click(cx, "logic-focus");
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.view.focus.clone()),
        parent
    );
    let first = view.read_with(cx, |v, _| v.current().doc.view.selected.clone());
    click(cx, "logic-edit");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("核对清单");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v
            .current()
            .doc
            .graph
            .node(&first)
            .unwrap()
            .title
            .clone()),
        "核对清单"
    );
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(view.read_with(cx, |v, _| v.current().doc.view.focus.is_empty()));
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.view.selected.clone()),
        first
    );
    click(cx, "logic-add-step");
    click(cx, "logic-place-1");
    cx.simulate_input("核对地址");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.graph.nodes.len()),
        10
    );
    cx.simulate_keystrokes("ctrl-z");
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.graph.nodes.len()),
        9
    );
    let (id, center) = view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        let scene = Scene::build(&d.graph, &d.view);
        let id = d.graph.nodes[0].id.clone();
        let p = v.camera(&scene).project(scene.rects[&id]).center();
        (id, v.area.get().origin + point(px(p.x), px(p.y)))
    });
    let end = center + point(px(20.), px(100.));
    cx.simulate_mouse_down(center, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Default::default());
    cx.simulate_mouse_up(end, MouseButton::Left, Default::default());
    draw(cx);
    assert!(view.read_with(cx, |v, _| v.current().doc.view.loc.pinned.contains(&id)));
    cx.simulate_resize(size(px(800.), px(600.)));
    draw(cx);
    let area = cx.debug_bounds("logic-board").unwrap();
    let input = cx.debug_bounds("logic-composer").unwrap();
    assert!(
        area.size.height > px(240.) && area.bottom() <= input.top() && input.bottom() <= px(600.)
    );
}

#[gpui::test]
fn context_menu_on_a_leaf_drills_into_an_empty_scope_and_returns_with_the_new_step(
    cx: &mut TestAppContext,
) {
    let (view, cx) = setup(cx, PersistentState::default());
    cx.simulate_resize(size(px(800.), px(600.)));
    draw(cx);
    click(cx, "logic-example-0");
    let board = cx.debug_bounds("logic-board").unwrap();
    let (leaf, at) = view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        let scene = Scene::build(&d.graph, &d.view);
        let id = d.graph.nodes[5].id.clone();
        let p = v.camera(&scene).project(scene.rects[&id]).center();
        (id, board.origin + point(px(p.x), px(p.y)))
    });
    cx.simulate_mouse_down(at, MouseButton::Right, Default::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Default::default());
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.view.selected.clone()),
        leaf
    );
    let menu = cx.debug_bounds("logic-popover").unwrap();
    assert!(menu.right() <= board.right() && menu.bottom() <= board.bottom());
    assert!(cx.debug_bounds("logic-selection-bar").is_none());
    for command in [
        "logic-focus",
        "logic-expand",
        "logic-decompose",
        "logic-add-step",
        "logic-connect",
        "logic-edit",
        "logic-delete",
        "logic-clear",
    ] {
        assert!(cx.debug_bounds(command).is_some(), "missing {command}");
    }
    click(cx, "logic-focus");
    view.read_with(cx, |v, _| {
        assert_eq!(v.current().doc.view.focus, leaf);
        assert!(v.current().doc.view.selected.is_empty());
        assert!(v.running.is_empty());
    });
    assert!(cx.debug_bounds("logic-example-0").is_none());
    click(cx, "logic-first-child");
    cx.simulate_input("核对新订单号");
    cx.simulate_keystrokes("enter");
    draw(cx);
    let step = view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        assert_eq!(d.view.focus, leaf);
        assert_eq!(d.graph.scope(&d.view.selected), Some(leaf.as_str()));
        d.view.selected.clone()
    });
    let tools = cx.debug_bounds("logic-selection-bar").unwrap();
    assert!(tools.top() >= board.top() && tools.bottom() <= board.bottom());
    let target = view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        let scene = Scene::build(&d.graph, &d.view);
        v.camera(&scene).project(scene.rects[&step])
    });
    assert!(tools.bottom() <= board.top() + px(target.p.y));
    cx.simulate_keystrokes("escape");
    draw(cx);
    view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        assert!(d.view.focus.is_empty());
        assert!(d.view.expanded.contains(&leaf));
        assert_eq!(d.view.selected, step);
    });
    cx.simulate_keystrokes("shift-f10 down enter");
    draw(cx);
    assert!(view.read_with(cx, |v, _| v.current().doc.view.expanded.contains(&step)));
    cx.simulate_keystrokes("space enter");
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.view.focus.clone()),
        step
    );
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.view.focus.clone()),
        leaf
    );
    click(cx, "logic-more");
    click(cx, "logic-delete");
    draw(cx);
    view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        assert_eq!(d.view.focus, leaf);
        assert!(!d.graph.has_children(&leaf));
        assert!(v.running.is_empty());
    });
}

#[gpui::test]
fn a_leaf_can_be_expanded_and_edited_inline_without_drilling_down(cx: &mut TestAppContext) {
    use super::graph::{Kind, Node};
    let mut doc = super::Document::default();
    let mut node = Node::new(Kind::Input, "起点");
    node.id = "start".into();
    doc.graph.nodes.push(node);
    doc.save(&PersistentState::store_dir().join("logic-canvas"))
        .unwrap();
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-toggle-start");
    click(cx, "logic-add-child-start");
    assert!(view.read_with(cx, |v, _| v.editor.is_some()));
    cx.simulate_input("校验输入");
    cx.simulate_keystrokes("enter");
    draw(cx);
    view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        assert!(d.view.focus.is_empty());
        assert_eq!(d.graph.scope(&d.view.selected), Some("start"));
        assert!(v.running.is_empty());
    });
    click(cx, "logic-toggle-start");
    view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        assert_eq!(d.view.selected, "start");
        assert!(!d.view.expanded.contains("start"));
        assert!(d.graph.has_children("start"));
    });
}

#[gpui::test]
fn canvas_context_menu_and_edge_context_menu_keep_their_own_actions(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    let area = cx.debug_bounds("logic-board").unwrap();
    let corner = area.bottom_right() - point(px(4.), px(4.));
    cx.simulate_mouse_down(corner, MouseButton::Right, Default::default());
    cx.simulate_mouse_up(corner, MouseButton::Right, Default::default());
    draw(cx);
    let popup = cx.debug_bounds("logic-popover").unwrap();
    assert!(popup.bottom() <= area.bottom() && popup.right() <= area.right());
    assert!(cx.debug_bounds("logic-delete").is_none());
    click(cx, "logic-add-free");
    assert!(view.read_with(cx, |v, _| v.editor.is_some()));
    cx.simulate_keystrokes("escape");
    draw(cx);
    let (edge, hit) = view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        let scene = Scene::build(&d.graph, &d.view);
        let camera = v.camera(&scene);
        let edge = &d.graph.edges[0];
        let a = camera.project(scene.rects[&edge.from]);
        let b = camera.project(scene.rects[&edge.to]);
        let hit = area.origin + point(px(a.right() + (b.p.x - a.right()) * 0.25), px(a.center().y));
        (edge.id.clone(), hit)
    });
    cx.simulate_mouse_down(hit, MouseButton::Right, Default::default());
    cx.simulate_mouse_up(hit, MouseButton::Right, Default::default());
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.view.selected.clone()),
        edge
    );
    assert!(cx.debug_bounds("logic-focus").is_none());
    click(cx, "logic-insert");
    assert!(view.read_with(cx, |v, _| v.editor.is_some()));
    cx.simulate_keystrokes("escape");
}

#[gpui::test]
fn ime_keeps_consecutive_words_in_order_across_canvas_redraws(cx: &mut TestAppContext) {
    use gpui::EntityInputHandler;

    let (view, cx) = setup(cx, PersistentState::default());
    let input = view.read_with(cx, |v, _| v.composer.state.clone());
    for (before, typed, word) in [("", "wo'xiang'yao", "我想要"), ("我想要", "yi'ge", "一个")]
    {
        for pending in [&typed[..1], typed] {
            cx.update(|w, cx| {
                input.update(cx, |s, cx| {
                    s.replace_and_mark_text_in_range(None, pending, None, w, cx)
                });
                view.update(cx, |_, cx| cx.notify());
            });
            if !before.is_empty() && pending.len() == 1 {
                cx.executor().advance_clock(Duration::from_millis(500));
                cx.run_until_parked();
                let directory = view.read_with(cx, |v, _| v.directory.clone());
                let (saved, warning) = super::Document::load_all(&directory);
                assert!(warning.is_none());
                assert_eq!(saved[0].draft, before);
            }
            draw(cx);
            assert_eq!(
                view.read_with(cx, |v, _| v.current().doc.draft.clone()),
                before
            );
            input.read_with(cx, |s, _| {
                assert_eq!(s.value().as_ref(), format!("{before}{pending}"));
                assert!(s.is_composing());
            });
        }
        cx.update(|w, cx| {
            input.update(cx, |s, cx| s.replace_text_in_range(None, word, w, cx));
        });
        draw(cx);
    }
    let expected = "我想要一个";
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.draft.clone()),
        expected
    );
    assert_eq!(input.read_with(cx, |s, _| s.cursor()), expected.len());
    cx.update(|w, cx| {
        input.update(cx, |s, cx| {
            s.replace_and_mark_text_in_range(None, "liu", None, w, cx);
        });
    });
    draw(cx);
    cx.update(|w, cx| {
        input.update(cx, |s, cx| {
            s.replace_and_mark_text_in_range(None, "", None, w, cx)
        });
    });
    draw(cx);
    input.read_with(cx, |s, _| {
        assert!(!s.is_composing());
        assert_eq!(s.value().as_ref(), expected);
        assert_eq!(s.cursor(), expected.len());
    });
    cx.simulate_keystrokes("ctrl-z");
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.draft.clone()),
        "我想要"
    );
}

#[gpui::test]
fn opened_document_autosaves_the_latest_node_selection(cx: &mut TestAppContext) {
    use super::graph::{Edge, Kind, Node};

    let dir = PersistentState::store_dir().join("logic-canvas");
    let mut doc = super::Document::default();
    for (id, kind, title) in [
        ("order", Kind::Process, "创建待付订单"),
        ("payment", Kind::Decision, "支付结果判断"),
    ] {
        let mut node = Node::new(kind, title);
        node.id = id.into();
        doc.graph.nodes.push(node);
    }
    doc.graph.edges.push(Edge::new("order", "payment", ""));
    doc.view.selected = "payment".into();
    doc.save(&dir).unwrap();

    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-node-order");
    assert!(cx.debug_bounds("logic-notice").is_none());
    assert!(view.read_with(cx, |v, _| v.current().dirty));
    cx.executor().advance_clock(Duration::from_millis(500));
    draw(cx);
    view.read_with(cx, |v, _| {
        assert!(v.save_error.is_empty(), "{}", v.save_error);
        assert!(!v.current().dirty);
    });
    let (saved, warning) = super::Document::load_all(&dir);
    assert!(warning.is_none());
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, doc.id);
    assert_eq!(saved[0].view.selected, "order");
    assert_eq!(saved[0].graph, doc.graph);
    assert!(cx.debug_bounds("logic-notice").is_none());
    click(cx, "logic-node-order");
    assert!(!view.read_with(cx, |v, _| v.current().dirty));
    cx.simulate_keystrokes("ctrl-s");
    draw(cx);
    assert!(cx.debug_bounds("logic-notice").is_some());
    cx.executor().advance_clock(Duration::from_secs(4));
    draw(cx);
    assert!(cx.debug_bounds("logic-notice").is_none());
}

#[gpui::test]
fn failed_save_does_not_hide_model_feedback_and_retry_keeps_the_draft(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("file");
    std::fs::write(&blocked, "existing").unwrap();
    let empty_height = cx.debug_bounds("logic-composer").unwrap().size.height;
    let draft = "提交订单\n校验商品\n预留库存\n支付完成\n进入发货队列\n超时关单";
    cx.simulate_input(draft);
    view.update(cx, |v, cx| {
        v.directory = blocked.clone();
        v.current_mut().touch();
        assert!(!v.flush());
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("logic-composer").unwrap().size.height > empty_height);
    click(cx, "logic-send");
    assert!(view.read_with(cx, |v, _| v.current().error.contains("模型")));
    assert!(cx.debug_bounds("logic-retry-save").is_some());
    click(cx, "logic-explanation");
    assert!(view.read_with(cx, |v, _| v.menu == super::Menu::Detail));
    cx.simulate_keystrokes("escape");
    draw(cx);
    view.update(cx, |v, _| v.directory = dir.path().join("docs"));
    click(cx, "logic-retry-save");
    view.read_with(cx, |v, _| {
        assert!(v.save_error.is_empty());
        assert!(!v.current().dirty);
        assert!(v.current().error.contains("模型"));
        let (docs, err) = super::Document::load_all(&v.directory);
        assert!(err.is_none());
        assert_eq!(docs[0].draft, draft);
    });
    assert_eq!(std::fs::read_to_string(blocked).unwrap(), "existing");
}

#[gpui::test]
fn documents_keep_their_own_drafts_and_local_edits_without_a_model(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    cx.simulate_input("订单处理");
    draw(cx);
    click(cx, "logic-send");
    assert!(view.read_with(cx, |v, _| v.current().error.contains("模型")));
    click(cx, "logic-new");
    cx.simulate_input("解释缓存");
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.draft.clone()),
        "解释缓存"
    );
    click(cx, "logic-doc-1");
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.draft.clone()),
        "订单处理"
    );
    cx.simulate_input("流程");
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.draft.clone()),
        "订单处理流程"
    );
    click(cx, "logic-example-0");
    view.update(cx, |v, _| assert!(v.flush()));
    let (docs, warning) =
        super::Document::load_all(&PersistentState::store_dir().join("logic-canvas"));
    assert!(warning.is_none());
    assert_eq!(docs.len(), 2);
    assert_eq!(
        docs.iter()
            .find(|d| d.title == "订单流程")
            .unwrap()
            .graph
            .nodes
            .len(),
        9
    );
}

#[gpui::test]
fn request_round_trip_uses_only_the_active_document_and_structured_reply(cx: &mut TestAppContext) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut state = PersistentState::default();
    state.settings.ai_base_url = format!("http://{}/v1", server.server_addr());
    state.settings.ai_configured = true;
    state.settings.ai_model = "local-fixture".into();
    let handle = std::thread::spawn(move || {
        let mut request = server
            .recv_timeout(Duration::from_secs(12))
            .unwrap()
            .unwrap();
        let input: Value = serde_json::from_reader(request.as_reader()).unwrap();
        let change = json!({"title":"测试图","nodes":[
            {"id":"a","kind":"input","title":"接收输入"},
            {"id":"b","kind":"output","title":"生成结果"}],
            "edges":[{"id":"ab","from":"a","to":"b"}],"focus":"b","message":"已建立输入输出关系。"});
        let response = json!({"choices":[{"message":{"role":"assistant","content":change.to_string()},"finish_reason":"stop"}]});
        let path = request.url().to_owned();
        request
            .respond(tiny_http::Response::from_string(response.to_string()))
            .unwrap();
        (path, input)
    });
    let (view, cx) = setup(cx, state);
    cx.simulate_input("不要发送另一张图");
    click(cx, "logic-new");
    cx.simulate_input("画出输入输出");
    draw(cx);
    click(cx, "logic-send");
    cx.run_until_parked();
    draw(cx);
    let (path, input) = handle.join().unwrap();
    assert_eq!(path, "/v1/chat/completions");
    assert!(input.get("tools").is_none());
    assert_eq!(input["model"], "local-fixture");
    assert!(input.to_string().contains("画出输入输出"));
    assert!(!input.to_string().contains("不要发送另一张图"));
    view.read_with(cx, |v, _| {
        assert!(v.current().error.is_empty(), "{}", v.current().error);
        assert_eq!(v.current().doc.title, "测试图");
        assert_eq!(v.current().doc.graph.nodes.len(), 2);
        assert_eq!(v.current().doc.graph.edges.len(), 1);
        assert!(v.docs[1].doc.graph.nodes.is_empty());
        assert_eq!(v.docs[1].doc.draft, "不要发送另一张图");
    });
}

#[gpui::test]
fn streaming_subflow_previews_once_and_commits_as_one_change(cx: &mut TestAppContext) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut state = PersistentState::default();
    state.settings.ai_base_url = format!("http://{}/v1", server.server_addr());
    state.settings.ai_configured = true;
    state.settings.ai_model = "local-fixture".into();
    let handle = std::thread::spawn(move || {
        let mut request = server
            .recv_timeout(Duration::from_secs(12))
            .unwrap()
            .unwrap();
        let body: Value = serde_json::from_reader(request.as_reader()).unwrap();
        let payload: Value =
            serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap();
        let chunks = [
            r#"{"nodes":[{"id":"a","kind":"input","title":"收到请求"},"#,
            r#"{"id":"b","kind":"output","title":"完成"}],"focus":"b","#,
            r#""edges":[{"id":"ab","from":"a","to":"b"}]}"#,
        ];
        let mut response = String::new();
        for chunk in chunks {
            let data = json!({"choices":[{"delta":{"content":chunk}}]});
            response.push_str(&format!("data: {data}\n\n"));
        }
        response.push_str("data: [DONE]\n\n");
        request
            .respond(tiny_http::Response::from_string(response))
            .unwrap();
        payload
    });
    let (view, cx) = setup(cx, state);
    click(cx, "logic-example-1");
    let parent = view.read_with(cx, |v, _| v.current().doc.view.selected.clone());
    click(cx, "logic-focus");
    cx.update(|_, app| app.set_reduce_motion(false));
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.send(true, cx);
            v.begin_edit(super::Edit::Title(v.current().doc.id.clone()), w, cx);
        })
    });
    draw(cx);
    let payload = handle.join().unwrap();
    assert_eq!(payload["editable_parent"], parent);
    assert_eq!(payload["selected"], parent);
    view.update(cx, |v, cx| {
        v.editor = None;
        v.next_focus = Some(super::FocusTarget::Board);
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("logic-node-a").is_some());
    assert!(cx.debug_bounds("logic-node-b").is_some());
    assert!(cx.debug_bounds("logic-toggle-a").is_none());
    assert!(cx.debug_bounds("logic-progress").is_some());
    view.update(cx, |v, cx| {
        assert!(!v.current().doc.graph.has_children(&parent));
        let id = v.current().doc.id.clone();
        v.finish_pending(&id, cx);
        assert!(v.running.is_empty() && v.drawing.is_none());
        assert!(v.current().error.is_empty(), "{}", v.current().error);
        let d = &v.current().doc;
        assert_eq!(d.view.focus, parent);
        assert!(d.graph.has_children(&parent));
        assert!(v.flush());
        let (saved, _) = super::Document::load_all(&v.directory);
        assert_eq!(saved[0].graph, v.current().doc.graph);
    });
    draw(cx);
    cx.simulate_keystrokes("ctrl-z");
    draw(cx);
    view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        assert!(!d.graph.has_children(&parent));
        assert_eq!(d.view.focus, parent);
        assert_eq!(d.graph.nodes.len(), 6);
    });
}

#[gpui::test]
fn streamed_preview_never_commits_a_partial_reply(cx: &mut TestAppContext) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut state = PersistentState::default();
    state.settings.ai_base_url = format!("http://{}/v1", server.server_addr());
    state.settings.ai_configured = true;
    state.settings.ai_model = "local-fixture".into();
    let handle = std::thread::spawn(move || {
        let request = server
            .recv_timeout(Duration::from_secs(12))
            .unwrap()
            .unwrap();
        let chunk = r#"{"nodes":[{"id":"a","kind":"input","title":"接收订单"},"#;
        let frame = json!({"choices":[{"delta":{"content":chunk}}]});
        request
            .respond(tiny_http::Response::from_string(format!(
                "data: {frame}\n\ndata: [DONE]\n\n"
            )))
            .unwrap();
    });
    let (view, cx) = setup(cx, state);
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.current_mut().doc.draft = "处理订单".into();
            v.send(false, cx);
            v.begin_edit(super::Edit::Title(v.current().doc.id.clone()), w, cx);
        })
    });
    draw(cx);
    handle.join().unwrap();
    view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        assert!(d.graph.nodes.is_empty());
        assert_eq!(v.running[&d.id].recent_nodes()[0].1, "接收订单");
    });
    assert!(cx.debug_bounds("logic-progress").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    view.read_with(cx, |v, _| {
        assert!(v.current().doc.graph.nodes.is_empty());
        assert_eq!(v.current().doc.draft, "处理订单");
        assert!(!v.current().error.is_empty());
        assert!(v.running.is_empty() && v.drawing.is_none());
    });
}

#[gpui::test]
fn model_response_keeps_the_active_menu_target_and_does_not_leave_a_new_scope(
    cx: &mut TestAppContext,
) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut state = PersistentState::default();
    state.settings.ai_base_url = format!("http://{}/v1", server.server_addr());
    state.settings.ai_configured = true;
    state.settings.ai_model = "local-fixture".into();
    let handle = std::thread::spawn(move || {
        for _ in 0..2 {
            let request = server
                .recv_timeout(Duration::from_secs(12))
                .unwrap()
                .unwrap();
            let content =
                json!({"nodes":[{"id":"new","kind":"output","title":"确认完成"}],"focus":"new"});
            let response = json!({"choices":[{"message":{"content":content.to_string()},"finish_reason":"stop"}]});
            request
                .respond(tiny_http::Response::from_string(response.to_string()))
                .unwrap();
        }
    });
    let (view, cx) = setup(cx, state);
    click(cx, "logic-example-1");
    let parent = view.read_with(cx, |v, _| v.current().doc.view.selected.clone());
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.current_mut().doc.draft = "加一个输出".into();
            v.send(false, cx);
            v.open_actions(None, w, cx);
        })
    });
    draw(cx);
    view.read_with(cx, |v, _| {
        assert!(v.running.is_empty());
        assert_eq!(v.current().doc.graph.nodes.len(), 7);
        assert_eq!(v.current().doc.view.selected, parent);
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    view.update(cx, |v, cx| {
        v.current_mut().doc.draft = "再加一个输出".into();
        v.send(false, cx);
        v.focus_scope(&parent, cx);
    });
    draw(cx);
    handle.join().unwrap();
    view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        assert_eq!(d.graph.nodes.len(), 8);
        assert_eq!(d.view.focus, parent);
        assert!(d.view.selected.is_empty());
        assert!(!d.graph.has_children(&parent));
    });
}

#[gpui::test]
fn repeated_launch_reuses_embedded_canvas_until_closed(cx: &mut TestAppContext) {
    cx.update(|app| {
        gpui_component::init(app);
        crate::theme::sync_components(app);
        app.set_reduce_motion(true);
    });
    let owner =
        cx.new(|cx| GxboardApp::from_workspace(PersistentState::default(), Default::default(), cx));
    let (_, cx) = cx.add_window_view(|w, cx| Root::new(owner.clone(), w, cx));
    cx.simulate_resize(size(px(1320.), px(850.)));
    owner.update(cx, |app, cx| {
        app.open_logic_canvas(cx);
        app.open_logic_canvas(cx);
    });
    draw(cx);
    let first = owner.read_with(cx, |app, _| {
        app.features.logic.view.as_ref().unwrap().entity_id()
    });
    let frame = cx.debug_bounds("logic-window").unwrap();
    assert!(frame.top() > px(0.) && frame.bottom() < px(850.));
    cx.update(|_, app| assert_eq!(app.windows().len(), 1));
    click(cx, "window-hide");
    assert!(cx.debug_bounds("logic-window").is_none());
    owner.update(cx, |app, cx| app.open_logic_canvas(cx));
    draw(cx);
    owner.read_with(cx, |app, _| {
        assert_eq!(first, app.features.logic.view.as_ref().unwrap().entity_id());
        assert!(
            app.state
                .recent_items
                .iter()
                .any(|(k, _)| k == "tool:logic-canvas")
        );
    });
    click(cx, "logic-start");
    click(cx, "window-close");
    assert!(cx.debug_bounds("logic-window").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    click(cx, "window-close");
    assert!(owner.read_with(cx, |app, _| app.features.logic.view.is_none()));
    assert!(cx.debug_bounds("logic-window").is_none());
}

#[gpui::test]
fn in_flight_result_stays_on_origin_even_after_switch_and_stopped_request_is_ignored(
    cx: &mut TestAppContext,
) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut state = PersistentState::default();
    state.settings.ai_base_url = format!("http://{}/v1", server.server_addr());
    state.settings.ai_configured = true;
    state.settings.ai_model = "fixture".into();
    let handle = std::thread::spawn(move || {
        let request = server
            .recv_timeout(Duration::from_secs(12))
            .unwrap()
            .unwrap();
        let change =
            json!({"title":"原文档","nodes":[{"id":"a","kind":"input","title":"提交订单"}]});
        let response = json!({"choices":[{"message":{"role":"assistant","content":change.to_string()},"finish_reason":"stop"}]});
        request
            .respond(tiny_http::Response::from_string(response.to_string()))
            .unwrap();
    });
    let (view, cx) = setup(cx, state);
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.current_mut().doc.draft = "绘制订单流程".into();
            v.send(false, cx);
            assert_eq!(v.running.len(), 1);
            v.new_doc(w, cx);
            assert!(!v.running.contains_key(&v.current().doc.id));
            v.current_mut().doc.draft = "停止这次任务".into();
            v.send(false, cx);
            assert_eq!(v.running.len(), 2);
            v.stop(cx);
            assert_eq!(v.running.len(), 1);
        });
    });
    cx.run_until_parked();
    draw(cx);
    handle.join().unwrap();
    view.read_with(cx, |v, _| {
        assert!(v.running.is_empty());
        assert_eq!(v.current().doc.title, "未命名画布");
        assert!(v.current().doc.graph.nodes.is_empty());
        assert_eq!(v.current().doc.draft, "停止这次任务");
        assert_eq!(v.docs[1].doc.title, "原文档");
        assert!(v.docs[1].doc.unread);
        assert_eq!(v.docs[1].doc.graph.nodes[0].title, "提交订单");
    });
}

#[gpui::test]
fn automatic_conflict_retry_reads_updated_graph_and_keeps_user_insertion(cx: &mut TestAppContext) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut state = PersistentState::default();
    state.settings.ai_base_url = format!("http://{}/v1", server.server_addr());
    state.settings.ai_configured = true;
    state.settings.ai_model = "fixture".into();
    let (view, cx) = setup(cx, state);
    click(cx, "logic-example-0");
    let (risk, edge) = view.read_with(cx, |v, _| {
        let e = v
            .current()
            .doc
            .graph
            .edges
            .iter()
            .find(|e| e.label == "否")
            .unwrap();
        (e.from.clone(), e.id.clone())
    });
    let target = risk.clone();
    let handle = std::thread::spawn(move || {
        let mut payloads = vec![];
        for _ in 0..2 {
            let mut request = server
                .recv_timeout(Duration::from_secs(10))
                .unwrap()
                .unwrap();
            let body: Value = serde_json::from_reader(request.as_reader()).unwrap();
            payloads.push(body["messages"][1]["content"].as_str().unwrap().to_owned());
            let change = json!({"nodes":[{"id":"review","kind":"process","title":"人工复核"}],
                "edges":[{"id":"branch","from":target,"to":"review","label":"高风险"}]});
            let response = json!({"choices":[{"message":{"role":"assistant","content":change.to_string()},"finish_reason":"stop"}]});
            request
                .respond(tiny_http::Response::from_string(response.to_string()))
                .unwrap();
        }
        payloads
    });
    view.update(cx, |v, cx| {
        v.select(&risk, cx);
        v.current_mut().doc.draft = "高风险转人工复核".into();
        v.send(false, cx);
        let mut g = v.current().doc.graph.clone();
        let n = super::graph::Node::new(super::graph::Kind::Process, "核对地址");
        g.insert(n.clone(), &super::graph::Place::Split(edge.clone()), "")
            .unwrap();
        v.current_mut().commit(g, None, &n.id).unwrap();
    });
    cx.run_until_parked();
    draw(cx);
    let payloads = handle.join().unwrap();
    assert!(!payloads[0].contains("核对地址"));
    assert!(payloads[1].contains("核对地址"));
    view.update(cx, |v, cx| {
        let s = v.current();
        assert!(s.error.is_empty(), "{}", s.error);
        assert!(s.doc.graph.nodes.iter().any(|n| n.title == "人工复核"));
        assert_eq!(
            s.doc.graph.node(&s.doc.view.selected).unwrap().title,
            "核对地址"
        );
        v.step(false, cx);
        let graph = &v.current().doc.graph;
        assert!(!graph.nodes.iter().any(|n| n.title == "人工复核"));
        assert_eq!(
            graph.node(&graph.edge(&edge).unwrap().to).unwrap().title,
            "核对地址"
        );
    });
}

#[gpui::test]
fn click_the_line_away_from_its_label_and_insert_a_node(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    let (original, hit) = view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        let scene = Scene::build(&d.graph, &d.view);
        let cam = v.camera(&scene);
        let first = d.graph.edges[0].clone();
        let a = cam.project(scene.rects[&first.from]);
        let b = cam.project(scene.rects[&first.to]);
        let at = point(
            px(a.right() + (b.p.x - a.right()) * 0.25),
            px(a.center().y + 2.),
        );
        (first, v.area.get().origin + at)
    });
    cx.simulate_click(hit, Default::default());
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.view.selected.clone()),
        original.id
    );
    click(cx, "logic-insert");
    cx.simulate_input("确认付款人");
    cx.simulate_keystrokes("enter");
    draw(cx);
    view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        let edge = d.graph.edge(&original.id).unwrap();
        assert_eq!(edge.from, original.from);
        assert_eq!(d.graph.node(&edge.to).unwrap().title, "确认付款人");
        assert!(
            d.graph
                .edges
                .iter()
                .any(|e| e.from == edge.to && e.to == original.to)
        );
    });
}

#[gpui::test]
fn study_uses_the_whole_board_and_protects_the_underlying_graph(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    let before = view.read_with(cx, |v, _| v.current().doc.graph.clone());
    cx.simulate_keystrokes("shift-f10");
    draw(cx);
    click(cx, "logic-learn");
    assert!(cx.debug_bounds("logic-study-canvas").is_some());
    assert!(cx.debug_bounds("logic-study-panel").is_none());
    assert!(cx.debug_bounds("logic-selection-bar").is_none());
    assert!(cx.debug_bounds("logic-plan").is_none());
    assert!(cx.debug_bounds("study-done").is_none());
    assert!(cx.debug_bounds("study-teach").is_some());
    view.read_with(cx, |v, _| {
        let s = v.current();
        assert!(s.doc.study.enabled);
        assert_eq!(s.doc.graph, before);
        assert!(v.running.is_empty());
        assert!(!s.doc.markdown().contains("学习计划"));
        assert!(!s.doc.view.selected.is_empty());
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    draw(cx);
    let study = cx.debug_bounds("logic-study-canvas").unwrap();
    let board = cx.debug_bounds("logic-board").unwrap();
    let composer = cx.debug_bounds("logic-composer").unwrap();
    assert_eq!(study, board);
    assert_eq!(board.size.width, px(800.));
    assert!(study.bottom() <= composer.top());
    let topic = view.read_with(cx, |v, _| v.current().doc.view.selected.clone());
    cx.simulate_keystrokes("delete ctrl-z");
    draw(cx);
    cx.simulate_keystrokes("tab");
    draw(cx);
    assert_ne!(
        view.read_with(cx, |v, _| v.current().doc.view.selected.clone()),
        topic
    );
    cx.simulate_keystrokes("shift-tab");
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.view.selected.clone()),
        topic
    );
    click(cx, "logic-study");
    assert!(cx.debug_bounds("logic-study-panel").is_none());
    cx.simulate_keystrokes("ctrl-n");
    draw(cx);
    click(cx, "logic-study");
    assert!(cx.debug_bounds("study-figure-0").is_none());
    click(cx, "logic-study-example");
    click(cx, "logic-send");
    view.read_with(cx, |v, _| {
        assert_eq!(v.docs.len(), 2);
        assert!(v.current().doc.graph.nodes.is_empty());
        assert!(!v.current().error.is_empty());
        assert!(v.current().doc.draft.contains("Transformer"));
        assert_eq!(v.docs[1].doc.graph, before);
        assert!(!v.docs[1].doc.study.enabled);
    });
}

fn tunnel_document() -> super::Document {
    let mut doc = super::Document::default();
    let sample = include_str!("../../../skills/qingye-study/references/visuals.md")
        .lines()
        .find(|line| line.trim().starts_with(r#"{"term":"内网穿透""#))
        .unwrap();
    let part: Value = serde_json::from_str(sample).unwrap();
    let lesson: super::study::Lesson = serde_json::from_value(json!({
        "date":"2026-12-30", "question":"内网穿透", "title":part["term"],
        "explanation":part["answer"],
        "sources":[{"title":"NAT traversal", "url":"https://en.wikipedia.org/wiki/NAT_traversal"}],
        "ui":{"version":2,"parts":[{
            "term":part["term"], "answer":part["answer"], "source":1,
            "scenes":[{"title":"内网穿透的过程","text":["内网电脑先向公网服务器发起一条连接，并一直保持。"],
                       "figure":part["scenes"][3]["figure"]}]}]}
    }))
    .unwrap();
    let topic = lesson.topic_node();
    doc.study.enabled = true;
    doc.study.add_lesson(&topic, lesson);
    doc.title = topic.title.clone();
    doc.view.selected = topic.id.clone();
    doc.graph.nodes.push(topic);
    doc
}

#[gpui::test]
fn tunnel_explanation_and_interactive_route_share_the_first_screen(cx: &mut TestAppContext) {
    let doc = tunnel_document();
    doc.save(&PersistentState::store_dir().join("logic-canvas"))
        .unwrap();
    let (view, cx) = setup(cx, PersistentState::default());
    for (width, height) in [(1598., 970.), (1370., 860.), (800., 600.), (640., 490.)] {
        cx.simulate_resize(size(px(width), px(height)));
        draw(cx);
        let board = cx.debug_bounds("logic-board").unwrap();
        let meaning = cx.debug_bounds("study-answer-0").unwrap();
        let figure = cx.debug_bounds("study-figure-0-0").unwrap();
        let play = cx.debug_bounds("study-story-play").unwrap();
        assert!(cx.debug_bounds("logic-study-panel").is_none());
        assert!(cx.debug_bounds("study-json-0").is_none());
        assert!(play.left() >= board.left() && play.right() <= board.right());
        assert!(board.top() <= play.top() && play.bottom() <= meaning.top());
        assert!(meaning.bottom() < figure.top());
        // 窗口够高时图和讲解同屏；矮窗口里图在首屏下方，可以滚动读到。
        if height >= 860. {
            assert!(figure.bottom() < board.bottom());
        }
        assert!((board.center().x - figure.center().x).abs() < px(2.));
        let phone = cx.debug_bounds("study-route-node-0").unwrap();
        let relay = cx.debug_bounds("study-route-node-1").unwrap();
        let computer = cx.debug_bounds("study-route-node-2").unwrap();
        assert!(phone.right() < relay.left() && relay.right() < computer.left());
        assert!(phone.left() > figure.left() && computer.right() < figure.right());
        assert!(cx.debug_bounds("logic-composer").unwrap().top() >= board.bottom());
    }
    cx.simulate_resize(size(px(800.), px(1000.)));
    draw(cx);
    click(cx, "study-story-play");
    let first = cx.debug_bounds("study-item-0").unwrap();
    let second = cx.debug_bounds("study-item-1").unwrap();
    let third = cx.debug_bounds("study-item-2").unwrap();
    assert!(first.left() > second.right() && first.bottom() <= third.top());
    click(cx, "study-item-2");
    let cue = cx.debug_bounds("study-cue-3").unwrap();
    assert!(cue.bottom() <= cx.debug_bounds("logic-composer").unwrap().top());
    assert!(cx.debug_bounds("logic-notice").is_none());
    assert!(view.read_with(cx, |v, _| !v.current().dirty));
    click(cx, "logic-study");
    assert!(cx.debug_bounds("logic-study-canvas").is_none());
    assert!(cx.debug_bounds("logic-selection-bar").is_some());
    assert_eq!(
        doc.graph,
        view.read_with(cx, |v, _| v.current().doc.graph.clone())
    );
}

fn attach_visual_note(view: &Entity<LogicWindow>, cx: &mut VisualTestContext) {
    let ui: Value = serde_json::from_str(include_str!(
        "../../../skills/qingye-study/references/prediction.json"
    ))
    .unwrap();
    let lesson: super::study::Lesson = serde_json::from_value(json!({
        "date":"2026-12-27","question":"猫狗预测的三个概念是什么？","title":"读懂一次预测",
        "explanation":"先得分，再换算成概率，最后从错误中找出影响。","example":"看一张猫的照片。",
        "sources":[],"ui":ui
    }))
    .unwrap();
    view.update(cx, |v, cx| {
        let d = &mut v.current_mut().doc;
        d.study
            .add_lesson(d.graph.node(&d.view.selected).unwrap(), lesson);
        v.changed(cx);
    });
    draw(cx);
}

#[gpui::test]
fn legacy_exercises_remain_in_the_export_without_reappearing_below_the_chart(
    cx: &mut TestAppContext,
) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    click(cx, "logic-study");
    let lesson: super::study::Lesson = serde_json::from_value(json!({
        "date":"2026-12-27","question":"讲解本节","goal":"课后自测",
        "explanation":format!("矩阵乘法、SOFTMAX、反向传播。{}", "请写出全部算式。".repeat(100)),
        "example":"原来的练习","quiz":"练习题","sources":[]
    }))
    .unwrap();
    view.update(cx, |v, cx| {
        let d = &mut v.current_mut().doc;
        d.study
            .add_lesson(d.graph.node(&d.view.selected).unwrap(), lesson);
        v.changed(cx);
    });
    draw(cx);
    assert!(cx.opened_url().is_none());
    // 分幕讲解比旧图解长，窗口够高时三段讲解的出处都在阅读区内。
    cx.simulate_resize(size(px(1500.), px(3200.)));
    draw(cx);
    click(cx, "study-source-0");
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://zh.wikipedia.org/wiki/矩阵乘法")
    );
    click(cx, "study-source-1");
    assert!(cx.opened_url().unwrap().contains("developers.google.com"));
    let panel = cx.debug_bounds("study-reader").unwrap();
    let last = cx.debug_bounds("study-source-2").unwrap();
    assert!(last.bottom() < panel.bottom());
    assert!(view.read_with(cx, |v, _| v.current().doc.markdown().contains("原来的练习")));
}

#[gpui::test]
fn concept_animation_is_local_until_requested_and_stays_in_its_reader(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    view.update(cx, |v, _| v.legacy_example = true);
    click(cx, "logic-study");
    click(cx, "study-example");
    cx.simulate_resize(size(px(1260.), px(1024.)));
    draw(cx);
    let first = cx.debug_bounds("study-figure-0").unwrap();
    let source = cx.debug_bounds("study-source-0").unwrap();
    let second = cx.debug_bounds("study-animate-1").unwrap();
    assert!(source.top() >= first.bottom() && source.bottom() < second.top());
    assert!(cx.debug_bounds("study-play").is_none());
    click(cx, "study-animate-0");
    cx.executor().advance_clock(Duration::from_secs(7));
    draw(cx);
    assert!(cx.debug_bounds("study-cue-0").is_some());
    click(cx, "study-next");
    assert!(cx.debug_bounds("study-cue-1").is_some());
    click(cx, "study-back");
    click(cx, "study-play");
    cx.executor().advance_clock(Duration::from_millis(4100));
    draw(cx);
    assert!(cx.debug_bounds("study-cue-1").is_some());
    click(cx, "study-play");
    cx.executor().advance_clock(Duration::from_secs(5));
    draw(cx);
    assert!(cx.debug_bounds("study-cue-1").is_some());
    for _ in 0..4 {
        click(cx, "study-next");
    }
    assert!(cx.debug_bounds("study-cue-5").is_some());
    click(cx, "study-play");
    assert!(cx.debug_bounds("study-cue-0").is_some());
    click(cx, "study-result-0-0");
    cx.executor().advance_clock(Duration::from_secs(6));
    draw(cx);
    assert!(cx.debug_bounds("study-cue-2").is_some());
    click(cx, "study-left-1-0");
    assert!(cx.debug_bounds("study-cue-3").is_some());
    click(cx, "study-input-1-0");
    assert!(cx.debug_bounds("study-cue-4").is_some());
    click(cx, "study-animate-1");
    assert!(cx.debug_bounds("study-animate-0").is_some());
    click(cx, "study-dismiss");
    assert!(view.read_with(cx, |v, _| v.playback.is_none()));
    cx.update(|_, app| app.set_reduce_motion(false));
    click(cx, "study-animate-0");
    cx.executor().advance_clock(Duration::from_millis(4100));
    draw(cx);
    assert!(cx.debug_bounds("study-cue-1").is_some());
    click(cx, "logic-study");
    assert!(view.read_with(cx, |v, _| v.playback.is_none()
        && v.current().doc.graph.nodes.is_empty()));
}

#[gpui::test]
fn non_matrix_animations_follow_the_figure_on_a_narrow_reader(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    click(cx, "logic-study");
    cx.simulate_resize(size(px(800.), px(880.)));
    for (visual, target, cue) in [
        (
            json!({"type":"flow","steps":["蒸发","成云","降水"],"feedback":"径流回海"}),
            "study-item-3",
            "study-cue-3",
        ),
        (
            json!({"type":"compare","left":{"label":"阴面","text":"水分保留更久"},"right":{"label":"阳面","text":"水分蒸发更快"}}),
            "study-item-1",
            "study-cue-1",
        ),
        (
            json!({"type":"bars","labels":["周一","周二","周三"],"values":[1,2,4],"unit":"毫米"}),
            "study-item-2",
            "study-cue-2",
        ),
        (
            json!({"type":"softmax","labels":["晴","雨"],"scores":[1.,3.]}),
            "study-next",
            "study-cue-1",
        ),
    ] {
        let lesson = serde_json::from_value(json!({
            "date":"2026-12-27","question":"天气","title":"观察天气","explanation":"观察图中变化","sources":[],
            "ui":{"version":1,"concepts":[{"term":"天气","meaning":"观察天气","scene":"窗外的天气",
                "visual":visual,"caption":"随时间变化"}]}
        })).unwrap();
        view.update(cx, |v, cx| {
            let d = &mut v.current_mut().doc;
            d.study
                .add_lesson(d.graph.node(&d.view.selected).unwrap(), lesson);
            v.changed(cx);
        });
        draw(cx);
        click(cx, "study-animate-0");
        click(cx, target);
        assert!(cx.debug_bounds(cue).is_some(), "{target}");
        click(cx, "study-dismiss");
    }
}

#[gpui::test]
fn animation_uses_only_the_selected_figure_and_the_model_timing(cx: &mut TestAppContext) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut state = PersistentState::default();
    state.settings.ai_base_url = format!("http://{}/v1", server.server_addr());
    state.settings.ai_configured = true;
    state.settings.ai_model = "local-fixture".into();
    let handle = std::thread::spawn(move || {
        let mut request = server
            .recv_timeout(Duration::from_secs(12))
            .unwrap()
            .unwrap();
        let payload: Value = serde_json::from_reader(request.as_reader()).unwrap();
        let steps = (1..=15)
            .map(|id| json!({"id":id,"tag":"特征贡献","text":format!("逐行讲解第 {id} 步"),"seconds":2}))
            .collect::<Vec<_>>();
        let response = json!({"choices":[{"message":{"role":"assistant","content":json!({"steps":steps}).to_string()},"finish_reason":"stop"}]});
        request
            .respond(tiny_http::Response::from_string(response.to_string()))
            .unwrap();
        payload
    });
    let (view, cx) = setup(cx, state);
    click(cx, "logic-example-0");
    click(cx, "logic-study");
    attach_visual_note(&view, cx);
    let original = view.read_with(cx, |v, _| v.current().doc.markdown());
    click(cx, "study-story-play");
    let payload = handle.join().unwrap();
    let content = payload["messages"][1]["content"].as_str().unwrap();
    let data: Value = serde_json::from_str(content).unwrap();
    assert!(data["term"].as_str().unwrap().contains("矩阵乘法"));
    assert_eq!(data["scenes"].as_array().unwrap().len(), 12);
    assert_eq!(data["cues"].as_array().unwrap().len(), 15);
    assert!(!content.contains("订单"));
    // 文字拍不出讲稿，播放到第一幅图的那一步才出现讲稿行。
    click(cx, "study-play");
    cx.executor().advance_clock(Duration::from_millis(4100));
    draw(cx);
    click(cx, "study-next");
    assert!(cx.debug_bounds("study-cue-2").is_some());
    view.update(cx, |v, cx| {
        assert_eq!(v.current().doc.markdown(), original);
        let id = v.current().doc.graph.nodes[0].id.clone();
        v.select(&id, cx);
    });
    draw(cx);
    assert!(view.read_with(cx, |v, _| v.playback.is_none()));
}

#[gpui::test]
fn static_diagrams_stay_in_the_reader_across_widths_and_selection(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    click(cx, "logic-study");
    attach_visual_note(&view, cx);
    for (w, h) in [(1680., 3200.), (800., 600.)] {
        cx.simulate_resize(size(px(w), px(h)));
        draw(cx);
        let board = cx.debug_bounds("logic-board").unwrap();
        assert!(cx.debug_bounds("logic-study-panel").is_none());
        let reader = cx.debug_bounds("study-reader").unwrap();
        let matrix = cx.debug_bounds("study-figure-0-1").unwrap();
        assert!(matrix.top() >= reader.top() && matrix.top() < reader.bottom());
        assert!(matrix.left() >= board.left() && matrix.right() <= board.right());
        assert!(matrix.size.width >= px(700.) && matrix.size.height > px(100.));
        assert!(cx.debug_bounds("logic-plan").is_none());
        if w > 900. {
            let probabilities = cx.debug_bounds("study-figure-1-2").unwrap();
            let flow = cx.debug_bounds("study-figure-2-2").unwrap();
            assert!(probabilities.top() > matrix.bottom());
            assert!(flow.top() > probabilities.bottom() && flow.bottom() <= reader.bottom());
        }
    }
    view.update(cx, |v, cx| {
        let id = v.current().doc.graph.nodes[0].id.clone();
        v.select(&id, cx);
    });
    draw(cx);
    assert!(cx.debug_bounds("study-figure-0-1").is_none());
    assert!(view.read_with(cx, |v, _| v.running.is_empty()));
}

#[gpui::test]
fn markdown_dialog_writes_a_complete_snapshot_and_respects_cancel(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("订单笔记.md");
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    click(cx, "logic-study");
    attach_visual_note(&view, cx);
    view.update(cx, |v, cx| v.export_study(cx));
    cx.simulate_new_path_selection(|_| None);
    draw(cx);
    assert!(!dest.exists());
    let expected = view.read_with(cx, |v, _| v.current().doc.markdown());
    view.update(cx, |v, cx| v.export_study(cx));
    click(cx, "logic-new");
    cx.simulate_new_path_selection(|_| Some(dest.clone()));
    draw(cx);
    let saved = std::fs::read_to_string(dest).unwrap();
    assert_eq!(saved, expected);
    assert!(
        saved.contains("核对商品价格") && saved.contains("73.1%") && !saved.contains("学习计划")
    );
    view.read_with(cx, |v, _| {
        assert!(v.docs[1].feedback.contains("订单笔记.md"));
        assert!(v.current().feedback.is_empty());
    });
}

#[gpui::test]
#[ignore = "显式联网检查维基百科，讲解模型仍使用本机回环服务"]
fn study_live_wikipedia_to_lesson_and_followup(cx: &mut TestAppContext) {
    assert!(std::env::var_os("QINGYE_TAVILY_API_KEY").is_none());
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut state = PersistentState::default();
    state.settings.ai_base_url = format!("http://{}/v1", server.server_addr());
    state.settings.ai_configured = true;
    state.settings.ai_model = "local-fixture".into();
    let handle = std::thread::spawn(move || {
        let mut calls = Vec::new();
        for i in 0..4 {
            let Some(mut request) = server.recv_timeout(Duration::from_secs(32)).unwrap() else {
                break;
            };
            let input: Value = serde_json::from_reader(request.as_reader()).unwrap();
            let mut payload = json!({"zh":"注意力机制","en":"Transformer deep learning"});
            if i % 2 == 1 {
                payload = json!({"lesson":{
                    "title":"注意力如何起作用？","explanation":"关注输入中的相关部分。",
                    "ui":{"version":1,"concepts":[{"term":"注意力","meaning":"让相关的词影响更大。","scene":"阅读时寻找代词指向的人。",
                        "visual":{"type":"flow","steps":["提问","找相关词","汇总"]},"caption":"先比较相关性，再汇总结果。","source":1}]}}});
            }
            let response = json!({"choices":[{"message":{"role":"assistant","content":payload.to_string()},"finish_reason":"stop"}]});
            request
                .respond(tiny_http::Response::from_string(response.to_string()))
                .unwrap();
            calls.push(input);
        }
        calls
    });
    let (view, cx) = setup(cx, state);
    click(cx, "logic-study");
    cx.simulate_input("Transformer 入门");
    draw(cx);
    click(cx, "logic-send");
    let graph = view.read_with(cx, |v, _| {
        let s = v.current();
        assert!(s.error.is_empty(), "{}", s.error);
        assert_eq!(s.doc.graph.nodes.len(), 1);
        assert!(s.doc.markdown().contains("wikipedia.org/?curid="));
        s.doc.graph.clone()
    });
    assert!(cx.debug_bounds("study-figure-0").is_some());
    assert!(cx.debug_bounds("logic-plan").is_none());
    click(cx, "logic-composer");
    cx.simulate_input("权重分配是什么意思？");
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.draft.clone()),
        "权重分配是什么意思？"
    );
    click(cx, "logic-send");
    view.read_with(cx, |v, _| {
        let s = v.current();
        assert!(s.error.is_empty(), "{}", s.error);
        assert!(s.doc.markdown().contains("第 2 次讲解"));
        assert_eq!(s.doc.graph, graph);
    });
    let calls = handle.join().unwrap();
    assert_eq!(calls.len(), 4);
    assert!(calls[1].to_string().contains("qingye-study"));
    assert!(calls[1].to_string().contains("excerpt"));
    assert!(calls[3].to_string().contains("注意力如何起作用"));
    assert!(calls[3].to_string().contains("权重分配是什么意思？"));
}

fn right_click_doc(cx: &mut VisualTestContext, selector: &'static str) {
    let at = cx.debug_bounds(selector).unwrap().center();
    cx.simulate_mouse_move(at, None, Default::default());
    cx.simulate_mouse_down(at, MouseButton::Right, Default::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Default::default());
    draw(cx);
    assert!(cx.debug_bounds("logic-doc-menu").is_some());
}

#[gpui::test]
fn document_menu_targets_the_clicked_row_and_persists_its_metadata(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    click(cx, "logic-new");
    cx.simulate_input("保留这份输入");
    draw(cx);
    let (source, active) = view.read_with(cx, |v, _| {
        (v.docs[1].doc.id.clone(), v.current().doc.id.clone())
    });
    right_click_doc(cx, "logic-doc-1");
    assert_eq!(
        view.read_with(cx, |v, _| v.menu_target().map(str::to_owned)),
        Some(source.clone())
    );
    cx.simulate_keystrokes("p");
    draw(cx);
    assert!(
        cx.debug_bounds("logic-doc-1").unwrap().top()
            < cx.debug_bounds("logic-doc-0").unwrap().top()
    );
    click(cx, "logic-doc-more-1");
    click(cx, "logic-rename");
    cx.simulate_keystrokes("ctrl-a backspace enter");
    draw(cx);
    assert!(view.read_with(cx, |v, _| v.editor.is_some()));
    cx.simulate_input("支付入门");
    cx.simulate_keystrokes("enter");
    draw(cx);
    right_click_doc(cx, "logic-doc-1");
    click(cx, "logic-unread");
    right_click_doc(cx, "logic-doc-1");
    click(cx, "logic-move");
    click(cx, "logic-group-new");
    cx.simulate_input("交易系统");
    cx.simulate_keystrokes("enter");
    draw(cx);
    let dir = view.update(cx, |v, _| {
        assert!(v.flush());
        assert_eq!(v.current().doc.id, active);
        assert_eq!(v.current().doc.draft, "保留这份输入");
        assert!(v.current().error.is_empty());
        assert!(!v.current().doc.pinned && v.current().doc.group.is_empty());
        v.directory.clone()
    });
    let (docs, warning) = super::Document::load_all(&dir);
    assert!(warning.is_none());
    let saved = docs.iter().find(|d| d.id == source).unwrap();
    assert!(saved.pinned && saved.unread);
    assert_eq!(saved.title, "支付入门");
    assert_eq!(saved.group, "交易系统");
    click(cx, "logic-doc-more-0");
    click(cx, "logic-move");
    click(cx, "logic-group-option-2");
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.group.clone()),
        "交易系统"
    );
    click(cx, "logic-doc-1");
    assert!(!view.read_with(cx, |v, _| v.current().doc.unread));
}

#[gpui::test]
fn document_menu_copy_branch_export_and_learning_do_not_cross_documents(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    cx.simulate_input("不要复制这份草稿");
    draw(cx);
    click(cx, "logic-example-0");
    click(cx, "logic-study");
    attach_visual_note(&view, cx);
    click(cx, "logic-new");
    let original = view.read_with(cx, |v, _| v.docs[1].doc.clone());
    right_click_doc(cx, "logic-doc-1");
    click(cx, "logic-copy");
    click(cx, "logic-copy-title");
    assert_eq!(
        cx.read_from_clipboard().and_then(|c| c.text()),
        Some(original.title.clone())
    );
    right_click_doc(cx, "logic-doc-1");
    click(cx, "logic-copy");
    click(cx, "logic-copy-outline");
    let outline = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
    assert!(outline.contains("核对商品价格") && outline.contains("否 → 第"));
    assert!(outline.contains("**所属流程**　校验订单"));
    assert!(!outline.contains("学习计划") && !outline.contains("已完成"));
    assert!(!outline.contains("不要复制这份草稿"));
    right_click_doc(cx, "logic-doc-1");
    click(cx, "logic-copy");
    click(cx, "logic-copy-md");
    assert_eq!(
        cx.read_from_clipboard().and_then(|c| c.text()),
        Some(original.markdown())
    );
    right_click_doc(cx, "logic-doc-1");
    click(cx, "logic-export-md");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("笔记.md");
    cx.simulate_new_path_selection(|_| Some(path.clone()));
    draw(cx);
    assert_eq!(std::fs::read_to_string(path).unwrap(), original.markdown());
    assert!(view.read_with(cx, |v, _| v.current().doc.graph.nodes.is_empty()));
    right_click_doc(cx, "logic-doc-1");
    click(cx, "logic-learn-doc");
    assert!(view.read_with(cx, |v, _| v.current().doc.study.enabled
        && v.running.is_empty()));
    click(cx, "logic-name");
    click(cx, "logic-branch-doc");
    view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        assert_ne!(d.id, original.id);
        assert_eq!(d.graph.nodes.len(), 4);
        assert_eq!(d.graph.edges.len(), 2);
        assert_eq!(d.graph.nodes[0].title, "校验订单");
        assert!(d.markdown().contains("73.1%"));
        assert!(d.draft.is_empty());
        d.graph.validate().unwrap();
    });
    right_click_doc(cx, "logic-doc-2");
    click(cx, "logic-copy");
    click(cx, "logic-duplicate");
    view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        assert_ne!(d.id, original.id);
        assert_eq!(d.graph, original.graph);
        assert!(d.draft.is_empty() && v.current().turns.is_empty());
        assert_eq!(v.docs[3].doc.draft, "不要复制这份草稿");
    });
}

#[gpui::test]
fn document_menu_archive_restore_confirm_delete_and_last_document(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-1");
    click(cx, "logic-new");
    let (file, active) = view.update(cx, |v, _| {
        assert!(v.flush());
        (
            v.directory.join(format!("{}.json", v.docs[1].doc.id)),
            v.current().doc.id.clone(),
        )
    });
    right_click_doc(cx, "logic-doc-1");
    click(cx, "logic-archive");
    assert!(view.read_with(cx, |v, _| v.docs[1].doc.archived
        && v.current().doc.id == active));
    click(cx, "logic-archive-list");
    right_click_doc(cx, "logic-doc-1");
    assert!(cx.debug_bounds("logic-pin").is_none());
    click(cx, "logic-restore");
    assert!(view.read_with(cx, |v, _| !v.current().doc.archived && v.active == 1));
    right_click_doc(cx, "logic-doc-1");
    click(cx, "logic-delete-doc");
    assert!(cx.debug_bounds("logic-doc-delete-dialog").is_some());
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert!(file.exists());
    assert_eq!(view.read_with(cx, |v, _| v.docs.len()), 2);
    right_click_doc(cx, "logic-doc-1");
    click(cx, "logic-delete-doc");
    click(cx, "logic-doc-delete-confirm");
    assert!(!file.exists());
    assert_eq!(
        view.read_with(cx, |v, _| v.current().doc.id.clone()),
        active
    );
    right_click_doc(cx, "logic-doc-0");
    click(cx, "logic-delete-doc");
    click(cx, "logic-doc-delete-confirm");
    view.update(cx, |v, _| {
        assert!(v.flush());
        assert_eq!(v.docs.len(), 1);
        assert_ne!(v.current().doc.id, active);
        assert!(v.current().doc.graph.nodes.is_empty());
    });
    assert!(!file.exists());
}

#[gpui::test]
fn document_menu_delete_error_retains_file_and_selection(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-1");
    click(cx, "logic-new");
    click(cx, "logic-doc-1");
    let dir = tempfile::tempdir().unwrap();
    let original = view.update(cx, |v, _| {
        assert!(v.flush());
        let original = v.directory.clone();
        v.directory = dir.path().to_owned();
        std::fs::create_dir(v.directory.join(format!("{}.json", v.docs[0].doc.id))).unwrap();
        original
    });
    right_click_doc(cx, "logic-doc-0");
    click(cx, "logic-delete-doc");
    click(cx, "logic-doc-delete-confirm");
    view.update(cx, |v, _| {
        assert_eq!(v.docs.len(), 2);
        assert_eq!(v.active, 1);
        assert!(matches!(&v.menu,super::Menu::DeleteDocument{error,..} if !error.is_empty()));
        assert!(original.join(format!("{}.json", v.docs[0].doc.id)).exists());
        v.directory = original;
    });
    click(cx, "logic-doc-delete-cancel");
    right_click_doc(cx, "logic-doc-0");
    click(cx, "logic-delete-doc");
    click(cx, "logic-doc-delete-confirm");
    assert!(view.read_with(cx, |v, _| v.active == 0
        && v.current().doc.title == "服务架构"));
}

#[gpui::test]
fn document_menu_archive_stops_only_the_target_and_restores_its_draft(cx: &mut TestAppContext) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut state = PersistentState::default();
    state.settings.ai_base_url = format!("http://{}/v1", server.server_addr());
    state.settings.ai_configured = true;
    state.settings.ai_model = "fixture".into();
    let (view, cx) = setup(cx, state);
    cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            v.current_mut().doc.draft = "待归档的请求".into();
            v.send(false, cx);
            v.new_doc(w, cx);
            v.current_mut().doc.draft = "保留的请求".into();
            v.send(false, cx);
            assert_eq!(v.running.len(), 2);
            v.open_documents(1, Some(point(px(80.), px(100.))), w, cx);
            v.document_key(&gpui::Keystroke::parse("a").unwrap(), w, cx);
            assert_eq!(v.running.len(), 1);
            assert!(v.running.contains_key(&v.current().doc.id));
            assert!(v.docs[1].doc.archived);
            assert_eq!(v.docs[1].doc.draft, "待归档的请求");
            v.stop(cx);
        });
    });
    drop(server);
    draw(cx);
    click(cx, "logic-archive-list");
    click(cx, "logic-doc-1");
    view.read_with(cx, |v, _| {
        assert_eq!(v.current().doc.draft, "待归档的请求");
        assert_eq!(v.docs[0].doc.draft, "保留的请求");
        assert!(v.running.is_empty());
    });
}

#[gpui::test]
fn document_menu_allows_diagonal_mouse_travel_into_submenus(cx: &mut TestAppContext) {
    let (_view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    right_click_doc(cx, "logic-doc-0");
    let hover = |cx: &mut VisualTestContext, key: &'static str| {
        let at = cx.debug_bounds(key).unwrap().center();
        cx.simulate_mouse_move(at, None, Default::default());
        draw(cx);
    };
    hover(cx, "logic-copy");
    hover(cx, "logic-export-md");
    hover(cx, "logic-copy-outline");
    cx.executor().advance_clock(Duration::from_millis(250));
    draw(cx);
    assert!(cx.debug_bounds("logic-copy-outline").is_some());
    hover(cx, "logic-move");
    cx.executor().advance_clock(Duration::from_millis(250));
    draw(cx);
    assert!(cx.debug_bounds("logic-copy-outline").is_none());
    assert!(cx.debug_bounds("logic-group-new").is_some());
}

#[gpui::test]
fn document_menu_fits_at_edges_and_supports_keyboard_submenus(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    view.update(cx, |v, cx| {
        v.sidebar = Some(true);
        for _ in 0..7 {
            v.docs.push(super::Session::new(super::Document::default()));
        }
        cx.notify();
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    draw(cx);
    right_click_doc(cx, "logic-doc-7");
    let rect = cx.debug_bounds("logic-doc-menu").unwrap();
    assert!(rect.bottom() <= px(600.) && rect.top() >= px(45.));
    cx.simulate_keystrokes("home down down right");
    draw(cx);
    let sub = cx.debug_bounds("logic-doc-submenu").unwrap();
    assert!(sub.bottom() <= px(600.) && sub.right() <= px(800.));
    cx.simulate_keystrokes("left escape");
    draw(cx);
    assert!(cx.debug_bounds("logic-doc-menu").is_none());
    cx.simulate_keystrokes("alt-f");
    draw(cx);
    assert!(cx.debug_bounds("logic-file-save").is_some());
    click(cx, "logic-file-save");
    assert!(view.read_with(cx, |v, _| v.menu == super::Menu::None && !v.current().dirty));
}

// 圈出一个节点，引用到对话，再撤销并关闭标注。
fn mark_first_node(view: &Entity<LogicWindow>, cx: &mut VisualTestContext, key: &str) {
    let node = view.read_with(cx, |v, _| v.current().doc.graph.nodes[0].id.clone());
    click(cx, "logic-annotate");
    cx.simulate_keystrokes(key);
    draw(cx);
    // 节点的选择器带标识，只能按镜头换算出它在窗口里的位置。
    let rect = view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        let scene = Scene::build(&d.graph, &d.view);
        v.camera(&scene).project(scene.rects[&node])
    });
    let board = cx.debug_bounds("logic-board").unwrap();
    let (from, to) = (
        point(board.left() + px(rect.p.x - 8.), board.top() + px(rect.p.y - 8.)),
        point(
            board.left() + px(rect.right() + 8.),
            board.top() + px(rect.bottom() + 8.),
        ),
    );
    cx.simulate_mouse_move(from, None, Default::default());
    cx.simulate_mouse_down(from, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Default::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Default::default());
    draw(cx);
}

#[gpui::test]
fn annotations_stay_on_the_canvas_and_can_be_quoted_into_the_next_question(
    cx: &mut TestAppContext,
) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    mark_first_node(&view, cx, "o");
    assert!(cx.debug_bounds("logic-annotate-bar").is_some());
    assert_eq!(
        view.read_with(cx, |v, _| v.annotate.board.describe()),
        "圈选 1 处"
    );
    click(cx, "annotate-quote");
    let quote = view
        .read_with(cx, |v, _| v.annotate.quotes.first().map(|q| (q.label.clone(), q.text.clone())))
        .expect("标注应当被引用");
    assert!(quote.0.contains("节点") && quote.1.contains("订单"));
    assert!(cx.debug_bounds("logic-quote-0").is_some());
    click(cx, "logic-quote-x-0");
    assert!(view.read_with(cx, |v, _| v.annotate.quotes.is_empty()));
    click(cx, "annotate-undo");
    assert_eq!(
        view.read_with(cx, |v, _| v.annotate.board.describe()),
        "没有标记"
    );
    click(cx, "annotate-close");
    assert!(cx.debug_bounds("logic-annotate-bar").is_none());
    // 标注和引用不改动画布；等自动保存跑完，文档仍是干净的。
    cx.executor().advance_clock(Duration::from_millis(500));
    draw(cx);
    assert!(!view.read_with(cx, |v, _| v.current().dirty));
}

#[gpui::test]
fn sidebar_followup_opens_with_the_marks_and_keeps_its_own_thread(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    mark_first_node(&view, cx, "o");
    click(cx, "annotate-ask");
    assert!(cx.debug_bounds("logic-followup").is_some());
    assert_eq!(view.read_with(cx, |v, _| v.followup.quotes.len()), 1);
    assert!(cx.debug_bounds("followup-quote-0").is_some());
    // 标注引用只给侧边栏，不进入底部输入框。
    assert!(view.read_with(cx, |v, _| v.annotate.quotes.is_empty()));
    click(cx, "followup-close");
    assert!(cx.debug_bounds("logic-followup").is_none());
    cx.executor().advance_clock(Duration::from_millis(500));
    draw(cx);
    assert!(!view.read_with(cx, |v, _| v.current().dirty));
}

#[gpui::test]
fn annotations_work_on_the_lesson_reader(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    click(cx, "logic-study");
    attach_visual_note(&view, cx);
    let text = cx.debug_bounds("study-text-0-0-0").unwrap();
    click(cx, "logic-annotate");
    cx.simulate_keystrokes("o");
    draw(cx);
    let (from, to) = (
        point(text.left() + px(20.), text.top() - px(4.)),
        point(text.right() - px(40.), text.bottom() + px(4.)),
    );
    cx.simulate_mouse_move(from, None, Default::default());
    cx.simulate_mouse_down(from, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Default::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Default::default());
    draw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.annotate.study.describe()),
        "圈选 1 处"
    );
    click(cx, "annotate-quote");
    let quote = view
        .read_with(cx, |v, _| v.annotate.quotes.first().map(|q| (q.label.clone(), q.text.clone())))
        .expect("讲解上的标注应当被引用");
    assert!(quote.0.contains("第 1 幕") && quote.1.contains("矩阵乘法"));
}

fn attach_script_note(view: &Entity<LogicWindow>, cx: &mut VisualTestContext) {
    let lines = vec![
        json!({"t":"title","text":"内网穿透"}),
        json!({"t":"say","text":"让外网也能访问内网服务。"}),
        json!({"t":"scene","text":"它是什么"}),
        json!({"t":"p","text":"内网电脑主动连上公网服务器。"}),
        json!({"t":"term","word":"NAT","text":"把内网地址换成公网地址。"}),
        json!({"t":"scene","text":"怎么运作"}),
        json!({"t":"p","text":"请求沿通道送回。"}),
        json!({"t":"box","id":"a","text":"内网电脑","note":"主动外连"}),
        json!({"t":"box","id":"b","text":"公网服务器","note":"保持通道"}),
        json!({"t":"arrow","from":"a","to":"b","label":"主动连接"}),
        json!({"t":"arrow","from":"b","to":"a","label":"沿通道转发"}),
        json!({"t":"rows","labels":["正写","倒写","相加"],"rows":[["1","2","3"],["3","2","1"],["4","4","4"]]}),
        json!({"t":"scene","text":"常见做法"}),
        json!({"t":"item","name":"反向代理","text":"服务器替内网服务接收请求。"}),
        json!({"t":"vs","left":"内网穿透","right":"端口转发","text":"是否需要公网地址"}),
        json!({"t":"key","text":"内网先连出去，外网才能进来。"}),
    ];
    let lesson: super::study::Lesson = serde_json::from_value(json!({
        "date":"2026-12-31","question":"内网穿透","title":"内网穿透","explanation":"让外网也能访问内网服务。",
        "sources":[],"script":lines
    }))
    .unwrap();
    view.update(cx, |v, cx| {
        let d = &mut v.current_mut().doc;
        d.study
            .add_lesson(d.graph.node(&d.view.selected).unwrap(), lesson);
        v.changed(cx);
    });
    draw(cx);
}

#[gpui::test]
fn a_scripted_lesson_is_drawn_as_a_handwritten_sheet(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    click(cx, "logic-study");
    attach_script_note(&view, cx);
    for key in [
        "study-title",
        "study-say",
        "study-scene-0",
        "study-scene-1",
        "study-scene-2",
        "study-p-3",
        "study-term-4",
        "study-figure-7",
        "study-rows-11",
        "study-item-13",
        "study-vs-14",
        "study-key",
    ] {
        assert!(cx.debug_bounds(key).is_some(), "{key}");
    }
    // 讲稿全文进入导出和对话记录。
    let md = view.read_with(cx, |v, _| v.current().doc.markdown());
    assert!(md.contains("内网先连出去") && md.contains("内网电脑 → 公网服务器　主动连接"));
    assert!(!md.contains("[a]") && !md.contains("a → b") && !md.contains("**主题**"));
    // 圈住第一幕的一句话，引用带出这一幕的原文。
    let text = cx.debug_bounds("study-p-3").unwrap();
    click(cx, "logic-annotate");
    cx.simulate_keystrokes("o");
    draw(cx);
    let (from, to) = (
        point(text.left() + px(20.), text.top() - px(4.)),
        point(text.right() - px(40.), text.bottom() + px(4.)),
    );
    cx.simulate_mouse_move(from, None, Default::default());
    cx.simulate_mouse_down(from, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Default::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Default::default());
    draw(cx);
    click(cx, "annotate-quote");
    let quote = view
        .read_with(cx, |v, _| v.annotate.quotes.first().map(|q| (q.label.clone(), q.text.clone())))
        .expect("板书上的标注应当被引用");
    assert!(quote.0.contains("第 1 幕") && quote.1.contains("NAT"));
    click(cx, "annotate-close");
    // 重播板书后各行仍在。窗口够高时重播入口在阅读区内。
    cx.simulate_resize(size(px(1260.), px(1400.)));
    draw(cx);
    click(cx, "study-replay");
    assert!(cx.debug_bounds("study-title").is_some());
}

fn drag_on(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    cx.simulate_mouse_move(from, None, Default::default());
    cx.simulate_mouse_down(from, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Default::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Default::default());
    draw(cx);
}

fn board_marks(view: &Entity<LogicWindow>, cx: &VisualTestContext) -> String {
    view.read_with(cx, |v, _| v.annotate.board.describe())
}

fn board_rect(view: &Entity<LogicWindow>, cx: &VisualTestContext) -> (f32, f32, f32, f32) {
    view.read_with(cx, |v, _| {
        let r = v.annotate.board.bounds().unwrap();
        (r.p.x, r.p.y, r.w, r.h)
    })
}

#[gpui::test]
fn every_annotation_tool_draws_edits_and_clears(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    click(cx, "logic-annotate");
    let board = cx.debug_bounds("logic-board").unwrap();
    let at = |x: f32, y: f32| point(board.left() + px(x), board.top() + px(y));
    for (key, strokes) in [("p", 2), ("h", 1), ("l", 1), ("a", 1), ("r", 1), ("o", 1)] {
        cx.simulate_keystrokes(key);
        draw(cx);
        for n in 0..strokes {
            let y = 40. + n as f32 * 30.;
            drag_on(cx, at(40., y), at(200., y + 20.));
        }
    }
    cx.simulate_keystrokes("n");
    draw(cx);
    cx.simulate_click(at(240., 60.), Default::default());
    draw(cx);
    cx.simulate_keystrokes("q");
    draw(cx);
    cx.simulate_click(at(280., 60.), Default::default());
    draw(cx);
    // 文字标注：点一下落笔，输入后回车提交。
    cx.simulate_keystrokes("t");
    draw(cx);
    cx.simulate_click(at(240., 120.), Default::default());
    draw(cx);
    cx.simulate_input("这里没看懂");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(
        board_marks(&view, cx),
        "画笔 2 处、荧光笔 1 处、直线 1 处、箭头 1 处、方框 1 处、圈选 1 处、序号 1 处、问号 1 处、文字 1 处"
    );
    // 选中后拖动、撤销、重做和橡皮，都在只有一笔时验证。
    click(cx, "annotate-clear");
    cx.simulate_keystrokes("p");
    draw(cx);
    drag_on(cx, at(40., 40.), at(200., 60.));
    assert_eq!(board_marks(&view, cx), "画笔 1 处");
    let before = board_rect(&view, cx);
    cx.simulate_keystrokes("v");
    draw(cx);
    drag_on(cx, at(120., 50.), at(140., 70.));
    let moved = board_rect(&view, cx);
    assert!(moved.0 > before.0 + 10. && moved.1 > before.1 + 10., "{before:?} {moved:?}");
    click(cx, "annotate-undo");
    assert_eq!(board_rect(&view, cx), before);
    click(cx, "annotate-redo");
    assert_eq!(board_rect(&view, cx), moved);
    cx.simulate_keystrokes("e");
    draw(cx);
    // 笔迹记在画布坐标里，按镜头换算回屏幕位置再擦。
    let camera = view.read_with(cx, |v, _| {
        let d = &v.current().doc;
        let scene = Scene::build(&d.graph, &d.view);
        v.camera(&scene)
    });
    let on_screen = |p: (f32, f32)| {
        let s = camera.screen(super::Pos::new(p.0, p.1));
        point(board.left() + px(s.x), board.top() + px(s.y))
    };
    drag_on(
        cx,
        on_screen((moved.0 + 30., moved.1 + 5.)),
        on_screen((moved.0 + 50., moved.1 + 15.)),
    );
    assert_eq!(board_marks(&view, cx), "没有标记");
    click(cx, "annotate-undo");
    assert_eq!(board_marks(&view, cx), "画笔 1 处");
    // Esc 关闭标注后，笔迹仍在。
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("logic-annotate-bar").is_none());
    assert_eq!(board_marks(&view, cx), "画笔 1 处");
}

#[gpui::test]
fn marks_land_under_the_pointer_after_the_reader_scrolls(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx, PersistentState::default());
    click(cx, "logic-example-0");
    click(cx, "logic-study");
    attach_script_note(&view, cx);
    view.update(cx, |v, _| v.study_scroll.set_offset(point(px(0.), px(-260.))));
    draw(cx);
    let reader = cx.debug_bounds("study-reader").unwrap();
    let sheet = cx.debug_bounds("study-sheet").unwrap();
    let target = ["study-p-3", "study-p-6", "study-scene-1", "study-scene-2", "study-item-12"]
        .into_iter()
        .filter_map(|key| cx.debug_bounds(key))
        .find(|b| b.top() > reader.top() + px(8.) && b.bottom() < reader.bottom() - px(8.))
        .expect("滚动后应当有内容留在阅读区里");
    click(cx, "logic-annotate");
    cx.simulate_keystrokes("o");
    draw(cx);
    let (from, to) = (
        point(target.left() + px(20.), target.top() - px(4.)),
        point(target.right() - px(40.), target.bottom() + px(4.)),
    );
    cx.simulate_mouse_move(from, None, Default::default());
    cx.simulate_mouse_down(from, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Default::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Default::default());
    draw(cx);
    let marks = view.read_with(cx, |v, _| v.annotate.study.bounds().expect("应当留下一笔"));
    let origin = view.read_with(cx, |v, _| v.annotate.origin.get());
    // 标注层记下的内容起点就是内容列在屏幕上的起点。
    assert!(
        (origin.x - sheet.origin.x).abs() < px(1.) && (origin.y - sheet.origin.y).abs() < px(1.),
        "origin={origin:?} sheet={:?}",
        sheet.origin
    );
    // 笔迹记在内容坐标里：等于指针位置减去内容列的屏幕起点。
    let expected = (
        (from.x - sheet.origin.x).as_f32(),
        (from.y - sheet.origin.y).as_f32(),
    );
    assert!(
        (marks.p.x - expected.0).abs() < 3. && (marks.p.y - expected.1).abs() < 3.,
        "marks={:?} expected={expected:?} sheet={:?} target={target:?}",
        marks,
        sheet.origin
    );
}
