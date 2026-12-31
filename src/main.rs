#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accounts;
mod activity;
mod app;
mod bookmarks;
mod brand_assets;
mod chat;
mod dpapi;
mod image_import;
mod instance;
mod listeners;
mod live;
mod net;
mod overlay;
mod projects;
mod publishing;
mod remote;
mod secrets;
mod store;
mod theme;
mod tray;
// 首页和独立组件预览共用一套原生控件，不让预览依赖业务工作区。
mod ui;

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
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--activity")) {
        activity::run();
        return;
    }
    if image_import::picker_mode() || remote::answer_prompt() || accounts::service_mode() {
        return;
    }
    let preview = DEVELOPMENT && std::env::var("GXBOARD_DEV_VIEW").as_deref() == Ok("ui");
    let instance = if preview {
        None
    } else {
        match instance::Instance::claim() {
            Ok(Some(first)) => Some(first),
            Ok(None) => return,
            Err(e) => {
                eprintln!("工作台启动失败 · {e}");
                return;
            }
        }
    };
    #[cfg(all(debug_assertions, feature = "dev-tools"))]
    development::load_initial_theme();
    application()
        .with_assets(DesktopAssets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            gpui_component::set_locale("zh-CN");
            #[cfg(all(debug_assertions, feature = "dev-tools"))]
            development::init(cx);
            // 编辑器初始化会创建笔记库并加载偏好。独立预览只需要 GPUI 控件，跳过这部分磁盘操作。
            if !preview {
                quiet_md_editor::embed::init(
                    quiet_md_editor::embed::library_root(store::PersistentState::store_dir()),
                    cx,
                );
                quiet_md_editor::embed::set_language("zh-CN");
            }
            // 预览没有工作台的自绘窗口控件，保留系统标题栏用于拖动和关闭。
            let bounds = Bounds::centered(
                None,
                if preview {
                    // 保证默认就能看到并排折页，缩窄后由真实首页组件切换布局。
                    size(px(1140.), px(760.))
                } else {
                    size(px(1320.0), px(850.0))
                },
                cx,
            );
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        // 预览和开发窗口沿用 xtask 按进程号定位的标题，不会与正式版托盘混淆。
                        title: Some(if DEVELOPMENT {
                            format!("qingye_board Dev · {}", std::process::id()).into()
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
                    #[cfg(all(debug_assertions, feature = "dev-tools"))]
                    if preview {
                        window.on_window_should_close(cx, |_, cx| {
                            cx.quit();
                            false
                        });
                        return development::preview_root(window, cx);
                    }
                    let app = cx.new(GxboardApp::new);
                    if let Some(instance) = instance {
                        instance.connect(&app, window, cx);
                    }
                    let owner = app.downgrade();
                    window.on_window_should_close(cx, move |_window, cx| {
                        if crate::tray::should_intercept_close() {
                            crate::tray::hide_main_window();
                        } else if owner
                            .update(cx, |app, cx| app.review_quit(cx))
                            .unwrap_or(false)
                        {
                            crate::tray::review_exit();
                        } else {
                            // Keep the main HWND alive while GPUI drains pending accessibility events.
                            cx.quit();
                        }
                        false
                    });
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
