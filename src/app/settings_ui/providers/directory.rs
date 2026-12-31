use super::*;
use gpui_component::{
    input::{Enter, Escape, MoveDown, MoveUp},
    scroll::{Scrollbar, ScrollbarMode},
};
use std::{collections::HashSet, os::windows::process::CommandExt, process::Command};

const ROW_HEIGHT: f32 = 44.;

#[derive(Clone)]
struct Provider {
    name: String,
    base: String,
    model: &'static str,
}

fn presets() -> Vec<Provider> {
    PRESETS
        .iter()
        .map(|&(name, base, model)| Provider {
            name: name.into(),
            base: base.into(),
            model,
        })
        .collect()
}

fn directory() -> Result<Vec<Provider>, String> {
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
    parse_directory(&result.stdout)
}

fn parse_directory(bytes: &[u8]) -> Result<Vec<Provider>, String> {
    let data: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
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
            .then(|| {
                (
                    name.trim().to_owned(),
                    base.trim_end_matches('/').to_owned(),
                )
            })
        })
        .collect::<Vec<_>>();
    if list.is_empty() {
        return Err("未找到兼容接口".into());
    }
    list.sort_by_cached_key(|(name, _)| name.to_lowercase());
    let mut providers = presets();
    let mut seen: HashSet<_> = PRESETS.iter().map(|p| p.1.to_owned()).collect();
    for (name, base) in list {
        if seen.insert(base.clone()) {
            providers.push(Provider {
                name,
                base,
                model: "",
            });
        }
    }
    Ok(providers)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Idle,
    Loading,
    Ready,
    Failed,
}

pub(in crate::app) struct ProviderDirectory {
    pub(super) open: bool,
    providers: Vec<Provider>,
    status: Status,
    cursor: usize,
    scroll: UniformListScrollHandle,
}

impl Default for ProviderDirectory {
    fn default() -> Self {
        Self {
            open: false,
            providers: presets(),
            status: Status::Idle,
            cursor: 0,
            scroll: UniformListScrollHandle::new(),
        }
    }
}

impl ProviderDirectory {
    pub(in crate::app) fn reset_results(&mut self) {
        self.cursor = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn matches(&self, filter: &str) -> Vec<usize> {
        let query = filter.trim().to_lowercase();
        self.providers
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let alias = match p.name.as_str() {
                    "Claude" => "anthropic",
                    "Kimi" => "moonshot ai",
                    "智谱" => "zhipu ai",
                    "DeepSeek" => "深度求索",
                    _ => "",
                };
                (query.is_empty()
                    || p.name.to_lowercase().contains(&query)
                    || alias.contains(&query)
                    || p.base.to_lowercase().contains(&query))
                .then_some(i)
            })
            .collect()
    }
}

impl GxboardApp {
    pub(in crate::app::settings_ui) fn open_api_tab(&mut self, cx: &mut Context<Self>) {
        let ui = &mut self.features.settings;
        ui.acp_tab = false;
        if ui.directory.open {
            self.features.active_input = Some(InputId::AiProviderFilter);
            if ui.directory.status != Status::Ready {
                self.load_directory(cx);
            }
        }
    }

    pub(super) fn show_provider_directory(&mut self, cx: &mut Context<Self>) {
        let ui = &mut self.features.settings;
        ui.ai_epoch += 1;
        ui.ai_remove = false;
        ui.message.clear();
        ui.scroll.set_offset(Default::default());
        if !ui.provider_id.is_empty() {
            self.features.forms.ai_provider_filter.clear();
            ui.directory.reset_results();
        }
        ui.directory.open = true;
        self.open_api_tab(cx);
        cx.notify();
    }

    fn load_directory(&mut self, cx: &mut Context<Self>) {
        let catalog = &mut self.features.settings.directory;
        if catalog.status == Status::Loading {
            return;
        }
        catalog.status = Status::Loading;
        cx.notify();
        let job = cx.background_spawn(async { directory() });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |app, cx| {
                // 目录是独立的公开数据，切换表单后返回的结果只能更新缓存。
                let catalog = &mut app.features.settings.directory;
                match result {
                    Ok(providers) => {
                        if catalog.providers.len() > PRESETS.len() {
                            catalog.reset_results();
                        }
                        catalog.providers = providers;
                        catalog.status = Status::Ready;
                    }
                    Err(_) => catalog.status = Status::Failed,
                }
                cx.notify()
            });
        })
        .detach()
    }

    fn choose_provider(&mut self, provider: Option<&Provider>, cx: &mut Context<Self>) {
        let mut profile = AiProfile::default();
        let focus = if let Some(provider) = provider {
            profile.name = provider.name.clone();
            profile.base = provider.base.clone();
            profile.model = provider.model.into();
            InputId::AiKey
        } else {
            InputId::AiName
        };
        self.features.settings.scroll.set_offset(Default::default());
        self.edit_provider(profile, cx);
        self.features.active_input = Some(focus);
    }

    pub(super) fn cancel_add_provider(&mut self, cx: &mut Context<Self>) {
        let ui = &mut self.features.settings;
        ui.scroll.set_offset(Default::default());
        if let Some(previous) = ui.previous_profile.take() {
            self.edit_provider(previous, cx);
        } else if !ui.provider_id.is_empty() {
            ui.directory.open = false;
            cx.notify();
        } else {
            self.edit_provider(AiProfile::default(), cx);
            self.show_provider_directory(cx);
        }
    }

    fn move_provider(&mut self, down: bool, n: usize, cx: &mut Context<Self>) {
        let catalog = &mut self.features.settings.directory;
        if n > 0 {
            catalog.cursor = if down {
                (catalog.cursor + 1).min(n - 1)
            } else {
                catalog.cursor.saturating_sub(1)
            };
            catalog
                .scroll
                .scroll_to_item(catalog.cursor, ScrollStrategy::Nearest);
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn directory_row(&self, row: usize, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let directory = &self.features.settings.directory;
        // 刷新期间条目可能重排，点击必须使用用户看到的地址。
        let provider = directory.providers[index].clone();
        let address = provider.base.trim_start_matches("https://");
        let host = url::Url::parse(&provider.base)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_default();
        ws::item(("directory-provider", index), row == directory.cursor)
            .w_full()
            .h(px(ROW_HEIGHT))
            .pr(px(22.))
            .role(Role::Button)
            .aria_label(format!("{} · {address}", provider.name))
            .child(brand_badge(&host, &provider.name))
            .child(
                div()
                    .w(relative(0.32))
                    .min_w_0()
                    .truncate()
                    .font_weight(WEIGHT_MEDIUM)
                    .child(provider.name.clone()),
            )
            .child(muted(address.to_owned()).min_w_0().flex_1().truncate())
            .child(kit_icon("chevron-right", 15., fg_muted()).flex_none())
            .on_click(cx.listener(move |app, _, _, cx| {
                app.features.settings.directory.cursor = row;
                app.choose_provider(Some(&provider), cx);
            }))
    }

    pub(super) fn provider_directory(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let ui = &self.features.settings;
        let catalog = &ui.directory;
        let matches = catalog.matches(&self.features.forms.ai_provider_filter);
        let count = matches.len();
        let selected = matches
            .get(catalog.cursor)
            .map(|&i| catalog.providers[i].clone());
        let can_return = !ui.provider_id.is_empty() || ui.previous_profile.is_some();
        let mut header = row()
            .h(px(32.))
            .when(can_return, |s| {
                s.child(
                    mini("cancel-add-provider", "arrow-left", "返回我的供应商")
                        .on_click(cx.listener(|a, _, _, cx| a.cancel_add_provider(cx))),
                )
            })
            .child(caption("选择供应商"))
            .child(ws::count(count))
            .child(div().flex_1());
        if catalog.status == Status::Loading {
            header = header.child(crate::ui::Loading::inline("正在读取 Models.dev"));
        } else {
            let failed = catalog.status == Status::Failed;
            header = header
                .child(kit_icon(
                    if failed { "circle-alert" } else { "globe" },
                    14.,
                    fg_muted(),
                ))
                .child(muted(
                    if failed && catalog.providers.len() == PRESETS.len() {
                        "Models.dev 不可用，显示内置预设"
                    } else if failed {
                        "更新失败，显示上次的目录"
                    } else {
                        "Models.dev"
                    },
                ))
                .child(
                    mini("refresh-providers", "refresh-cw", "刷新供应商目录")
                        .on_click(cx.listener(|a, _, _, cx| a.load_directory(cx))),
                );
        }
        let search = div()
            .flex_1()
            .min_w_0()
            .capture_action(
                cx.listener(move |a, _: &MoveDown, _, cx| a.move_provider(true, count, cx)),
            )
            .capture_action(
                cx.listener(move |a, _: &MoveUp, _, cx| a.move_provider(false, count, cx)),
            )
            .capture_action(cx.listener(move |a, _: &Enter, _, cx| {
                if let Some(provider) = &selected {
                    a.choose_provider(Some(provider), cx);
                }
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(move |a, _: &Escape, _, cx| {
                if !a.features.forms.ai_provider_filter.is_empty() {
                    a.features.forms.ai_provider_filter.clear();
                    a.features.settings.directory.reset_results();
                    cx.notify();
                } else if can_return {
                    a.cancel_add_provider(cx);
                }
                cx.stop_propagation();
            }))
            .child(self.input_box(InputId::AiProviderFilter, "搜索供应商名称或域名", cx));
        let panel = stack()
            .child(header)
            .child(row().child(search).child(self.icon_action(
                "custom-provider",
                "plus",
                "自定义接口",
                false,
                cx,
                |app, cx| app.choose_provider(None, cx),
            )));

        // 预留设置标题、分段、目录工具栏和页边距，只展示完整的行。
        let capacity = ((self.frame(window).height - 248.) / ROW_HEIGHT)
            .floor()
            .clamp(3., 9.) as usize;
        let rows = if count == 0 { 2 } else { count.min(capacity) };
        // 外层设置页也可滚动。列表单独命中滚轮，搜索框和外层位置保持不动。
        let mut list = div()
            .relative()
            .w_full()
            .flex_none()
            .h(px(rows as f32 * ROW_HEIGHT + 2.))
            .border_1()
            .border_color(border_soft())
            .rounded(px(spacing().radius_lg))
            .overflow_hidden();
        if count == 0 {
            let hint = if catalog.status == Status::Loading {
                "正在查询更多供应商…"
            } else {
                "没有匹配的供应商，请换个关键词或选择「自定义接口」"
            };
            list = list
                .flex()
                .items_center()
                .justify_center()
                .child(muted(hint));
        } else {
            list = list
                .when(count > rows, |s| s.occlude())
                .child(
                    uniform_list(
                        "ai-directory",
                        count,
                        cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|row| app.directory_row(row, matches[row], cx))
                                .collect()
                        }),
                    )
                    .size_full()
                    .track_scroll(&catalog.scroll),
                )
                .child(Scrollbar::vertical(&catalog.scroll).mode(ScrollbarMode::Always));
        }
        panel.child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{PRESETS, ProviderDirectory, parse_directory};

    #[test]
    fn compatible_endpoints_merge_with_presets_and_keep_distinct_paths() {
        let bytes = br#"{
            "first":{"name":"Acme","api":"https://api.test/v1/","npm":"@ai-sdk/openai-compatible"},
            "duplicate":{"name":"Acme B","api":"https://api.test/v1","npm":"@ai-sdk/openai-compatible"},
            "second":{"name":"Acme EU","api":"https://api.test/eu","npm":"@ai-sdk/openai-compatible"},
            "preset":{"name":"Other","api":"https://api.deepseek.com/","npm":"@ai-sdk/openai-compatible"},
            "templated":{"name":"Invalid","api":"https://api.test/{id}","npm":"@ai-sdk/openai-compatible"},
            "http":{"name":"Invalid","api":"http://api.test","npm":"@ai-sdk/openai-compatible"},
            "native":{"name":"Invalid","api":"https://native.test","npm":"@ai-sdk/anthropic"}
        }"#;
        let catalog = ProviderDirectory {
            providers: parse_directory(bytes).unwrap(),
            ..Default::default()
        };
        assert_eq!(catalog.providers.len(), PRESETS.len() + 2);
        assert_eq!(catalog.matches(" Api.TEST ").len(), 2);
        assert_eq!(catalog.matches("ACME eu").len(), 1);
        assert_eq!(catalog.matches("深度求索"), catalog.matches("deepseek"));
        let deepseek = &catalog.providers[catalog.matches("deepseek")[0]];
        assert_eq!(deepseek.model, "deepseek-flash");
        assert!(parse_directory(b"{}").is_err());
        assert!(parse_directory(b"not JSON").is_err());
    }

    #[cfg(feature = "workspace-tests")]
    #[gpui::test]
    fn provider_list_scroll_search_choose_and_cancel(cx: &mut gpui::TestAppContext) {
        use super::{FeatureState, GxboardApp, Provider, Status, init_providers};
        use crate::{app::DesktopApp, store::PersistentState};
        use gpui::{
            AppContext, ScrollDelta, ScrollEvent, TouchPhase, VisualTestContext, point, px, size,
        };

        fn draw(cx: &mut VisualTestContext) {
            cx.update(|w, app| w.simulate_next_frame(app));
            cx.run_until_parked();
            cx.update(|w, app| w.draw(app).clear(app));
        }

        cx.update(|app| {
            gpui_component::init(app);
            crate::theme::sync_components(app);
            app.set_reduce_motion(true);
        });
        let board = cx.new(|cx| {
            let mut data = PersistentState::default();
            data.settings.ai_configured = true;
            data.settings.layout = "bottom".into();
            let mut f = FeatureState::default();
            init_providers(&mut data.settings, &mut f);
            f.forms.ai_key = "test-draft".into();
            f.forms.ai_name = "编辑中的名称".into();
            f.settings.directory.status = Status::Ready;
            f.settings
                .directory
                .providers
                .extend((0..280).map(|i| Provider {
                    name: format!("Provider {i}"),
                    base: format!("https://example.test/{i}"),
                    model: "",
                }));
            let mut app = GxboardApp::from_workspace(data, f, cx);
            app.open_desktop_app(DesktopApp::Settings, cx);
            app.settings_open_section(3, cx);
            app.show_provider_directory(cx);
            app
        });
        let (_, cx) = cx.add_window_view(|w, cx| gpui_component::Root::new(board.clone(), w, cx));
        let (list, outer) = board.read_with(cx, |app, _| {
            let ui = &app.features.settings;
            (
                ui.directory.scroll.0.borrow().base_handle.clone(),
                ui.scroll.clone(),
            )
        });
        for (width, height) in [(1320., 850.), (780., 590.)] {
            cx.simulate_resize(size(px(width), px(height)));
            draw(cx);
            assert!(list.bounds().size.height >= px(4. * super::ROW_HEIGHT));
            assert!(list.bounds().bottom() <= outer.bounds().bottom());
            assert!(list.max_offset().y > px(10000.));
            cx.simulate_event(ScrollEvent {
                position: list.bounds().center(),
                delta: ScrollDelta::Pixels(point(px(0.), px(-400.))),
                touch_phase: TouchPhase::Moved,
                ..Default::default()
            });
            draw(cx);
            assert!(list.offset().y <= px(-390.), "{:?}", list.offset());
            assert_eq!(outer.offset().y, px(0.));
        }
        cx.simulate_input("example.test/27");
        draw(cx);
        assert_eq!(list.offset().y, px(0.));
        cx.simulate_keystrokes("down enter");
        draw(cx);
        board.update(cx, |app, cx| {
            assert!(!app.features.settings.directory.open);
            assert_eq!(app.features.forms.ai_name, "Provider 270");
            assert_eq!(app.features.forms.ai_base, "https://example.test/270");
            assert!(app.features.forms.ai_key.is_empty());
            assert_eq!(app.state.settings.ai_profiles.len(), 1);
            app.cancel_add_provider(cx);
        });
        draw(cx);
        board.read_with(cx, |app, _| {
            assert_eq!(app.features.forms.ai_name, "编辑中的名称");
            assert_eq!(app.features.forms.ai_key, "test-draft");
            assert_eq!(app.features.settings.provider_id, "legacy");
        });
    }
}
