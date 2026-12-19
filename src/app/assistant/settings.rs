use super::*;
use std::path::PathBuf;
pub(super) fn global() -> Resource {
    Resource::new(0, "global", "", "全局")
}
pub(super) fn path(r: &Resource) -> PathBuf {
    let mut p = PersistentState::store_dir().join("instructions");
    if r.kind != "global" {
        p.push(KEYS[r.page]);
        if !r.id.is_empty() {
            p.push(digest(&format!("{}:{}", r.kind, r.id)))
        }
    }
    p.join("AGENTS.md")
}
pub(super) fn probe(url: String, key: String, model: String) -> Result<bool, String> {
    let mut last = String::new();
    for stream in [true, false] {
        let mut body = json!({"model":model,"stream":stream,"messages":[{"role":"user","content":"Call capability_check exactly once with {} and wait. After receiving its result, reply OK."}],"tools":[{"type":"function","function":{"name":"capability_check","description":"Local capability test","parameters":{"type":"object","properties":{},"additionalProperties":false}}}]});
        let mut test = || -> Result<(), String> {
            let stop = AtomicBool::new(false);
            let r =
                crate::chat::complete(url.clone(), key.clone(), body.to_string(), &stop, |_| {})?;
            if r.calls.len() != 1
                || r.calls[0].name != "capability_check"
                || serde_json::from_str::<Value>(&r.calls[0].args).ok() != Some(json!({}))
            {
                return Err("未返回指定的结构化调用".into());
            }
            let messages = body["messages"].as_array_mut().unwrap();
            messages.push(r.message());
            messages.push(tool_response(&r.calls[0].id, "OK"));
            let done =
                crate::chat::complete(url.clone(), key.clone(), body.to_string(), &stop, |_| {})?;
            if done.calls.is_empty() && !done.text.trim().is_empty() {
                Ok(())
            } else {
                Err("模型未完成工具结果回传".into())
            }
        };
        match test() {
            Ok(()) => return Ok(!stream),
            Err(e) => last = e,
        }
    }
    Err(last)
}

impl GxboardApp {
    pub(in crate::app) fn probe_model(&mut self, cx: &mut Context<Self>) {
        if self.features.assistant.checking || self.features.assistant.task.is_some() {
            return;
        }
        let endpoint = self.endpoint();
        let key_generation = self.features.assistant.generation;
        let url = self.chat_url();
        let key = self.state.settings.ai_api_key.clone();
        let model = self.state.settings.ai_model.clone();
        self.features.assistant.checking = true;
        self.features.assistant.probe = "正在验证工具调用与结果回传…".into();
        self.state.assistant.verified.clear();
        cx.notify();
        let future = cx.background_spawn(async move { probe(url, key, model) });
        cx.spawn(async move |this, cx| {
            let outcome = future.await;
            let _ = this.update(cx, |app, cx| {
                app.features.assistant.checking = false;
                if app.endpoint() != endpoint || key_generation != app.features.assistant.generation
                {
                    app.features.assistant.probe.clear();
                    app.probe_model(cx);
                    cx.notify();
                    return;
                }
                app.features.assistant.probe = match outcome {
                    Ok(plain) => {
                        app.state.assistant.verified = endpoint;
                        app.state.assistant.plain = plain;
                        if plain {
                            "支持工具调用 · 非流式".into()
                        } else {
                            "支持工具调用 · 流式".into()
                        }
                    }
                    Err(e) => {
                        app.state.assistant.plain = false;
                        format!("验证未通过，暂用对话 · {}", clip(&redact(&e), 120))
                    }
                };
                app.persist();
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn open_ai_settings(&mut self, cx: &mut Context<Self>) {
        self.features.home.panel = false;
        self.features.assistant.menu = "";
        self.visit_page(8, cx);
        self.settings_open_section(3, cx)
    }
    pub(super) fn edit_rules(&mut self, scope: Resource, cx: &mut Context<Self>) {
        let text = std::fs::read_to_string(path(&scope)).unwrap_or_default();
        self.features.forms.instruction_text = text;
        self.features.assistant.scope = Some(scope);
        self.features.assistant.menu = "rules";
        self.features.active_input = Some(InputId::InstructionText);
        cx.notify()
    }
    pub(super) fn rules_editor(&self, cx: &mut Context<Self>) -> Div {
        let Some(r) = self.features.assistant.scope.as_ref() else {
            return div();
        };
        let file = path(r);
        let open = file.clone();
        let title = if r.kind == "global" {
            "全局指令".into()
        } else {
            format!("指令 · {}", r.display())
        };
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .w_full()
            .child(div().font_weight(WEIGHT_MEDIUM).child(title))
            .child(self.input_box(
                InputId::InstructionText,
                "记录偏好或工作约定。指令不能授予操作权限。",
                cx,
            ))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(fg_muted())
                    .child("按全局、模块、资源顺序加载。仅填写可发给模型的内容，下一次任务生效。"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(
                        self.action("rule-file", "打开文件", false, cx, move |a, cx| {
                            let result =
                                std::fs::create_dir_all(open.parent().unwrap()).and_then(|_| {
                                    std::fs::OpenOptions::new()
                                        .append(true)
                                        .create(true)
                                        .open(&open)
                                });
                            match result {
                                Ok(_) => cx.open_with_system(&open),
                                Err(e) => a.set_toast(e.to_string(), cx),
                            }
                        }),
                    )
                    .child(div().flex_1())
                    .child(self.action("rule-close", "取消", false, cx, |a, cx| {
                        a.features.assistant.menu = "";
                        a.features.assistant.scope = None;
                        cx.notify()
                    }))
                    .child(self.action("rule-save", "保存", true, cx, move |a, cx| {
                        let data = &a.features.forms.instruction_text;
                        if data.chars().count() > 2400 {
                            a.set_toast("每层指令最多 2400 个字符", cx);
                            return;
                        }
                        match std::fs::create_dir_all(file.parent().unwrap())
                            .and_then(|_| std::fs::write(&file, data))
                        {
                            Ok(()) => {
                                a.features.assistant.menu = "";
                                a.features.assistant.scope = None;
                                a.set_toast("指令已保存", cx)
                            }
                            Err(e) => a.set_toast(e.to_string(), cx),
                        }
                    })),
            )
    }
    pub(super) fn mode_picker(&self, cx: &mut Context<Self>) -> Div {
        let mut view = div().flex().flex_col().gap(px(4.)).w_full();
        for (i, m) in [Mode::ReadOnly, Mode::Ask, Mode::Auto]
            .into_iter()
            .enumerate()
        {
            let chosen = m == self.state.assistant.mode;
            view = view.child(
                div()
                    .id(format!("permission-{i}"))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(8.))
                    .px(px(10.))
                    .py(px(8.))
                    .cursor_pointer()
                    .when(chosen, |s| s.bg(primary_soft()))
                    .hover(|s| s.bg(picked_color()))
                    .child(kit_icon(
                        if chosen { "circle-check" } else { "circle" },
                        16.,
                        if chosen { accent_color() } else { fg_muted() },
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap(px(3.))
                            .child(m.label())
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(fg_muted())
                                    .child(m.desc()),
                            ),
                    )
                    .on_click(cx.listener(move |a, _, _, cx| {
                        if a.features.assistant.task.is_some() {
                            a.set_toast("请先停止或完成当前任务", cx);
                            return;
                        }
                        a.state.assistant.mode = m;
                        a.features.assistant.menu = "";
                        a.persist();
                        a.set_toast(format!("{} · 将持续生效", m.label()), cx)
                    })),
            )
        }
        view.child(
            div()
                .px(px(10.))
                .text_size(px(11.))
                .text_color(fg_muted())
                .child("选择后持续生效，敏感内容另行授权。"),
        )
    }
    pub(in crate::app) fn assistant_settings(&self, cx: &mut Context<Self>) -> Div {
        let ai = &self.features.assistant;
        let status = if ai.probe.is_empty() {
            if self.granted() {
                "已验证工具调用"
            } else {
                "尚未验证 · 仅对话"
            }
        } else {
            &ai.probe
        };
        let count = self.state.assistant.grants.len();
        div().flex().flex_col().gap(px(12.)).py(px(12.)).border_t_1().border_color(border_soft())
            .child(div().font_weight(WEIGHT_MEDIUM).child("系统操作"))
            .child(div().flex().items_center().gap(px(10.)).child(self.action("probe-tools","检测已保存模型",false,cx,|a,cx|a.probe_model(cx)))
                .child(div().flex_1().text_size(px(12.)).text_color(fg_secondary()).child(status.to_string())))
            .child(div().text_size(px(12.)).text_color(fg_muted()).child("保存后用测试函数验证 Function Calling。更换地址会清空密钥，历史消息按服务地址与模型隔离。"))
            .child(self.mode_picker(cx))
            .children(self.state.assistant.rules.iter().enumerate().map(|(i,(key,title))|{
                let k=key.clone();
                div().flex().gap(px(8.)).items_center().child(div().flex_1().text_size(px(12.)).child(title.clone())).child(self.action(format!("revoke-{i}"),"撤销",false,cx,move|a,cx|{a.state.assistant.rules.remove(&k);a.persist();cx.notify()}))
            }))
            .child(div().flex().flex_wrap().gap(px(8.))
                .child(self.action("reset-consent",format!("撤销长期数据授权（{count}）"),false,cx,|a,cx|{a.state.assistant.grants.clear();a.persist();a.set_toast("已撤销全部数据授权",cx)}))
                .child(self.action("global-md","编辑全局指令",false,cx,|a,cx|a.edit_rules(global(),cx))))
            .child(div().text_size(px(12.)).text_color(fg_secondary()).child("在各工作区的助手菜单中可编辑模块指令与资源指令。"))
            .when(ai.menu=="rules"&&!self.features.home.panel,|s|s.child(self.rules_editor(cx)))
    }
}
