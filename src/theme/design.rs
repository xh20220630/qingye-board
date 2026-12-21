//! 客户端和组件预览共用一套设计参数。发布时嵌入 JSON，开发时整组替换，
//! 不在渲染路径里访问文件系统，也不向界面暴露解析到一半的主题。

use anyhow::{Context, Result, ensure};
use gpui::Rgba;
use serde::Deserialize;
use std::sync::{OnceLock, RwLock};

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Palette {
    pub background: Rgba,
    pub surface: Rgba,
    pub sidebar: Rgba,
    pub dialog: Rgba,
    pub inset: Rgba,
    pub selected: Rgba,
    pub foreground: Rgba,
    pub secondary: Rgba,
    pub muted: Rgba,
    pub border: Rgba,
    pub border_soft: Rgba,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Spacing {
    pub radius: f32,
    pub radius_lg: f32,
    pub dialog_padding: f32,
    pub button_padding_x: f32,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Typography {
    pub body: f32,
    pub button: f32,
    pub rem: f32,
    pub mono: f32,
}

#[derive(PartialEq)]
struct Design {
    light: Palette,
    dark: Palette,
    spacing: Spacing,
    typography: Typography,
}

impl Design {
    fn parse([light, dark, spacing, typography]: [&str; 4]) -> Result<Self> {
        let spacing: Spacing = serde_json::from_str(spacing).context("spacing.json")?;
        let typography: Typography = serde_json::from_str(typography).context("typography.json")?;
        // 只接受有限的布局范围，避免一次误输入使弹窗按钮越界或文字无法阅读。
        ensure!(
            [spacing.radius, spacing.radius_lg, spacing.button_padding_x]
                .into_iter()
                .all(|v| (0.0..=32.0).contains(&v))
                && (8.0..=48.0).contains(&spacing.dialog_padding),
            "spacing.json 的圆角和按钮边距应为 0–32，弹窗内边距应为 8–48"
        );
        ensure!(
            [
                typography.body,
                typography.button,
                typography.rem,
                typography.mono
            ]
            .into_iter()
            .all(|v| (10.0..=24.0).contains(&v)),
            "typography.json 的字号应为 10–24"
        );
        Ok(Self {
            light: serde_json::from_str(light).context("light.json")?,
            dark: serde_json::from_str(dark).context("dark.json")?,
            spacing,
            typography,
        })
    }
}

// 调试进程只从磁盘读取，避免主题文件成为热补丁编译器追踪的 Rust 输入。
#[cfg(any(test, not(all(debug_assertions, feature = "dev-tools"))))]
const EMBEDDED: [&str; 4] = [
    include_str!("../../assets/themes/light.json"),
    include_str!("../../assets/themes/dark.json"),
    include_str!("../../assets/themes/spacing.json"),
    include_str!("../../assets/themes/typography.json"),
];

static DESIGN: OnceLock<RwLock<Design>> = OnceLock::new();

fn current() -> &'static RwLock<Design> {
    #[cfg(any(test, not(all(debug_assertions, feature = "dev-tools"))))]
    return DESIGN.get_or_init(|| {
        RwLock::new(Design::parse(EMBEDDED).expect("内置主题格式错误，请检查 assets/themes"))
    });
    #[cfg(all(not(test), debug_assertions, feature = "dev-tools"))]
    DESIGN.get().expect("启动 GPUI 前需要加载开发主题")
}

pub(super) fn palette() -> Palette {
    let design = current().read().unwrap();
    if super::is_dark() {
        design.dark
    } else {
        design.light
    }
}

pub(crate) fn spacing() -> Spacing {
    current().read().unwrap().spacing
}

pub(crate) fn typography() -> Typography {
    current().read().unwrap().typography
}

#[cfg(all(debug_assertions, feature = "dev-tools"))]
pub(crate) fn reload(files: [&str; 4]) -> Result<bool> {
    // 先完整解析再持有写锁。出错时保留上一份，避免重复刷新和长时间阻塞绘制。
    let next = Design::parse(files)?;
    let Some(design) = DESIGN.get() else {
        // 首次加载在启动 GPUI 前同步执行，此时还没有并发读者。
        let _ = DESIGN.set(RwLock::new(next));
        return Ok(true);
    };
    let mut current = design.write().unwrap();
    let changed = *current != next;
    *current = next;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_themes_are_valid_and_invalid_edits_are_rejected() {
        let design = Design::parse(EMBEDDED).unwrap();
        assert!(design.typography.body.is_finite());
        for (index, key, value) in [
            (1, "dialog", serde_json::json!("bad")),
            (2, "dialog_padding", serde_json::json!(999)),
            (3, "body", serde_json::json!(-1)),
        ] {
            let mut files = EMBEDDED;
            let mut file: serde_json::Value = serde_json::from_str(files[index]).unwrap();
            file[key] = value;
            let replacement = file.to_string();
            files[index] = &replacement;
            assert!(Design::parse(files).is_err());
        }
    }
}
