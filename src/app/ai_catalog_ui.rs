use std::{
    collections::HashSet,
    sync::{Arc, OnceLock},
};

use gpui::prelude::*;
use gpui::*;
use serde::Deserialize;

use super::{GxboardApp, kit_icon, state::InputId};
use crate::theme::*;

#[derive(Deserialize)]
struct AiTool {
    title: String,
    desc: String,
    url: String,
    icon: String,
}

#[derive(Deserialize)]
struct AiCategory {
    name: String,
    items: Vec<AiTool>,
}

fn catalog() -> &'static [AiCategory] {
    static CATALOG: OnceLock<Vec<AiCategory>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../../assets/ai-tools.json"))
            .expect("invalid built-in tool catalog")
    })
}

pub(super) fn tool_links() -> impl Iterator<Item = (&'static str, &'static str)> {
    let mut seen = HashSet::new();
    catalog()
        .iter()
        .flat_map(|group| group.items.iter())
        .filter(move |t| seen.insert(&t.url))
        .map(|t| (t.title.as_str(), t.url.as_str()))
}

fn tile_color(title: &str) -> u32 {
    const COLORS: [u32; 8] = [
        0x3b82f6, 0x8b5cf6, 0x06b6d4, 0x10b981, 0xf59e0b, 0xec4899, 0x6366f1, 0x14b8a6,
    ];
    let key = title
        .encode_utf16()
        .fold(0u32, |k, u| k.wrapping_mul(31).wrapping_add(u as u32));
    COLORS[key as usize % COLORS.len()]
}

struct ToolIcon;

impl Asset for ToolIcon {
    type Source = &'static str;
    type Output = Option<Arc<Image>>;

    fn load(url: Self::Source, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        // A page can reveal dozens of logos. Keep blocking downloads off GPUI’s shared executor.
        static DOWNLOADS: OnceLock<Option<tokio::runtime::Runtime>> = OnceLock::new();
        let pool = DOWNLOADS.get_or_init(|| {
            tokio::runtime::Builder::new_current_thread()
                .max_blocking_threads(4)
                .build()
                .ok()
        });
        async move {
            pool.as_ref()?
                .spawn_blocking(move || load_icon(url))
                .await
                .ok()
                .flatten()
        }
    }
}

fn load_icon(url: &str) -> Option<Arc<Image>> {
    use std::os::windows::process::CommandExt;
    let uri = url::Url::parse(url).ok()?;
    if std::env::var_os("GXBOARD_OFFLINE").is_some()
        || uri.scheme() != "https"
        || !matches!(
            uri.host_str()?,
            "ai-bot.cn" | "cdn.feelfish.com" | "www.classppt.cn" | "melolab.ai"
        )
    {
        return None;
    }
    let curl = std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/curl.exe");
    let result = std::process::Command::new(curl)
        .creation_flags(0x08000000)
        .args([
            "-q",
            "--silent",
            "--fail",
            "--max-filesize",
            "524288",
            "--max-time",
            "6",
            "--proto",
            "=https",
            "--url",
            url,
        ])
        .output()
        .ok()?;
    let bytes = result.stdout;
    if !result.status.success() || bytes.len() > 524288 {
        return None;
    }
    let image = ::image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?;
    let format = match image.format()? {
        ::image::ImageFormat::Png => ImageFormat::Png,
        ::image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        ::image::ImageFormat::WebP => ImageFormat::Webp,
        _ => return None,
    };
    let (w, h) = image.into_dimensions().ok()?;
    if w > 1024 || h > 1024 {
        return None;
    }
    Some(Arc::new(Image::from_bytes(format, bytes)))
}

struct Section {
    title: &'static str,
    items: Vec<&'static AiTool>,
}

fn sections(active: usize, query: &str, saved: Option<&HashSet<String>>) -> Vec<Section> {
    let categories = catalog()
        .iter()
        .enumerate()
        .filter(|(i, _)| active == 0 || i + 1 == active);
    if query.is_empty() && saved.is_none() {
        return categories
            .map(|(_, c)| Section {
                title: &c.name,
                items: c.items.iter().collect(),
            })
            .collect();
    }
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for (_, category) in categories {
        let match_all = category.name.to_lowercase().contains(query);
        for tool in &category.items {
            if saved.is_some_and(|set| !set.contains(&tool.url)) {
                continue;
            }
            if (match_all
                || [&tool.title, &tool.desc, &tool.url]
                    .iter()
                    .any(|s| s.to_lowercase().contains(query)))
                && seen.insert(&tool.url)
            {
                items.push(tool);
            }
        }
    }
    if items.is_empty() {
        Vec::new()
    } else {
        vec![Section {
            title: if query.is_empty() {
                "我的收藏"
            } else {
                "搜索结果"
            },
            items,
        }]
    }
}

fn badge(count: usize) -> Div {
    div()
        .h(px(20.))
        .px(px(7.))
        .rounded(px(6.))
        .bg(border_soft())
        .text_color(fg_secondary())
        .flex()
        .items_center()
        .text_size(px(12.))
        .font_family("Consolas")
        .child(count.to_string())
}

fn tool_tile(
    tool: &'static AiTool,
    id: usize,
    saved: bool,
    owner: WeakEntity<GxboardApp>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let icon = window
        .use_asset::<ToolIcon>(&tool.icon.as_str(), cx)
        .flatten();
    let logo = div()
        .size(px(38.))
        .rounded(px(10.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(border())
        .overflow_hidden();
    let logo = if let Some(icon) = icon {
        logo.bg(bg_color()).child(
            img(icon)
                .size(px(36.))
                .rounded(px(9.))
                .object_fit(ObjectFit::Cover),
        )
    } else {
        logo.bg(rgb(tile_color(&tool.title)))
            .text_color(rgb(0xffffff))
            .text_size(px(15.))
            .font_weight(WEIGHT_BOLD)
            .child(tool.title.chars().take(1).collect::<String>())
    };
    div()
        .id(("ai-tool", id))
        .relative()
        .flex_1()
        .min_w(px(0.))
        .rounded(px(13.))
        .bg(surface_color())
        .border_1()
        .border_color(border())
        .hover(|s| s.border_color(primary_ring()).shadow_sm())
        .cursor_pointer()
        .on_click(move |_, _, cx| cx.open_url(&tool.url))
        .flex()
        .p(px(13.))
        .gap(px(11.))
        .child(logo)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .gap(px(3.))
                .child(
                    div()
                        .pr(px(21.))
                        .text_size(px(13.5))
                        .line_height(px(17.))
                        .font_weight(WEIGHT_SEMIBOLD)
                        .text_color(fg_color())
                        .truncate()
                        .child(tool.title.as_str()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .line_clamp(2)
                        .text_color(fg_secondary())
                        .child(tool.desc.as_str()),
                ),
        )
        .child(
            {
                use gpui_component::{
                    Sizable,
                    button::{Button, ButtonVariants},
                };
                Button::new(("star", id))
                    .ghost()
                    .small()
                    .absolute()
                    .right(px(6.))
                    .top(px(7.))
                    .size(px(29.))
                    .p_0()
                    .tooltip(if saved { "取消收藏" } else { "收藏" })
                    .accessibility_label(format!(
                        "{} {}",
                        if saved { "取消收藏" } else { "收藏" },
                        tool.title
                    ))
            }
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let _ = owner.update(cx, |app, cx| {
                    let fav = &mut app.state.favorite_tools;
                    if !fav.remove(&tool.url) {
                        fav.insert(tool.url.clone());
                    }
                    app.persist();
                    cx.notify()
                });
            })
            .child(kit_icon(
                "star",
                15.,
                if saved { rgb(0xe9a226) } else { fg_muted() },
            )),
        )
}

enum Row {
    Heading(&'static str, usize),
    Cards(Vec<&'static AiTool>),
}

fn rows(sections: Vec<Section>, columns: usize) -> Vec<Row> {
    let mut rows = Vec::new();
    for section in sections {
        rows.push(Row::Heading(section.title, section.items.len()));
        rows.extend(
            section
                .items
                .chunks(columns)
                .map(|c| Row::Cards(c.to_vec())),
        );
    }
    rows
}

impl GxboardApp {
    pub(super) fn render_ai_catalog(
        &self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let toolbox = &self.features.toolbox;
        let query = self
            .input_value(InputId::AiCatalogSearch)
            .trim()
            .to_lowercase();
        let saved = toolbox.favorites;
        let active = toolbox.ai_category.min(catalog().len());
        let fav = &self.state.favorite_tools;
        let total = catalog()
            .iter()
            .flat_map(|c| c.items.iter().map(|t| &t.url))
            .collect::<HashSet<_>>()
            .len();
        let narrow = width <= 640.;
        let pad = (width * 0.025).clamp(16., 32.);
        let gap = if narrow { 8. } else { 12. };
        let columns = (((width - 2. * pad + gap) / (226. + gap)).floor() as usize).max(1);
        let data = rows(sections(active, &query, saved.then_some(fav)), columns);
        let body = if data.is_empty() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .pt(px(75.))
                .gap(px(12.))
                .text_size(px(13.))
                .text_color(fg_secondary())
                .child(kit_icon(
                    if saved { "star" } else { "search" },
                    26.,
                    fg_muted(),
                ))
                .child(if saved && fav.is_empty() {
                    "点击卡片上的星标，收藏常用工具"
                } else {
                    "没有符合条件的工具"
                })
                .child(
                    self.action("reset-catalog", "清空筛选", false, cx, |app, cx| {
                        app.features.toolbox.ai_category = 0;
                        app.features.toolbox.favorites = false;
                        app.features.forms.ai_catalog_search.clear();
                        cx.notify()
                    }),
                )
                .into_any_element()
        } else {
            let state = window
                .use_keyed_state(
                    format!("catalog-{columns}-{active}-{saved}-{}-{query}", data.len()),
                    cx,
                    |_, _| ListState::new(data.len(), ListAlignment::Top, px(32.)),
                )
                .read(cx)
                .clone();
            let owner = cx.weak_entity();
            let fav = fav.clone();
            list(state, move |index, window, cx| {
                let base = div().w_full().px(px(pad)).flex();
                match &data[index] {
                    Row::Heading(title, count) => base
                        .pt(px(if index == 0 { 20. } else { 26. - gap }))
                        .pb(px(12.))
                        .items_center()
                        .gap(px(7.))
                        .text_size(px(15.))
                        .line_height(px(23.))
                        .font_weight(WEIGHT_SEMIBOLD)
                        .when(*title == "热门工具", |s| {
                            s.child(kit_icon("flame", 14., rgb(0xf28337)))
                        })
                        .child(*title)
                        .child(badge(*count))
                        .into_any_element(),
                    Row::Cards(tools) => {
                        let mut row = base.gap(px(gap)).pb(px(if index + 1 == data.len() {
                            32.
                        } else {
                            gap
                        }));
                        for (i, &tool) in tools.iter().enumerate() {
                            row = row.child(tool_tile(
                                tool,
                                index * columns + i,
                                fav.contains(&tool.url),
                                owner.clone(),
                                window,
                                cx,
                            ));
                        }
                        for _ in tools.len()..columns {
                            row = row.child(div().flex_1().min_w(px(0.)))
                        }
                        row.into_any_element()
                    }
                }
            })
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .into_any_element()
        };
        use gpui_component::Selectable;
        let labels = std::iter::once("全部".to_owned()).chain(catalog().iter().map(|c| {
            c.name
                .trim_start_matches("AI")
                .trim_end_matches("工具")
                .to_owned()
        }));
        let shortcuts = div().flex_1().min_w_0().child(
            super::tabs("catalog-categories", active, labels, cx, |a, i, _| {
                a.features.toolbox.ai_category = i
            })
            .pill()
            .menu(true),
        );
        let header = div()
            .flex()
            .flex_col()
            .flex_none()
            .bg(surface_color())
            .px(px(pad))
            .pt(px(18.))
            .pb(px(12.))
            .gap(px(15.))
            .border_b_1()
            .border_color(border_soft())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .when(narrow, |s| s.flex_col().items_start())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .size(px(36.))
                                    .rounded(px(11.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(primary_soft())
                                    .child(kit_icon("sparkles", 21., accent_color())),
                            )
                            .child(
                                div()
                                    .text_size(px(19.))
                                    .font_weight(WEIGHT_CARD_TITLE)
                                    .child("AI 工具集"),
                            )
                            .child(badge(total)),
                    )
                    .child(
                        div()
                            .w(if narrow {
                                relative(1.).into()
                            } else {
                                Length::from(px(((width - 2. * pad) * 0.52).min(480.)))
                            })
                            .flex()
                            .gap(px(10.))
                            .items_center()
                            .child(div().flex_1().min_w(px(0.)).child(self.input_box(
                                InputId::AiCatalogSearch,
                                "搜索名称、用途或网址",
                                cx,
                            )))
                            .child(
                                crate::app::command_button("ai-saved", false)
                                    .selected(saved)
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        app.features.toolbox.favorites =
                                            !app.features.toolbox.favorites;
                                        cx.notify()
                                    }))
                                    .child(kit_icon(
                                        "star",
                                        15.,
                                        if saved {
                                            accent_color()
                                        } else {
                                            fg_secondary()
                                        },
                                    ))
                                    .child(format!("收藏 {}", fav.len())),
                            ),
                    ),
            )
            .child(div().flex().items_center().gap(px(6.)).child(shortcuts));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .h_full()
            .bg(inset_color())
            .child(header)
            .child(body)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{HashSet, sections};

    #[test]
    fn all_categories_preserve_repeats_while_search_and_favorites_deduplicate() {
        let all = sections(0, "", None);
        assert_eq!(all.len(), 18);
        assert_eq!(all.iter().map(|c| c.items.len()).sum::<usize>(), 481);
        let saved = all
            .iter()
            .flat_map(|c| c.items.iter().map(|t| t.url.clone()))
            .collect::<HashSet<_>>();
        assert_eq!(saved.len(), 459);
        assert_eq!(sections(0, "", Some(&saved))[0].items.len(), 459);
        assert_eq!(
            sections(0, "loomy", None)[0]
                .items
                .iter()
                .filter(|t| t.title == "Loomy")
                .count(),
            2
        );
        assert_eq!(sections(1, "热门", None)[0].items.len(), 18);
        assert!(sections(2, "", Some(&HashSet::new())).is_empty());
    }
}
