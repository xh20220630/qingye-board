//! Shared surfaces and GPUI Kit colors for the GXboard workspace.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use gpui::{FontWeight, Rgba, rgb, rgba};

pub const FONT: &str = "Segoe UI";
pub const MONO: &str = "Consolas";

pub const WEIGHT_REGULAR: FontWeight = FontWeight(400.0);
pub const WEIGHT_MEDIUM: FontWeight = FontWeight(500.0);
pub const WEIGHT_SEMIBOLD: FontWeight = FontWeight(600.0);
pub const WEIGHT_BOLD: FontWeight = FontWeight(700.0);
pub const WEIGHT_CARD_TITLE: FontWeight = FontWeight(650.0);

static DARK: AtomicBool = AtomicBool::new(false);
static ACCENT: AtomicU8 = AtomicU8::new(0);

pub const ACCENTS: [(&str, &str, u32); 11] = [
    ("ink", "墨黑", 0x19191a),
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

pub fn accent_rgb() -> u32 {
    let index = ACCENT.load(Ordering::Relaxed) as usize;
    if index == 2 && is_dark() {
        0xa9a2ff
    } else if index == 0 && is_dark() {
        0xf5f5f4
    } else {
        ACCENTS
            .get(index)
            .map(|item| item.2)
            .unwrap_or_else(|| CUSTOM.load(Ordering::Relaxed))
    }
}

fn luminance(color: u32) -> f32 {
    let red = ((color >> 16) & 0xff) as f32 / 255.0;
    let green = ((color >> 8) & 0xff) as f32 / 255.0;
    let blue = (color & 0xff) as f32 / 255.0;
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

pub fn bg_color() -> Rgba {
    rgb(if is_dark() { 0x1d1e1e } else { 0xf6f6f6 })
}

pub fn surface_color() -> Rgba {
    rgb(if is_dark() { 0x1d1e1e } else { 0xffffff })
}

pub fn inset_color() -> Rgba {
    rgb(if is_dark() { 0x2c2e2e } else { 0xf6f6f6 })
}

pub fn picked_color() -> Rgba {
    rgb(if is_dark() { 0x343636 } else { 0xe9e9e9 })
}

pub fn rail_color() -> Rgba {
    rgb(if is_dark() { 0x161717 } else { 0xf7f7f7 })
}

pub fn tone(kind: usize) -> Rgba {
    let colors = if is_dark() {
        [0x7dbfff, 0x60dbb2, 0xff997a, 0xffd16b, 0xff9aaf, 0x58cede]
    } else {
        [0x277eda, 0x098464, 0xdc5933, 0xbd790b, 0xbf5570, 0x13839d]
    };
    rgb(colors[kind])
}

pub fn fg_color() -> Rgba {
    rgb(if is_dark() { 0xf5f5f4 } else { 0x171717 })
}

pub fn fg_secondary() -> Rgba {
    rgb(if is_dark() { 0xd8d9d8 } else { 0x3b3b3d })
}

pub fn fg_muted() -> Rgba {
    rgb(if is_dark() { 0xb6bcb9 } else { 0x66676b })
}

pub fn accent_color() -> Rgba {
    rgb(accent_rgb())
}

pub fn on_accent() -> Rgba {
    rgb(if luminance(accent_rgb()) > 0.6 {
        0x19191a
    } else {
        0xffffff
    })
}

pub fn danger_text() -> Rgba {
    rgb(if is_dark() { 0xffaaa3 } else { 0xb42318 })
}
pub fn warning_text() -> Rgba {
    rgb(if is_dark() { 0xffcc84 } else { 0x905005 })
}
pub fn success_color() -> Rgba {
    rgb(if is_dark() { 0x34d399 } else { 0x10b981 })
}

pub fn success_text_color() -> Rgba {
    rgb(if is_dark() { 0x68d4a2 } else { 0x18825b })
}

pub fn border() -> Rgba {
    if is_dark() {
        rgba(0xffffff36)
    } else {
        rgba(0x16161a1c)
    }
}

pub fn border_soft() -> Rgba {
    if is_dark() {
        rgba(0xffffff24)
    } else {
        rgba(0x16161a12)
    }
}

pub fn primary_soft() -> Rgba {
    let accent = accent_rgb();
    let alpha = if is_dark() { 0x19 } else { 0x10 };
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
    let theme = Theme::global_mut(cx);
    theme.background = surface_color().into();
    theme.foreground = fg_color().into();
    theme.popover = if is_dark() {
        rgb(0x272828)
    } else {
        surface_color()
    }
    .into();
    theme.popover_foreground = fg_color().into();
    theme.muted = inset_color().into();
    theme.muted_foreground = fg_muted().into();
    theme.border = border().into();
    theme.primary = accent_color().into();
    theme.primary_foreground = on_accent().into();
    theme.ring = accent_color().into();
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
    theme.tokens.button_primary.background = theme.button_primary.into();
    theme.tokens.button_primary_hover.background = theme.button_primary_hover.into();
    theme.tokens.button_primary_active.background = theme.button_primary_active.into();
    theme.tokens.primary.background = theme.primary.into();
}
