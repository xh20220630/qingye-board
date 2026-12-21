//! Operations extras: SFTP batch files, site profiles + local preview + remote
//! deployment via SFTP, self-signed SSL certificates, and Cloudflare quick
//! tunnels via the cloudflared binary.

use gpui_component::button::ButtonVariants;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use gpui::prelude::*;
use gpui::*;

use crate::store::SiteProfile;
use crate::theme::*;

use super::GxboardApp;
use super::state::InputId;

mod browser;
mod listing;
pub(super) use browser::Browser;

fn extra_id(prefix: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or_default();
    format!("{prefix}-{now}")
}

fn base_dir() -> PathBuf {
    // 证书、下载工具与隧道配置必须跟随当前实例的数据目录。
    crate::store::PersistentState::store_dir()
}

pub(crate) fn deployment_batch(local: &str, remote: &str) -> Result<String, String> {
    if remote.trim().is_empty()
        || [local, remote]
            .iter()
            .any(|p| p.contains(['\n', '\r', '\0', '*', '?', '[', ']', '"']))
    {
        return Err("请指定本地目录和远程目录，路径不能含有通配符、换行或引号".into());
    }
    if !std::path::Path::new(local.trim()).is_dir() {
        return Err("本地部署目录不存在".into());
    }
    let remote = quote_batch_path(remote);
    let local = quote_batch_path(local);
    Ok(format!(
        "-mkdir \"{remote}\"\nput -r \"{local}\" \"{remote}\"\nls -la \"{remote}\"\n"
    ))
}

pub(crate) fn remote_text(
    p: &crate::store::SshProfile,
    file: &str,
    change: Option<(&str, &str)>,
) -> Result<String, String> {
    if file.trim().is_empty()
        || file.trim().starts_with('-')
        || file.contains(['\0', '\n', '\r', '*', '?', '[', '"'])
    {
        return Err("请指定单个远程文件".into());
    }
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = temp.path().join("editor.txt");
    let remote = quote_batch_path(file);
    let local = quote_batch_path(&path.display().to_string());
    let transfer = |cmd: &str| {
        let result = crate::remote::sftp(p, cmd, 40);
        if result.code == Some(0) {
            Ok(())
        } else {
            Err(sftp_result_text(result))
        }
    };
    let read = || -> Result<String, String> {
        transfer(&format!("get \"{remote}\" \"{local}\"\n"))?;
        if path.metadata().map_err(|e| e.to_string())?.len() > 2 * 1024 * 1024 {
            return Err("编辑器支持 2 MiB 内的 UTF-8 文件".into());
        }
        fs::read_to_string(&path).map_err(|e| e.to_string())
    };
    let original = read()?;
    if let Some((seen, text)) = change {
        if original != seen {
            return Err("远程文件已变化，未覆盖。请先复制草稿，再重新读取。".into());
        }
        if text.len() > 2 * 1024 * 1024 {
            return Err("编辑器支持 2 MiB 内的 UTF-8 文件".into());
        }
        fs::write(&path, text).map_err(|e| e.to_string())?;
        transfer(&format!("put \"{local}\" \"{remote}\"\n"))?;
        let checked = read()?;
        if checked != text {
            return Err("已上传但回读不一致，请核对远程文件".into());
        }
        return Ok(checked);
    }
    Ok(original)
}
fn quote_batch_path(path: &str) -> String {
    path.trim()
        .replace('\\', "/")
        .replace(['\n', '\r'], "")
        .replace('"', "\\\"")
}

fn sftp_result_text(result: crate::net::CommandResult) -> String {
    let mut output = String::new();
    if let Some(error) = &result.error {
        output.push_str(error);
        output.push('\n');
    }
    if !result.stdout.is_empty() {
        output.push_str(&result.stdout);
    }
    if !result.stderr.is_empty() {
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str("[stderr]\n");
        output.push_str(&result.stderr);
    }
    if output.is_empty() {
        output = result
            .code
            .map_or_else(|| "连接已中断".into(), |n| format!("退出码 {n}"));
    }
    output
}

fn ensure_cloudflared() -> Result<PathBuf, String> {
    let bin_dir = base_dir().join("bin");
    let target = bin_dir.join("cloudflared.exe");
    if target.is_file() {
        return Ok(target);
    }
    fs::create_dir_all(&bin_dir).map_err(|error| error.to_string())?;
    let temporary = bin_dir.join("cloudflared-download.exe");
    let url = "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-windows-amd64.exe";
    let mut command = Command::new("curl.exe");
    command
        .args([
            "-L",
            "--fail",
            "--retry",
            "2",
            "--connect-timeout",
            "25",
            "--max-time",
            "600",
            "--silent",
            "--show-error",
            "-o",
        ])
        .arg(&temporary)
        .arg(url);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command.output().map_err(|error| error.to_string())?;
    if !output.status.success() {
        let _ = fs::remove_file(&temporary);
        return Err(format!(
            "下载 cloudflared 失败：{}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    fs::rename(&temporary, &target).map_err(|error| error.to_string())?;
    Ok(target)
}

fn read_tail(path: &PathBuf, max_lines: usize) -> String {
    fs::read_to_string(path)
        .map(|text| {
            let lines: Vec<&str> = text.lines().collect();
            lines[lines.len().saturating_sub(max_lines)..].join("\n")
        })
        .unwrap_or_default()
}

impl GxboardApp {
    fn extra_field(
        &self,
        label: &'static str,
        id: InputId,
        placeholder: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // 字段标题与输入框的间距跟随预览中的统一表单规范。
        crate::ui::form::stacked(label, self.input_box(id, placeholder, cx)).into_any_element()
    }

    // ---- SFTP --------------------------------------------------------------

    pub(super) fn edit_sftp(&mut self, save: bool, cx: &mut Context<Self>) {
        if self.features.ops.sftp_running {
            return;
        }
        let Some(p) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| Some(&p.id) == self.features.ops.selected_ssh.as_ref())
            .cloned()
        else {
            self.set_toast("请选择 SSH 档案", cx);
            return;
        };
        let Some(file) = self.features.ops.browser.selected_path() else {
            return;
        };
        if file.is_empty() || file.contains(['*', '?', '\r', '\n', '[']) || file.starts_with('-') {
            self.set_toast("请输入单个远程文件的路径", cx);
            return;
        }
        let pair = (p.id.clone(), file.clone());
        if save && self.features.ops.editing_file.as_ref() != Some(&pair) {
            self.set_toast("目标已改变，请重新读取", cx);
            return;
        }
        let generation = self.features.ops.file_generation;
        self.features.ops.browser.pause_refresh();
        let text = self.features.forms.sftp_text.clone();
        self.features.ops.sftp_running = true;
        self.features.ops.sftp_status = "正在传输文本…".into();
        cx.notify();
        let original = self.features.ops.edit_original.clone();
        let task = cx.background_spawn(async move {
            remote_text(
                &p,
                &file,
                save.then_some((original.as_str(), text.as_str())),
            )
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                let ops = &mut app.features.ops;
                ops.sftp_running = false;
                if save {
                    ops.invalidate_files(&pair.0, &listing::parent(&pair.1), &pair.1);
                }
                if ops.file_generation != generation
                    || ops.selected_ssh.as_ref() != Some(&pair.0)
                    || ops.browser.selected_path().as_ref() != Some(&pair.1)
                {
                    if ops.detail.files {
                        app.show_files(cx);
                    }
                    cx.notify();
                    return;
                }
                ops.sftp_status = match result {
                    Ok(text) => {
                        let draft = ops.file_drafts.remove(&pair);
                        ops.editing_file = Some(pair);
                        if let Some((original, draft)) = draft {
                            app.features.forms.sftp_text = draft;
                            let changed = original != text;
                            ops.edit_original = original;
                            if changed {
                                "已恢复草稿，远程文件已变化，请先复制草稿再重新读取".into()
                            } else {
                                "已恢复未保存的草稿".into()
                            }
                        } else if save {
                            ops.edit_original = text;
                            "已保存并回读验证".into()
                        } else {
                            ops.edit_original = text.clone();
                            app.features.forms.sftp_text = text;
                            "已读取远程文件".into()
                        }
                    }
                    Err(e) => e,
                };
                cx.notify();
            });
        })
        .detach()
    }

    fn confirm_transfer(
        &mut self,
        token: String,
        description: String,
        cx: &mut Context<Self>,
    ) -> bool {
        let previous = self.features.ops.transfer_confirmation.take();
        if previous.is_some_and(|(value, at)| value == token && at.elapsed().as_secs() < 12) {
            return true;
        }
        self.features.ops.transfer_confirmation = Some((token, std::time::Instant::now()));
        self.features.ops.sftp_status = format!("请在 12 秒内再次点击以确认{description}");
        self.set_toast(self.features.ops.sftp_status.clone(), cx);
        false
    }

    // ---- website deployment ------------------------------------------------

    pub(super) fn render_ops_sites(&self, cx: &mut Context<Self>) -> AnyElement {
        let selected_ssh_name = self
            .features
            .ops
            .selected_ssh
            .as_deref()
            .and_then(|id| {
                self.state
                    .ssh_profiles
                    .iter()
                    .find(|profile| profile.id == id)
            })
            .map(|profile| format!("{}@{}", profile.username, profile.host))
            .unwrap_or_else(|| "未选择（部署前请到服务器页选择 SSH）".to_string());

        let site_rows = self
            .state
            .sites
            .iter()
            .cloned()
            .map(|site| {
                let running = self
                    .software_processes
                    .contains_key(&format!("site:{}", site.id));
                let id_preview = site.id.clone();
                let id_deploy = site.id.clone();
                let id_delete = site.id.clone();
                let draft = site.clone();
                let preview_url = format!(
                    "http://127.0.0.1:{}/",
                    if site.port.trim().is_empty() {
                        "8090"
                    } else {
                        site.port.trim()
                    }
                );
                // 同一站点的预览、部署与路径信息始终收在一个面板内。
                crate::ui::workspace::panel()
                    .flex_none()
                    .gap(px(8.))
                    .w_full()
                    .p(px(14.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(WEIGHT_SEMIBOLD)
                                    .child(site.name.clone()),
                            )
                            .child(
                                div()
                                    .h(px(19.0))
                                    .px(px(6.0))
                                    .rounded(px(4.0))
                                    .bg(if running {
                                        // 部署状态使用主题色和文字双重标记，切换深浅色无需改写状态。
                                        success_color().opacity(0.11)
                                    } else {
                                        primary_soft()
                                    })
                                    .flex()
                                    .items_center()
                                    .text_size(px(10.0))
                                    .text_color(if running {
                                        success_text_color()
                                    } else {
                                        fg_muted()
                                    })
                                    .child(if running {
                                        "本地预览运行中"
                                    } else {
                                        "未启动预览"
                                    }),
                            )
                            .when(!site.domain.trim().is_empty(), |s| {
                                s.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(fg_muted())
                                        .child(site.domain.clone()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(fg_secondary())
                            .child(format!("本地：{}  ·  端口 {}", site.local_dir, site.port)),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(fg_muted())
                            .child(format!(
                                "远程目录：{}  ·  {}",
                                if site.remote_dir.trim().is_empty() {
                                    "(未设置)"
                                } else {
                                    site.remote_dir.as_str()
                                },
                                site.last_deploy
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                crate::app::command_button(
                                    format!("site-preview-{}", site.id),
                                    false,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.site_preview_toggle(id_preview.clone(), cx)
                                }))
                                .child(if running {
                                    "停止本地预览"
                                } else {
                                    "启动本地预览"
                                }),
                            )
                            .child(
                                crate::app::command_button(format!("site-open-{}", site.id), false)
                                    .ghost()
                                    .on_click(
                                        cx.listener(move |_, _, _, cx| cx.open_url(&preview_url)),
                                    )
                                    .child("打开预览 URL"),
                            )
                            .child(
                                crate::app::command_button(
                                    format!("site-deploy-{}", site.id),
                                    false,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.site_deploy(id_deploy.clone(), cx)
                                }))
                                .child("部署到 SSH 服务器"),
                            )
                            .child(self.action(
                                format!("edit-site-{}", site.id),
                                "编辑",
                                false,
                                cx,
                                move |app, cx| {
                                    if running {
                                        app.set_toast("编辑前请停止预览", cx);
                                        return;
                                    }
                                    let f = &mut app.features.forms;
                                    f.site_name = draft.name.clone();
                                    f.site_local_dir = draft.local_dir.clone();
                                    f.site_remote_dir = draft.remote_dir.clone();
                                    f.site_domain = draft.domain.clone();
                                    f.site_port = draft.port.clone();
                                    if !draft.ssh_id.is_empty() {
                                        app.ssh_select(&draft.ssh_id, cx)
                                    }
                                    app.features.ops.editing_site = Some(draft.id.clone());
                                    cx.notify()
                                },
                            ))
                            .child(
                                crate::app::command_button(
                                    format!("site-delete-{}", site.id),
                                    false,
                                )
                                .ghost()
                                .text_color(danger_text())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.site_delete(id_delete.clone(), cx)
                                }))
                                .child("删除"),
                            ),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();

        div()
            .id("ops-sites-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scroll()
            .px(px(22.0))
            .pt(px(16.0))
            // 部署依赖与当前连接分行显示，小窗口下目录输入和操作按钮可换行。
            .pb(px(18.))
            .gap(px(12.))
            .child(crate::ui::workspace::heading("globe", "网站部署"))
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(fg_muted())
                    .child("本地预览需要 Python。远程部署通过 OpenSSH 的 SFTP 上传目录。"),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(fg_secondary())
                    .child(format!("当前 SSH：{selected_ssh_name}")),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(div().w(px(180.0)).child(self.extra_field(
                        "站点名称",
                        InputId::SiteName,
                        "我的网站",
                        cx,
                    )))
                    .child(div().w(px(200.0)).child(self.extra_field(
                        "域名（可选）",
                        InputId::SiteDomain,
                        "example.com",
                        cx,
                    )))
                    .child(div().w(px(86.0)).child(self.extra_field(
                        "端口",
                        InputId::SitePort,
                        "8090",
                        cx,
                    ))),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w(px(180.)).child(self.extra_field(
                        "本地目录",
                        InputId::SiteLocalDir,
                        "C:\\sites\\my-site",
                        cx,
                    )))
                    .child(div().flex_1().min_w(px(180.)).child(self.extra_field(
                        "远程目录",
                        InputId::SiteRemoteDir,
                        "/var/www/my-site",
                        cx,
                    )))
                    .child(self.action(
                        "site-add",
                        if self.features.ops.editing_site.is_some() {
                            "保存修改"
                        } else {
                            "添加站点"
                        },
                        true,
                        cx,
                        |this, cx| this.site_add(cx),
                    )),
            )
            .when(self.features.ops.editing_site.is_some(), |s| {
                s.child(
                    self.action("cancel-edit-site", "取消编辑", false, cx, |app, cx| {
                        app.clear_site();
                        cx.notify()
                    }),
                )
            })
            .when(site_rows.is_empty(), |s| {
                s.child(
                    crate::ui::workspace::empty(
                        &crate::ui::art::FOLDER,
                        "还没有站点",
                        "填写本地目录后点击「添加站点」",
                    )
                    .py(px(22.)),
                )
            })
            .children(site_rows)
            .into_any_element()
    }

    pub(super) fn site_add(&mut self, cx: &mut Context<Self>) {
        let local_dir = self.features.forms.site_local_dir.trim().to_string();
        if local_dir.is_empty() || !std::path::Path::new(&local_dir).is_dir() {
            self.set_toast("本地目录不存在，请填写一个已存在的目录", cx);
            return;
        }
        let port_text = self.features.forms.site_port.trim().to_string();
        let port = if port_text.is_empty() {
            "8090".to_string()
        } else if port_text.parse::<u16>().is_ok_and(|p| p > 0) {
            port_text
        } else {
            self.set_toast("端口必须是数字", cx);
            return;
        };
        let ssh_id = self.features.ops.selected_ssh.clone().unwrap_or_default();
        let name = self.features.forms.site_name.trim().to_string();
        let site = SiteProfile {
            id: extra_id("site"),
            name: if name.is_empty() {
                format!("网站 {}", self.state.sites.len() + 1)
            } else {
                name
            },
            domain: self.features.forms.site_domain.trim().to_string(),
            local_dir,
            remote_dir: self.features.forms.site_remote_dir.trim().to_string(),
            port,
            ssh_id,
            last_ok: None,
            last_deploy: "尚未部署".to_string(),
        };
        if let Some(id) = self.features.ops.editing_site.clone() {
            if self.software_processes.contains_key(&format!("site:{id}")) {
                self.set_toast("请先停止站点预览", cx);
                return;
            }
            if let Some(old) = self.state.sites.iter_mut().find(|s| s.id == id) {
                *old = SiteProfile {
                    id,
                    last_deploy: old.last_deploy.clone(),
                    last_ok: old.last_ok,
                    ..site
                };
            }
        } else {
            self.state.sites.push(site);
        }
        self.clear_site();
        self.persist();
        cx.notify();
    }

    fn clear_site(&mut self) {
        self.features.ops.editing_site = None;
        self.features.forms.site_name.clear();
        self.features.forms.site_domain.clear();
        self.features.forms.site_local_dir.clear();
        self.features.forms.site_remote_dir.clear();
        self.features.forms.site_port.clear();
        self.features.active_input = None;
    }

    pub(super) fn site_preview_toggle(&mut self, id: String, cx: &mut Context<Self>) {
        let key = format!("site:{id}");
        if let Some(mut child) = self.software_processes.remove(&key) {
            crate::app::software_runtime::stop_process_tree(&mut child);
            self.set_toast("本地预览已停止", cx);
            cx.notify();
            return;
        }
        let Some(site) = self.state.sites.iter().find(|site| site.id == id).cloned() else {
            return;
        };
        if !std::path::Path::new(&site.local_dir).is_dir() {
            self.set_toast("本地目录不存在", cx);
            return;
        }
        let port = site.port.parse::<u16>().unwrap_or(8090);
        let mut command = Command::new("python.exe");
        command
            .args([
                "-m",
                "http.server",
                &port.to_string(),
                "--bind",
                "127.0.0.1",
                "--directory",
                &site.local_dir,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        match command.spawn() {
            Ok(child) => {
                self.software_processes.insert(key, child);
                self.set_toast(format!("本地预览已启动：http://127.0.0.1:{port}/"), cx);
            }
            Err(error) => {
                self.set_toast(format!("无法启动 python http.server：{error}"), cx);
            }
        }
        cx.notify();
    }

    pub(super) fn site_deploy(&mut self, id: String, cx: &mut Context<Self>) {
        if self.features.ops.sftp_running {
            self.set_toast("SFTP 正在执行其他任务", cx);
            return;
        }
        let Some(site) = self.state.sites.iter().find(|site| site.id == id).cloned() else {
            return;
        };
        if site.remote_dir.trim().is_empty() {
            self.set_toast("请编辑站点并保存远程目录", cx);
            return;
        }
        let selected = if site.ssh_id.is_empty() {
            self.features.ops.selected_ssh.as_deref()
        } else {
            Some(site.ssh_id.as_str())
        };
        let Some(profile) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| Some(p.id.as_str()) == selected)
            .cloned()
        else {
            self.set_toast("站点没有可用的 SSH 连接，请重新选择并保存", cx);
            return;
        };
        let commands = match deployment_batch(&site.local_dir, &site.remote_dir) {
            Ok(c) => c,
            Err(e) => {
                self.set_toast(e, cx);
                return;
            }
        };
        if !self.confirm_transfer(
            format!("{}:{}:{}:{}", site.id, profile.id, profile.host, commands),
            format!("部署到 {} · {}", profile.host, site.remote_dir),
            cx,
        ) {
            return;
        }
        self.features.ops.sftp_running = true;
        self.features.ops.sftp_status = format!("正在部署 {}…", site.name);
        self.features.active_input = None;
        cx.notify();
        let deploy_id = id.clone();
        let server = profile.id.clone();
        let destination = site.remote_dir.clone();
        let task =
            cx.background_spawn(async move { crate::remote::sftp(&profile, &commands, 180) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.features.ops.sftp_running = false;
                this.features.ops.invalidate_files(
                    &server,
                    &listing::parent(&destination),
                    &destination,
                );
                let output = sftp_result_text(result.clone());
                let ok = result.error.is_none()
                    && result.code == Some(0)
                    && !output.contains("No such file");
                if this.features.ops.detail.files {
                    this.show_files(cx);
                }
                this.features.ops.sftp_status = if ok {
                    "部署完成".into()
                } else {
                    "部署未完成，请查看站点详情".into()
                };
                this.set_toast(this.features.ops.sftp_status.clone(), cx);
                if let Some(site) = this
                    .state
                    .sites
                    .iter_mut()
                    .find(|site| site.id == deploy_id)
                {
                    site.last_ok = Some(ok);
                    site.last_deploy = if ok {
                        "已部署（SFTP put -r）".to_string()
                    } else {
                        format!(
                            "部署失败：{}",
                            output.lines().take(2).collect::<Vec<_>>().join(" | ")
                        )
                    };
                }
                this.persist();
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn site_delete(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(mut child) = self.software_processes.remove(&format!("site:{id}")) {
            crate::app::software_runtime::stop_process_tree(&mut child);
        }
        if self.features.ops.editing_site.as_deref() == Some(&id) {
            self.clear_site()
        }
        self.state.sites.retain(|site| site.id != id);
        self.persist();
        cx.notify();
    }

    // ---- SSL certificate ----------------------------------------------------

    pub(super) fn render_ops_ssl(&self, cx: &mut Context<Self>) -> AnyElement {
        let output = if self.features.ops.ssl_output.is_empty() {
            format!(
                "自签名证书会以 PEM 保存到 {}，证书是真实 X.509 证书，但需要客户端手动信任。",
                base_dir().join("certs").display()
            )
        } else {
            self.features.ops.ssl_output.clone()
        };
        div()
            .id("ops-ssl-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scroll()
            .px(px(22.0))
            .pt(px(16.0))
            .pb(px(18.0))
            // 证书和站点使用相同的标题层级，操作组换行时保留整行日志宽度。
            .gap(px(12.))
            .child(crate::ui::workspace::heading(
                "shield-check",
                "SSL 证书 · 本地签发",
            ))
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(fg_muted())
                    .child("自签名证书和私钥以 PEM 保存。申请公共证书需要通过 ACME 域名验证。"),
            )
            .child(self.extra_field(
                "域名 / 主机名",
                InputId::SslDomain,
                "localhost 或 example.com",
                cx,
            ))
            .child(self.action(
                "ssl-generate",
                "生成 / 轮换自签名证书",
                true,
                cx,
                |this, cx| this.ssl_generate(cx),
            ))
            .child(self.extra_field(
                "ACME · 现有网站根目录（HTTP-01）",
                InputId::Webroot,
                "已对公网开放 80 端口的站点目录",
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        self.action("acme", "使用 Certbot 申请", false, cx, |app, cx| {
                            app.acme(false, cx)
                        }),
                    )
                    .child(
                        self.action("renew", "续期 Certbot 证书", false, cx, |app, cx| {
                            app.acme(true, cx)
                        }),
                    )
                    .child(
                        self.action("certs", "自签名证书目录", false, cx, |app, cx| {
                            let dir = base_dir().join("certs");
                            let _ = fs::create_dir_all(&dir);
                            if let Err(e) = Command::new("explorer.exe").arg(dir).spawn() {
                                app.set_toast(e.to_string(), cx)
                            }
                        }),
                    ),
            )
            .child(
                crate::ui::workspace::code_block()
                    .id("ssl-output")
                    .w_full()
                    .min_h(px(240.))
                    .overflow_y_scroll()
                    .child(output),
            )
            .into_any_element()
    }

    pub(super) fn ssl_generate(&mut self, cx: &mut Context<Self>) {
        let domain = self.features.forms.ssl_domain.trim().to_lowercase();
        if domain.is_empty() || domain.contains('/') || domain.contains(' ') {
            self.features.ops.ssl_output =
                "请输入有效域名，例如 localhost 或 example.com".to_string();
            cx.notify();
            return;
        }
        let generated = rcgen::generate_simple_self_signed(vec![domain.clone()]);
        match generated {
            Ok(certified) => {
                let dir = base_dir().join("certs");
                if let Err(error) = fs::create_dir_all(&dir) {
                    self.features.ops.ssl_output = format!("无法创建证书目录：{error}");
                    cx.notify();
                    return;
                }
                let safe: String = domain
                    .chars()
                    .map(|character| {
                        if character.is_ascii_alphanumeric() || character == '.' || character == '-'
                        {
                            character
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let safe = if dir.join(format!("{safe}.crt")).exists()
                    || dir.join(format!("{safe}.key")).exists()
                {
                    format!("{safe}-{}", uuid::Uuid::new_v4())
                } else {
                    safe
                };
                let cert_path = dir.join(format!("{safe}.crt"));
                let key_path = dir.join(format!("{safe}.key"));
                let cert_pem = certified.cert.pem();
                let key_pem = certified.signing_key.serialize_pem();
                if let Err(error) = fs::write(&cert_path, &cert_pem) {
                    self.features.ops.ssl_output = format!("写证书失败：{error}");
                    cx.notify();
                    return;
                }
                if let Err(error) = fs::write(&key_path, key_pem) {
                    self.features.ops.ssl_output = format!("写私钥失败：{error}");
                    cx.notify();
                    return;
                }
                self.features.ops.ssl_output = format!(
                    "已为 {domain} 生成自签名证书\n\n证书：{}\n私钥：{}\n主题备用名称 (SAN)：{domain}\n编码：PEM / X.509\n\n证书内容预览：\n{}",
                    cert_path.display(),
                    key_path.display(),
                    cert_pem.lines().take(12).collect::<Vec<_>>().join("\n")
                );
                self.set_toast("SSL 自签名证书已生成", cx);
            }
            Err(error) => {
                self.features.ops.ssl_output = format!("证书生成失败：{error}");
            }
        }
        cx.notify();
    }

    // ---- cloudflared tunnel ------------------------------------------------

    pub(super) fn tunnel_toggle(&mut self, cx: &mut Context<Self>) {
        if self.features.ops.tunnel_running {
            if let Some(mut child) = self.software_processes.remove("tunnel") {
                crate::app::software_runtime::stop_process_tree(&mut child);
            }
            self.features.ops.tunnel_running = false;
            self.features.ops.tunnel_output = "隧道已停止".to_string();
            cx.notify();
            return;
        }
        let token = self.features.forms.tunnel_token.trim().to_string();
        let local_url = self.features.forms.tunnel_url.trim().to_string();
        if token.is_empty() && local_url.is_empty() {
            self.features.ops.tunnel_output =
                "请填写本地服务 URL（或填写 Tunnel Token）".to_string();
            cx.notify();
            return;
        }

        if self.features.ops.tunnel_starting {
            return;
        }
        if token.is_empty()
            && !url::Url::parse(&local_url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
        {
            self.set_toast("本地服务需要 HTTP 或 HTTPS 地址", cx);
            return;
        }
        self.features.ops.tunnel_starting = true;
        self.features.ops.tunnel_output = "正在准备 cloudflared 并等待隧道地址…".into();
        self.features.ops.tunnel_public_url.clear();
        cx.notify();
        let task = cx.background_spawn(async move { launch_tunnel(token, local_url) });
        cx.spawn(async move |this, cx| {
            let mut result = Some(task.await);
            let _ = this.update(cx, |app, cx| {
                let ops = &mut app.features.ops;
                ops.tunnel_starting = false;
                match result.take().unwrap() {
                    Ok((child, url, log)) => {
                        app.software_processes.insert("tunnel".to_string(), child);
                        ops.tunnel_running = true;
                        ops.tunnel_public_url = url.clone();
                        ops.tunnel_output = format!("隧道进程已启动   {url}\n\n{log}");
                    }
                    Err(message) => ops.tunnel_output = message,
                }
                cx.notify()
            });
            if let Some(Ok((mut child, _, _))) = result {
                super::software_runtime::stop_process_tree(&mut child)
            }
        })
        .detach()
    }

    pub(super) fn acme(&mut self, renew: bool, cx: &mut Context<Self>) {
        use std::os::windows::process::CommandExt;
        let domain = self.features.forms.ssl_domain.trim();
        let root = self.features.forms.webroot.trim();
        let mut command = Command::new("certbot.exe");
        if renew {
            command.arg("renew");
        } else {
            if !std::path::Path::new(root).is_dir()
                || !domain.contains('.')
                || domain.starts_with('-')
                || !domain
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
            {
                self.set_toast("请提供公网域名和已对外提供 HTTP 服务的网站根目录", cx);
                return;
            }
            command.args(["certonly", "--webroot", "-w", root, "-d", domain]);
        }
        match command.creation_flags(0x10).spawn() {
            Ok(_) => {
                self.features.ops.ssl_output =
                    "请在 Certbot 窗口中完成交互与域名验证，签发结果及路径以 Certbot 输出为准。"
                        .into()
            }
            Err(e) => {
                self.features.ops.ssl_output =
                    format!("未能启动 certbot.exe，请检查安装和 PATH。\n{e}")
            }
        }
        cx.notify()
    }
}

fn launch_tunnel(
    token: String,
    local_url: String,
) -> Result<(std::process::Child, String, String), String> {
    let executable = ensure_cloudflared()?;
    let rt = base_dir()
        .join("soft-services")
        .join("runtime")
        .join("tunnel");
    let _ = fs::create_dir_all(&rt);
    let log_path = rt.join("cloudflared.log");
    let _ = fs::write(&log_path, "");
    let mut command = Command::new(&executable);
    if token.is_empty() {
        command.args(["tunnel", "--url", &local_url, "--no-autoupdate"]);
    } else {
        command.args(["tunnel", "run"]).env("TUNNEL_TOKEN", &token);
    }
    let stdout = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .ok()
        .map(Stdio::from)
        .unwrap_or_else(Stdio::null);
    let stderr = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .ok()
        .map(Stdio::from)
        .unwrap_or_else(Stdio::null);
    command.stdin(Stdio::null()).stdout(stdout).stderr(stderr);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }

    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let mut address = String::new();
    for _ in 0..if token.is_empty() { 40 } else { 4 } {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "cloudflared 退出 {status}\n{}",
                read_tail(&log_path, 12)
            ));
        }
        let log = read_tail(&log_path, 50);
        if let Some(url) = log
            .split_whitespace()
            .find(|s| s.starts_with("https://") && s.ends_with(".trycloudflare.com"))
        {
            address = url.to_owned();
            break;
        }
    }
    Ok((child, address, read_tail(&log_path, 20)))
}
