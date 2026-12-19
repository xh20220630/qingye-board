use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};

pub(super) fn replace_vars(text: &str, env: &str) -> String {
    if env.is_empty() || !text.contains("{{") {
        return text.to_owned();
    }
    let vars = env
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect::<std::collections::HashMap<_, _>>();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((head, next)) = rest.split_once("{{") {
        let Some((key, tail)) = next.split_once("}}") else {
            break;
        };
        out.push_str(head);
        if let Some(value) = vars.get(key.trim()) {
            if out.len() + value.len() > 8 * 1024 * 1024 {
                return text.to_string();
            }
            out.push_str(value);
        } else {
            out.push_str("{{");
            out.push_str(key);
            out.push_str("}}");
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

fn parse_message(message: &str) -> Result<ApiStep, String> {
    let content = message.replace("\r\n", "\n");
    let (head, body) = content.split_once("\n\n").unwrap_or((&content, ""));
    let mut lines = head.lines();
    let first = lines.next().ok_or("请求内容为空")?;
    let mut request = first.split_whitespace();
    let method = request.next().ok_or("缺少方法")?.to_uppercase();
    if !API_METHODS.contains(&method.as_str()) {
        return Err("请求方法无效".into());
    }
    let target = request.next().ok_or("缺少请求路径")?;
    let mut host = None;
    let mut headers = Vec::new();
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            match key.to_ascii_lowercase().as_str() {
                "host" => host = Some(value.trim()),
                "content-length" | "transfer-encoding" | "connection" => {}
                _ => headers.push(line),
            }
        }
    }
    let url = if target.starts_with('/') {
        format!("https://{}{target}", host.ok_or("缺少 Host")?)
    } else {
        target.to_owned()
    };
    Ok(ApiStep {
        method,
        url,
        headers: headers.join("\n"),
        body: body.into(),
        ..Default::default()
    })
}

pub(super) fn assertions(
    script: &str,
    result: &crate::net::HttpResponse,
) -> Result<usize, Vec<String>> {
    let mut errors = Vec::new();
    let mut total = 0;
    for line in script
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let rule = line.to_ascii_lowercase();
        if let Some(status) = rule.strip_prefix("status ") {
            if !crate::app::api_suite_ui::status_matches(status.trim(), result.status) {
                errors.push(format!(
                    "status {} ≠ {status}",
                    result.status.unwrap_or_default()
                ))
            }
        } else if rule.starts_with("body contains ") {
            let text = line[14..].trim();
            if !result.body.contains(text) {
                errors.push(format!("body 不含 {text}"))
            }
        } else {
            errors.push(format!("未识别的断言 {line}"))
        }
        total += 1;
    }
    if errors.is_empty() {
        Ok(total)
    } else {
        Err(errors)
    }
}

impl GxboardApp {
    pub(in crate::app) fn api_request_step_from_forms(&self) -> Result<ApiStep, String> {
        let api = &self.features.api;
        let wb = &api.workbench;
        let d = wb.current();
        let f = &self.features.forms;
        let expand = |s: &str| replace_vars(s, &wb.env);
        let method = API_METHODS[api.method_idx].to_string();
        let mut url =
            url::Url::parse(expand(f.api_url.trim()).trim()).map_err(|_| "请输入请求 URL")?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err("请输入 HTTP 或 HTTPS URL".into());
        }
        for p in d.pairs[0]
            .iter()
            .filter(|p| p.enabled && !p.key.trim().is_empty())
        {
            let (k, v) = (expand(p.key.trim()), expand(&p.value));
            if d.options[3] && v.is_empty() {
                url.query_pairs_mut().append_key_only(&k);
            } else {
                url.query_pairs_mut().append_pair(&k, &v);
            }
        }
        let mut headers = d.headers();
        let credential = match d.auth {
            1 => format!(
                "Authorization: Basic {}",
                STANDARD.encode(format!("{}:{}", expand(&d.user), expand(&d.password)))
            ),
            2 => format!("Authorization: Bearer {}", expand(&d.password)),
            3 => {
                if d.user.is_empty() || d.user.contains(['\r', '\n', ':']) {
                    return Err("请输入合法的 API Key 名".into());
                }
                format!("{}: {}", expand(&d.user), expand(&d.password))
            }
            _ => String::new(),
        };
        if credential.contains(['\r', '\n']) {
            return Err("授权内容不能含换行符".into());
        }
        if !credential.is_empty() {
            headers.push('\n');
            headers.push_str(&credential)
        }
        let mut content_type = match d.body_kind {
            1 => "application/json",
            2 => "text/plain",
            3 => "application/xml",
            6 => "application/x-www-form-urlencoded",
            _ => "",
        }
        .to_string();
        let body = match d.body_kind {
            0 => String::new(),
            5 => {
                let boundary = format!("----GXboard{}", uuid::Uuid::new_v4().simple());
                content_type = format!("multipart/form-data; boundary={boundary}");
                let mut data = String::new();
                for p in d.pairs[2].iter().filter(|p| p.enabled && !p.key.is_empty()) {
                    let name = expand(&p.key).replace(['"', '\n', '\r'], "_");
                    data.push_str(&format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{}\r\n",expand(&p.value)));
                }
                format!("{data}--{boundary}--\r\n")
            }
            6 => {
                let mut data = url::form_urlencoded::Serializer::new(String::new());
                for p in d.pairs[2].iter().filter(|p| p.enabled && !p.key.is_empty()) {
                    data.append_pair(&expand(&p.key), &expand(&p.value));
                }
                data.finish()
            }
            _ => f.api_body.clone(),
        };
        if !content_type.is_empty()
            && !headers
                .lines()
                .any(|l| l.to_ascii_lowercase().starts_with("content-type:"))
        {
            headers.push_str(&format!("\nContent-Type: {content_type}"))
        }
        let timeout_secs = d
            .timeout
            .parse::<u64>()
            .ok()
            .filter(|t| (1..=300000).contains(t))
            .ok_or("超时请填写 1–300000 毫秒")?
            .div_ceil(1000);
        let (expect_status, expect_body) = d.script_fields();
        let name = if d.name.trim().is_empty() || d.name == "未命名" {
            url.path().to_owned()
        } else {
            d.name.clone()
        };
        Ok(ApiStep {
            timeout_secs,
            id: uuid::Uuid::new_v4().to_string(),
            name,
            url: if f.api_url.contains("{{") {
                let mut raw = f.api_url.trim().to_string();
                if let Some(query) = url.query() {
                    let skip = url::Url::parse(&expand(f.api_url.trim()))
                        .ok()
                        .and_then(|u| u.query().map(|q| q.len()))
                        .unwrap_or(0);
                    if query.len() > skip {
                        raw.push(if raw.contains('?') { '&' } else { '?' });
                        raw.push_str(query[skip..].trim_start_matches('&'));
                    }
                }
                raw
            } else {
                url.to_string()
            },
            pre_script: d.before.clone(),
            post_script: d.script.clone(),
            scripts_disabled: !d.options[0],
            method,
            headers: headers.trim().to_owned(),
            body,
            expect_status,
            expect_body,
        })
    }

    pub(in crate::app) fn send_api_request(&mut self, cx: &mut Context<Self>) {
        if self.features.api.sending {
            return;
        }
        if self
            .features
            .forms
            .api_url
            .trim_start()
            .starts_with("curl ")
        {
            match parse_curl(&self.features.forms.api_url) {
                Ok(step) => self.load_request(&step, cx),
                Err(e) => {
                    self.set_toast(e, cx);
                    return;
                }
            }
        }
        let step = match self.api_request_step_from_forms() {
            Ok(step) => step,
            Err(e) => {
                self.set_toast(e, cx);
                return;
            }
        };
        let api = &mut self.features.api;
        let d = api.workbench.current();
        let [_, history, cookies, _, _, follow] = d.options;
        let mut vars = api.workbench.env.clone();
        let jar = cookies.then(|| api.workbench.cookies.clone());
        if history {
            api.history.push(step.clone());
            if api.history.len() > 100 {
                api.history.remove(0);
            }
        }
        api.workbench.current_mut().script_log.clear();
        api.workbench.dialog = None;
        api.workbench.collapsed = false;
        api.workbench.show_search = false;
        api.workbench.search.clear();
        api.workbench.response_tab = 1;
        api.workbench.view = 0;
        api.sending = true;
        api.status = None;
        api.elapsed_ms = None;
        api.error = None;
        api.response_headers.clear();
        api.response_body.clear();
        self.features.active_input = None;
        cx.notify();
        let task = cx.background_spawn(async move {
            let run = runtime::execute(&step, &mut vars, follow, jar.as_ref(), false);
            (run, vars)
        });
        cx.spawn(async move |this, cx| {
            let (run, vars) = task.await;
            let _ = this.update(cx, |app, cx| {
                let api = &mut app.features.api;
                let ok = run.ok();
                let summary = run.summary();
                let result = run.response;
                let origin = run.origin;
                if ok {
                    api.workbench.env = vars;
                }
                api.workbench.current_mut().script_log = run.log;
                if cookies
                    && result
                        .headers
                        .lines()
                        .filter(|h| h.starts_with("HTTP/"))
                        .count()
                        == 1
                {
                    let values = result
                        .headers
                        .lines()
                        .filter_map(|line| {
                            let (key, data) = line.split_once(':')?;
                            if !key.eq_ignore_ascii_case("set-cookie") {
                                return None;
                            }
                            let raw = data.trim().split(';').next()?;
                            if raw.contains(['\r', '\n']) {
                                return None;
                            }
                            Some(raw)
                        })
                        .collect::<Vec<_>>()
                        .join("; ");
                    if !values.is_empty() {
                        api.workbench.cookies.insert(origin, values);
                    }
                }
                api.sending = false;
                api.status = result.status;
                api.elapsed_ms = Some(result.elapsed_ms);
                api.response_headers = result.headers;
                api.response_body = result.body;
                api.error = result.error;
                if api.error.is_none() && (!ok || run.tests > 0) {
                    if !ok {
                        api.workbench.response_tab = 4;
                    }
                    app.set_toast(summary.chars().take(108).collect::<String>(), cx);
                }
                cx.notify()
            });
        })
        .detach()
    }

    pub(in crate::app) fn load_request(&mut self, step: &ApiStep, cx: &mut Context<Self>) {
        if self.features.api.sending {
            self.set_toast("等待请求完成", cx);
            return;
        }
        let mut d = Draft {
            name: if step.name.is_empty() {
                "未命名".into()
            } else {
                step.name.clone()
            },
            method: API_METHODS
                .iter()
                .position(|m| *m == step.method)
                .unwrap_or(0),
            url: step.url.clone(),
            body: step.body.clone(),
            timeout: (step.timeout_secs.max(1) * 1000).to_string(),
            ..Default::default()
        };
        if step.timeout_secs == 0 {
            d.timeout = "30000".into()
        }
        d.set_headers(&step.headers);
        if !step.body.is_empty() {
            d.body_kind = if serde_json::from_str::<serde_json::Value>(&step.body).is_ok() {
                1
            } else {
                4
            };
            d.tab = 2;
        }
        d.options[0] = !step.scripts_disabled;
        d.before = step.pre_script.clone();
        d.script = step.post_script.clone();
        if d.script.is_empty() {
            if !step.expect_status.is_empty() {
                d.script = format!("status {}\n", step.expect_status)
            }
            if !step.expect_body.is_empty() {
                d.script
                    .push_str(&format!("body contains {}", step.expect_body))
            }
        }
        self.features.api.tab = 1;
        let wb = &mut self.features.api.workbench;
        *wb.current_mut() = d;
        let index = wb.selected;
        self.restore_api(index, cx);
    }

    pub(super) fn api_more(&mut self, item: &'static str, cx: &mut Context<Self>) {
        let mut data = String::new();
        match item {
            "下载响应" => {
                if self.features.api.status.is_some() {
                    self.save_file(
                        "response.txt",
                        self.features.api.response_body.as_bytes().to_vec(),
                        cx,
                    )
                } else {
                    self.set_toast("尚未收到响应", cx)
                }
                return;
            }
            "重置" => {
                self.load_request(&ApiStep::default(), cx);
                return;
            }
            "清除" => {
                let api = &mut self.features.api;
                api.status = None;
                api.elapsed_ms = None;
                api.error = None;
                api.response_headers.clear();
                api.response_body.clear();
                return;
            }
            "添加接口测试" => {
                self.features.api.tab = 2;
                return;
            }
            "保存" | "生成测试用例" => {
                if self.save_case(cx) && item == "生成测试用例" {
                    self.features.api.tab = 3;
                }
                return;
            }
            "导出 cURL" | "生成代码" => match self.api_request_step_from_forms() {
                Ok(step) => {
                    data = if item == "导出 cURL" {
                        curl_text(&step)
                    } else {
                        let entries = step
                            .headers
                            .lines()
                            .filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim(), v.trim())))
                            .collect::<std::collections::BTreeMap<_, _>>();
                        let mut obj = serde_json::json!({"method":step.method,"headers":entries});
                        if !step.body.is_empty() {
                            obj["body"] = step.body.into();
                        }
                        format!(
                            "fetch({:?}, {})",
                            step.url,
                            serde_json::to_string_pretty(&obj).unwrap_or_default()
                        )
                    }
                }
                Err(e) => {
                    self.set_toast(e, cx);
                    return;
                }
            },
            "我的集合" => {
                self.features.api.workbench.cases_tab = 3;
                self.features.api.tab = 3;
                return;
            }
            "环境变量" => data = self.features.api.workbench.env.clone(),
            "管理 Cookie" => {
                data = self
                    .features
                    .api
                    .workbench
                    .cookies
                    .iter()
                    .map(|(k, v)| format!("{k}\t{v}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            "请求历史" => self.features.api.history_visible = true,
            _ => {}
        }
        self.features.api.workbench.data = data;
        self.features.api.workbench.dialog = Some(item);
    }

    pub(super) fn api_dialog(&self, label: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let popup = div()
            .id("api-popup")
            .absolute()
            .occlude()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(5.))
            .rounded(px(8.))
            .bg(surface_color())
            .border_1()
            .border_color(border())
            .shadow_md()
            .text_size(px(13.))
            .text_color(fg_color());
        let inner = {
            let history = label == "请求历史";
            popup
                .w(px(560.))
                .p(px(16.))
                .gap(px(10.))
                .top(px(55.))
                .left(relative(0.05))
                .max_w(relative(0.9))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().font_weight(WEIGHT_SEMIBOLD).child(label))
                        .child(
                            self.action("api-close-dialog", "关闭", false, cx, |app, cx| {
                                app.features.api.workbench.dialog = None;
                                cx.notify()
                            }),
                        ),
                )
                .when(history, |s| {
                    s.child(
                        div()
                            .id("api-history-items")
                            .flex()
                            .flex_col()
                            .h(px(290.))
                            .overflow_y_scroll()
                            .when(self.features.api.history.is_empty(), |s| {
                                s.items_center()
                                    .child(
                                        crate::app::studio::illustration(2).w(px(128.)).h(px(80.)),
                                    )
                                    .child("暂无请求历史")
                            })
                            .children(self.features.api.history.iter().enumerate().rev().map(
                                |(i, step)| {
                                    let step = step.clone();
                                    self.action(
                                        format!("open-request-{i}"),
                                        format!("{}  {}", step.method, step.url),
                                        false,
                                        cx,
                                        move |app, cx| app.library_request(&step, None, cx),
                                    )
                                },
                            )),
                    )
                })
                .when(!history, |s| {
                    s.child(self.api_field(
                        Cell::Data,
                        match label {
                            "导入报文" => "粘贴 HTTP 请求报文",
                            "导入 cURL" => "粘贴 cURL 命令",
                            "环境变量" => "每行一项，格式 name=value，在请求中使用 {{name}}",
                            "管理 Cookie" => "来源与 Cookie 之间使用制表符分隔",
                            _ => "请求内容",
                        },
                        cx,
                    ))
                    .child(self.action(
                        "api-modal-confirm",
                        if matches!(label, "导出 cURL" | "生成代码") {
                            "复制"
                        } else {
                            "确定"
                        },
                        true,
                        cx,
                        move |app, cx| {
                            let wb = &mut app.features.api.workbench;
                            let data = wb.data.clone();
                            wb.dialog = None;
                            match label {
                                "导入报文" | "导入 cURL" => {
                                    let step = if label == "导入报文" {
                                        parse_message(&data)
                                    } else {
                                        parse_curl(&data)
                                    };
                                    match step {
                                        Ok(s) => app.load_request(&s, cx),
                                        Err(e) => {
                                            app.features.api.workbench.dialog = Some(label);
                                            app.set_toast(e, cx)
                                        }
                                    }
                                }
                                "环境变量" => wb.env = data,
                                "管理 Cookie" => {
                                    wb.cookies = data
                                        .lines()
                                        .filter_map(|l| {
                                            l.split_once('\t')
                                                .map(|(k, v)| (k.to_string(), v.to_string()))
                                        })
                                        .collect()
                                }
                                _ => cx.write_to_clipboard(ClipboardItem::new_string(data)),
                            }
                            cx.notify()
                        },
                    ))
                })
        };
        div()
            .absolute()
            .size_full()
            .child(
                div()
                    .id("dismiss-api-menu")
                    .absolute()
                    .size_full()
                    .occlude()
                    .bg(rgba(0x00000044))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.features.api.workbench.dialog = None;
                        cx.notify()
                    })),
            )
            .child(inner.with_animation(
                "http-menu",
                crate::app::studio::ease(140, !self.state.settings.reduced_motion),
                |s, t| s.opacity(t),
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{assertions, parse_message, replace_vars};
    #[test]
    fn imports_raw_http_and_supports_script_assertions() {
        let step = parse_message(
            "POST /echo HTTP/1.1\r\nHost: example.org\r\nContent-Length: 2\r\n\r\nok",
        )
        .unwrap();
        assert_eq!(step.url, "https://example.org/echo");
        assert_eq!(step.body, "ok");
        let result = crate::net::HttpResponse {
            status: Some(200),
            body: "hello world".into(),
            ..Default::default()
        };
        assert_eq!(
            assertions("status 200\nbody contains world", &result).unwrap(),
            2
        );
        assert!(assertions("status 403", &result).is_err());
        assert_eq!(
            replace_vars("{{host}}/api", "host=http://localhost"),
            "http://localhost/api"
        )
    }
}
