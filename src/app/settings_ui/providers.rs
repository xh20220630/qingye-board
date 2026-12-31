use super::*;
use crate::app::{acp, state::FeatureState, studio::mini};
use crate::store::{AiProfile, Settings};
use gpui_component::{Disableable, scroll::ScrollableElement};

mod directory;
pub(in crate::app) use directory::ProviderDirectory;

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
    f.settings.acp_tab = !s.ai_acp.is_empty();
    let profile = s
        .ai_profiles
        .iter()
        .find(|p| p.id == s.ai_active)
        .or_else(|| s.ai_profiles.first());
    f.settings.directory.open = profile.is_none();
    if let Some(profile) = profile {
        replace_form(f, profile.clone());
    }
}

fn replace_form(f: &mut FeatureState, profile: AiProfile) -> AiProfile {
    use std::mem::replace;
    AiProfile {
        id: replace(&mut f.settings.provider_id, profile.id),
        name: replace(&mut f.forms.ai_name, profile.name),
        base: replace(&mut f.forms.ai_base, profile.base),
        model: replace(&mut f.forms.ai_model, profile.model),
        key: replace(&mut f.forms.ai_key, profile.key),
    }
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

fn row() -> Div {
    div().flex().items_center().gap_2().min_w_0()
}
fn stack() -> Div {
    div().flex().flex_col().gap_3().min_w_0().w_full()
}
fn brand_badge(id: &str, label: &str) -> Div {
    let name = match id {
        "claude" | "api.anthropic.com" => "claude-code",
        "api.openai.com" => "codex",
        "opencode.ai" => "opencode",
        _ => id,
    };
    if let Some(asset) = crate::brand_assets::brand(name) {
        return crate::ui::workspace::brand_tile(32., asset.bg).child(
            svg()
                .size(px(20.))
                .data(asset.svg.as_bytes())
                .text_color(rgb(asset.fg)),
        );
    }
    let tile = ws::well(32.)
        .bg(inset_color())
        .border_color(border_soft())
        .text_color(fg_secondary())
        .font_weight(WEIGHT_SEMIBOLD);
    match id {
        "localhost" | "127.0.0.1" => tile.child(kit_icon("server", 17., fg_secondary())),
        "gemini" | "generativelanguage.googleapis.com" => {
            tile.child(kit_icon("sparkles", 17., tone(0)))
        }
        _ => tile.child(
            label
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string(),
        ),
    }
}

impl GxboardApp {
    fn edit_provider(&mut self, profile: AiProfile, cx: &mut Context<Self>) {
        let previous = replace_form(&mut self.features, profile);
        let ui = &mut self.features.settings;
        // 添加时暂存原编辑内容。新表单的密钥只来自本次选择，不复用原供应商的值。
        if ui.directory.open && !previous.id.is_empty() {
            ui.previous_profile = Some(previous);
        }
        ui.ai_epoch += 1;
        ui.message.clear();
        ui.models.clear();
        ui.ai_remove = false;
        ui.directory.open = false;
        self.features.forms.ai_model_filter.clear();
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
        ui.previous_profile = None;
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
            .or_else(|| self.state.settings.ai_profiles.first())
            .cloned()
            .unwrap_or_default();
        self.edit_provider(next, cx);
        if self.state.settings.ai_profiles.is_empty() {
            self.show_provider_directory(cx);
        }
        self.persist();
        self.features.settings.message = self
            .save_error
            .clone()
            .unwrap_or_else(|| "已删除供应商".into());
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

    pub(super) fn render_settings_ai(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let ui = &self.features.settings;
        let s = &self.state.settings;
        let active = if let Some(agent) = acp::agent(&s.ai_acp) {
            format!("ACP · {}", agent.name)
        } else if s.ai_configured {
            format!("{} · {}", s.ai_provider, s.ai_model)
        } else {
            "尚未启用".into()
        };
        // 两种来源共享分段控件。切换时仍清理旧提示并推进请求代次，防止过期响应覆盖新面板。
        let sources = [("API 供应商", "cloud"), ("本地 ACP", "terminal")]
            .into_iter()
            .enumerate()
            .map(|(index, (label, glyph))| {
                let selected = index == usize::from(ui.acp_tab);
                let ink = if selected { accent_ink() } else { fg_muted() };
                gpui_component::tab::Tab::new().aria_label(label).child(
                    row()
                        .gap(px(6.))
                        .text_color(ink)
                        .child(kit_icon(glyph, 16., ink))
                        .child(label),
                )
            });
        let tabs = row().child(
            div()
                .w(px(240.))
                .flex_none()
                .child(crate::app::section_tabs(
                    "ai-provider-source",
                    usize::from(ui.acp_tab),
                    sources,
                    cx,
                    |app, index, cx| {
                        let ui = &mut app.features.settings;
                        ui.message.clear();
                        ui.ai_epoch += 1;
                        ui.ai_remove = false;
                        ui.scroll.set_offset(Default::default());
                        if index == 1 {
                            ui.acp_tab = true;
                            app.scan_agents(cx)
                        } else {
                            app.open_api_tab(cx)
                        }
                    },
                )),
        );
        stack()
            .flex_none()
            .text_size(px(13.))
            .child(
                self.setting_anchor(
                    "provider",
                    tabs.child(
                        row()
                            .flex_1()
                            .justify_end()
                            .gap(px(6.))
                            .when(s.ai_configured || !s.ai_acp.is_empty(), |s| {
                                s.child(kit_icon("circle-check", 14., success_color()).flex_none())
                            })
                            .child(muted(active).min_w_0().truncate()),
                    ),
                ),
            )
            .child(rule())
            .child(if ui.acp_tab {
                self.agent_panel(cx)
            } else if ui.directory.open {
                self.provider_directory(window, cx)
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
                .child(brand_badge(agent.id, agent.name))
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
                        "通过 npm 安装{description} {} 到 qingye_board 用户目录",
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

    fn saved_providers(&self, cx: &mut Context<Self>) -> Div {
        let ui = &self.features.settings;
        let s = &self.state.settings;
        let header = row()
            .child(caption("我的供应商"))
            .child(ws::count(s.ai_profiles.len()))
            .child(div().flex_1())
            .child(self.icon_action(
                "add-api",
                "plus",
                "添加供应商",
                false,
                cx,
                Self::show_provider_directory,
            ));
        let mut list = div()
            .max_h(px(182.))
            .flex()
            .flex_col()
            .gap_1()
            .when(s.ai_profiles.len() > 3, |s| s.occlude());
        for (i, p) in s.ai_profiles.iter().enumerate() {
            let id = p.id.clone();
            let active = s.ai_acp.is_empty() && s.ai_active == p.id;
            let selected = ui.provider_id == p.id;
            let host = url::Url::parse(&p.base)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_default();
            list = list.child(
                // 左边线标记正在编辑的配置，实际启用状态仍由右侧徽标单独表示。
                ws::item(("api-profile", i), selected)
                    .h(px(53.))
                    .child(brand_badge(&host, &p.name))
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
        stack()
            .child(header)
            .child(list.overflow_y_scrollbar().id("saved-providers"))
    }

    fn provider_panel(&self, cx: &mut Context<Self>) -> Div {
        let ui = &self.features.settings;
        let f = &self.features.forms;
        let new = ui.provider_id.is_empty();
        let mut panel = stack().when(!new, |s| s.child(self.saved_providers(cx)));
        let header = if new {
            row()
                .child(caption("添加供应商"))
                .child(muted("OpenAI Chat Completions"))
                .child(div().flex_1())
                .child(self.icon_action(
                    "change-provider",
                    "arrow-left",
                    "更换供应商",
                    false,
                    cx,
                    Self::show_provider_directory,
                ))
        } else {
            row()
                .child(caption("编辑 API 配置"))
                .child(div().flex_1())
                .child(muted("OpenAI Chat Completions"))
        };
        panel = panel.child(header);
        panel = panel
            .child(
                row()
                    .flex_wrap()
                    .gap_3()
                    .child(div().min_w(px(150.)).flex_1().child(self.settings_field(
                        "供应商名称",
                        InputId::AiName,
                        "例如团队网关",
                        cx,
                    )))
                    .child(div().min_w(px(240.)).flex_1().flex_grow(2.).child(
                        self.settings_field(
                            "API Base URL",
                            InputId::AiBase,
                            "https://api.example.com/v1",
                            cx,
                        ),
                    )),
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
                        self.icon_action(
                            "models-fetch",
                            "list",
                            "获取模型",
                            false,
                            cx,
                            Self::settings_fetch_models,
                        )
                        .h(px(crate::ui::form::HEIGHT)),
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
                        .flex()
                        .flex_col()
                        .max_h(px(160.))
                        .when(filtered.len() > 5, |s| s.occlude())
                        .when(filtered.is_empty(), |s| {
                            s.child(muted("没有匹配的模型").p_2())
                        })
                        .children(filtered.into_iter().map(|(i, model)| {
                            let model = model.clone();
                            ws::item(("ai-model", i), model == f.ai_model)
                                .h(px(32.))
                                .text_size(px(13.))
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
                        }))
                        .overflow_y_scrollbar()
                        .id("ai-models"),
                )
        }
        panel.child(
            row()
                .flex_wrap()
                .when(new, |s| {
                    s.child(self.icon_action(
                        "cancel-new-provider",
                        "x",
                        "取消",
                        false,
                        cx,
                        Self::cancel_add_provider,
                    ))
                })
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
                            self.icon_action(
                                "confirm-profile-delete",
                                "trash",
                                "确认删除",
                                false,
                                cx,
                                Self::remove_provider,
                            )
                            .text_color(danger_text()),
                        )
                        .child(self.icon_action(
                            "cancel-profile-delete",
                            "x",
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
                .child(self.icon_action(
                    "settings-test-ai",
                    "plug",
                    "测试连接",
                    false,
                    cx,
                    Self::settings_test_ai,
                ))
                .child(self.icon_action(
                    "settings-save-ai",
                    "check",
                    "保存并启用",
                    true,
                    cx,
                    Self::save_provider,
                )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{AiProfile, FeatureState, Settings, init_providers, valid_base};

    #[test]
    fn starts_with_picker_or_restores_a_saved_profile_without_enabling_it() {
        let mut settings = Settings::default();
        let mut features = FeatureState::default();
        init_providers(&mut settings, &mut features);
        assert!(features.settings.directory.open);
        settings.ai_profiles.push(AiProfile {
            id: "saved".into(),
            name: "本地服务".into(),
            base: "http://localhost:11434/v1".into(),
            ..Default::default()
        });
        init_providers(&mut settings, &mut features);
        assert!(!features.settings.directory.open);
        assert_eq!(features.settings.provider_id, "saved");
        assert_eq!(features.forms.ai_base, settings.ai_profiles[0].base);
        assert!(settings.ai_active.is_empty());
        assert!(!settings.ai_configured);
    }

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
