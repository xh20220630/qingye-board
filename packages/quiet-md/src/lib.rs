//! Quiet.md editor and document engine, adapted for the GXboard GPUI runtime.
#![recursion_limit = "512"]


// 上游把这几项以 `use` 引到 crate 根，子模块通过 `crate::model` / `crate::store`
// / `crate::time` 等路径访问；bin crate 里 `use` 在 crate 根对整棵树可见，
// 改成 lib 后必须显式 `pub(crate) use` 才能保持同样的解析结果。
// fdl_core 已内联为本 crate 的私有模块；上游源码里的 `crate::model` 等路径
// 由下面的 crate 根 re-export 解析，只有与编辑器 UI 同名的 `editor` 改名为
// `fdl_editor`（上游 5 处引用已同步改写）。
#[allow(dead_code, unused_imports)]
pub(crate) mod fdl_core;
pub(crate) use fdl_core::{
    data_images, docxml, emoji, fdl_editor, lang, markdown, model, palette, paste, store, time,
};

pub mod assets;
pub mod clipboard;

/// 上游的 devtools 是 FDL_SCRIPT 脚本驱动（bin crate 的 feature）。渲染层不需要
/// 脚本化，但 `editor/file.rs`、`editor/render.rs` 会读这几个入口，所以保留
/// 一个恒为空实现的模块，签名与上游一致。
pub mod devtools {
    pub static RENDER_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    pub fn scripted() -> bool {
        false
    }
    pub fn start(_: &mut gpui::Window, _: &mut gpui::App) {}
    pub fn take_pick() -> Option<Vec<std::path::PathBuf>> {
        None
    }
}

pub mod editor;
pub mod editor_theme;
pub mod editor_ui;
// 宿主嵌入层：init / EditorView / 语言与明暗跟随。
pub mod embed;
pub mod feishu_theme;
pub mod highlight;
pub mod i18n;
pub mod input;
pub mod settings;
pub mod shortcuts;
pub mod theme;
pub mod themes;
pub mod ui;
