#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accounts;
mod app;
mod brand_assets;
mod capture;
mod chat;
mod image_import;
mod model;
mod net;
mod remote;
mod secrets;
mod store;
mod theme;
mod tray;

use app::GxboardApp;
use gpui::{
    App, AppContext as _, Bounds, TaskExt as _, TitlebarOptions, WindowBounds, WindowOptions, px,
    size,
};
use gpui_platform::application;

fn main() {
    if image_import::picker_mode() || remote::answer_prompt() || accounts::service_mode() {
        return;
    }
    application()
        .with_assets(DesktopAssets)
        .run(|cx: &mut App| {
            gpui_component::init(cx);
            gpui_component::set_locale("zh-CN");
            quiet_md_editor::embed::init(
                quiet_md_editor::embed::library_root(store::PersistentState::store_dir()),
                cx,
            );
            quiet_md_editor::embed::set_language("zh-CN");
            let bounds = Bounds::centered(None, size(px(1320.0), px(850.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some(crate::tray::TITLE.into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    window_min_size: Some(size(px(780.0), px(590.0))),
                    ..Default::default()
                },
                |window, cx| {
                    window.on_window_should_close(cx, |_window, cx| {
                        if crate::tray::should_intercept_close() {
                            crate::tray::hide_main_window();
                        } else {
                            // Keep the single HWND alive while GPUI drains pending accessibility events.
                            cx.quit();
                        }
                        false
                    });
                    let app = cx.new(GxboardApp::new);
                    cx.new(|cx| gpui_component::Root::new(app, window, cx))
                },
            )
            .detach_and_log_err(cx);
            crate::tray::start();
            cx.activate(true);
        });
}

struct DesktopAssets;

impl gpui::AssetSource for DesktopAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(bytes) = gpui_kit_assets::AllAssets.load(path)? {
            return Ok(Some(bytes));
        }
        quiet_md_editor::assets::Assets.load(path)
    }
    fn list(&self, path: &str) -> gpui::Result<Vec<gpui::SharedString>> {
        let mut names = gpui_kit_assets::AllAssets.list(path)?;
        names.extend(quiet_md_editor::assets::Assets.list(path)?);
        Ok(names)
    }
}
