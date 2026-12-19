mod button;
mod caption;
mod catalogue;
/// 嵌入宿主画标题等页面级元素时，要和正文列收同一份页边距。
pub(crate) use catalogue::PAD_EMBEDDED;
mod countdown;
mod cover;
pub use crate::fdl_core::fdl_editor::core;
mod drag;
pub mod emoji;
mod emoji_picker;
mod file;
mod find;
mod gap;
mod grid;
pub mod image;
pub mod keymap;
mod link;
pub mod links;
pub mod math;
pub mod menus;
mod overlays;
mod numbering;
mod reading;
mod scrollbar;
pub mod reminder;
mod render;
mod stats;
mod subpages;
pub mod table;
pub use crate::fdl_core::fdl_editor::table_ops;
pub mod text;
pub mod view;

// 宿主嵌入层（`crate::embed`）要直接拿编辑器实体与它的事件。
pub use view::{Editor, EditorEvent, Menu};
