//! 工作台与嵌入编辑器的共用外观。注意配置中的色值与实际绘制用色分离。

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use gpui::{FontWeight, Rgba, rgb, rgba};

mod design;
mod sheet;
use design::palette;
#[cfg(all(debug_assertions, feature = "dev-tools"))]
pub(crate) use design::reload;
pub(crate) use design::{spacing, typography};
#[cfg(all(debug_assertions, feature = "dev-tools"))]
pub(crate) use sheet::collection_surface;
pub(crate) use sheet::{dialog_surface, folded_corner, folder_surface};

/// 只在同步主题时解析字体，避免逐帧枚举 Windows 字库。GPUI 在缺字族时也会返回
/// 默认字体的 ID，必须核对实际命中的字族，才能优先回退到能覆盖中文的微软雅黑 UI。
fn resolve_ui_font(cx: &gpui::App) -> &'static str {
    let text = cx.text_system();
    for family in ["Noto Sans SC", "Microsoft YaHei UI"] {
        let requested = gpui::font(family);
        let id = text.resolve_font(&requested);
        if text
            .get_font_for_id(id)
            .is_some_and(|resolved| resolved.family == requested.family)
        {
            return family;
        }
    }
    ".SystemUIFont"
}

/// 工作台、预览窗口和组件库共用已解析的字族，避免切换主题后正文和弹窗使用不同字体。
pub(crate) fn ui_font(cx: &gpui::App) -> gpui::SharedString {
    gpui_component::Theme::global(cx).font_family.clone()
}

// 代码编辑器继续使用等宽字体，保持列宽、光标和选区对齐。
pub const MONO: &str = "Consolas";

pub const WEIGHT_REGULAR: FontWeight = FontWeight(400.0);
pub const WEIGHT_MEDIUM: FontWeight = FontWeight(500.0);
pub const WEIGHT_SEMIBOLD: FontWeight = FontWeight(600.0);
pub const WEIGHT_BOLD: FontWeight = FontWeight(700.0);
pub const WEIGHT_CARD_TITLE: FontWeight = FontWeight(650.0);

static DARK: AtomicBool = AtomicBool::new(false);
static ACCENT: AtomicU8 = AtomicU8::new(0);

pub const ACCENTS: [(&str, &str, u32); 12] = [
    ("ink", "黑白", 0x19191a),
    ("slate", "石板", 0x475569),
    ("indigo", "暮光紫", 0x6155e8),
    ("blue", "海蓝", 0x2563eb),
    ("teal", "青绿", 0x0d9488),
    ("green", "翠绿", 0x16a34a),
    ("amber", "琥珀", 0xd97706),
    ("orange", "橙红", 0xea580c),
    ("red", "朱红", 0xdc2626),
    ("pink", "玫红", 0xdb2777),
    ("violet", "紫罗兰", 0x7c3aed),
    ("lime", "黄绿", 0xd2f322),
];

static CUSTOM: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Applies a persisted preference. `theme` is light/dark/system; `system`
/// resolves through the Windows "app mode" registry value at this moment.
pub fn apply_theme(theme: &str, accent: &str) {
    let dark = match theme {
        "dark" => true,
        "light" => false,
        _ => system_uses_dark(),
    };
    DARK.store(dark, Ordering::Relaxed);
    let accent = if accent == "cyan" { "teal" } else { accent };
    let index = if let Some(value) = accent
        .strip_prefix('#')
        .filter(|s| s.len() == 6)
        .and_then(|v| u32::from_str_radix(v, 16).ok())
    {
        CUSTOM.store(value, Ordering::Relaxed);
        ACCENTS.len()
    } else {
        ACCENTS
            .iter()
            .position(|(name, _, _)| *name == accent)
            .unwrap_or(0)
    };
    ACCENT.store(index as u8, Ordering::Relaxed);
}

fn system_uses_dark() -> bool {
    let output = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "/v",
            "AppsUseLightTheme",
        ])
        .output();
    output
        .ok()
        .map(|out| {
            let text = String::from_utf8_lossy(&out.stdout);
            text.contains("0x0")
        })
        .unwrap_or(false)
}

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

/// 黑白只是一组可反转的操作强调色。资源、品牌和状态不根据它决定是否显示颜色。
/// 色板、设置项和主按钮共用同一明暗规则。
pub fn swatch_rgb(key: &str, color: u32) -> u32 {
    if key == "ink" && is_dark() {
        0xf2f2f4
    } else {
        color
    }
}

pub fn accent_rgb() -> u32 {
    let index = ACCENT.load(Ordering::Relaxed) as usize;
    // 黑白强调色按深浅背景反转按钮明度。其余色板仍允许单独选择，浅色下黄绿需降低亮度。
    if ACCENTS.get(index).is_some_and(|item| item.0 == "lime") && !is_dark() {
        0x526900
    } else if index == 2 && is_dark() {
        0xa9a2ff
    } else {
        ACCENTS
            .get(index)
            .map(|item| swatch_rgb(item.0, item.2))
            .unwrap_or_else(|| CUSTOM.load(Ordering::Relaxed))
    }
}

// 先把 sRGB 转为线性光，再挑选主按钮上的文字色。直接用原始分量求平均会误判饱和色。
fn luminance(color: u32) -> f32 {
    let channel = |v: u32| {
        let v = (v & 255) as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color >> 16) + 0.7152 * channel(color >> 8) + 0.0722 * channel(color)
}

fn foreground_for(color: u32) -> u32 {
    let l = luminance(color);
    if l > 0.3 {
        0x141416
    } else if l > 0.179 {
        0x000000
    } else {
        0xffffff
    }
}

/// 用户可以选纯白或纯黑。保留按钮填色，只调整面板上的文字和图标以保证可见。
pub fn accent_ink() -> Rgba {
    let color = accent_rgb();
    let l = luminance(color);
    if (is_dark() && l < 0.31) || (!is_dark() && l > 0.16) {
        rgb(color).blend(fg_color().opacity(0.62))
    } else {
        rgb(color)
    }
}

/// 原生渐变仅用于凸起的控件与框架，长文本和网格保留纯色背景。
pub fn relief(top: Rgba, bottom: Rgba) -> gpui::Background {
    gpui::linear_gradient(
        166.,
        gpui::linear_color_stop(top, 0.),
        gpui::linear_color_stop(bottom, 1.),
    )
}

pub fn bg_color() -> Rgba {
    palette().background
}

pub fn surface_color() -> Rgba {
    palette().surface
}

/// 弹窗前页、浮层和组件预览统一读取主题中的 dialog 值。
pub fn dialog_color() -> Rgba {
    palette().dialog
}

pub fn inset_color() -> Rgba {
    palette().inset
}

pub fn picked_color() -> Rgba {
    palette().selected
}

pub fn rail_color() -> Rgba {
    palette().sidebar
}

/// 顺序与资源的分类索引一致。颜色取自原版插画，浅色背景降低明度以保证小字号可读。
/// 不要通过强调色开关重设它，切换配色后同一种资源仍应一眼可辨。
pub fn tone(kind: usize) -> Rgba {
    let colors = if is_dark() {
        [0x7dbfff, 0x60dbb2, 0xff997a, 0xffd16b, 0xff9aaf, 0x58cede]
    } else {
        [0x1669b5, 0x087557, 0xb74120, 0x925b06, 0xae3857, 0x076c85]
    };
    rgb(colors[kind])
}

pub fn fg_color() -> Rgba {
    palette().foreground
}

pub fn fg_secondary() -> Rgba {
    palette().secondary
}

pub fn fg_muted() -> Rgba {
    palette().muted
}

pub fn accent_color() -> Rgba {
    rgb(accent_rgb())
}

pub fn on_accent() -> Rgba {
    rgb(foreground_for(accent_rgb()))
}

pub fn danger_text() -> Rgba {
    rgb(if is_dark() { 0xffaaa3 } else { 0xb42318 })
}
pub fn warning_text() -> Rgba {
    rgb(if is_dark() { 0xffcc84 } else { 0x905005 })
}
/// 圆点等小面积标记和状态文字分别校准亮度，不能把按钮强调色用作成功提示。
pub fn success_color() -> Rgba {
    rgb(if is_dark() { 0x34d399 } else { 0x10b981 })
}

pub fn success_text_color() -> Rgba {
    rgb(if is_dark() { 0x68d4a2 } else { 0x10734f })
}

pub fn border() -> Rgba {
    palette().border
}

/// 输入轮廓比普通面板分隔线亮一档，便于在深色弹窗中区别可输入区域和只读内容。
pub(crate) fn field_border() -> Rgba {
    fg_color().opacity(if is_dark() { 0.19 } else { 0.20 })
}

pub fn border_soft() -> Rgba {
    palette().border_soft
}

/// 无描边工具按钮和列表行的悬停底色。选中态单独使用强调色，切换主题不会污染悬停。
pub(crate) fn hover_fill() -> Rgba {
    fg_color().opacity(if is_dark() { 0.07 } else { 0.05 })
}

pub fn primary_soft() -> Rgba {
    let accent = accent_rgb();
    let alpha = if is_dark() { 0x21 } else { 0x19 };
    rgba((accent << 8) | alpha)
}

pub fn primary_ring() -> Rgba {
    let accent = accent_rgb();
    let alpha = if is_dark() { 0x66 } else { 0x33 };
    rgba((accent << 8) | alpha)
}

pub fn transparent() -> Rgba {
    rgba(0x00000000)
}

pub fn sync_components(cx: &mut gpui::App) {
    quiet_md_editor::embed::set_dark(is_dark());
    let accent = accent_rgb();
    quiet_md_editor::embed::set_accent((accent, accent), (accent, accent));
    use gpui_component::{Theme, ThemeMode};
    Theme::change(
        if is_dark() {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    // 切换模式会重载组件库配色，必须在其后通过 update 同步颜色和绘制用的 token。
    // 直接修改全局颜色会让弹窗等读取 token 的组件继续使用默认主题。
    let family = resolve_ui_font(cx);
    // 富文本正文和浮动菜单使用独立的排版引擎，必须传入同一份解析结果。
    quiet_md_editor::embed::init_ui_font(family);
    Theme::update(cx, |theme| {
        theme.font_family = family.into();
        // 代码编辑器从组件主题取等宽字体。
        theme.mono_font_family = MONO.into();
        apply_component_colors(theme);
    });
}

fn apply_component_colors(theme: &mut gpui_component::Theme) {
    // 组件库的 rem、圆角和浮层与应用共享设计参数，强调色仍由用户偏好控制。
    crate::ui::motion::sync(&mut theme.motion);
    theme.radius = gpui::px(spacing().radius);
    theme.radius_lg = gpui::px(spacing().radius_lg);
    theme.font_size = gpui::px(typography().rem);
    theme.mono_font_size = gpui::px(typography().mono);
    theme.background = surface_color().into();
    theme.foreground = fg_color().into();
    theme.popover = dialog_color().into();
    theme.popover_foreground = fg_color().into();
    // 单层中性遮罩，让用户仍能辨认来源列表。弹窗自身负责背页与投影。
    theme.overlay = rgba(if is_dark() { 0x00000066 } else { 0x09090b33 }).into();
    theme.muted = inset_color().into();
    theme.muted_foreground = fg_muted().into();
    // 表格标题和斑马线有独立颜色，跟随主题一起刷新以维持可读性。
    theme.table = surface_color().into();
    theme.table_head = inset_color().into();
    theme.table_head_foreground = fg_secondary().into();
    theme.table_even = rail_color().into();
    theme.table_row_border = border_soft().into();
    theme.border = border().into();
    // 悬停使用中性亮面，持续选中与键盘焦点才使用强调色，输入区和浮层保持独立层次。
    let highlight = surface_color().blend(primary_soft());
    // 光标、选区和开关跟随当前强调色，避免普通输入控件沿用 Kit 默认的蓝色光标。
    theme.input = field_border().into();
    theme.caret = accent_ink().into();
    theme.switch = picked_color().blend(fg_color().opacity(0.12)).into();
    theme.switch_thumb = if is_dark() {
        fg_color()
    } else {
        dialog_color()
    }
    .into();
    theme.selection = accent_color().opacity(0.26).into();
    theme.button = dialog_color().into();
    theme.button_foreground = fg_color().into();
    theme.button_hover = dialog_color().blend(hover_fill()).into();
    theme.button_active = picked_color().into();
    theme.accent = highlight.into();
    theme.accent_foreground = fg_color().into();
    theme.list_hover = surface_color().blend(hover_fill()).into();
    theme.list_active = highlight.into();
    theme.list_active_border = primary_ring().into();
    theme.list_highlight_foreground = accent_ink().into();
    theme.tab_bar = rail_color().into();
    theme.tab_bar_segmented = inset_color().into();
    theme.tab = rail_color().into();
    theme.tab_foreground = fg_secondary().into();
    theme.tab_active = surface_color().into();
    theme.tab_active_foreground = fg_color().into();
    theme.table_active = highlight.into();
    theme.table_hover = theme.list_hover;
    theme.table_active_border = primary_ring().into();
    theme.scrollbar_thumb = fg_muted().opacity(0.36).into();
    theme.scrollbar_thumb_hover = fg_muted().opacity(0.7).into();
    theme.primary = accent_color().into();
    theme.primary_foreground = on_accent().into();
    theme.ring = accent_ink().into();
    theme.button_primary = accent_color().into();
    theme.button_primary_foreground = on_accent().into();
    theme.button_primary_hover = accent_color()
        .blend(if is_dark() {
            rgba(0x0000001a)
        } else {
            rgba(0xffffff23)
        })
        .into();
    theme.button_primary_active = accent_color()
        .blend(if is_dark() {
            rgba(0x00000030)
        } else {
            rgba(0xffffff42)
        })
        .into();
}

#[cfg(test)]
mod color_tests {
    use super::{ACCENTS, foreground_for, luminance};

    #[test]
    fn primary_labels_have_contrast_on_all_swatches() {
        // 测试纯函数，不变更进程全局主题，以免与并发的窗口测试相互影响。
        for color in ACCENTS
            .iter()
            .map(|p| p.2)
            .chain([0x526900, 0xffffff, 0x000000, 0x777777])
        {
            let bg = luminance(color);
            let text = luminance(foreground_for(color));
            assert!(
                (bg.max(text) + 0.05) / (bg.min(text) + 0.05) >= 4.5,
                "{color:06x}"
            );
        }
    }
}
