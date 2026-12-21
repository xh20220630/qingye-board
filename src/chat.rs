use std::{
    io::{BufRead, BufReader, Read},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

const LIMIT: u64 = 4 * 1024 * 1024;

use serde_json::{Value, json};
#[derive(Default, Debug)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub args: String,
}
#[derive(Default, Debug)]
pub struct Reply {
    pub text: String,
    pub calls: Vec<Call>,
    reasoning: String,
}

impl Reply {
    pub fn message(&self) -> Value {
        let mut msg = json!({"role":"assistant","content":self.text,"tool_calls":self.calls.iter().map(|c|json!({"id":c.id,"type":"function","function":{"name":c.name,"arguments":c.args}})).collect::<Vec<_>>()});
        if !self.reasoning.is_empty() {
            msg["reasoning_content"] = json!(self.reasoning)
        }
        msg
    }
    fn collect(&mut self, choice: &Value) -> Result<(), String> {
        if matches!(
            choice["finish_reason"].as_str(),
            Some("length" | "content_filter")
        ) {
            return Err("模型输出已截断，未执行不完整的请求".into());
        }
        let msg = choice.get("delta").unwrap_or(&choice["message"]);
        if let Some(t) = msg["reasoning_content"].as_str() {
            self.reasoning.push_str(t)
        }
        if let Some(calls) = msg["tool_calls"].as_array() {
            for (i, c) in calls.iter().enumerate() {
                let slot = c["index"].as_u64().unwrap_or(i as u64);
                if slot >= 24 {
                    return Err("一次最多处理 24 项操作".into());
                }
                let n = slot as usize;
                if self.calls.len() <= n {
                    self.calls.resize_with(n + 1, Default::default)
                }
                let a = &mut self.calls[n];
                if let Some(id) = c["id"].as_str() {
                    if !a.id.is_empty() && a.id != id {
                        return Err("调用编号不一致".into());
                    }
                    a.id = id.into()
                }
                if let Some(t) = c["function"]["name"].as_str() {
                    a.name.push_str(t)
                }
                if let Some(t) = c["function"]["arguments"].as_str() {
                    a.args.push_str(t)
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
fn decode(input: impl Read, update: impl Fn(&str)) -> Result<String, String> {
    read_reply(input, update).map(|r| r.text)
}
#[cfg(test)]
fn request(
    url: String,
    key: String,
    body: String,
    stop: &AtomicBool,
    update: impl Fn(&str) + Send,
) -> Result<String, String> {
    complete(url, key, body, stop, update).map(|r| r.text)
}
fn read_reply(input: impl Read, update: impl Fn(&str)) -> Result<Reply, String> {
    let mut reply = Reply::default();
    let mut finished = false;
    let mut stream = BufReader::new(input.take(LIMIT + 1));
    let mut data = String::new();
    let mut plain = String::new();
    let mut answer = String::new();
    let mut bytes = 0;
    let mut sse = false;
    loop {
        data.clear();
        let got = stream
            .read_line(&mut data)
            .map_err(|_| "无法读取模型返回的数据")?;
        if got == 0 {
            break;
        }
        bytes += got as u64;
        if bytes > LIMIT {
            return Err("回复超过 4 MB，请缩短提问".into());
        }
        let line = data.trim();
        let Some(payload) = line.strip_prefix("data:") else {
            if !sse && !line.starts_with([':', '#']) && !line.starts_with("event:") {
                plain.push_str(&data)
            }
            continue;
        };
        sse = true;
        let payload = payload.trim();
        if payload == "[DONE]" {
            finished = true;
            break;
        }
        if payload.is_empty() {
            continue;
        }
        let value: serde_json::Value =
            serde_json::from_str(payload).map_err(|_| "模型返回了无效的流式数据")?;
        if let Some(err) = value["error"]["message"].as_str() {
            return Err(format!("服务返回错误 · {err}"));
        }
        let choice = &value["choices"][0];
        reply.collect(choice)?;
        finished |= matches!(
            choice["finish_reason"].as_str(),
            Some("tool_calls" | "stop")
        );
        if let Some(delta) = choice["delta"]["content"]
            .as_str()
            .or_else(|| choice["message"]["content"].as_str())
        {
            answer.push_str(delta);
            update(delta)
        }
    }
    if !sse {
        let value: serde_json::Value =
            serde_json::from_str(plain.trim()).map_err(|_| "服务未返回有效的 OpenAI 兼容响应")?;
        if let Some(err) = value["error"]["message"]
            .as_str()
            .or_else(|| value["message"].as_str())
        {
            return Err(format!("服务返回错误 · {err}"));
        }
        reply.collect(&value["choices"][0])?;
        answer = value["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_string();
    }
    if answer.is_empty() && reply.calls.is_empty() {
        return Err("模型没有返回文本或工具调用".into());
    }
    if !reply.calls.is_empty() && sse && !finished {
        return Err("工具调用中断，未执行".into());
    }
    let mut seen = std::collections::HashSet::new();
    for c in &reply.calls {
        if c.id.is_empty()
            || c.name.is_empty()
            || !seen.insert(&c.id)
            || !serde_json::from_str::<Value>(&c.args).is_ok_and(|v| v.is_object())
        {
            return Err("工具参数或编号无效，未执行".into());
        }
    }
    reply.text = answer;
    Ok(reply)
}
pub fn complete(
    url: String,
    key: String,
    body: String,
    stop: &AtomicBool,
    update: impl Fn(&str) + Send,
) -> Result<Reply, String> {
    if !url::Url::parse(&url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
        || key.contains(['\r', '\n'])
    {
        return Err("请检查服务地址和密钥格式".into());
    }
    if stop.load(Ordering::Relaxed) {
        return Err("已停止生成".into());
    }
    let dir = tempfile::Builder::new()
        .prefix("gxboard-chat-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let headers = dir.path().join("headers");
    let input = dir.path().join("input");
    let response_headers = dir.path().join("http");
    let mut header = String::from("Content-Type: application/json\r\n");
    if !key.is_empty() {
        header.push_str(&format!("Authorization: Bearer {key}\r\n"))
    }
    std::fs::write(&headers, header).map_err(|e| e.to_string())?;
    std::fs::write(&input, body).map_err(|e| e.to_string())?;
    let mut child = Command::new("curl.exe")
        .creation_flags(0x08000000)
        .args([
            "--disable",
            "--globoff",
            "--silent",
            "--no-buffer",
            "--max-time",
            "90",
            "--proto",
            "=http,https",
            "--noproxy",
            "localhost,127.0.0.1,::1",
        ])
        .arg("--header")
        .arg(format!("@{}", headers.display()))
        .arg("--dump-header")
        .arg(&response_headers)
        .arg("--data-binary")
        .arg(format!("@{}", input.display()))
        .arg("--url")
        .arg(&url)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().expect("piped curl stdout");
    // A server can pause between events. Monitoring the child separately keeps Stop responsive.
    thread::scope(|scope| {
        let reader = scope.spawn(move || read_reply(stdout, update));
        let mut interrupted = false;
        let mut reader_finished = false;
        while let Ok(None) = child.try_wait() {
            interrupted = stop.load(Ordering::Relaxed);
            reader_finished = reader.is_finished();
            if interrupted || reader_finished {
                let _ = child.kill();
                break;
            }
            thread::sleep(Duration::from_millis(30));
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        let response = reader.join().map_err(|_| "读取模型响应失败")?;
        if interrupted || stop.load(Ordering::Relaxed) {
            return Err("已停止生成".into());
        }
        let code = std::fs::read_to_string(response_headers)
            .ok()
            .and_then(|text| {
                text.lines()
                    .rev()
                    .find(|line| line.starts_with("HTTP/"))
                    .and_then(|line| line.split_whitespace().nth(1)?.parse::<u16>().ok())
            });
        if let Some(n) = code.filter(|n| *n >= 300) {
            let hint = match n {
                401 | 403 => "请检查密钥和模型访问权限",
                404 => "请检查服务地址和模型名称",
                429 => "限流或余额不足",
                500.. => "上游服务异常",
                _ => "请检查接口路径、请求参数及服务兼容性",
            };
            let detail = response.err().unwrap_or_default();
            return Err(format!("HTTP {n} · {hint} · {detail}"));
        }
        if !reader_finished && !status.success() {
            return Err(format!("连接模型失败，请检查地址与网络 ({status})"));
        }
        response
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stream_merges_calls_by_index_and_keeps_continuation() {
        let input = r#"data: {"choices":[{"delta":{"reasoning_content":"context","tool_calls":[{"index":0,"id":"a","function":{"name":"res","arguments":"{\"input\":"}},{"index":1,"id":"b","function":{"name":"services","arguments":"{}"}}]}}]}
data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"ources","arguments":"\"server\"}"}}]},"finish_reason":"tool_calls"}]}
data: [DONE]
"#;
        let r = read_reply(input.as_bytes(), |_| {}).unwrap();
        assert_eq!(r.calls.len(), 2);
        assert_eq!(r.calls[0].name, "resources");
        assert_eq!(r.calls[0].args, r#"{"input":"server"}"#);
        assert_eq!(r.message()["reasoning_content"], "context");
        assert_eq!(r.message()["tool_calls"][1]["id"], "b");
    }
    #[test]
    fn incomplete_or_unstructured_output_never_dispatches() {
        let frame = r#"data: {"choices":[{"delta":{"tool_calls":[{"id":"a","function":{"name":"services","arguments":"{}"}}]}}]}"#;
        assert!(read_reply(frame.as_bytes(), |_| {}).is_err());
        let invalid = r#"{"choices":[{"message":{"tool_calls":[{"id":"a","function":{"name":"query","arguments":"[]"}}]}}]}"#;
        assert!(read_reply(invalid.as_bytes(), |_| {}).is_err());
        let plain =
            r#"{"choices":[{"message":{"content":"{\"tool_calls\":[{\"name\":\"shell\"}]}"}}]}"#;
        assert!(
            read_reply(plain.as_bytes(), |_| {})
                .unwrap()
                .calls
                .is_empty()
        );
    }
    #[test]
    fn streaming_and_plain_responses() {
        let updates = std::cell::RefCell::new(Vec::new());
        let events = ": ping\r\n\r\ndata: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"示\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"例\"}}]}\n\ndata: [DONE]\n";
        assert_eq!(
            decode(events.as_bytes(), |s| updates
                .borrow_mut()
                .push(s.to_owned()))
            .unwrap(),
            "示例"
        );
        assert_eq!(*updates.borrow(), vec!["示", "例"]);
        let plain = r#"{"choices":[{"message":{"content":"ok"}}]}"#;
        assert_eq!(decode(plain.as_bytes(), |_| unreachable!()).unwrap(), "ok");
        assert_eq!(
            decode(br#"{"error":{"message":"no model"}}"#.as_slice(), |_| {}).unwrap_err(),
            "服务返回错误 · no model"
        );
        let fault = "data: {\"error\":{\"message\":\"no model\"}}\n\n";
        assert_eq!(
            decode(fault.as_bytes(), |_| unreachable!()).unwrap_err(),
            "服务返回错误 · no model"
        );
    }
    #[test]
    fn stop_interrupts_stalled_stream() {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/chat/completions", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut data = [0; 2048];
            assert!(socket.read(&mut data).unwrap() > 0);
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"first\"}}]}\n\n").unwrap();
            while let Ok(n) = socket.read(&mut data) {
                if n == 0 {
                    break;
                }
            }
        });
        let stop = AtomicBool::new(false);
        let result = request(url, String::new(), "{}".into(), &stop, |_| {
            stop.store(true, Ordering::Relaxed)
        });
        assert_eq!(result.unwrap_err(), "已停止生成");
        server.join().unwrap();
    }
    #[test]
    fn local_chat_request() {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap()
        );
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut req = BufReader::new(&socket);
            let mut line = String::new();
            while req.read_line(&mut line).unwrap() > 0 && !line.ends_with("\r\n\r\n") {}
            assert!(line.contains("Authorization: Bearer sample"));
            let mut body = [0; 2];
            req.read_exact(&mut body).unwrap();
            assert_eq!(&body, b"{}");
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\ndata: [DONE]\n\n").unwrap();
        });
        let r = request(
            url,
            "sample".into(),
            "{}".into(),
            &AtomicBool::new(false),
            |_| {},
        );
        assert_eq!(r.unwrap(), "hi");
        server.join().unwrap();
    }
}
