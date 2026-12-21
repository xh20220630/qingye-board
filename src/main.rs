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

// 只有显式选择开发特性的调试构建才会启动预览、文件监听和页面恢复。
// 发布版即使继承了开发终端的环境变量，也始终走正常启动流程。
#[cfg(all(debug_assertions, feature = "dev-tools"))]
mod development;
const DEVELOPMENT: bool = cfg!(all(debug_assertions, feature = "dev-tools"));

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
    #[cfg(all(debug_assertions, feature = "dev-tools"))]
    development::load_initial_theme();
    application()
        .with_assets(DesktopAssets)
        .run(|cx: &mut App| {
            gpui_component::init(cx);
            gpui_component::set_locale("zh-CN");
            #[cfg(all(debug_assertions, feature = "dev-tools"))]
            development::init(cx);
            quiet_md_editor::embed::init(
                quiet_md_editor::embed::library_root(store::PersistentState::store_dir()),
                cx,
            );
            quiet_md_editor::embed::set_language("zh-CN");
            // 预览没有工作台的自绘窗口控件，应保留系统标题栏用于拖动和关闭。
            let preview = DEVELOPMENT && std::env::var("GXBOARD_DEV_VIEW").as_deref() == Ok("ui");
            let bounds = Bounds::centered(
                None,
                if preview {
                    size(px(960.), px(670.))
                } else {
                    size(px(1320.0), px(850.0))
                },
                cx,
            );
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        // 分离窗口标题，避免正式版托盘按标题找到开发窗口。
                        title: Some(if DEVELOPMENT {
                            format!("GXboard Dev · {}", std::process::id()).into()
                        } else {
                            crate::tray::TITLE.into()
                        }),
                        appears_transparent: !preview,
                        ..Default::default()
                    }),
                    window_min_size: Some(size(px(780.0), px(590.0))),
                    ..Default::default()
                },
                move |window, cx| {
                    window.on_window_should_close(cx, |_window, cx| {
                        if crate::tray::should_intercept_close() {
                            crate::tray::hide_main_window();
                        } else {
                            // Keep the single HWND alive while GPUI drains pending accessibility events.
                            cx.quit();
                        }
                        false
                    });
                    #[cfg(all(debug_assertions, feature = "dev-tools"))]
                    if preview {
                        return development::preview_root(window, cx);
                    }
                    let app = cx.new(GxboardApp::new);
                    cx.new(|cx| gpui_component::Root::new(app, window, cx))
                },
            )
            .detach_and_log_err(cx);
            if !DEVELOPMENT {
                crate::tray::start();
            }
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
