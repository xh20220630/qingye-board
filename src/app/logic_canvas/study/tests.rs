use super::super::{
    document::Session,
    graph::{Edge, Kind, Node},
    protocol::Request,
};
use super::*;
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

#[test]
fn notes_follow_the_graph_without_a_schedule_and_visit_cycles_once() {
    let mut doc = Document::default();
    let a = Node::new(Kind::Input, "前置");
    let b = Node::new(Kind::Process, "注意力");
    let mut c = Node::new(Kind::Process, "打分");
    c.parent = b.id.clone();
    let end = Node::new(Kind::Output, "复盘");
    doc.graph.edges = vec![
        Edge::new(&a.id, &b.id, ""),
        Edge::new(&b.id, &end.id, "达标"),
        Edge::new(&end.id, &b.id, "重学"),
    ];
    doc.graph.nodes = vec![c.clone(), b.clone(), end.clone(), a.clone()];
    doc.graph.validate().unwrap();
    let titles: Vec<_> = doc
        .ordered_nodes()
        .iter()
        .map(|n| n.title.as_str())
        .collect();
    assert_eq!(titles, ["前置", "注意力", "打分", "复盘"]);
    let md = doc.markdown();
    assert!(md.contains("重学 → 第 2 步"));
    assert!(md.contains("**所属流程**　注意力"));
    assert!(!md.contains("学习计划") && !md.contains("每天") && !md.contains("- [ ]"));
}

#[test]
fn last_level_still_allows_tutoring_and_deleted_notes_only_survive_in_undo() {
    let mut doc = Document::default();
    doc.study.enabled = true;
    let mut parent = String::new();
    for i in 0..=super::super::graph::MAX_DEPTH {
        let mut node = Node::new(Kind::Process, &format!("第 {i} 层"));
        node.parent = parent;
        parent = node.id.clone();
        doc.graph.nodes.push(node);
    }
    doc.graph.validate().unwrap();
    doc.view.focus = parent.clone();
    let mut s = Session::new(doc);
    let question = Request::new(&s, "请讲解当前层".into(), false).unwrap();
    let task = Task::new(&s, &question, "test-model", &[]);
    assert_eq!(task.target, parent);
    assert!(Request::new(&s, "继续拆解".into(), true).is_err());
    let lesson = simulate(&task, teaching()).unwrap();
    s.doc
        .study
        .add_lesson(s.doc.graph.node(&parent).unwrap(), lesson);
    let mut graph = s.doc.graph.clone();
    graph.remove(&parent);
    s.commit(graph, None, "").unwrap();
    let dir = tempfile::tempdir().unwrap();
    s.doc.save(dir.path()).unwrap();
    let (restored, warning) = Document::load_all(dir.path());
    assert!(warning.is_none());
    assert!(restored[0].study.records.is_empty());
    s.step(false);
    assert!(s.doc.markdown().contains("相关词获得五分之四的分量"));
}

fn materials() -> Vec<search::Material> {
    search::wiki_pages(
        &json!({"query":{"pages":[
            {"index":3, "pageid":21, "title":"无摘要"},
            {"index":2, "pageid":22, "title":"机器学习","extract":"机器学习的介绍和应用场景。这个摘要只用于检索。"},
            {"index":1, "pageid":42, "title":"注意力机制","extract":"注意力机制可以根据当前查询给输入中的不同位置赋予不同权重。"}
        ]}}),
        "zh",
    )
}

fn teaching() -> Value {
    json!({"lesson":{"title":"解释注意力","explanation":"根据当前查询分配权重。",
        "ui":{"version":1,"concepts":[{"term":"注意力","meaning":"把更多分量分给相关的词。","scene":"读到代词时先看它和前面哪些词相关。",
            "visual":{"type":"bars","labels":["相关词","其余词"],"values":[80,20],"unit":"%"},
            "caption":"在这个例子里，相关词获得五分之四的分量。","source":1}]}}})
}

fn request(doc: Document) -> Task {
    let session = Session::new(doc);
    let req = Request::new(&session, "请讲解注意力机制。".into(), false).unwrap();
    Task::new(&session, &req, "test-model", &[])
}

fn simulate(task: &Task, output: Value) -> Result<Lesson, String> {
    task.run_with(
        &AtomicBool::new(false),
        |messages, teaching| {
            if teaching {
                let body = messages.to_string();
                assert!(body.contains("qingye-study"));
                assert!(body.contains("赋予不同权重"));
                assert!(!body.contains("wikipedia.org"));
                Ok(output.to_string())
            } else {
                Ok(json!({"zh":"注意力机制","en":"Attention mechanism"}).to_string())
            }
        },
        |zh, en, _| {
            assert_eq!(zh, "注意力机制");
            assert_eq!(en, "Attention mechanism");
            Ok(materials())
        },
    )
}

#[test]
fn visual_notes_keep_sources_and_semantic_text_after_reload() {
    let mut doc = Document::default();
    doc.study.enabled = true;
    let lesson = simulate(&request(doc.clone()), teaching()).unwrap();
    assert_eq!(lesson.sources.len(), 1);
    assert_eq!(lesson.sources[0].url, "https://zh.wikipedia.org/?curid=42");
    let first = lesson.topic_node();
    doc.graph.nodes.push(first.clone());
    doc.study.add_lesson(&first, lesson);
    let dir = tempfile::tempdir().unwrap();
    doc.save(dir.path()).unwrap();
    let (mut restored, error) = Document::load_all(dir.path());
    assert!(error.is_none());
    let mut doc = restored.pop().unwrap();
    assert!(doc.study.enabled);
    assert_eq!(
        doc.study
            .record(&first)
            .unwrap()
            .lessons
            .last()
            .unwrap()
            .ui
            .as_ref()
            .unwrap()
            .terms()
            .collect::<Vec<_>>(),
        ["注意力"]
    );
    let lesson = simulate(&request(doc.clone()), teaching()).unwrap();
    doc.study.add_lesson(&first, lesson);
    let md = doc.markdown();
    assert!(md.contains("第 2 次讲解"));
    assert!(md.contains("[注意力机制](<https://zh.wikipedia.org/?curid=42>)"));
    assert!(!md.contains("摘要只用于检索"));
    assert!(md.contains("##### 注意力") && md.contains("相关词　80%"));
    assert!(!md.contains("自测") && !md.contains("学习计划"));
    let outline = doc.outline();
    assert!(!outline.contains("wikipedia.org") && !outline.contains("相关词　80%"));
    let mut old = serde_json::to_value(doc).unwrap();
    old.as_object_mut().unwrap().remove("study");
    assert!(
        !serde_json::from_value::<Document>(old)
            .unwrap()
            .study
            .enabled
    );
}

#[test]
fn no_fabricated_links_unrelated_operations_or_partial_notes() {
    let mut doc = Document::default();
    doc.graph.nodes.push(Node::new(Kind::Input, "已有内容"));
    let task = request(doc);
    for refs in [
        json!(null),
        json!(0),
        json!(777),
        json!("https://wrong.example"),
    ] {
        let mut bad = teaching();
        bad["lesson"]["ui"]["concepts"][0]["source"] = refs;
        assert!(simulate(&task, bad).is_err());
    }
    let mut bad = teaching();
    bad["nodes"] = json!([]);
    assert!(simulate(&task, bad).is_err());
    let mut bad = teaching();
    bad["lesson"]["answer"] = json!("链接 https://wrong.example");
    assert!(simulate(&task, bad).is_err());
    assert!(simulate(&task, json!({"insufficient":true})).is_err());
    let mut count = 0;
    let result = task.run_with(
        &AtomicBool::new(false),
        |_, _| {
            count += 1;
            Ok(json!({"zh":"学习","en":"Learning"}).to_string())
        },
        |_, _, _| Ok(Vec::new()),
    );
    assert!(result.is_err());
    assert_eq!(count, 1);
    let stop = AtomicBool::new(false);
    let result = task.run_with(
        &stop,
        |_, teaching| {
            assert!(!teaching);
            Ok(json!({"zh":"学习","en":"Learning"}).to_string())
        },
        |_, _, signal| {
            signal.store(true, std::sync::atomic::Ordering::Relaxed);
            Ok(materials())
        },
    );
    assert!(result.is_err());
}

#[test]
fn external_queries_and_markdown_use_separate_trust_boundaries() {
    for private in [
        "邮件 a@b.com",
        "https://example.test",
        "sk-12345",
        "18512345678 用户",
        "换行\n滥用",
        "token=secret",
    ] {
        assert!(search::public_term(private).is_err(), "{private}");
    }
    assert_eq!(search::public_term("C++ 模板").unwrap(), "C++ 模板");
    let hits = search::web_pages(&json!({"results":[
        {"title":"参考","url":"https://example.org/question_(a)","content":"这是一份用于讲解注意力机制的真实资料摘录。"},
        {"title":"不可信","url":"javascript:alert(1)","content":"这是一份用于讲解注意力机制的真实资料摘录。"},
        {"title":"短","url":"https://example.org/q","content":"无"},
        {"title":"重定向","url":"https://name@bad.example/a","content":"这是一份用于讲解注意力机制的真实资料摘录。"}
    ]}));
    assert_eq!(hits.len(), 1);
    let mut doc = Document::default();
    doc.graph.nodes.push(Node::new(
        Kind::Input,
        "[文本](javascript:alert(1))\n# 标题 <script>",
    ));
    let md = doc.markdown();
    assert!(!md.contains("[文本]("));
    assert!(!md.contains("<script>"));
    assert!(!md.contains("\n# 标题"));
}

#[test]
fn multiple_terms_get_distinct_sources_and_a_connected_explanation() {
    let mut doc = Document::default();
    let mut node = Node::new(Kind::Process, "编程线小测");
    node.detail = "矩阵乘法、SOFTMAX、反向传播".into();
    doc.graph.nodes.push(node);
    let session = Session::new(doc);
    let req = Request::new(&session, "请解释这几个名词".into(), false).unwrap();
    let task = Task::new(&session, &req, "fixture", &[]);
    let lesson = task
        .run_with(
            &AtomicBool::new(false),
            |messages, explaining| {
                let user: Value =
                    serde_json::from_str(messages[1]["content"].as_str().unwrap()).unwrap();
                assert_eq!(user["topic"]["detail"], "矩阵乘法、SOFTMAX、反向传播");
                if !explaining {
                    return Ok(json!({"terms":[
                        {"zh":"矩阵乘法","en":"Matrix multiplication"},
                        {"zh":"Softmax","en":"Softmax function"},
                        {"zh":"反向传播","en":"Backpropagation"}
                    ]})
                    .to_string());
                }
                let term = user["terms"][0].as_str().unwrap();
                let index = ["矩阵乘法", "Softmax", "反向传播"]
                    .iter()
                    .position(|&s| s == term)
                    .unwrap();
                assert_eq!(user["terms"].as_array().unwrap().len(), 1);
                assert_eq!(user["materials"][0]["title"], term);
                assert_eq!(user["materials"][1]["title"], "机器学习");
                let mut output = teaching();
                let example = serde_json::to_value(visuals::LessonUi::legacy()).unwrap();
                let mut concept = example["concepts"][index].clone();
                concept["source"] = json!(1);
                output["lesson"]["ui"] = json!({"version":1,"concepts":[concept]});
                Ok(output.to_string())
            },
            |zh, en, _| {
                let mut result = materials();
                result[0].source.title = zh.into();
                result[0].source.url = format!("https://example.org/{}", en.replace(' ', "-"));
                Ok(result)
            },
        )
        .unwrap();
    assert_eq!(lesson.source_count(), 3);
    let ui = lesson.ui.as_ref().unwrap();
    for (i, term) in ui.terms().enumerate() {
        assert_eq!(ui.source_for(i, &lesson.sources).unwrap().title, term);
    }
    assert_eq!(
        lesson.ui.as_ref().unwrap().terms().collect::<Vec<_>>(),
        ["矩阵乘法", "Softmax", "反向传播"]
    );
    let text = lesson.summary();
    assert!(text.contains("2 × 1 + 1 × 2 = 4") && text.contains("1 × 1 + 1 × 2 = 3"));
    assert!(text.contains("73.1%") && text.contains("26.9%"));
    assert!(text.contains("参数 → 预测 → 误差") && text.contains("逐层往回算梯度"));
}

#[test]
fn private_or_excess_keywords_never_start_a_lookup() {
    let task = request(Document::default());
    for terms in [
        json!([{"zh":"矩阵","en":"Matrix"},{"zh":"账号","en":"a@example.org"}]),
        json!([{}, {}, {}, {}]),
        json!([]),
    ] {
        let result = task.run_with(
            &AtomicBool::new(false),
            |_, _| Ok(json!({"terms":terms}).to_string()),
            |_, _, _| panic!("invalid terms must not leave the app"),
        );
        assert!(result.is_err());
    }
}

#[test]
fn the_protocol_example_answers_the_question_before_tracing_the_route() {
    let mut doc = Document::default();
    doc.study.enabled = true;
    let session = Session::new(doc.clone());
    let req = Request::new(&session, "我想了解内网穿透".into(), false).unwrap();
    let task = Task::new(&session, &req, "fixture", &[]);
    assert_eq!(task.explicit_terms().unwrap(), ["内网穿透"]);
    let mut explanations = 0;
    let lesson = task
        .run_with(
            &AtomicBool::new(false),
            |messages, explaining| {
                if !explaining {
                    return Ok(json!({"zh":"内网穿透","en":"NAT traversal"}).to_string());
                }
                explanations += 1;
                let guide = messages[0]["content"].as_str().unwrap();
                assert!(guide.contains("term、answer、scenes、source"));
                let sample = guide
                    .lines()
                    .find(|line| line.trim().starts_with(r#"{"term":"内网穿透""#))
                    .unwrap();
                Ok(sample.to_owned())
            },
            |zh, _, _| {
                assert_eq!(zh, "内网穿透");
                Ok(vec![search::Material {
                    source: Source {
                        title: zh.into(),
                        url: "https://example.org/relay".into(),
                    },
                    excerpt: "内网设备先连接公网服务器，外部设备发来的请求由该服务器转发。".into(),
                }])
            },
        )
        .unwrap();
    assert_eq!(explanations, 1);
    assert!(lesson.explanation.starts_with("内网穿透让外网的设备也能访问"));
    let summary = lesson.summary();
    let node = lesson.topic_node();
    doc.graph.nodes.push(node.clone());
    doc.study.add_lesson(&node, lesson);
    let restored: Document = serde_json::from_value(serde_json::to_value(doc).unwrap()).unwrap();
    let md = restored.markdown();
    assert!(md.contains("[内网穿透](<https://example.org/relay>)"));
    for mut text in [summary.as_str(), md.as_str()] {
        assert_eq!(text.matches(&node.detail).count(), 1);
        assert!(!text.contains("条件"));
        for expected in [
            node.detail.as_str(),
            "内网电脑 → 公网服务器　主动建立通道",
            "外网手机 → 公网服务器　请求查看相册",
            "公网服务器 → 内网电脑　沿通道转发",
            "中转只是其中一种做法",
        ] {
            text = text.split_once(expected).unwrap().1;
        }
    }
}

#[test]
fn legacy_background_is_preserved_after_the_definition_and_figure() {
    let mut doc = Document::default();
    let task = request(doc.clone());
    let mut direct = teaching()["lesson"]["ui"]["concepts"][0].clone();
    direct["origin"] = json!("长句里的代词指谁？");
    direct["scene"] = json!("候选词有好几个，它们和代词的关联强弱不同。");
    let lesson = simulate(&task, direct.clone()).unwrap();
    let summary = lesson.summary();
    let node = lesson.topic_node();
    doc.graph.nodes.push(node.clone());
    doc.study.add_lesson(&node, lesson);
    let restored: Document = serde_json::from_value(serde_json::to_value(doc).unwrap()).unwrap();
    let md = restored.markdown();
    for text in [summary, md] {
        assert!(text.find("把更多分量").unwrap() < text.find("相关词　80%").unwrap());
        assert!(text.find("相关词　80%").unwrap() < text.find("长句里的代词").unwrap());
        assert!(text.find("长句里的代词").unwrap() < text.find("候选词").unwrap());
        assert_eq!(text.matches("把更多分量").count(), 1);
    }
    direct["origin"] = json!("https://bad.example");
    assert!(simulate(&task, direct).is_err());
}

#[test]
fn repaired_direct_answer_replaces_the_opening_question_in_the_note_and_node() {
    let task = request(Document::default());
    let mut direct = teaching()["lesson"]["ui"]["concepts"][0].clone();
    direct.as_object_mut().unwrap().remove("scene");
    let mut explanations = 0;
    let lesson = task
        .run_with(
            &AtomicBool::new(false),
            |_, explaining| {
                if !explaining {
                    return Ok(json!({"zh":"注意力机制","en":"Attention mechanism"}).to_string());
                }
                explanations += 1;
                let mut answer = direct.clone();
                if explanations == 1 {
                    answer["meaning"] = json!("长句里的代词指谁？");
                }
                Ok(answer.to_string())
            },
            |_, _, _| Ok(materials()),
        )
        .unwrap();
    assert_eq!(explanations, 2);
    assert_eq!(
        lesson.topic_node().detail,
        direct["meaning"].as_str().unwrap()
    );
    assert!(!lesson.summary().contains("代词指谁"));
}

#[test]
fn syntax_correction_is_bounded_and_never_resumes_broken_or_cancelled_content() {
    for (bad, cancel, expected) in [
        (r#"{"version":1,}"#, false, 3),
        (r#"{"version":1,"concepts":["#, false, 2),
        (r#"{"version":1,}"#, true, 2),
    ] {
        let stop = AtomicBool::new(false);
        let mut count = 0;
        let result = request(Document::default()).run_with(
            &stop,
            |_, teaching_stage| {
                count += 1;
                if !teaching_stage {
                    return Ok(json!({"zh":"注意力机制","en":"Attention mechanism"}).to_string());
                }
                if count == 2 {
                    stop.store(cancel, std::sync::atomic::Ordering::Relaxed);
                    return Ok(bad.to_owned());
                }
                assert_eq!(count, 3);
                Ok(teaching().to_string())
            },
            |_, _, _| Ok(materials()),
        );
        assert_eq!(count, expected);
        assert_eq!(result.is_ok(), expected == 3);
    }
}

#[test]
fn streamed_lesson_accepts_the_compact_format_only_after_full_validation() {
    let task = request(Document::default());
    let expected = teaching();
    let mut flat = expected["lesson"]["ui"].clone();
    flat["title"] = expected["lesson"]["title"].clone();
    flat["explanation"] = expected["lesson"]["explanation"].clone();
    let lesson = simulate(&task, flat.clone()).unwrap();
    assert_eq!(lesson.title, "解释注意力");
    assert_eq!(lesson.source_count(), 1);
    flat["nodes"] = json!([]);
    assert!(simulate(&task, flat).is_err());
}

#[test]
fn illustration_validation_and_single_repair_keep_the_original_note() {
    let task = request(Document::default());
    for drawing in [
        json!({"type":"matrix","rows":[[1,2],[3]],"vector":[1,2]}),
        json!({"type":"flow","steps":["甲","乙"],"script":"click()"}),
        json!({"type":"bars","labels":["甲","乙"],"values":[0,0]}),
        json!({"type":"softmax","labels":["甲","乙"],"scores":[1]}),
        json!({"type":"html","text":"<script>"}),
        json!({"type":"compare","left":{"label":"x","text":"https://example.test"},"right":{"label":"y","text":"test"}}),
    ] {
        let mut ui = teaching()["lesson"]["ui"].clone();
        ui["concepts"][0]["visual"] = drawing;
        assert!(visuals::LessonUi::parse(ui).is_err());
    }
    for valid in [false, true] {
        let mut count = 0;
        let result = task.run_with(
            &AtomicBool::new(false),
            |_, _| {
                count += 1;
                Ok(match count {
                    1 => json!({"zh":"注意力机制","en":"Attention mechanism"}),
                    2 => {
                        let mut output = teaching();
                        output["lesson"]["ui"] = Value::Null;
                        output
                    }
                    3 if valid => teaching()["lesson"]["ui"].clone(),
                    3 => json!({"version": 1, "concepts":[],"nodes":[]}),
                    _ => panic!("more than one repair"),
                }
                .to_string())
            },
            |_, _, _| Ok(materials()),
        );
        assert_eq!(count, 3);
        assert_eq!(result.is_ok(), valid);
        if let Ok(lesson) = result {
            assert_eq!(lesson.title, "解释注意力");
            assert_eq!(lesson.source_count(), 1);
        }
    }
}

#[test]
fn routes_only_connect_neighboring_objects_with_short_labels_and_known_icons() {
    let route = json!({
        "type":"route",
        "nodes":[{"label":"用户","icon":"user"},{"label":"服务器","icon":"server"},{"label":"文件","icon":"file"}],
        "links":[{"from":1,"to":2,"label":"读取"},{"from":2,"to":3,"label":"查找"}]
    });
    let valid = |figure| {
        let mut ui = teaching()["lesson"]["ui"].clone();
        ui["concepts"][0]["visual"] = figure;
        visuals::LessonUi::parse(ui).is_ok()
    };
    assert!(valid(route.clone()));
    for (path, value) in [
        ("/nodes/0/icon", json!("script")),
        ("/nodes/0/label", json!("超过六个字的名称")),
        ("/links/0/label", json!("")),
        ("/links/0/from", json!(0)),
        ("/links/1/to", json!(4)),
        ("/links/0/to", json!(1)),
        ("/links/0/to", json!(3)),
        ("/links/1/to", json!(1)),
    ] {
        let mut malformed = route.clone();
        *malformed.pointer_mut(path).unwrap() = value;
        assert!(!valid(malformed), "{path}");
    }
    let mut pair = route;
    pair["nodes"].as_array_mut().unwrap().pop();
    pair["links"][1] = json!({"from":2,"to":1,"label":"返回"});
    assert!(valid(pair.clone()));
    pair["links"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from":1,"to":2,"label":"再次读取"}));
    assert!(!valid(pair));
}

#[test]
fn general_diagrams_and_large_scores_have_readable_text_equivalents() {
    let ui = visuals::LessonUi::parse(json!({"version":1, "concepts":[
        {"term":"任务调度","meaning":"安排工作执行的顺序。","caption":"两个灶台可以同时使用。",
         "visual":{"type":"compare","left":{"label":"串行","text":"煮完饭再炒菜"},"right":{"label":"并行","text":"一边煮饭一边炒菜"}}},
        {"term":"归一化","meaning":"把分数变成份额。","caption":"分差相同，概率分布不变。",
         "visual":{"type":"softmax","labels":["甲","乙"],"scores":[10000,9999]}},
        {"term":"乘加","meaning":"把对应的数相乘，再相加。","caption":"第二个输入为负，留意符号。",
         "visual":{"type":"matrix","rows":[[1,2,3]],"vector":[1,-2,3]}}
    ]})).unwrap();
    let rows = ui.notes().map(|(_, note)| note).collect::<Vec<_>>();
    assert!(rows[0].contains("串行　煮完饭") && rows[0].contains("并行　一边煮饭"));
    assert!(rows[1].contains("73.1%") && rows[1].contains("26.9%"));
    assert!(rows[2].contains("2 × (-2) + 3 × 3 = 6"));
}

#[test]
fn old_notes_and_unknown_saved_diagrams_remain_readable() {
    let mut doc = Document::default();
    let node = Node::new(Kind::Input, "原有内容");
    doc.graph.nodes.push(node.clone());
    let old = json!({"date":"2026-10-01","question":"怎么看？","goal":"从例子开始",
        "explanation":"原来的讲解","example":"一张照片","quiz":"旧题","answer":"旧答案","sources":[]});
    let lesson: Lesson = serde_json::from_value(old.clone()).unwrap();
    assert!(lesson.ui.is_none());
    doc.study.add_lesson(&node, lesson);
    let mut saved = serde_json::to_value(&doc).unwrap();
    saved["study"]["pace"] = json!(2);
    saved["study"]["start"] = json!("2026-12-27");
    saved["study"]["records"][&node.id]["done"] = json!(true);
    saved["study"]["records"][&node.id]["lessons"][0]["ui"] = json!({"version": 99});
    let restored: Document = serde_json::from_value(saved).unwrap();
    let text = restored.markdown();
    assert!(text.contains("原来的讲解") && text.contains("旧答案") && text.contains("从例子开始"));
    assert!(!text.contains("学习计划") && !text.contains("已完成"));
    let legend = visuals::LessonUi::example();
    assert!(visuals::LessonUi::local_from(legend, "矩阵乘法、SOFTMAX 和反向传播").is_some());
    assert!(visuals::LessonUi::local_from(legend, "历史沿革").is_none());
}

#[test]
fn section_sources_survive_reordering_deduplication_and_export() {
    let mut ui = serde_json::to_value(visuals::LessonUi::legacy()).unwrap();
    for (i, id) in [2, 1, 2].into_iter().enumerate() {
        ui["concepts"][i]["source"] = json!(id);
    }
    let mut doc = Document::default();
    let mut output = teaching();
    output["lesson"]["ui"] = ui;
    let session = Session::new(doc.clone());
    let req = Request::new(&session, "矩阵乘法、Softmax 和反向传播".into(), false).unwrap();
    let task = Task::new(&session, &req, "test", &[]);
    let lesson=task.run_with(&AtomicBool::new(false),|messages,teaching|{
        if teaching {
            let user:Value=serde_json::from_str(messages[1]["content"].as_str().unwrap()).unwrap();
            let mut part=output.clone();
            let concept=output["lesson"]["ui"]["concepts"].as_array().unwrap().iter().find(|c|c["term"]==user["terms"][0]).unwrap();
            part["lesson"]["ui"]["concepts"]=json!([concept]);
            Ok(part.to_string())
        }else{Ok(json!({"terms":[
            {"zh":"矩阵乘法","en":"Matrix multiplication"},{"zh":"Softmax","en":"Softmax"},{"zh":"反向传播","en":"Backpropagation"}
        ]}).to_string())}
    },|_,_,_|Ok(materials())).unwrap();
    assert_eq!(lesson.source_count(), 2);
    let n = lesson.topic_node();
    doc.graph.nodes.push(n.clone());
    doc.study.add_lesson(&n, lesson);
    let restored: Document = serde_json::from_value(serde_json::to_value(doc).unwrap()).unwrap();
    let md = restored.markdown();
    let sections = md.split("##### ").skip(1).collect::<Vec<_>>();
    assert_eq!(sections.len(), 3);
    for (section, id) in sections.iter().zip([22, 42, 22]) {
        assert!(section.contains(&format!("curid={id}")));
        assert_eq!(section.matches("https://").count(), 1);
    }
    let links = visuals::LessonUi::example_sources();
    let sample = visuals::LessonUi::local_from(visuals::LessonUi::example(), "SOFTMAX").unwrap();
    assert_eq!(sample.terms().collect::<Vec<_>>(), ["Softmax"]);
    assert!(
        sample
            .source_for(0, links)
            .unwrap()
            .title
            .contains("Softmax")
    );
    let mut legacy = serde_json::to_value(visuals::LessonUi::legacy()).unwrap();
    legacy["concepts"][0]
        .as_object_mut()
        .unwrap()
        .remove("source");
    let legacy = visuals::LessonUi::parse(legacy).unwrap();
    assert!(legacy.source_for(0, links).is_none());
}

#[test]
fn a_single_question_filters_unrequested_background_before_lookup() {
    for (title, question) in [
        ("注意力机制", "请讲解当前节点"),
        ("概念回顾", "请解释注意力机制"),
    ] {
        let mut doc = Document::default();
        doc.graph.nodes.push(Node::new(Kind::Process, title));
        let s = Session::new(doc);
        let task = Task::new(
            &s,
            &Request::new(&s, question.into(), false).unwrap(),
            "fixture",
            &[],
        );
        task.run_with(
            &AtomicBool::new(false),
            |messages, explaining| {
                if !explaining {
                    return Ok(json!({"terms":[
                        {"zh":"注意力","en":"Attention"},
                        {"zh":"注意力机制","en":"Attention mechanism"},
                        {"zh":"机器学习","en":"Machine learning"}
                    ]})
                    .to_string());
                }
                let context: Value =
                    serde_json::from_str(messages[1]["content"].as_str().unwrap()).unwrap();
                assert_eq!(context["terms"], json!(["注意力机制"]));
                Ok(teaching().to_string())
            },
            |zh, _, _| {
                assert_eq!(zh, "注意力机制");
                Ok(materials())
            },
        )
        .unwrap();
    }
}

#[test]
fn new_lessons_need_concise_answers_and_distinct_diagrams_but_old_notes_can_be_read() {
    let mut ui = serde_json::to_value(visuals::LessonUi::legacy()).unwrap();
    let validate = |ui: Value, n| visuals::LessonUi::parse(ui).unwrap().check_teaching(n);
    assert!(validate(ui.clone(), 1).is_err());
    assert!(validate(ui.clone(), 3).is_ok());
    assert!(ui["concepts"][0].get("scene").is_none());
    assert!(ui["concepts"][0].get("origin").is_none());
    for (field, limit) in [("meaning", 52), ("caption", 44)] {
        let mut old = ui.clone();
        old["concepts"][0][field] = json!("原".repeat(limit + 1));
        assert!(validate(old, 3).is_err());
    }
    let mut legacy = ui.clone();
    legacy["concepts"][0]["visual"]
        .as_object_mut()
        .unwrap()
        .remove("labels");
    assert!(validate(legacy, 3).is_err());
    let mut malformed = ui.clone();
    malformed["concepts"][0]["visual"]["labels"]["row_names"] = json!(["one"]);
    assert!(visuals::LessonUi::parse(malformed).is_err());
    ui["concepts"][1]["visual"] = ui["concepts"][0]["visual"].clone();
    ui["concepts"][1]["visual"]["labels"]["row_names"] = json!(["甲", "乙"]);
    assert!(validate(ui, 3).is_err());
    for kind in [
        json!({"type":"flow","steps":["交付","签收"]}),
        json!({"type":"bars","labels":["甲","乙"],"values":[1,2]}),
        json!({"type":"compare","left":{"label":"红","text":"甲"},"right":{"label":"蓝","text":"乙"}}),
        json!({"type":"softmax","labels":["甲","乙"],"scores":[1,2]}),
    ] {
        let mut ui = serde_json::to_value(visuals::LessonUi::legacy()).unwrap();
        ui["concepts"][0]["visual"] = kind.clone();
        ui["concepts"][1]["visual"] = kind;
        assert!(validate(ui, 3).is_err());
    }

    // 分幕讲解：主题数要对上，每幕要有文字，图不能重复。
    let story = serde_json::to_value(visuals::LessonUi::example()).unwrap();
    assert!(validate(story.clone(), 3).is_ok());
    assert!(validate(story.clone(), 1).is_err());
    let mut thin = story.clone();
    thin["parts"][0]["scenes"].as_array_mut().unwrap().truncate(2);
    assert!(validate(thin, 3).is_err());
    let mut wordy = story.clone();
    wordy["parts"][0]["answer"] = json!("问".repeat(61));
    assert!(visuals::LessonUi::parse(wordy).is_err());
    let mut repeated = story.clone();
    let figure = repeated["parts"][0]["scenes"][1]["figure"].clone();
    repeated["parts"][1]["scenes"][2]["figure"] = figure;
    assert!(validate(repeated, 3).is_err());
}
