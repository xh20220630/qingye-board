use super::GxboardApp;
use gpui::{AppContext, Context, PathPromptOptions};
use std::{fs, path::PathBuf};

impl GxboardApp {
    pub(super) fn save_file(&self, name: &str, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let folder = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dialog = cx.prompt_for_new_path(&folder, Some(name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = dialog.await else {
                return;
            };
            let result = cx
                .background_spawn(async move { fs::write(&path, bytes).map(|_| path) })
                .await;
            let _ = this.update(cx, |app, cx| {
                let message = match result {
                    Ok(path) => format!("已导出到 {}", path.display()),
                    Err(e) => e.to_string(),
                };
                app.set_toast(message, cx);
            });
        })
        .detach();
    }

    pub(super) fn open_file(
        &self,
        cx: &mut Context<Self>,
        on_open: impl FnOnce(&mut GxboardApp, PathBuf, &mut Context<GxboardApp>) + 'static,
    ) {
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = dialog.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |app, cx| {
                    on_open(app, path, cx);
                    cx.notify()
                });
            }
        })
        .detach();
    }
}
