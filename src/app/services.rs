use super::GxboardApp;
use gpui::Context;
use std::{
    collections::HashMap,
    os::windows::process::CommandExt,
    process::{Child, Command},
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

#[derive(Default)]
pub(super) struct Services {
    pub(super) processes: HashMap<String, Child>,
    pub(super) next_checks: HashMap<String, Instant>,
}

impl GxboardApp {
    pub(super) fn start_background_checks(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this
                    .update(cx, |app, cx| {
                        let stopped: Vec<_> = app
                            .services
                            .processes
                            .iter_mut()
                            .filter_map(|(id, child)| {
                                child.try_wait().ok().flatten().map(|_| id.clone())
                            })
                            .collect();
                        for id in stopped {
                            app.services.processes.remove(&id);
                            if id == "tunnel" {
                                app.features.ops.tunnel_running = false;
                                app.set_toast("内网穿透已停止", cx);
                            } else {
                                app.set_toast("站点预览已停止", cx);
                            }
                            cx.notify();
                        }
                        app.monitor_tick(cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }
}

impl Drop for GxboardApp {
    fn drop(&mut self) {
        self.flush_drafts();
        // 站点预览与穿透进程只随本次会话运行。
        for child in self.services.processes.values_mut() {
            stop_process_tree(child);
        }
    }
}

pub(super) fn stop_process_tree(child: &mut Child) {
    if !matches!(child.try_wait(), Ok(None)) {
        return;
    }
    let pid = child.id().to_string();
    let mut command = Command::new("taskkill.exe");
    command.args(["/PID", &pid, "/T", "/F"]);
    let _ = command.creation_flags(CREATE_NO_WINDOW).output();
    if matches!(child.try_wait(), Ok(None)) && child.kill().is_ok() {
        let _ = child.wait();
    }
}
