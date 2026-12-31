use super::{
    document::{Document, Session},
    examples::example,
    graph::{Edge, Graph, Kind, Node, Place},
    layout::{Camera, Pos, Scene, View},
    protocol::{Answer, Request},
};
use serde_json::{Value, json};
use std::collections::HashSet;

fn session(graph: Graph) -> Session {
    let mut doc = Document {
        graph,
        ..Default::default()
    };
    doc.view.tidy(&doc.graph);
    Session::new(doc)
}

fn sample() -> Session {
    session(example(0))
}

fn selected(s: &Session, title: &str) -> String {
    s.doc
        .graph
        .nodes
        .iter()
        .find(|n| n.title == title)
        .unwrap()
        .id
        .clone()
}

fn draw(s: &mut Session, req: &mut Request, payload: Value) {
    let Answer::Apply(result) = req.receive(s, &payload.to_string()).unwrap() else {
        panic!("unexpected conflict")
    };
    s.commit(result.graph, result.title, &result.focus).unwrap();
}

fn context(s: &Session) -> Value {
    let body = Request::new(s, "继续".into(), false)
        .unwrap()
        .messages(&[], &[])
        .unwrap();
    serde_json::from_str(body[1]["content"].as_str().unwrap()).unwrap()
}

#[test]
fn creates_main_graph_from_structured_answer_and_opening_children_is_local() {
    let mut s = session(Graph::default());
    let mut req = Request::new(&s, "解析用户输入".into(), false).unwrap();
    draw(
        &mut s,
        &mut req,
        json!({
        "title":"输入处理","nodes":[
            {"id":"a","kind":"input","title":"输入"},
            {"id":"b","kind":"process","title":"解析","input":"文本","output":"结构化数据"},
            {"id":"c","kind":"output","title":"输出"}],
        "edges":[{"id":"l1","from":"a","to":"b"},{"id":"l2","from":"b","to":"c"}],"focus":"b"}),
    );
    assert_eq!(s.doc.title, "输入处理");
    assert_eq!(s.doc.graph.nodes.len(), 3);
    assert!(s.doc.graph.nodes.iter().all(|n| n.parent.is_empty()));
    let b = selected(&s, "解析");
    assert_ne!(b, "b");
    assert_eq!(s.doc.view.selected, b);
    let mut req = Request::new(&s, "拆解".into(), true).unwrap();
    draw(
        &mut s,
        &mut req,
        json!({"nodes":[{"id":"a","kind":"input","title":"读取"},
        {"id":"b","kind":"output","title":"转换"}],"edges":[{"id":"ab","from":"a","to":"b"}],"focus":"b"}),
    );
    assert!(s.doc.view.expanded.contains(&b));
    let child = selected(&s, "转换");
    assert_eq!(s.doc.graph.scope(&child), Some(b.as_str()));
    let version = s.revision;
    let graph = s.doc.graph.clone();
    s.doc.view.toggle(&graph, &b);
    assert_eq!(s.doc.view.selected, b);
    assert!(Request::new(&s, "再次拆解".into(), true).is_err());
    s.doc.view.toggle(&graph, &b);
    s.doc.view.focus = b.clone();
    s.doc.view.selected = child.clone();
    s.doc.view.back(&graph);
    assert!(s.doc.view.focus.is_empty());
    assert_eq!(s.doc.view.selected, child);
    assert!(s.doc.view.expanded.contains(&b));
    assert_eq!(s.doc.graph, graph);
    assert_eq!(s.revision, version);
}

#[test]
fn leaf_expansion_drill_down_and_back_do_not_create_steps_or_change_the_graph() {
    let mut s = sample();
    let parent = selected(&s, "校验订单");
    let leaf = selected(&s, "核对商品价格");
    let graph = s.doc.graph.clone();
    let v = &mut s.doc.view;
    v.reveal(&graph, &leaf);
    let before = Scene::build(&graph, v);
    v.toggle(&graph, &leaf);
    assert!(Scene::build(&graph, v).rects[&leaf].h > before.rects[&leaf].h);
    v.toggle(&graph, &leaf);
    assert_eq!(
        Scene::build(&graph, v).rects[&leaf].p,
        before.rects[&leaf].p
    );
    v.enter(&graph, &leaf);
    assert_eq!(v.focus, leaf);
    assert!(v.selected.is_empty());
    assert!(Scene::build(&graph, v).order.is_empty());
    let dir = tempfile::tempdir().unwrap();
    s.doc.save(dir.path()).unwrap();
    let (mut docs, warning) = Document::load_all(dir.path());
    assert!(warning.is_none());
    let mut reopened = docs.remove(0);
    assert_eq!(reopened.view.focus, leaf);
    reopened.view.back(&graph);
    assert_eq!(reopened.view.focus, parent);
    assert_eq!(reopened.view.selected, leaf);
    assert!(!reopened.view.expanded.contains(&leaf));
    reopened.view.back(&graph);
    assert!(reopened.view.focus.is_empty());
    assert!(reopened.view.expanded.contains(&parent));
    assert_eq!(reopened.view.selected, leaf);
    assert_eq!(reopened.graph, graph);
    assert_eq!(s.revision, 0);
}

#[test]
fn drawing_inside_an_empty_node_preserves_parent_context_and_can_be_undone() {
    let mut s = sample();
    let parent = selected(&s, "创建订单");
    let original = s.doc.graph.clone();
    s.doc.view.enter(&original, &parent);
    let payload = context(&s);
    assert_eq!(payload["editable_parent"], parent);
    let selected = payload["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == parent)
        .unwrap();
    assert_eq!(selected["output"], "新订单");
    let mut req = Request::new(&s, "拆解".into(), true).unwrap();
    assert_eq!(req.scope, parent);
    assert_eq!(req.target, parent);
    draw(
        &mut s,
        &mut req,
        json!({"nodes":[
        {"id":"first","kind":"input","title":"准备数据"},
        {"id":"last","kind":"output","title":"保存订单"}],
        "edges":[{"id":"e","from":"first","to":"last"}]}),
    );
    assert_eq!(s.doc.view.focus, parent);
    assert_eq!(Scene::build(&s.doc.graph, &s.doc.view).order.len(), 2);
    s.step(false);
    assert_eq!(s.doc.graph, original);
    assert_eq!(s.doc.view.focus, parent);
    assert!(s.doc.view.selected.is_empty());
    s.step(true);
    assert!(s.doc.graph.has_children(&parent));
    let mut req = Request::new(&s, "解释这一步".into(), false).unwrap();
    draw(
        &mut s,
        &mut req,
        json!({"focus":parent,"message":"这是创建订单的内部流程。"}),
    );
    assert_eq!(s.doc.view.focus, parent);
    assert_eq!(
        s.doc.graph.scope(&s.doc.view.selected),
        Some(parent.as_str())
    );
}

#[test]
fn stream_progress_handles_split_strings_and_reports_only_complete_entries() {
    let mut stream = super::progress::Stream::default();
    assert!(stream.summary().contains("等待"));
    let text = json!({"message":"不要把 { } 当成条目","nodes":[
        {"id":"a","kind":"input","title":"接收 \"{内容}\""},
        {"id":"b","kind":"output","title":"完成"}]});
    for ch in text.to_string().chars() {
        stream.push(&ch.to_string());
    }
    assert_eq!(stream.summary(), "收到 2 个节点 · 完成");
    let mut stream = super::progress::Stream::default();
    stream.push(
        r#"{"nodes":[{"id":"a","kind":"process","title":"A}"}],"edges":[{"id":"ab","from":"a","#,
    );
    assert_eq!(stream.summary(), "收到 1 个节点 · A}");
    stream.push(r#""to":"b"}]}"#);
    assert_eq!(stream.summary(), "收到 1 个节点 · 1 条连线");
}

#[test]
fn conditional_insert_is_local_preserves_other_paths_and_rejects_ambiguous_choice() {
    let mut s = sample();
    let risk = selected(&s, "重复提交？");
    let edge = s
        .doc
        .graph
        .edges
        .iter()
        .find(|e| e.label == "否")
        .unwrap()
        .clone();
    let other = s
        .doc
        .graph
        .edges
        .iter()
        .find(|e| e.label == "是")
        .unwrap()
        .clone();
    let n = Node::new(Kind::Process, "核对地址");
    let mut graph = s.doc.graph.clone();
    assert!(graph.insert(n.clone(), &Place::After(risk), "").is_err());
    graph
        .insert(n.clone(), &Place::Split(edge.id.clone()), "")
        .unwrap();
    s.commit(graph, None, &n.id).unwrap();
    let e = s.doc.graph.edge(&edge.id).unwrap();
    assert_eq!(e.to, n.id);
    assert_eq!(e.label, "否");
    assert_eq!(other, *s.doc.graph.edge(&other.id).unwrap());
    assert!(
        s.doc
            .graph
            .edges
            .iter()
            .any(|e| e.from == n.id && e.to == edge.to && e.label.is_empty())
    );
    let path = s.doc.graph.path_to(&edge.to);
    assert!(path.contains(&n.id));
    assert!(!path.contains(&other.id));
}

#[test]
fn manual_change_wins_during_generation_and_whole_retry_undo_keeps_it() {
    let mut s = sample();
    let risk = selected(&s, "重复提交？");
    let e = s
        .doc
        .graph
        .edges
        .iter()
        .find(|e| e.label == "否")
        .unwrap()
        .clone();
    s.doc.view.selected = risk.clone();
    let mut req = Request::new(&s, "高风险转人工".into(), false).unwrap();
    let mut graph = s.doc.graph.clone();
    let address = Node::new(Kind::Process, "核对地址");
    graph
        .insert(address.clone(), &Place::Split(e.id.clone()), "")
        .unwrap();
    s.commit(graph.clone(), None, &address.id).unwrap();
    let patch = json!({"nodes":[{"id":"review","kind":"process","title":"人工复核"}],
        "edges":[{"id":e.id,"label":"低风险"},{"id":"high","from":risk,"to":"review","label":"高风险"}]});
    assert!(matches!(
        req.receive(&s, &patch.to_string()).unwrap(),
        Answer::Retry
    ));
    assert!(req.messages(&[], &[]).unwrap().to_string().contains("核对地址"));
    let mut overwrite = req.clone();
    let stale = json!({"edges":[{"id":e.id,"to":e.to}]});
    assert!(overwrite.receive(&s, &stale.to_string()).is_err());
    let bypass = json!({"edges":[{"id":"new_link","from":risk,"to":e.to,"label":"低风险"}]});
    assert!(overwrite.receive(&s, &bypass.to_string()).is_err());
    draw(&mut s, &mut req, patch);
    assert!(s.doc.graph.edges.iter().any(|l| l.label == "高风险"));
    assert_eq!(s.doc.graph.edge(&e.id).unwrap().to, address.id);
    assert!(context(&s).to_string().contains("人工复核"));
    s.step(false);
    assert_eq!(s.doc.graph, graph);
    let latest = context(&s).to_string();
    assert!(latest.contains("核对地址") && !latest.contains("人工复核"));
    s.step(true);
    assert_eq!(s.doc.graph.edge(&e.id).unwrap().label, "低风险");
}

#[test]
fn unrelated_edits_merge_and_moving_does_not_invalidate_a_request() {
    let mut s = sample();
    let a = selected(&s, "返回原订单号");
    let b = selected(&s, "提交订单");
    s.doc.view.selected = a.clone();
    let mut req = Request::new(&s, "更新说明".into(), false).unwrap();
    let old = s.doc.view.loc.clone();
    let user_pos = Pos::new(501., 441.);
    s.doc.view.loc.coords.insert(a.clone(), user_pos);
    s.doc.view.loc.pinned.insert(a.clone());
    s.moved(old);
    assert_eq!(s.revision, 0);
    let mut g = s.doc.graph.clone();
    g.nodes.iter_mut().find(|n| n.id == b).unwrap().title = "提交购物车".into();
    s.commit(g, None, &b).unwrap();
    draw(
        &mut s,
        &mut req,
        json!({"nodes":[{"id":a,"detail":"沿着是分支返回原始编号"}]}),
    );
    assert!(!req.retried);
    assert_eq!(s.doc.graph.node(&b).unwrap().title, "提交购物车");
    assert_eq!(s.doc.view.loc.coords[&a], user_pos);
    s.step(false);
    assert_eq!(s.doc.graph.node(&b).unwrap().title, "提交购物车");
    assert_eq!(s.doc.view.loc.coords[&a], user_pos);
}

#[test]
fn reject_late_wrong_document_missing_target_and_second_conflict() {
    let mut s = sample();
    let id = selected(&s, "提交订单");
    s.doc.view.selected = id.clone();
    let mut req = Request::new(&s, "调整".into(), false).unwrap();
    let patch = json!({"nodes":[{"id":id,"title":"冲突"}]}).to_string();
    assert!(req.receive(&sample(), &patch).is_err());
    let mut g = s.doc.graph.clone();
    g.nodes[0].title = "提交 A".into();
    s.commit(g.clone(), None, &id).unwrap();
    assert!(matches!(req.receive(&s, &patch).unwrap(), Answer::Retry));
    assert!(req.receive(&s, &patch).is_err());
    g.nodes[0].title = "提交 B".into();
    s.commit(g.clone(), None, &id).unwrap();
    assert!(req.receive(&s, &patch).is_err());
    let mut req = Request::new(&s, "调整".into(), false).unwrap();
    g.remove(&id);
    s.commit(g, None, "").unwrap();
    assert!(req.receive(&s, &patch).is_err());
    assert!(s.doc.graph.node(&id).is_none());
}

#[test]
fn invalid_answers_never_mutate_or_reconnect_across_levels() {
    let mut s = sample();
    let old = s.doc.graph.clone();
    let parent = selected(&s, "校验订单");
    let child = selected(&s, "核对商品价格");
    let mut req = Request::new(&s, "生成".into(), false).unwrap();
    for patch in [
        json!({"nodes":[{"id":child,"title":"不应改变"}]}),
        json!({"edges":[{"id":"e","from":parent,"to":child}]}),
        json!({"edges":[{"id":"e","from":parent,"to":"missing"}]}),
        json!({"nodes":[{"id":"dup","kind":"process","title":"A"},{"id":"dup","kind":"process","title":"B"}]}),
        json!({"nodes":[{"id":"n","title":"A","kind":"process","parent":parent}]}),
        json!({"remove_nodes":["gone"]}),
        json!({"commands":["write"]}),
        json!({}),
    ] {
        assert!(req.receive(&s, &patch.to_string()).is_err(), "{patch}");
    }
    assert!(req.receive(&s, "{").is_err());
    assert_eq!(s.doc.graph, old);
    assert!(!s.can_step(false));
    draw(&mut s, &mut req, json!({"remove_nodes":[parent]}));
    assert!(s.doc.graph.node(&child).is_none());
    s.step(false);
    assert_eq!(s.doc.graph, old);
}

#[test]
fn compact_positions_recover_after_expansion_and_drag_during_expansion_stays() {
    let mut s = sample();
    let parent = selected(&s, "校验订单");
    let neighbor = selected(&s, "重复提交？");
    let manual = selected(&s, "返回原订单号");
    let d = &mut s.doc;
    let start = Scene::build(&d.graph, &d.view);
    d.view.toggle(&d.graph, &parent);
    let expanded = Scene::build(&d.graph, &d.view);
    assert!(expanded.rects[&neighbor].p.x > start.rects[&neighbor].p.x);
    let pinned = Pos::new(853., -270.);
    d.view.loc.coords.insert(manual.clone(), pinned);
    d.view.loc.pinned.insert(manual.clone());
    assert_eq!(Scene::build(&d.graph, &d.view).rects[&manual].p, pinned);
    d.view.toggle(&d.graph, &parent);
    let collapsed = Scene::build(&d.graph, &d.view);
    assert_eq!(collapsed.rects[&neighbor].p, start.rects[&neighbor].p);
    assert_eq!(collapsed.rects[&manual].p, pinned);
    assert!(!collapsed.order.contains(&d.graph.nodes[7].id));
}

#[test]
fn inserting_between_two_nodes_only_pushes_the_colliding_neighbor() {
    let a = Node::new(Kind::Input, "提交订单");
    let b = Node::new(Kind::Output, "创建订单");
    let c = Node::new(Kind::Process, "发送通知");
    let mut s = session(Graph {
        nodes: vec![a.clone(), b.clone(), c.clone()],
        edges: vec![Edge::new(&a.id, &b.id, "")],
    });
    let pinned = Pos::new(360., 316.);
    s.doc.view.loc.coords.insert(c.id.clone(), pinned);
    s.doc.view.loc.pinned.insert(c.id.clone());
    let old = s.doc.view.loc.coords.clone();
    let mut g = s.doc.graph.clone();
    let insert = Node::new(Kind::Decision, "风控检查");
    g.insert(insert.clone(), &Place::After(a.id.clone()), "")
        .unwrap();
    s.commit(g, None, &insert.id).unwrap();
    let current = &s.doc.view.loc.coords;
    assert_eq!(old[&a.id], current[&a.id]);
    assert_eq!(current[&c.id], pinned);
    assert_eq!(old[&b.id], current[&insert.id]);
    assert!(current[&b.id].x > old[&b.id].x);
    s.tidy();
    assert!(s.doc.view.loc.pinned.is_empty());
    s.step(false);
    assert_eq!(s.doc.view.loc.coords[&c.id], pinned);
}

#[test]
fn cycles_fan_in_long_titles_and_nested_scopes_have_finite_geometry() {
    let mut g = example(2);
    let id = g.nodes[1].id.clone();
    let last = g.nodes.last().unwrap().id.clone();
    g.edges.push(Edge::new(&last, &id, "重试"));
    g.edges.push(Edge::new(&id, &id, "等待"));
    g.edges.push(Edge::new(&g.nodes[2].id, &last, "汇合"));
    let mut parent = id.clone();
    let mut expanded = HashSet::new();
    for _ in 0..5 {
        let n = Node::new(Kind::Service, &"中文标题".repeat(25));
        g.insert(n.clone(), &Place::Child(parent.clone()), "")
            .unwrap();
        expanded.insert(parent);
        parent = n.id.clone();
    }
    g.validate().unwrap();
    let mut view = View {
        expanded,
        ..Default::default()
    };
    view.tidy(&g);
    let scene = Scene::build(&g, &view);
    assert_eq!(scene.order.len(), g.nodes.len());
    assert_eq!(g.ancestors(&parent).len(), 5);
    assert!(scene.bounds.w.is_finite() && scene.bounds.h.is_finite());
    assert!(g.path_to(&last).contains(&id));
    let mut camera = Camera::fit(scene.bounds, Pos::new(800., 450.));
    let anchor = Pos::new(370., 200.);
    let point = anchor.minus(camera.offset).scale(1. / camera.zoom);
    camera.zoom_at(anchor, 1.4);
    assert!((camera.screen(point).x - anchor.x).abs() < 0.001);
}

#[test]
fn encrypted_documents_reopen_without_history_or_credentials_and_bad_files_survive() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = sample();
    let id = selected(&s, "核对商品价格");
    let parent = selected(&s, "校验订单");
    let mut edited = s.doc.graph.clone();
    edited.nodes.iter_mut().find(|n| n.id == id).unwrap().title = "更新后的价格".into();
    s.commit(edited, None, &id).unwrap();
    s.doc.view.toggle(&s.doc.graph, &parent);
    s.doc.model = "profile-id".into();
    s.doc.draft = "这条路径为什么成立".into();
    s.doc.save(dir.path()).unwrap();
    let bytes = std::fs::read_to_string(dir.path().join(format!("{}.json", s.doc.id))).unwrap();
    assert!(!bytes.contains("价格") && !bytes.contains("profile-id"));
    let bad = dir.path().join("bad.json");
    std::fs::write(&bad, b"broken").unwrap();
    let (mut docs, warning) = Document::load_all(dir.path());
    assert_eq!(docs.len(), 1);
    assert!(warning.is_some());
    assert_eq!(std::fs::read(&bad).unwrap(), b"broken");
    let mut loaded = Session::new(docs.remove(0));
    assert!(loaded.turns.is_empty());
    assert_eq!(loaded.doc.graph, s.doc.graph);
    assert_eq!(loaded.doc.draft, s.doc.draft);
    assert!(!loaded.doc.view.expanded.contains(&parent));
    loaded.doc.view.toggle(&loaded.doc.graph, &parent);
    loaded.doc.view.selected = id;
    let msg = context(&loaded).to_string();
    assert!(msg.contains("更新后的价格"));
    assert!(!msg.contains("profile-id") && !msg.contains("这条路径为什么成立"));
}

#[test]
fn stale_turns_never_reenter_context_after_manual_edit_undo_or_switching_models() {
    let mut s = sample();
    s.conversation_model = "one".into();
    s.turns.push_back(super::document::Turn {
        revision: s.revision,
        question: "第一次提问".into(),
        answer: "旧结论".into(),
        study_page: None,
    });
    assert_eq!(s.recent("one").len(), 1);
    assert!(s.recent("two").is_empty());
    let mut g = s.doc.graph.clone();
    g.nodes[2].title = "库存足够？".into();
    s.commit(g, None, "").unwrap();
    assert!(s.recent("one").is_empty());
    s.turns.push_back(super::document::Turn {
        revision: s.revision,
        question: "再问".into(),
        answer: "新结论".into(),
        study_page: None,
    });
    assert_eq!(s.recent("one"), [("再问".to_owned(), "新结论".to_owned())]);
    s.step(false);
    assert!(s.recent("one").is_empty());
    assert!(context(&s).to_string().contains("重复提交？"));
    assert!(!context(&s).to_string().contains("库存足够？"));
    s.new_conversation();
    assert!(s.turns.is_empty());
    assert!(context(&s).to_string().contains("重复提交？"));
}

#[test]
fn wide_windows_straighten_only_unmodified_automatic_rows() {
    let mut graph = Graph::default();
    for i in 0..6 {
        let n = Node::new(Kind::Process, &format!("第{i}步"));
        if let Some(last) = graph.nodes.last() {
            graph.edges.push(Edge::new(&last.id, &n.id, ""));
        }
        graph.nodes.push(n);
    }
    let mut view = View::default();
    view.tidy(&graph);
    let original = view.loc.coords.clone();
    let last = &graph.nodes[5].id;
    assert!(original[last].y > 0.);
    view.adapt_width(&graph, 1536.);
    let wide = view.loc.coords.clone();
    assert!(wide.values().all(|p| p.y == 0.));
    assert!(
        graph
            .nodes
            .windows(2)
            .all(|pair| wide[&pair[0].id].x < wide[&pair[1].id].x)
    );
    view.adapt_width(&graph, 1036.);
    assert_eq!(view.loc.coords, original);
    view.loc.pinned.insert(last.clone());
    view.adapt_width(&graph, 1536.);
    assert_eq!(view.loc.coords, original);
    view.loc.pinned.clear();
    view.loc.coords.get_mut(last).unwrap().x += 12.;
    let local = view.loc.coords.clone();
    view.adapt_width(&graph, 1536.);
    assert_eq!(view.loc.coords, local);
    view.loc.coords = wide;
    let scene = Scene::build(&graph, &view);
    let camera = Camera::fit(scene.bounds, Pos::new(2300., 1000.));
    assert_eq!(camera.zoom, 1.25);
    view.cameras.insert(String::new(), camera);
    view.adapt_width(&graph, 1036.);
    assert_eq!(view.loc.coords[last].y, 0.);
}

#[test]
fn short_subflows_stack_but_long_flows_wrap_without_overlap() {
    let s = sample();
    let d = &s.doc;
    let mut view = d.view.clone();
    let parent = selected(&s, "校验订单");
    view.expanded.insert(parent.clone());
    let scene = Scene::build(&d.graph, &view);
    let inside = &d.graph.nodes[6..];
    for pair in inside.windows(2) {
        let a = scene.rects[&pair[0].id];
        let b = scene.rects[&pair[1].id];
        assert!(a.bottom() < b.p.y);
        assert_eq!(a.p.x, b.p.x);
    }
    let mut graph = Graph::default();
    for i in 0..16 {
        let n = Node::new(Kind::Process, &format!("第{i}步"));
        if let Some(last) = graph.nodes.last() {
            graph.edges.push(Edge::new(&last.id, &n.id, ""));
        }
        graph.nodes.push(n);
    }
    view.tidy(&graph);
    let wrapped = Scene::build(&graph, &view);
    assert!(wrapped.bounds.w < 1700. && wrapped.bounds.h > 240.);
    for a in &graph.nodes {
        for b in &graph.nodes {
            if a.id == b.id {
                continue;
            }
            let left = wrapped.rects[&a.id];
            let right = wrapped.rects[&b.id];
            assert!(
                left.right() <= right.p.x
                    || right.right() <= left.p.x
                    || left.bottom() <= right.p.y
                    || right.bottom() <= left.p.y
            );
        }
    }
}

#[test]
fn redact_context_and_keep_conditional_edit_when_explaining_a_saved_path() {
    let mut s = sample();
    let mut graph = s.doc.graph.clone();
    let node = &mut graph.nodes[3];
    let id = node.id.clone();
    node.detail = "password=do-not-share".into();
    s.commit(graph.clone(), None, &id).unwrap();
    let body = context(&s);
    assert!(!body.to_string().contains("do-not-share"));
    assert!(!body.to_string().contains("cameras"));
    assert_eq!(body["selected"], id);
    let revision = s.revision;
    let mut req = Request::new(&s, "什么情况下走到这里？".into(), false).unwrap();
    let response = json!({"focus":id,"message":"请求已处理过，会沿「是」返回原订单号。"});
    let raw = format!("```json\n{response}\n```");
    let Answer::Apply(explanation) = req.receive(&s, &raw).unwrap() else {
        panic!()
    };
    assert!(explanation.message.contains("原订单号"));
    s.commit(explanation.graph, explanation.title, &explanation.focus)
        .unwrap();
    assert_eq!(s.revision, revision);
    assert_eq!(s.doc.graph, graph);
}

#[test]
fn manually_added_child_beats_a_pending_decomposition_and_archive_blocks_late_answers() {
    let mut s = sample();
    let id = selected(&s, "创建订单");
    s.doc.view.selected = id.clone();
    let mut req = Request::new(&s, "拆解".into(), true).unwrap();
    let mut graph = s.doc.graph.clone();
    let child = Node::new(Kind::Process, "写入订单表");
    graph.insert(child.clone(), &Place::Child(id), "").unwrap();
    s.commit(graph.clone(), None, &child.id).unwrap();
    let reply = json!({"nodes":[{"id":"a","kind":"input","title":"写订单"}]}).to_string();
    assert!(req.receive(&s, &reply).is_err());
    assert_eq!(s.doc.graph, graph);
    let mut req = Request::new(&s, "改图".into(), false).unwrap();
    s.doc.archived = true;
    assert!(req.receive(&s, &reply).is_err());
    assert_eq!(s.doc.graph, graph);
}

#[test]
fn a_single_undo_restores_removed_nodes_and_rerouted_edges_including_conditions() {
    let mut s = sample();
    let old = s.doc.graph.clone();
    let a = selected(&s, "创建订单");
    let b = selected(&s, "返回新订单号");
    let edge = old.edges.iter().find(|e| e.to == a).unwrap();
    let mut req = Request::new(&s, "跳过创建，直接返回".into(), false).unwrap();
    draw(
        &mut s,
        &mut req,
        json!({"remove_nodes":[a],"edges":[{"id":edge.id,"to":b,"label":"直接返回"}]}),
    );
    assert!(s.doc.graph.node(&a).is_none());
    assert_eq!(s.doc.graph.edge(&edge.id).unwrap().to, b);
    s.step(false);
    assert_eq!(s.doc.graph, old);
    assert!(!s.can_step(false));
}

#[test]
fn graph_preview_waits_for_endpoints_and_does_not_publish_partial_changes() {
    let s = session(Graph::default());
    let mut request = Request::new(&s, "画一个流程".into(), false).unwrap();
    let mut stream = super::progress::Stream::default();
    let mut raw = String::new();
    for (chunk, want) in [
        (
            r#"{"edges":[{"id":"bc","from":"b","to":"c"}],"nodes":["#,
            None,
        ),
        (
            r#"{"id":"a","kind":"input","title":"提交"},{"id":"b","kind":"decision","title":"通过？","incoming":[{"id":"ab","from":"a"}"#,
            Some((1, 0)),
        ),
        (r#"]},"#, Some((2, 1))),
        (r#"{"id":"c","kind":"output","title":"接受"}"#, Some((3, 2))),
    ] {
        raw.push_str(chunk);
        assert!(stream.push(chunk));
        let preview = request.preview(stream.snapshot.as_deref().unwrap());
        assert_eq!(
            preview.map(|graph| (graph.nodes.len(), graph.edges.len())),
            want
        );
        assert!(request.receive(&s, &raw).is_err());
        assert!(s.doc.graph.nodes.is_empty());
    }
    raw.push_str("]}");
    let Answer::Apply(change) = request.receive(&s, &raw).unwrap() else {
        panic!()
    };
    assert_eq!(change.graph.edges.len(), 2);
    assert!(!change.graph.exists("b"));
    change.graph.validate().unwrap();
}

#[test]
fn preview_keeps_the_original_scope_and_never_applies_deletions() {
    let mut s = sample();
    let target = s.doc.graph.nodes[0].id.clone();
    s.doc.view.selected = target.clone();
    let split = Request::new(&s, "拆解".into(), true).unwrap();
    let child = json!({"nodes":[{"id":"a","kind":"process","title":"检查"}]});
    let graph = split.preview(&child).unwrap();
    assert_eq!(graph.node("a").unwrap().parent, target);
    assert!(
        split
            .preview(&json!({"nodes":[{"id":target,"title":"越界"}]}))
            .is_none()
    );
    let edit = Request::new(&s, "调整".into(), false).unwrap();
    let mut deletion = child;
    deletion["remove_nodes"] = json!([target]);
    assert!(edit.preview(&deletion).unwrap().exists(&target));
    assert!(edit.current_revision(&s));
    s.revision += 1;
    assert!(!edit.current_revision(&s));
    assert!(!s.doc.graph.exists("a"));
}

#[test]
fn wrapped_graph_avoids_turns_that_stack_both_branches_on_the_same_wire() {
    let mut graph = Graph::default();
    for i in 0..8 {
        graph
            .nodes
            .push(Node::new(Kind::Process, &format!("步骤{i}")));
    }
    for (a, b) in [(0, 1), (1, 2), (1, 3), (3, 4), (4, 5), (4, 6), (6, 7)] {
        graph
            .edges
            .push(Edge::new(&graph.nodes[a].id, &graph.nodes[b].id, ""));
    }
    let s = session(graph);
    let points = |i: usize| s.doc.view.loc.coords[&s.doc.graph.nodes[i].id];
    for (start, upper, lower) in [(1, 2, 3), (4, 5, 6)] {
        assert_ne!(points(start).x, points(upper).x);
        assert_ne!(points(start).x, points(lower).x);
        assert_ne!(points(upper).y, points(lower).y);
    }
}
