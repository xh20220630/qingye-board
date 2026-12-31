// 真实模型探针：用本机已保存的模型配置发一个问题，记录首字延迟和原始输出。
// 只在显式运行时执行（--ignored），密钥只交给本机的 curl，不打印、不写文件。

use super::runtime::Model;
use crate::store::PersistentState;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::{Duration, Instant},
};

fn state_path() -> PathBuf {
    if let Some(path) = std::env::var_os("QINGYE_PROBE_STATE") {
        return PathBuf::from(path);
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_default();
    for dir in ["GXboard", "GXboard-dev"] {
        for name in ["state-v9.json", "state-v8.json"] {
            let path = base.join(dir).join(name);
            if path.exists() {
                return path;
            }
        }
    }
    base.join("GXboard").join("state-v9.json")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("无法读取 {path}: {e}"))
}

#[test]
#[ignore = "用本机保存的真实模型配置发一次请求"]
fn probe_real_model() {
    let path = state_path();
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("无法读取 {}: {e}", path.display()));
    let state: PersistentState = serde_json::from_str(&text).expect("配置文件格式不符");
    let profile = std::env::var("QINGYE_PROBE_PROFILE").unwrap_or_default();
    let model = Model::resolve(&state.settings, &profile, false).expect("没有可用的模型配置");
    let name = model.name.clone();
    let (base, key) = model.endpoint();
    let host = url::Url::parse(&base)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default();
    let system = read(&std::env::var("QINGYE_PROBE_SYSTEM").expect("需要 QINGYE_PROBE_SYSTEM"));
    let question =
        read(&std::env::var("QINGYE_PROBE_QUESTION").expect("需要 QINGYE_PROBE_QUESTION"));
    let mut body = json!({
        "model": name,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": question}
        ],
        "stream": true,
    });
    if let Ok(extra) = std::env::var("QINGYE_PROBE_EXTRA")
        && let Ok(Value::Object(extra)) = serde_json::from_str::<Value>(&extra)
    {
        for (k, v) in extra {
            body[k] = v;
        }
    }
    let url = if base.ends_with("/chat/completions") {
        base
    } else {
        format!("{base}/chat/completions")
    };
    let started = Instant::now();
    let first = Arc::new(Mutex::new(None::<Duration>));
    let chunks = Arc::new(Mutex::new(Vec::<(Duration, String)>::new()));
    let (seen, parts) = (first.clone(), chunks.clone());
    let stop = AtomicBool::new(false);
    let result = crate::chat::complete(url, key, body.to_string(), &stop, move |part| {
        let at = started.elapsed();
        let mut seen = seen.lock().unwrap();
        if seen.is_none() && !part.trim().is_empty() {
            *seen = Some(at);
        }
        drop(seen);
        parts.lock().unwrap().push((at, part.to_owned()));
    });
    let total = started.elapsed();
    let mut out = String::new();
    out.push_str(&format!(
        "model={name} host={host} first={:?} total={:?} chunks={}\n",
        first.lock().unwrap(),
        total,
        chunks.lock().unwrap().len()
    ));
    match result {
        Ok(reply) => {
            out.push_str("---- raw ----\n");
            out.push_str(&reply.text);
            if !reply.calls.is_empty() {
                out.push_str("\n---- tool calls ----\n");
                out.push_str(&format!("{:?}", reply.calls));
            }
        }
        Err(e) => {
            out.push_str(&format!("---- error ----\n{e}\n"));
        }
    }
    out.push_str("\n---- timeline ----\n");
    let all = chunks.lock().unwrap();
    // 只列每行完成的时刻，方便看每一行什么时候能画出来。
    let mut line = String::new();
    for (at, part) in all.iter() {
        line.push_str(part);
        while let Some(pos) = line.find('\n') {
            let done: String = line.drain(..=pos).collect();
            out.push_str(&format!("{:>7.3}s  {}\n", at.as_secs_f32(), done.trim_end()));
        }
    }
    if !line.is_empty() {
        out.push_str(&format!("{:>7.3}s  {}\n", total.as_secs_f32(), line));
    }
    if let Some(target) = std::env::var_os("QINGYE_PROBE_OUT") {
        std::fs::write(target, &out).expect("无法写入探针输出");
    } else {
        println!("{out}");
    }
}

// 用真实模型跑一遍应用里的实时讲解：问题发出后多久画出第一行，整份讲解是否完整。
#[test]
#[ignore = "用本机保存的真实模型配置跑一次完整讲解"]
fn probe_live_lesson() {
    use super::{
        document::{Document, Session},
        protocol::Request,
        study::Live,
    };
    let path = state_path();
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("无法读取 {}: {e}", path.display()));
    let state: PersistentState = serde_json::from_str(&text).expect("配置文件格式不符");
    let model = Model::resolve(&state.settings, "", false).expect("没有可用的模型配置");
    let question =
        read(&std::env::var("QINGYE_PROBE_QUESTION").expect("需要 QINGYE_PROBE_QUESTION"));
    let session = Session::new(Document::default());
    let request = Request::new(&session, question, false).expect("问题无效");
    let started = Instant::now();
    let marks = Arc::new(Mutex::new(Vec::<Duration>::new()));
    let seen = marks.clone();
    let stop = AtomicBool::new(false);
    let result = Live::new(&session, &request, &[]).run(model, &stop, move || {
        seen.lock().unwrap().push(started.elapsed())
    });
    let total = started.elapsed();
    let marks = marks.lock().unwrap();
    let mut out = format!(
        "total={:?} lines={} first_line={:?}\n---- timeline ----\n",
        total,
        marks.len(),
        marks.first()
    );
    for at in marks.iter() {
        out.push_str(&format!("{:>7.3}s\n", at.as_secs_f32()));
    }
    match result {
        Ok(lesson) => {
            let script = lesson.script().expect("应当保存教学脚本");
            out.push_str("---- outline ----\n");
            out.push_str(&script.outline());
            out.push_str(&format!(
                "\n---- check ----\ntitle={} say={} scenes={} complete={}\n",
                script.title(),
                script.say(),
                script.scenes().len(),
                script.complete()
            ));
        }
        Err(e) => out.push_str(&format!("---- error ----\n{e}\n")),
    }
    let target = std::env::var_os("QINGYE_PROBE_OUT").expect("需要 QINGYE_PROBE_OUT");
    std::fs::write(target, &out).expect("无法写入探针输出");
}

#[test]
#[ignore = "生成一份带板书讲解的画布，供本机截图检查"]
fn make_preview_store() {
    use super::{
        document::Document,
        graph::{Kind, Node},
        study::Lesson,
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target/devroot/GXboard-dev/logic-canvas");
    std::fs::create_dir_all(&root).unwrap();
    let lines = vec![
        json!({"t":"title","text":"求和公式怎么来的"}),
        json!({"t":"say","text":"把 1 到 n 写两遍，一遍正写一遍倒写，对齐后每一对加起来都一样，就能算出总和。"}),
        json!({"t":"scene","text":"先看 1 到 3"}),
        json!({"t":"rows","labels":["正写","倒写","相加"],"rows":[["1","2","3"],["3","2","1"],["4","4","4"]]}),
        json!({"t":"p","text":"以 1 到 3 为例：正着写 1 2 3，倒着写 3 2 1。"}),
        json!({"t":"p","text":"上下对齐相加，每一列都是 4。"}),
        json!({"t":"scene","text":"三步走完"}),
        json!({"t":"box","id":"a","text":"正着写一遍","note":"1 2 3 … n"}),
        json!({"t":"box","id":"b","text":"倒着写一遍","note":"n … 3 2 1"}),
        json!({"t":"arrow","from":"a","to":"b","label":"上下对齐"}),
        json!({"t":"box","id":"c","text":"每一列相加","note":"都是 n+1"}),
        json!({"t":"arrow","from":"b","to":"c","label":"加起来"}),
        json!({"t":"arrow","from":"a","to":"c","label":"首尾配对"}),
        json!({"t":"arrow","from":"c","to":"a","label":"回头再看"}),
        json!({"t":"p","text":"正写和倒写上下对齐，每一列加起来都一样。"}),
        json!({"t":"scene","text":"1 到 5 也这样"}),
        json!({"t":"rows","labels":["正写","倒写","相加"],"rows":[["1","2","3","4","5"],["5","4","3","2","1"],["6","6","6","6","6"]]}),
        json!({"t":"p","text":"正写 1 到 5，倒写 5 到 1，每列相加都是 6。"}),
        json!({"t":"p","text":"一共 5 列，每列 6，两行合起来是 30。"}),
        json!({"t":"scene","text":"算出一行的和"}),
        json!({"t":"p","text":"两行合起来是 5×6=30，一行就是它的一半。"}),
        json!({"t":"p","text":"所以 1+2+3+4+5 = 15。"}),
        json!({"t":"term","word":"配对求和","text":"正着写一遍、倒着写一遍，让每列的和都一样。"}),
        json!({"t":"scene","text":"换成 n 个"}),
        json!({"t":"rows","labels":["正写","倒写","相加"],"rows":[["1","2","…","n-1","n"],["n","n-1","…","2","1"],["n+1","n+1","…","n+1","n+1"]]}),
        json!({"t":"p","text":"第 1 个配最后 1 个：1+n，共 n+1。"}),
        json!({"t":"p","text":"每一列都是 n+1，一共有 n 列。"}),
        json!({"t":"item","name":"两行合起来","text":"n 列，每列 n+1，合起来是 n(n+1)。"}),
        json!({"t":"item","name":"求一行","text":"再除以 2，得到 n(n+1)÷2。"}),
        json!({"t":"key","text":"1 到 n 的和 = n×(n+1)÷2：正写倒写配对，每对都相等。"}),
    ];
    let mut doc = Document::default();
    doc.title = "求和公式的推导".into();
    doc.study.enabled = true;
    let node = Node::new(Kind::Process, "求和公式的推导");
    doc.view.selected = node.id.clone();
    doc.graph.nodes.push(node.clone());
    let lesson: Lesson = serde_json::from_value(json!({
        "date":"2026-12-31","question":"求和公式的推导","title":"求和公式怎么来的",
        "explanation":"把 1 到 n 写两遍，一遍正写一遍倒写，对齐后每一对加起来都一样，就能算出总和。",
        "sources":[],"script":lines
    }))
    .unwrap();
    doc.study.add_lesson(&node, lesson);
    doc.save(&root).unwrap();
    println!("saved {}", root.display());
}
