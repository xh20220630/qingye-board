use super::*;
use crate::app::{acp, state::FeatureState, studio::mini};
use crate::store::{AiProfile, Settings};
use gpui_component::Disableable;
use std::{os::windows::process::CommandExt, process::Command};

const PRESETS: &[(&str, &str, &str)] = &[
    ("DeepSeek", "https://api.deepseek.com", "deepseek-flash"),
    ("OpenAI", "https://api.openai.com/v1", "gpt-5.4"),
    (
        "Claude",
        "https://api.anthropic.com/v1",
        "claude-sonnet-4-6",
    ),
    (
        "OpenCode",
        "https://opencode.ai/inference/openai/v1",
        "deepseek-v4.1-flash",
    ),
    ("OpenRouter", "https://openrouter.ai/api/v1", ""),
    (
        "Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        "",
    ),
    ("Kimi", "https://api.moonshot.ai/v1", ""),
    ("智谱", "https://open.bigmodel.cn/api/paas/v4", ""),
    ("Ollama", "http://localhost:11434/v1", ""),
    ("自定义", "", ""),
];

pub(in crate::app) fn init_providers(s: &mut Settings, f: &mut FeatureState) {
    if s.ai_profiles.is_empty() && (s.ai_configured || !s.ai_api_key.is_empty()) {
        let name = PRESETS
            .iter()
            .find(|(_, base, _)| *base == s.ai_base_url.trim_end_matches('/'))
            .map_or("已有配置", |p| p.0);
        s.ai_active = "legacy".into();
        s.ai_provider = name.into();
        s.ai_profiles.push(AiProfile {
            id: s.ai_active.clone(),
            name: name.into(),
            base: s.ai_base_url.clone(),
            model: s.ai_model.clone(),
            key: s.ai_api_key.clone(),
        });
    }
    f.settings.provider_id = s.ai_active.clone();
    f.settings.acp_tab = !s.ai_acp.is_empty();
    f.forms.ai_name = s
        .ai_profiles
        .iter()
        .find(|p| p.id == s.ai_active)
        .map_or_else(|| "DeepSeek".into(), |p| p.name.clone());
}

fn valid_base(base: &str) -> bool {
    url::Url::parse(base.trim()).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
    })
}

fn directory() -> Result<Vec<(String, String)>, String> {
    let result = Command::new("curl.exe")
        .creation_flags(0x08000000)
        .args([
            "--disable",
            "--fail",
            "--silent",
            "--max-time",
            "20",
            "--max-filesize",
            "20971520",
            "https://models.dev/api.json",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err("无法读取 Models.dev，请检查网络或使用内置预设".into());
    }
    let data: serde_json::Value =
        serde_json::from_slice(&result.stdout).map_err(|e| e.to_string())?;
    let mut list = data
        .as_object()
        .ok_or("目录格式异常")?
        .values()
        .filter_map(|p| {
            let base = p["api"].as_str()?;
            let name = p["name"].as_str()?;
            (p["npm"] == "@ai-sdk/openai-compatible"
                && valid_base(base)
                && base.starts_with("https://")
                && !base.contains(['{', '}', '$'])
                && !name.trim().is_empty())
            .then(|| (name.to_owned(), base.to_owned()))
        })
        .collect::<Vec<_>>();
    list.sort();
    list.dedup();
    Ok(list)
}

fn row() -> Div {
    div().flex().items_center().gap_2().min_w_0()
}
fn stack() -> Div {
    div().flex().flex_col().gap_3().min_w_0().w_full()
}
fn brand_badge(id: &str, index: usize) -> Div {
    let name = match id {
        "claude" | "api.anthropic.com" => "claude-code",
        "api.openai.com" => "codex",
        "opencode.ai" => "opencode",
        _ => id,
    };
    if let Some(asset) = crate::brand_assets::brand(name) {
        return div()
            .size(px(32.))
            .flex_none()
            .rounded(px(7.))
            .bg(rgb(asset.bg))
            .flex()
            .items_center()
            .justify_center()
            .child(
                svg()
                    .size(px(20.))
                    .data(asset.svg.as_bytes())
                    .text_color(rgb(asset.fg)),
            );
    }
    badge(
        match id {
            "localhost" | "127.0.0.1" => "server",
            "gemini" | "generativelanguage.googleapis.com" => "sparkles",
            _ => "cloud",
        },
        index,
    )
}

fn badge(glyph: &'static str, index: usize) -> Div {
    div()
        .size(px(31.))
        .flex_none()
        .rounded(px(6.))
        .bg(inset_color())
        .flex()
        .items_center()
        .justify_center()
        .child(kit_icon(glyph, 17., tone(index % 3)))
}

impl GxboardApp {
    fn edit_provider(&mut self, p: AiProfile, cx: &mut Context<Self>) {
        let ui = &mut self.features.settings;
        ui.ai_epoch += 1;
        ui.message.clear();
        ui.models.clear();
        ui.provider_id = p.id;
        ui.ai_remove = false;
        ui.directory.clear();
        let f = &mut self.features.forms;
        f.ai_provider_filter.clear();
        f.ai_model_filter.clear();
        f.ai_name = p.name;
        f.ai_base = p.base;
        f.ai_model = p.model;
        f.ai_key = p.key;
        cx.notify()
    }
    pub(super) fn begin_api_request(&mut self, cx: &mut Context<Self>) -> Option<u64> {
        let f = &self.features.forms;
        let ui = &mut self.features.settings;
        ui.ai_epoch += 1;
        if !valid_base(&f.ai_base) || f.ai_key.contains(['\r', '\n']) {
            ui.message = "请检查服务地址和密钥格式".into();
            cx.notify();
            return None;
        }
        Some(ui.ai_epoch)
    }
    fn save_provider(&mut self, cx: &mut Context<Self>) {
        if self.begin_api_request(cx).is_none() {
            return;
        }
        let f = &self.features.forms;
        if f.ai_name.trim().is_empty() || f.ai_model.trim().is_empty() {
            self.features.settings.message = "请填写供应商名称和模型".into();
            cx.notify();
            return;
        }
        if self.features.assistant.task.is_some() {
            self.set_toast("请先停止或完成当前任务", cx);
            return;
        }
        let ui = &mut self.features.settings;
        if ui.provider_id.is_empty() {
            ui.provider_id = uuid::Uuid::new_v4().to_string()
        }
        let p = AiProfile {
            id: ui.provider_id.clone(),
            name: f.ai_name.trim().to_owned(),
            base: f.ai_base.trim().trim_end_matches('/').into(),
            model: f.ai_model.trim().into(),
            key: f.ai_key.trim().into(),
        };
        let s = &mut self.state.settings;
        if let Some(old) = s.ai_profiles.iter_mut().find(|v| v.id == p.id) {
            *old = p.clone()
        } else {
            s.ai_profiles.push(p.clone())
        }
        s.ai_active = p.id;
        s.ai_acp.clear();
        s.ai_configured = true;
        s.ai_provider = p.name;
        s.ai_base_url = p.base;
        s.ai_model = p.model;
        s.ai_api_key = p.key;
        ui.ai_remove = false;
        self.reset_provider();
        self.persist();
        self.features.settings.message = self
            .save_error
            .clone()
            .unwrap_or_else(|| "已保存并启用，密钥由 Windows 加密保存".into());
        if self.save_error.is_none() {
            self.probe_model(cx)
        }
        cx.notify()
    }
    fn remove_provider(&mut self, cx: &mut Context<Self>) {
        if self.features.assistant.task.is_some() {
            self.set_toast("请先完成当前任务", cx);
            return;
        }
        let ui = &mut self.features.settings;
        if !ui.ai_remove {
            ui.ai_remove = true;
            cx.notify();
            return;
        }
        let s = &mut self.state.settings;
        s.ai_profiles.retain(|p| p.id != ui.provider_id);
        if s.ai_active == ui.provider_id {
            s.ai_active.clear();
            s.ai_provider.clear();
            s.ai_configured = false;
            s.ai_api_key.clear();
            s.ai_base_url.clear();
            s.ai_model.clear();
            if s.ai_acp.is_empty() {
                self.reset_provider()
            }
        }
        let next = self
            .state
            .settings
            .ai_profiles
            .iter()
            .find(|p| p.id == self.state.settings.ai_active)
            .cloned()
            .unwrap_or_default();
        self.edit_provider(next, cx);
        self.persist();
        self.features.settings.message = self
            .save_error
            .clone()
            .unwrap_or_else(|| "已删除供应商".into());
    }
    fn load_directory(&mut self, cx: &mut Context<Self>) {
        let ui = &mut self.features.settings;
        if ui.catalog_query {
            return;
        }
        if !ui.directory.is_empty() {
            ui.directory.clear();
            ui.message.clear();
            cx.notify();
            return;
        }
        ui.catalog_query = true;
        ui.ai_epoch += 1;
        let epoch = ui.ai_epoch;
        ui.message = "正在读取 Models.dev 兼容供应商目录…".into();
        cx.notify();
        let job = cx.background_spawn(async { directory() });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |app, cx| {
                let ui = &mut app.features.settings;
                ui.catalog_query = false;
                if ui.ai_epoch == epoch {
                    ui.message = match result {
                        Ok(list) => {
                            ui.directory = list;
                            format!("{} 个兼容端点 · 填写密钥前请核对域名", ui.directory.len())
                        }
                        Err(e) => e,
                    };
                }
                cx.notify()
            });
        })
        .detach()
    }

    pub(super) fn scan_agents(&mut self, cx: &mut Context<Self>) {
        let ui = &mut self.features.settings;
        if ui.scanning || ui.installing_agent.is_some() {
            return;
        }
        ui.scanning = true;
        ui.ai_epoch += 1;
        ui.message.clear();
        cx.notify();
        let job = cx.background_spawn(async { acp::scan() });
        cx.spawn(async move |this, cx| {
            let list = job.await;
            let _ = this.update(cx, |a, cx| {
                a.features.settings.scanning = false;
                a.features.settings.agents = list;
                cx.notify()
            });
        })
        .detach()
    }

    fn install_agent(&mut self, agent: acp::Agent, cx: &mut Context<Self>) {
        let ui = &mut self.features.settings;
        if ui.scanning || ui.installing_agent.is_some() {
            return;
        }
        ui.installing_agent = Some(agent.id);
        ui.agent_install_result = None;
        ui.message.clear();
        cx.notify();
        let job = cx.background_spawn(async move {
            let result = acp::install(agent);
            let agents = acp::scan();
            let found = agents
                .iter()
                .any(|d| d.agent.id == agent.id && d.bridge.is_some());
            let result = if found {
                Ok(())
            } else {
                result.and(Err("安装后未检测到启动文件，请重试".into()))
            };
            (agents, result)
        });
        cx.spawn(async move |this, cx| {
            let (agents, result) = job.await;
            let _ = this.update(cx, |app, cx| {
                let ui = &mut app.features.settings;
                ui.installing_agent = None;
                ui.agents = agents;
                ui.agent_install_result = Some((agent.id, result));
                cx.notify()
            });
        })
        .detach()
    }
    fn handshake(&mut self, agent: acp::Agent, enable: bool, cx: &mut Context<Self>) {
        let ui = &mut self.features.settings;
        ui.ai_epoch += 1;
        let epoch = ui.ai_epoch;
        ui.message = format!("正在连接 {}…", agent.name);
        cx.notify();
        let job = cx.background_spawn(async move {
            acp::run(
                agent.id,
                None,
                &std::sync::atomic::AtomicBool::new(false),
                |_| {},
            )
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |a, cx| {
                if a.features.settings.ai_epoch != epoch {
                    return;
                }
                a.features.settings.message = match result {
                    Err(e) => format!("{} · {e}", agent.name),
                    Ok(msg) if !enable => format!("{} · {msg}", agent.name),
                    Ok(_) if a.features.assistant.task.is_some() => "请先完成或停止当前任务".into(),
                    Ok(_) => {
                        a.state.settings.ai_acp = agent.id.into();
                        a.reset_provider();
                        a.persist();
                        a.save_error.clone().unwrap_or_else(|| {
                            format!("已启用 {} · 使用 CLI 的登录和默认模型", agent.name)
                        })
                    }
                };
                cx.notify()
            });
        })
        .detach()
    }

    pub(super) fn render_settings_ai(&self, cx: &mut Context<Self>) -> AnyElement {
        let ui = &self.features.settings;
        let s = &self.state.settings;
        let active = if let Some(agent) = acp::agent(&s.ai_acp) {
            format!("ACP · {}", agent.name)
        } else if s.ai_configured {
            format!("{} · {}", s.ai_provider, s.ai_model)
        } else {
            "尚未启用".into()
        };
        let mut tabs = row().flex_wrap();
        for (local, label, glyph) in [
            (false, "API 供应商", "cloud"),
            (true, "本地 ACP", "terminal"),
        ] {
            let selected = ui.acp_tab == local;
            tabs = tabs.child(
                div()
                    .id(format!("ai-tab-{local}"))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .h(px(35.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(selected, |s| s.bg(primary_soft()))
                    .hover(|s| s.bg(picked_color()))
                    .child(kit_icon(
                        glyph,
                        16.,
                        if selected { accent_color() } else { fg_muted() },
                    ))
                    .child(
                        div()
                            .font_weight(WEIGHT_MEDIUM)
                            .text_color(if selected {
                                accent_color()
                            } else {
                                fg_secondary()
                            })
                            .child(label),
                    )
                    .on_click(cx.listener(move |a, _, _, cx| {
                        let ui = &mut a.features.settings;
                        ui.acp_tab = local;
                        ui.message.clear();
                        ui.ai_epoch += 1;
                        ui.ai_remove = false;
                        if local {
                            a.scan_agents(cx)
                        }
                        cx.notify()
                    })),
            );
        }
        stack()
            .flex_none()
            .text_size(px(13.))
            .child(
                self.setting_anchor(
                    "provider",
                    tabs.child(div().flex_1())
                        .child(kit_icon(
                            "circle-check",
                            14.,
                            if s.ai_configured || !s.ai_acp.is_empty() {
                                success_color()
                            } else {
                                fg_muted()
                            },
                        ))
                        .child(muted(active).max_w(px(280.)).truncate()),
                ),
            )
            .child(rule())
            .child(if ui.acp_tab {
                self.agent_panel(cx)
            } else {
                self.provider_panel(cx)
            })
            .when(!ui.message.is_empty(), |s| {
                s.child(
                    row()
                        .p_2()
                        .bg(inset_color())
                        .rounded(px(5.))
                        .child(kit_icon("info", 15., fg_secondary()))
                        .child(muted(ui.message.clone()).flex_1()),
                )
            })
            .child(self.setting_anchor("tools", self.assistant_settings(cx)))
            .into_any_element()
    }
    fn agent_panel(&self, cx: &mut Context<Self>) -> Div {
        let ui = &self.features.settings;
        let mut panel = stack()
            .child(
                row()
                    .child(caption("本地代理"))
                    .child(div().flex_1())
                    .child(
                        self.action(
                            "scan-cli",
                            if ui.scanning {
                                "扫描中…"
                            } else {
                                "重新检测"
                            },
                            false,
                            cx,
                            Self::scan_agents,
                        )
                        .disabled(ui.scanning || ui.installing_agent.is_some())
                        .child(kit_icon("refresh-cw", 14., fg_secondary())),
                    ),
            )
            .child(muted(
                "使用本地 CLI 的账号与模型。消息可能由 CLI 转发到云端，首次使用请先在终端登录。",
            ));
        for (i, d) in ui.agents.iter().enumerate() {
            let agent = d.agent;
            let active = self.state.settings.ai_acp == agent.id;
            let installing = ui.installing_agent == Some(agent.id);
            let outcome = ui
                .agent_install_result
                .as_ref()
                .filter(|(id, _)| *id == agent.id)
                .map(|(_, result)| result);
            let failed = d.bridge.is_none() && matches!(outcome, Some(Err(_)));
            let status = if installing {
                format!("正在安装 {}，完成后自动检测…", agent.adapter)
            } else if let Some(path) = &d.bridge {
                format!("{}  {}", path.display(), agent.args.join(" "))
            } else if d.cli.is_some() {
                format!("已发现 {} · 缺少 {}", agent.id, agent.adapter)
            } else {
                format!("未发现 {}", agent.adapter)
            };
            let mut item = row()
                .flex_wrap()
                .p_3()
                .border_1()
                .rounded(px(7.))
                .border_color(if active {
                    primary_ring()
                } else {
                    border_soft()
                })
                .child(brand_badge(agent.id, i))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(146.))
                        .child(row().child(agent.name).when(active, |s| {
                            s.child(muted("使用中").text_color(success_text_color()))
                        }))
                        .child(muted(status).w_full().truncate())
                        .when(!installing, |s| match outcome {
                            Some(Err(reason)) if failed => {
                                s.child(muted(reason.clone()).text_color(danger_text()))
                            }
                            Some(Ok(())) if d.bridge.is_some() => s.child(
                                muted("安装完成 · 已检测到启动文件")
                                    .text_color(success_text_color()),
                            ),
                            _ => s,
                        }),
                );
            if active {
                item = item.child(self.action(
                    ("stop-acp", i),
                    if self.state.settings.ai_configured {
                        "切回 API"
                    } else {
                        "停用"
                    },
                    false,
                    cx,
                    |a, cx| {
                        if a.features.assistant.task.is_some() {
                            a.set_toast("请先完成或停止当前任务", cx);
                            return;
                        }
                        a.features.settings.ai_epoch += 1;
                        a.state.settings.ai_acp.clear();
                        a.reset_provider();
                        a.persist();
                        a.features.settings.message =
                            a.save_error.clone().unwrap_or_else(|| "已停用 ACP".into());
                        cx.notify()
                    },
                ))
            }
            if d.bridge.is_some() {
                item = item.child(self.action(
                    ("test-acp", i),
                    "测试握手",
                    false,
                    cx,
                    move |a, cx| a.handshake(agent, false, cx),
                ));
                if !active {
                    item = item.child(self.action(
                        ("use-acp", i),
                        "启用",
                        false,
                        cx,
                        move |a, cx| a.handshake(agent, true, cx),
                    ))
                }
            } else {
                let label = if installing {
                    "安装中…"
                } else if failed {
                    "重试安装"
                } else if agent.adapter == agent.id {
                    "安装 CLI"
                } else {
                    "一键安装"
                };
                let description = if agent.adapter == agent.id {
                    "CLI"
                } else {
                    "ACP 适配器"
                };
                item = item.child(
                    self.action(("install-acp", i), label, true, cx, move |a, cx| {
                        a.install_agent(agent, cx)
                    })
                    .disabled(ui.scanning || ui.installing_agent.is_some())
                    .tooltip(format!(
                        "通过 npm 安装{description} {} 到 GXboard 用户目录",
                        agent.package
                    ))
                    .child(kit_icon(
                        if installing { "refresh-cw" } else { "download" },
                        14.,
                        on_accent(),
                    )),
                );
            }
            panel = panel.child(item)
        }
        panel.child(muted("测试握手只创建会话，不发送对话。启用后，聊天与 SQL 生成、修复走 ACP。连续 Tab 补全仅适用于 API。"))
    }

    fn provider_panel(&self, cx: &mut Context<Self>) -> Div {
        let ui = &self.features.settings;
        let f = &self.features.forms;
        let s = &self.state.settings;
        let new = ui.provider_id.is_empty();
        let mut panel = stack().child(
            row()
                .child(caption("我的供应商"))
                .child(muted(s.ai_profiles.len().to_string()))
                .child(div().flex_1())
                .child(
                    self.action("add-api", "添加供应商", false, cx, |a, cx| {
                        a.edit_provider(AiProfile::default(), cx);
                        a.features.active_input = Some(InputId::AiName)
                    })
                    .child(kit_icon("plus", 14., fg_secondary())),
                ),
        );
        if !s.ai_profiles.is_empty() {
            let mut list = div()
                .id("saved-providers")
                .max_h(px(182.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_1();
            for (i, p) in s.ai_profiles.iter().enumerate() {
                let id = p.id.clone();
                let active = s.ai_acp.is_empty() && s.ai_active == p.id;
                let selected = ui.provider_id == p.id;
                let host = url::Url::parse(&p.base)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_string))
                    .unwrap_or_default();
                list = list.child(
                    row()
                        .id(("api-profile", i))
                        .flex_none()
                        .h(px(53.))
                        .px_2()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .when(selected, |s| s.bg(primary_soft()))
                        .hover(|s| s.bg(picked_color()))
                        .child(brand_badge(&host, i))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(WEIGHT_MEDIUM)
                                        .child(p.name.clone()),
                                )
                                .child(muted(format!("{host}  ·  {}", p.model)).truncate()),
                        )
                        .when(active, |s| {
                            s.child(muted("使用中").text_color(success_text_color()))
                        })
                        .child(kit_icon(
                            if selected { "pencil" } else { "chevron-right" },
                            14.,
                            fg_muted(),
                        ))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            if let Some(p) = a
                                .state
                                .settings
                                .ai_profiles
                                .iter()
                                .find(|p| p.id == id)
                                .cloned()
                            {
                                a.edit_provider(p, cx)
                            }
                        })),
                );
            }
            panel = panel.child(list)
        }
        panel = panel.child(
            row()
                .child(caption(if new {
                    "添加 API 配置"
                } else {
                    "编辑 API 配置"
                }))
                .child(div().flex_1())
                .child(muted("OpenAI Chat Completions")),
        );
        if new {
            let mut presets = row().flex_wrap();
            for (i, &(name, base, model)) in PRESETS.iter().enumerate() {
                presets = presets.child(self.action(
                    ("preset", i),
                    name,
                    f.ai_base == base,
                    cx,
                    move |a, cx| {
                        a.edit_provider(
                            AiProfile {
                                name: if base.is_empty() {
                                    String::new()
                                } else {
                                    name.into()
                                },
                                base: base.into(),
                                model: model.into(),
                                ..Default::default()
                            },
                            cx,
                        )
                    },
                ));
            }
            let catalog = self
                .action(
                    "provider-catalog",
                    if ui.directory.is_empty() {
                        "更多供应商"
                    } else {
                        "收起目录"
                    },
                    false,
                    cx,
                    Self::load_directory,
                )
                .child(kit_icon("globe", 14., fg_secondary()));
            panel = panel.child(presets.child(catalog)).child(muted(
                "Codex 和 Claude Code 请在「本地 ACP」中连接。这里使用 API 密钥，仅支持兼容模型。",
            ));
            if !ui.directory.is_empty() {
                let query = f.ai_provider_filter.trim().to_lowercase();
                let matches = ui
                    .directory
                    .iter()
                    .enumerate()
                    .filter(|(_, (name, base))| {
                        name.to_lowercase().contains(&query) || base.to_lowercase().contains(&query)
                    })
                    .collect::<Vec<_>>();
                panel = panel
                    .child(
                        row()
                            .child(div().flex_1().min_w_0().child(self.input_box(
                                InputId::AiProviderFilter,
                                "搜索供应商名称或域名",
                                cx,
                            )))
                            .child(muted(format!("Models.dev · {} 项", matches.len()))),
                    )
                    .child(
                        div()
                            .id("ai-directory")
                            .max_h(px(200.))
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(border_soft())
                            .rounded(px(5.))
                            .when(matches.is_empty(), |s| {
                                s.child(muted("没有匹配的供应商，可手动填写地址").p_2())
                            })
                            .children(matches.into_iter().map(|(i, (name, base))| {
                                let name = name.clone();
                                let base = base.clone();
                                row()
                                    .id(("directory-provider", i))
                                    .cursor_pointer()
                                    .h(px(32.))
                                    .px_2()
                                    .hover(|s| s.bg(primary_soft()))
                                    .child(div().w(px(155.)).truncate().child(name.clone()))
                                    .child(muted(base.clone()).flex_1().truncate())
                                    .on_click(cx.listener(move |a, _, _, cx| {
                                        a.edit_provider(
                                            AiProfile {
                                                name: name.clone(),
                                                base: base.clone(),
                                                ..Default::default()
                                            },
                                            cx,
                                        )
                                    }))
                            })),
                    )
            }
        }
        panel = panel
            .child(
                row()
                    .flex_wrap()
                    .child(div().min_w(px(150.)).flex_1().child(self.settings_field(
                        "供应商名称",
                        InputId::AiName,
                        "例如团队网关",
                        cx,
                    )))
                    .child(
                        div()
                            .min_w(px(240.))
                            .flex_grow(2.)
                            .child(self.settings_field(
                                "API Base URL",
                                InputId::AiBase,
                                "https://api.example.com/v1",
                                cx,
                            )),
                    ),
            )
            .child(self.settings_field(
                "API Key（选填）",
                InputId::AiKey,
                "本地服务可留空，更换地址会清空密钥",
                cx,
            ))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(self.settings_field(
                        "模型",
                        InputId::AiModel,
                        "填写模型 ID 或获取模型列表",
                        cx,
                    )))
                    .child(
                        self.action(
                            "models-fetch",
                            "获取模型",
                            false,
                            cx,
                            Self::settings_fetch_models,
                        )
                        .child(kit_icon("list", 14., fg_secondary())),
                    ),
            );
        if !ui.models.is_empty() {
            let query = f.ai_model_filter.trim().to_lowercase();
            let filtered = ui
                .models
                .iter()
                .enumerate()
                .filter(|(_, model)| model.to_lowercase().contains(&query))
                .collect::<Vec<_>>();
            panel = panel
                .child(self.input_box(InputId::AiModelFilter, "搜索可用模型", cx))
                .child(
                    div()
                        .id("ai-models")
                        .max_h(px(158.))
                        .overflow_y_scroll()
                        .when(filtered.is_empty(), |s| {
                            s.child(muted("没有匹配的模型").p_2())
                        })
                        .children(filtered.into_iter().map(|(i, model)| {
                            let model = model.clone();
                            row()
                                .id(("ai-model", i))
                                .cursor_pointer()
                                .h(px(30.))
                                .px_2()
                                .hover(|s| s.bg(primary_soft()))
                                .child(kit_icon(
                                    if model == f.ai_model {
                                        "circle-check"
                                    } else {
                                        "circle"
                                    },
                                    14.,
                                    fg_secondary(),
                                ))
                                .child(div().flex_1().truncate().child(model.clone()))
                                .on_click(cx.listener(move |a, _, _, cx| {
                                    a.features.forms.ai_model = model.clone();
                                    a.features.settings.models.clear();
                                    a.features.settings.message.clear();
                                    cx.notify()
                                }))
                        })),
                )
        }
        panel.child(
            row()
                .flex_wrap()
                .when(!new, |s| {
                    s.child(
                        mini("remove-profile", "trash", "删除此供应商").on_click(cx.listener(
                            |a, _, _, cx| {
                                a.features.settings.ai_remove = !a.features.settings.ai_remove;
                                cx.notify()
                            },
                        )),
                    )
                    .when(ui.ai_remove, |s| {
                        s.child(
                            self.action(
                                "confirm-profile-delete",
                                "确认删除",
                                false,
                                cx,
                                Self::remove_provider,
                            )
                            .text_color(danger_text()),
                        )
                        .child(self.action(
                            "cancel-profile-delete",
                            "取消",
                            false,
                            cx,
                            |a, cx| {
                                a.features.settings.ai_remove = false;
                                cx.notify()
                            },
                        ))
                    })
                })
                .child(div().flex_1())
                .child(
                    self.action(
                        "settings-test-ai",
                        "测试连接",
                        false,
                        cx,
                        Self::settings_test_ai,
                    )
                    .child(kit_icon("plug", 14., fg_secondary())),
                )
                .child(
                    self.action(
                        "settings-save-ai",
                        "保存并启用",
                        true,
                        cx,
                        Self::save_provider,
                    )
                    .child(kit_icon("check", 14., on_accent())),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{AiProfile, FeatureState, Settings, init_providers, valid_base};

    #[test]
    fn migrates_once_and_protects_each_profile() {
        let mut s:Settings=serde_json::from_str(r#"{"ai_configured":true,"ai_base_url":"https://example.org/v1","ai_model":"test","ai_api_key":"fake-key-one"}"#).unwrap();
        let mut f = FeatureState::default();
        init_providers(&mut s, &mut f);
        init_providers(&mut s, &mut f);
        assert_eq!(s.ai_profiles.len(), 1);
        assert_eq!(f.settings.provider_id, s.ai_profiles[0].id);
        s.ai_profiles.push(AiProfile {
            id: "two".into(),
            key: "fake-key-two".into(),
            ..Default::default()
        });
        let data = serde_json::to_string(&s).unwrap();
        assert!(!data.contains("fake-key"));
        let loaded: Settings = serde_json::from_str(&data).unwrap();
        assert_eq!(loaded.ai_profiles[0].key, "fake-key-one");
        assert_eq!(loaded.ai_profiles[1].key, "fake-key-two");
    }
    #[test]
    fn validate_endpoint() {
        assert!(valid_base("http://localhost:11434/v1"));
        assert!(valid_base("https://api.example.org/v1"));
        for address in [
            "file:///c:/",
            "https://key@example.org",
            "https://example.org/?key=a",
        ] {
            assert!(!valid_base(address))
        }
    }
}
