use super::{API_METHODS, actions};
use crate::{
    net::{self, HttpResponse},
    store::ApiStep,
};
use rquickjs::{CatchResultExt, Context, Promise, Runtime};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(in crate::app) struct Run {
    pub response: HttpResponse,
    pub tests: usize,
    pub problems: Vec<String>,
    pub log: String,
    pub origin: String,
    pub sent: Option<ApiStep>,
}

#[derive(Deserialize)]
struct Output {
    environment: BTreeMap<String, String>,
    logs: Vec<String>,
    tests: Vec<Check>,
    request: Request,
}
#[derive(Deserialize)]
struct Request {
    url: String,
    method: String,
    headers: String,
    body: String,
}
#[derive(Deserialize)]
struct Check {
    name: String,
    ok: bool,
    reason: String,
}

fn evaluate(
    code: &str,
    step: &ApiStep,
    env: &str,
    res: Option<&HttpResponse>,
) -> Result<Output, String> {
    if code.len() > 128 * 1024 {
        return Err("脚本超过 128 KB".into());
    }
    let environment = env
        .lines()
        .filter_map(|s| s.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect::<BTreeMap<_, _>>();
    let input=json!({"code":code,"environment":environment,"request":{"url":step.url,"method":step.method,"headers":step.headers,"body":step.body},
        "response":res.map(|r|json!({"body":r.body,"status":r.status,"headers":r.headers,"elapsed":r.elapsed_ms}))}).to_string();
    if input.len() > 8 * 1024 * 1024 {
        return Err("脚本上下文超过 8 MB".into());
    }
    let rt = Runtime::new().map_err(|e| e.to_string())?;
    rt.set_memory_limit(48 * 1024 * 1024);
    rt.set_max_stack_size(384 * 1024);
    let deadline = Instant::now() + Duration::from_millis(850);
    rt.set_interrupt_handler(Some(Box::new(move || Instant::now() > deadline)));
    let context = Context::full(&rt).map_err(|e| e.to_string())?;
    let raw = context.with(|ctx| -> Result<String, String> {
        ctx.globals()
            .set("__gxInput", input)
            .map_err(|e| e.to_string())?;
        let p: Promise = ctx
            .eval(include_str!("sandbox.js"))
            .catch(&ctx)
            .map_err(|e| e.to_string())?;
        p.finish::<String>().catch(&ctx).map_err(|e| {
            if Instant::now() >= deadline {
                "脚本执行超时".into()
            } else {
                e.to_string()
            }
        })
    })?;
    if raw.len() > 8 * 1024 * 1024 {
        return Err("脚本输出超过 8 MB".into());
    }
    serde_json::from_str(&raw).map_err(|e| format!("脚本输出格式不正确 {e}"))
}

impl Run {
    fn phase(
        &mut self,
        code: &str,
        step: &mut ApiStep,
        env: &mut String,
        before: bool,
    ) -> Result<(), String> {
        if code.trim().is_empty() {
            return Ok(());
        }
        let phase = if before { "请求前" } else { "响应后" };
        let mut legacy = String::new();
        let mut js = String::new();
        for line in code.lines() {
            let clean = line.trim();
            if clean.starts_with('#') {
                continue;
            }
            let low = clean.to_ascii_lowercase();
            if !before && (low.starts_with("status ") || low.starts_with("body contains ")) {
                legacy.push_str(clean);
                legacy.push('\n')
            } else {
                js.push_str(line);
                js.push('\n')
            }
        }
        if !legacy.is_empty() {
            match actions::assertions(&legacy, &self.response) {
                Ok(n) => {
                    self.tests += n;
                    self.log.push_str(&format!("✓ 通过 {n} 条文本断言\n"));
                }
                Err(errors) => self.problems.extend(errors),
            }
        }
        if js.trim().is_empty() {
            return Ok(());
        }
        let out = evaluate(&js, step, env, (!before).then_some(&self.response))
            .map_err(|e| format!("{phase}脚本 · {}", e.chars().take(450).collect::<String>()))?;
        if before {
            step.method = out.request.method.to_ascii_uppercase();
            step.headers = out.request.headers;
            step.url = out.request.url;
            step.body = out.request.body;
        }
        let mut next = vec![];
        for (k, v) in out.environment {
            if k.is_empty() || k.contains(['=', '\n', '\r']) || v.contains(['\n', '\r']) {
                return Err("无效环境变量".into());
            }
            next.push(format!("{k}={v}"));
        }
        *env = next.join("\n");
        for item in out.logs {
            self.log.push_str(&format!("[{phase}] {item}\n"))
        }
        for check in out.tests {
            self.tests += 1;
            if check.ok {
                self.log.push_str(&format!("✓ {}\n", check.name))
            } else {
                self.problems
                    .push(format!("{} · {}", check.name, check.reason))
            }
        }
        Ok(())
    }
    pub fn summary(&self) -> String {
        if let Some(e) = &self.response.error {
            return e.chars().take(400).collect();
        }
        if !self.problems.is_empty() {
            return self.problems.join(" · ").chars().take(500).collect();
        }
        format!("通过 {} 条断言", self.tests)
    }
    pub fn ok(&self) -> bool {
        self.response.error.is_none() && self.problems.is_empty()
    }
}
pub(super) fn resolve(step: &mut ApiStep, env: &str) -> Result<url::Url, String> {
    for field in [&mut step.url, &mut step.headers, &mut step.body] {
        *field = actions::replace_vars(field, env)
    }
    if !API_METHODS.contains(&step.method.as_str()) {
        return Err("不支持的请求方法".into());
    }
    let url = url::Url::parse(&step.url).map_err(|_| "无效 URL，请检查环境变量")?;
    if !matches!(url.scheme(), "http" | "https") || step.url.contains("{{") {
        return Err("请填写有效的 HTTP 地址并检查环境变量".into());
    }
    Ok(url)
}

pub(super) fn attach_cookie(
    step: &mut ApiStep,
    url: &url::Url,
    jar: &std::collections::HashMap<String, String>,
) {
    if let Some(v) = jar.get(&url.origin().ascii_serialization())
        && !step
            .headers
            .lines()
            .any(|h| h.to_ascii_lowercase().starts_with("cookie:"))
    {
        step.headers.push_str(&format!("\nCookie: {v}"))
    }
}
pub(in crate::app) fn execute(
    base: &ApiStep,
    env: &mut String,
    follow: bool,
    cookies: Option<&std::collections::HashMap<String, String>>,
    suite: bool,
) -> Run {
    let mut step = base.clone();
    let mut run = Run::default();
    let mut vars = env.clone();
    let expected_origin = url::Url::parse(&actions::replace_vars(&step.url, env))
        .ok()
        .map(|u| u.origin());
    let pre = if base.scripts_disabled {
        ""
    } else {
        &base.pre_script
    };
    let prepared = run
        .phase(pre, &mut step, &mut vars, true)
        .and_then(|_| resolve(&mut step, &vars));
    let url = match prepared {
        Ok(u) => u,
        Err(e) => {
            run.response.error = Some(e);
            return run;
        }
    };
    if !run.problems.is_empty() {
        run.response.error = Some(format!("前置断言失败 · {}", run.summary()));
        return run;
    }
    if !pre.trim().is_empty() && expected_origin.is_none_or(|o| o != url.origin()) {
        run.response.error = Some("前置脚本不能改变请求来源，请直接修改地址栏或环境变量".into());
        return run;
    }
    run.origin = url.origin().ascii_serialization();
    if let Some(jar) = cookies {
        attach_cookie(&mut step, &url, jar)
    }
    if !suite {
        run.sent = Some(step.clone())
    } else {
        run.sent = Some(ApiStep {
            url: step.url.clone(),
            method: step.method.clone(),
            ..Default::default()
        })
    }
    run.response = net::request_bytes(
        &step.method,
        &step.url,
        &step.headers,
        step.body.as_bytes(),
        if step.timeout_secs == 0 {
            30
        } else {
            step.timeout_secs
        },
        follow,
    );
    if run.response.error.is_some() {
        return run;
    }
    if !base.scripts_disabled
        && let Err(error) = run.phase(&base.post_script, &mut step, &mut vars, false)
    {
        run.problems.push(error)
    }
    if suite {
        if !crate::app::api_suite_ui::status_matches(&step.expect_status, run.response.status) {
            run.problems.push(format!(
                "状态码不符，预期 {}，实际 {}",
                if step.expect_status.trim().is_empty() {
                    "200–399"
                } else {
                    step.expect_status.trim()
                },
                run.response.status.unwrap_or_default()
            ))
        }
        if !step.expect_body.is_empty() && !run.response.body.contains(step.expect_body.trim()) {
            run.problems.push("响应体不包含预期内容".into())
        }
    }
    if run.ok() {
        *env = vars
    }
    for item in &run.problems {
        run.log.push_str(&format!("✗ {item}\n"))
    }
    run
}

pub(in crate::app) fn run_suite(
    steps: &[ApiStep],
    env: &str,
    skip: impl Fn(&str) -> bool,
) -> (bool, String) {
    let mut variables = env.to_owned();
    let mut log = String::new();
    let mut ok = true;
    for (i, step) in steps.iter().enumerate() {
        if skip(&step.id) {
            log.push_str("未运行\n");
            continue;
        }
        let run = execute(step, &mut variables, true, None, true);
        ok &= run.ok();
        let path = super::review::target(run.sent.as_ref().unwrap_or(step));
        log.push_str(&format!(
            "{}. {} {} · {} · {} · {} ms · {}\n",
            i + 1,
            if run.ok() { "PASS" } else { "FAIL" },
            step.name.replace(['\r', '\n'], " "),
            path,
            run.response
                .status
                .map_or("无响应".into(), |v| format!("HTTP {v}")),
            run.response.elapsed_ms,
            run.summary().replace(['\r', '\n'], " ")
        ));
    }
    (ok, log)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suite_passes_values_and_keeps_failed_steps_isolated() {
        let srv = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", srv.server_addr());
        let server =
            std::thread::spawn(move || {
                for (i, path) in ["/issue", "/users/42", "/check", "/disabled"]
                    .iter()
                    .enumerate()
                {
                    let mut req = srv.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
                    assert_eq!(req.url(), *path);
                    if i == 1 {
                        assert_eq!(req.method(), &tiny_http::Method::Post);
                        let data: serde_json::Value =
                            serde_json::from_reader(req.as_reader()).unwrap();
                        assert_eq!(data["message"], "数据库");
                    }
                    req.respond(
                        tiny_http::Response::from_string(r#"{"id":42}"#)
                            .with_status_code(if i == 1 { 201 } else { 200 }),
                    )
                    .unwrap();
                }
            });
        let step = |path: &str| ApiStep {
            url: format!("{url}/{path}"),
            method: "GET".into(),
            ..Default::default()
        };
        let mut issue = step("issue");
        issue.post_script = "pm.environment.set('id',pm.response.json().id)".into();
        let mut create = step("users/{{id}}");
        create.pre_script =
            "pm.request.method='POST';pm.request.body.update({message:'数据库'});".into();
        create.post_script = "pm.test('新增成功',()=>pm.response.to.have.status(201))".into();
        let (ok, log) = run_suite(&[issue, create], "", |_| false);
        assert!(ok, "{log}");
        assert!(log.contains("201"));
        let mut bad = step("check");
        bad.post_script =
            "pm.environment.set('name','bad');pm.test('fail',()=>pm.expect(false).to.be.true)"
                .into();
        let mut env = "name=unchanged".to_string();
        assert!(!execute(&bad, &mut env, false, None, false).ok());
        assert_eq!(env, "name=unchanged");
        let mut disabled = step("disabled");
        disabled.pre_script = "throw new Error('disabled')".into();
        disabled.post_script = disabled.pre_script.clone();
        disabled.scripts_disabled = true;
        assert!(execute(&disabled, &mut env, false, None, false).ok());
        server.join().unwrap();
        let mut denied = step("deny");
        denied.pre_script = "pm.request.url='http://127.0.0.1:1/'".into();
        assert!(
            execute(&denied, &mut env, false, None, false)
                .summary()
                .contains("来源")
        );
        denied.pre_script = "pm.test('阻止请求',()=>{throw new Error('stop')})".into();
        assert!(
            execute(&denied, &mut env, false, None, false)
                .summary()
                .contains("阻止请求")
        );
    }
    #[test]
    fn js_pipeline_over_real_http() {
        use std::io::{Read, Write};
        let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/items", srv.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut c, _) = srv.accept().unwrap();
            c.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
            let mut buf = [0u8; 8192];
            let n = c.read(&mut buf).unwrap();
            let request = String::from_utf8_lossy(&buf[..n]);
            assert!(request.contains("X-Run: 42"));
            assert!(request.contains("/items?q=42"));
            c.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 12\r\nConnection: close\r\n\r\n{\"value\":42}").unwrap();
        });
        let step=ApiStep{
            method:"GET".into(),url,
            pre_script:r#"const n=await Promise.resolve(6*7); pm.environment.set('q',n);pm.request.url+='?q={{q}}';pm.request.headers.upsert({key:'X-Run',value:n})"#.into(),
            post_script:r#"pm.test('status',()=>pm.response.to.have.status(200));pm.test('json',async()=>{const obj=pm.response.json();pm.expect(obj).to.deep.equal({value:42});pm.environment.set("next",obj.value+1)});console.log("finished");"#.into(),
            ..Default::default()
        };
        let mut env = String::new();
        let run = execute(&step, &mut env, true, None, true);
        assert!(run.ok(), "{}", run.summary());
        assert_eq!(run.tests, 2);
        assert!(run.log.contains("finished"));
        assert!(env.contains("next=43"));
        server.join().unwrap();
    }
    #[test]
    fn limited_js_and_legacy_assertions() {
        let step = ApiStep::default();
        assert!(evaluate("for(;;){}", &step, "", None).is_err());
        assert!(evaluate("require('fs')", &step, "", None).is_err());
        assert!(evaluate("return process.env", &step, "", None).is_err());
        let mut run = Run::default();
        run.response.status = Some(200);
        run.phase(
            "status 200\npm.test('broken',()=>pm.expect(2).to.equal(3))",
            &mut step.clone(),
            &mut String::new(),
            false,
        )
        .unwrap();
        assert_eq!(run.tests, 2);
        assert!(run.summary().contains("broken"));
    }
}
