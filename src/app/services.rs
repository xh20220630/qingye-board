use super::{
    DetailTab, GxboardApp, Software, load_catalog, software_runtime as rt, state::InputId,
};
use crate::{model::SoftwareVersion, store::PersistentState, theme::*};
use gpui::{prelude::*, *};
use gpui_component::dialog::{Dialog, DialogFooter};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, atomic::Ordering::Relaxed},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Services {
    pub installs: HashMap<String, Arc<rt::Download>>,
    pub(super) starting: HashSet<String>,
    confirmation: String,
    config: Option<PathBuf>,
    advanced: bool,
    log: String,
    log_text: String,
    pub(super) next_checks: HashMap<String, std::time::Instant>,
}

pub fn root(path: &str) -> PathBuf {
    if path.is_empty() {
        PersistentState::store_dir().join("soft-services")
    } else {
        PathBuf::from(path)
    }
}

fn binary_version(bin: &Path, source: &str) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    if let Some(package) = source.strip_prefix("npm:")
        && let Some(base) = bin.parent()
    {
        let file = base.join("node_modules").join(package).join("package.json");
        if fs::metadata(&file).is_ok_and(|v| v.len() < 1024 * 1024)
            && let Ok(bytes) = fs::read(file)
            && let Ok(info) = serde_json::from_slice::<serde_json::Value>(&bytes)
            && let Some(v) = info["version"]
                .as_str()
                .filter(|v| v.len() <= 64 && !v.is_empty() && !v.contains(char::is_whitespace))
        {
            return Some(v.to_owned());
        }
    }
    let wide = bin
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<u16>>();
    // Read version resources without launching an executable discovered on PATH.
    unsafe {
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), std::ptr::null_mut());
        if size == 0 || size > 4 * 1024 * 1024 {
            return None;
        }
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        if GetFileVersionInfoW(wide.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let mut raw = std::ptr::null_mut();
        let mut len = 0;
        if VerQueryValueW(
            data.as_ptr().cast(),
            [92u16, 0].as_ptr(),
            &mut raw,
            &mut len,
        ) == 0
            || raw.is_null()
            || (len as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let info = raw.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        let (hi, lo) = (info.dwProductVersionMS, info.dwProductVersionLS);
        let (hi, lo) = if hi == 0 && lo == 0 {
            (info.dwFileVersionMS, info.dwFileVersionLS)
        } else {
            (hi, lo)
        };
        if hi == 0 && lo == 0 {
            return None;
        }
        Some(format!(
            "{}.{}.{}{}",
            hi >> 16,
            hi & 65535,
            lo >> 16,
            if lo & 65535 != 0 {
                format!(".{}", lo & 65535)
            } else {
                String::new()
            }
        ))
    }
}
fn system_binary(id: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| {
            rt::candidates_for(id)
                .iter()
                .map(|name| dir.join(name))
                .find(|p| p.is_file())
        })
}

fn select(sw: &mut Software, selected: Option<String>) {
    sw.active_version = selected
        .filter(|s| sw.versions.iter().any(|v| v.installed && v.version == *s))
        .or_else(|| {
            sw.versions
                .iter()
                .find(|v| v.installed)
                .map(|v| v.version.clone())
        });
    for v in &mut sw.versions {
        v.active = Some(&v.version) == sw.active_version.as_ref();
    }
}

pub fn catalog(path: &str, previous: &[Software], live: bool) -> Vec<Software> {
    scan_catalog(path, previous, live, system_binary)
}

fn scan_catalog(
    path: &str,
    previous: &[Software],
    live: bool,
    find_system: impl Fn(&str) -> Option<PathBuf>,
) -> Vec<Software> {
    let apps = root(path).join("apps");
    let mut list = load_catalog();
    for sw in &mut list {
        let old = previous.iter().find(|s| s.id == sw.id);
        sw.running = live && old.is_some_and(|s| s.running);
        sw.running_version = old
            .filter(|_| sw.running)
            .and_then(|s| s.running_version.clone());
        sw.default_port = old.and_then(|s| s.default_port).or(sw.default_port);
        sw.config_path = None;
        sw.log_files.clear();
        // The rustup entry tracks the isolated toolchain, not a system rustc shim.
        let external = if sw.is_service || sw.id == "rust" {
            None
        } else {
            find_system(&sw.id)
        };
        for v in &mut sw.versions {
            let saved = old.and_then(|s| {
                s.versions
                    .iter()
                    .find(|e| e.version == v.version && e.installed)
            });
            let dir = apps.join(&sw.id).join(&v.version);
            let system = v.url.is_empty();
            let npm = v.url.starts_with("npm:");
            let other = saved.filter(|e| {
                let saved_dir = Path::new(&e.install_dir);
                !system
                    && (!npm
                        || saved_dir.ends_with(Path::new("apps").join(&sw.id).join(&v.version)))
                    && saved_dir.is_dir()
            });
            v.install_dir =
                other.map_or_else(|| dir.display().to_string(), |e| e.install_dir.clone());
            let mut bin = if system || v.url.starts_with("ps:") {
                None
            } else {
                rt::find_binary(&sw.id, &v.install_dir, other.map_or("", |e| &e.bin_path))
            };
            if bin.is_none()
                && (system || npm || v.url.starts_with("ps:"))
                && let Some(p) = &external
            {
                bin = Some(p.clone());
                v.install_dir = p.parent().unwrap_or(p).display().to_string();
                v.detected_version = Some(binary_version(p, &v.url).unwrap_or("版本未声明".into()));
                v.label = "系统 PATH".into();
            }
            v.installed = bin.is_some();
            v.bin_path = bin.map(|p| p.display().to_string()).unwrap_or_default();
            v.running = sw.running_version.as_ref() == Some(&v.version);
            v.port = if v.running {
                saved.and_then(|e| e.port)
            } else {
                None
            };
        }
        sw.versions.retain(|v| !v.url.is_empty() || v.installed);
        if let Some(bin) = external
            && !sw
                .versions
                .iter()
                .any(|v| v.url.is_empty() || v.url.starts_with("ps:") || v.url.starts_with("npm:"))
            && !sw.versions.iter().any(|v| Path::new(&v.bin_path) == bin)
        {
            sw.versions.push(SoftwareVersion {
                version: "system".into(),
                label: "系统 PATH".into(),
                detected_version: Some(binary_version(&bin, "").unwrap_or("版本未声明".into())),
                installed: true,
                install_dir: bin.parent().unwrap_or(&bin).display().to_string(),
                bin_path: bin.display().to_string(),
                ..Default::default()
            });
        }
        select(sw, old.and_then(|s| s.active_version.clone()));
    }
    list
}

fn marker(v: &SoftwareVersion) -> PathBuf {
    Path::new(&v.install_dir).join(".gxboard-install")
}
pub(super) fn managed(id: &str, v: &SoftwareVersion) -> bool {
    let path = Path::new(&v.install_dir);
    !v.url.is_empty()
        && !v.url.starts_with("ps:")
        && path.is_absolute()
        && path.ends_with(Path::new("apps").join(id).join(&v.version))
        && fs::read_to_string(marker(v)).ok().as_deref() == Some(&format!("{id}/{}", v.version))
}

fn install(id: &str, v: &SoftwareVersion, job: &rt::Download) -> Result<(String, PathBuf), String> {
    let dir = Path::new(&v.install_dir);
    if !dir.is_absolute() || !dir.ends_with(Path::new("apps").join(id).join(&v.version)) {
        return Err("安装路径无效".into());
    }
    if dir.exists() {
        return Err("安装目录已存在，请刷新或选择其他安装目录".into());
    }
    let result = rt::install_version(id, &v.version, &v.url, &v.install_dir, job);
    let detail = match result {
        Ok(detail) => detail,
        Err(e) => {
            if dir.exists() {
                let _ = fs::rename(
                    dir,
                    dir.with_file_name(format!("{}.failed-{}", v.version, uuid::Uuid::new_v4())),
                );
            }
            return Err(e);
        }
    };
    let binary = if v.url.starts_with("ps:") {
        system_binary(id)
    } else {
        fs::write(marker(v), format!("{id}/{}", v.version)).map_err(|e| e.to_string())?;
        rt::find_binary(id, &v.install_dir, "")
    };
    Ok((
        detail,
        binary.ok_or("安装器已结束，未找到对应的可执行文件")?,
    ))
}

fn log_names(id: &str) -> Vec<String> {
    let mut names = vec!["stdout.log".into(), "stderr.log".into()];
    if let Ok(entries) = fs::read_dir(rt::runtime_dir(id).join("logs")) {
        for file in entries.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if file.file_type().is_ok_and(|t| t.is_file())
                && name.ends_with(".log")
                && !names.contains(&name)
            {
                names.push(name)
            }
        }
    }
    names
}

pub(super) fn tail(path: &Path) -> std::io::Result<String> {
    let mut f = fs::File::open(path)?;
    f.seek(SeekFrom::Start(
        f.metadata()?.len().saturating_sub(256 * 1024),
    ))?;
    let mut buf = Vec::new();
    f.take(256 * 1024).read_to_end(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

impl GxboardApp {
    pub(super) fn refresh_software(&mut self, cx: &mut Context<Self>) {
        self.catalog = catalog(&self.state.install_root, &self.catalog, true);
        self.persist();
        let (total, installed, running) = self.counts();
        self.set_toast(
            format!("已扫描 {total} 款软件 · 已安装 {installed} · 运行中 {running}"),
            cx,
        );
        cx.notify();
    }

    pub(in crate::app) fn install_settings(
        &self,
        dialog: Dialog,
        cx: &mut Context<Self>,
    ) -> Dialog {
        dialog
            .title("安装目录")
            .description("新版本将安装到此目录的 apps 子目录，已安装的版本和服务数据保留在原处。")
            .child(self.input_box(InputId::InstallRoot, "请输入绝对路径", cx))
            .footer(
                DialogFooter::new()
                    .child(self.dialog_action(
                        "default-path",
                        "恢复默认",
                        false,
                        cx,
                        |app, cx| {
                            app.features.forms.install_root = root("").display().to_string();
                            cx.notify()
                        },
                    ))
                    .child(div().flex_1())
                    .child(
                        self.dialog_action("cancel-path", "取消", false, cx, |app, cx| {
                            app.close_overlay(cx)
                        }),
                    )
                    .child(
                        self.dialog_action("save-path", "保存", true, cx, |app, cx| {
                            let path = PathBuf::from(app.features.forms.install_root.trim());
                            if !app.services.installs.is_empty() {
                                app.set_toast("请等待安装结束", cx);
                                return;
                            }
                            if !path.is_absolute() {
                                app.set_toast("请输入绝对路径", cx);
                                return;
                            }
                            if let Err(e) = fs::create_dir_all(path.join("apps")) {
                                app.set_toast(e.to_string(), cx);
                                return;
                            }
                            app.state.install_root = path.display().to_string();
                            app.close_overlay(cx);
                            app.refresh_software(cx);
                        }),
                    ),
            )
    }

    pub(super) fn confirm_install(&mut self, id: String, version: String, cx: &mut Context<Self>) {
        self.overlay = Some(super::Overlay::Install { id, version });
        cx.notify()
    }
    pub(in crate::app) fn install_review(
        &self,
        dialog: Dialog,
        id: &str,
        version: &str,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let Some((sw, v)) = self.catalog.iter().find(|s| s.id == id).and_then(|s| {
            s.versions
                .iter()
                .find(|v| v.version == version)
                .map(|v| (s, v))
        }) else {
            return dialog.title("安装包已不可用");
        };
        let script = v.url.starts_with("ps:");
        let source = if let Some(package) = v.url.strip_prefix("npm:") {
            format!("npm · {package}")
        } else if script {
            v.url.clone()
        } else {
            url::Url::parse(&v.url)
                .map(|u| u.origin().ascii_serialization())
                .unwrap_or_default()
        };
        let hint = if script {
            "将执行外部 PowerShell 脚本。安装位置由脚本决定，可能更改用户目录和环境变量。"
        } else if v.url.starts_with("npm:") {
            "将通过 npm 安装包和依赖，可能运行包的安装脚本。"
        } else if v.url.ends_with(".exe") {
            "将运行下载的安装程序，可能需要额外权限或更改系统配置。"
        } else {
            "将下载并解压到以下目录，安装后可在版本列表中切换。"
        };
        let id = id.to_owned();
        let version = version.to_owned();
        dialog
            .title(format!("安装 {} · {}", sw.name, version))
            .description(hint)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(format!("来源  {source}"))
                    .when(!script, |s| {
                        s.child(
                            div()
                                .p_2()
                                .rounded_md()
                                .font_family(MONO)
                                .bg(inset_color())
                                .child(v.install_dir.clone()),
                        )
                    }),
            )
            .footer(
                DialogFooter::new()
                    .child(self.dialog_action(
                        "cancel-install",
                        "取消",
                        false,
                        cx,
                        Self::close_overlay,
                    ))
                    .child(self.dialog_action(
                        "confirm-install",
                        "确认安装",
                        true,
                        cx,
                        move |a, cx| {
                            a.close_overlay(cx);
                            a.start_install(id.clone(), version.clone(), cx)
                        },
                    )),
            )
    }
    pub(super) fn start_install(&mut self, id: String, version: String, cx: &mut Context<Self>) {
        if self.services.installs.contains_key(&id) {
            self.open_software_details(&id, DetailTab::Versions, cx);
            return;
        }
        let Some(v) = self
            .catalog
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| s.versions.iter().find(|v| v.version == version))
            .cloned()
        else {
            return;
        };
        if v.installed || v.url.is_empty() {
            self.set_toast("该版本已安装", cx);
            return;
        }
        let job = Arc::new(rt::Download::default());
        self.services.installs.insert(id.clone(), job.clone());
        self.open_software_details(&id, DetailTab::Versions, cx);
        let key = id.clone();
        let task = cx.background_spawn(async move { install(&key, &v, &job) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                app.services.installs.remove(&id);
                match result {
                    Ok((detail, path)) => {
                        if let Some(sw) = app.catalog.iter_mut().find(|s| s.id == id) {
                            if let Some(v) = sw.versions.iter_mut().find(|v| v.version == version) {
                                v.installed = true;
                                v.bin_path = path.display().to_string();
                            }
                            select(sw, Some(version));
                        }
                        app.persist();
                        app.set_toast(detail, cx);
                    }
                    Err(error) => app.set_toast(error, cx),
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn install_status(&self, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let job = self.services.installs[id].clone();
        let installing = job.installing.load(Relaxed);
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(8.))
            .child(gpui_component::spinner::Spinner::new())
            .child(if installing {
                "正在安装…".to_string()
            } else {
                format!("已下载 {:.1} MB", job.bytes.load(Relaxed) as f64 / 1048576.)
            })
            .when(!installing, |s| {
                s.child(
                    self.action("cancel-download", "取消下载", false, cx, move |_, _| {
                        job.cancelled.store(true, Relaxed)
                    }),
                )
            })
            .into_any_element()
    }

    pub(super) fn version_actions(
        &self,
        sw: &Software,
        v: &SoftwareVersion,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let folder = v.install_dir.clone();
        let id = sw.id.clone();
        let version = v.version.clone();
        let bin = v.bin_path.clone();
        let env_id = sw.id.clone();
        let env_root = folder.clone();
        let token = format!("{id}:{version}");
        div()
            .flex()
            .gap(px(8.))
            .mt(px(5.))
            .child(self.action(
                format!("open-{version}"),
                "打开目录",
                false,
                cx,
                move |app, cx| {
                    if let Err(e) = Command::new("explorer.exe").arg(&folder).spawn() {
                        app.set_toast(e.to_string(), cx)
                    }
                },
            ))
            .when(!sw.is_service, |s| {
                s.child(self.action(
                    format!("env-{version}"),
                    "使用此版本打开终端",
                    false,
                    cx,
                    move |app, cx| {
                        let Some(dir) = Path::new(&bin).parent() else {
                            return;
                        };
                        let paths = std::env::var_os("PATH").unwrap_or_default();
                        if let Ok(path) = std::env::join_paths(
                            std::iter::once(dir.to_owned()).chain(std::env::split_paths(&paths)),
                        ) {
                            use std::os::windows::process::CommandExt;
                            let mut cmd = Command::new("cmd.exe");
                            if env_id == "rust" && Path::new(&env_root).join("rustup").is_dir() {
                                cmd.env("RUSTUP_HOME", Path::new(&env_root).join("rustup"))
                                    .env("CARGO_HOME", Path::new(&env_root).join("cargo"));
                            }
                            if env_id == "java"
                                && let Some(root) = dir.parent()
                            {
                                cmd.env("JAVA_HOME", root);
                            }
                            if let Err(e) = cmd
                                .arg("/D")
                                .arg("/K")
                                .env("PATH", path)
                                .creation_flags(0x10)
                                .spawn()
                            {
                                app.set_toast(e.to_string(), cx)
                            }
                        }
                    },
                ))
            })
            .when(managed(&sw.id, v) && !v.running, |s| {
                s.child(self.action(
                    format!("remove-{version}"),
                    if self.services.confirmation == token {
                        "确认移至回收目录"
                    } else {
                        "卸载"
                    },
                    false,
                    cx,
                    move |app, cx| {
                        if app.services.confirmation != token {
                            app.services.confirmation = token.clone();
                            cx.notify();
                            return;
                        }
                        app.services.confirmation.clear();
                        let msg = app
                            .remove_installed_version(&id, &version, cx)
                            .unwrap_or_else(|e| e);
                        app.set_toast(msg, cx)
                    },
                ))
            })
            .into_any_element()
    }

    pub(super) fn remove_installed_version(
        &mut self,
        id: &str,
        version: &str,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        if self.services.starting.contains(id) {
            return Err("正在启动，无法移除".into());
        }
        let sw = self
            .catalog
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or("软件不存在")?;
        let v = sw
            .versions
            .iter_mut()
            .find(|v| v.version == version && !v.running && managed(id, v))
            .ok_or("只能移除未运行的托管版本")?;
        let dir = Path::new(&v.install_dir);
        let trash = dir
            .parent()
            .ok_or("安装目录无效")?
            .join(".removed")
            .join(format!("{}-{}", version, uuid::Uuid::new_v4()));
        fs::create_dir_all(trash.parent().unwrap())
            .and_then(|_| fs::rename(dir, &trash))
            .map_err(|e| e.to_string())?;
        v.installed = false;
        v.bin_path.clear();
        select(sw, sw.active_version.clone());
        self.refresh_software(cx);
        Ok(format!("已卸载 · 原文件保留于 {}", trash.display()))
    }
    pub(super) fn toggle_service_running(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.services.starting.contains(id) {
            self.set_toast("服务正在启动", cx);
            return;
        }
        let Some(sw) = self.catalog.iter().find(|s| s.id == id && s.is_service) else {
            return;
        };
        if sw.running {
            if let Some(mut child) = self.software_processes.remove(id) {
                rt::stop_process_tree(&mut child)
            }
            self.mark_stopped(id, cx);
            return;
        }
        let Some(v) = sw
            .versions
            .iter()
            .find(|v| v.active && v.installed)
            .cloned()
        else {
            self.set_toast("请先安装并选择版本", cx);
            return;
        };
        let id = id.to_owned();
        let key = id.clone();
        let port = sw.default_port;
        self.services.starting.insert(id.clone());
        self.set_toast("正在启动服务…", cx);
        cx.notify();
        let login = self.state.logins.get(&id).cloned();
        let task = cx.background_spawn(async move {
            rt::start_service(&key, &v.install_dir, &v.bin_path, port, login)
        });
        cx.spawn(async move |this, cx| {
            let mut result = Some(task.await);
            let _ = this.update(cx, |app, cx| {
                app.services.starting.remove(&id);
                match result.take().unwrap() {
                    Ok(child) => {
                        app.software_processes.insert(id.clone(), child);
                        if let Some(sw) = app.catalog.iter_mut().find(|s| s.id == id) {
                            sw.running = true;
                            sw.running_version = Some(v.version.clone());
                            for item in &mut sw.versions {
                                item.running = item.version == v.version;
                                item.port = port.filter(|_| item.running);
                            }
                        }
                        app.persist();
                        app.set_toast(format!("{id} 已启动"), cx)
                    }
                    Err(message) => app.set_toast(message, cx),
                }
                cx.notify()
            });
            if let Some(Ok(mut orphan)) = result {
                rt::stop_process_tree(&mut orphan)
            }
        })
        .detach();
    }

    pub(super) fn mark_stopped(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(sw) = self.catalog.iter_mut().find(|s| s.id == id) {
            sw.running = false;
            sw.running_version = None;
            for v in &mut sw.versions {
                v.running = false;
                v.port = None;
            }
            self.persist();
        }
        if id == "tunnel" {
            self.features.ops.tunnel_running = false;
        }
        self.set_toast(format!("{id} 已停止"), cx);
        cx.notify();
    }

    pub(super) fn service_actions(&self, sw: &Software, cx: &mut Context<Self>) -> AnyElement {
        let id = sw.id.clone();
        let key = id.clone();
        let url = format!("http://127.0.0.1:{}", sw.default_port.unwrap_or(8080));
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .w(px(120.))
                    .child(self.input_box(InputId::ServicePort, "端口", cx)),
            )
            .child(
                self.action("set-port", "保存端口", false, cx, move |app, cx| {
                    let Some(port) = app
                        .features
                        .forms
                        .service_port
                        .trim()
                        .parse::<u16>()
                        .ok()
                        .filter(|p| *p > 0)
                    else {
                        app.set_toast("请输入 1–65535 的端口", cx);
                        return;
                    };
                    if app.services.starting.contains(&id) {
                        return;
                    }
                    if let Some(sw) = app.catalog.iter_mut().find(|s| s.id == id) {
                        sw.default_port = Some(port)
                    }
                    app.persist();
                    app.set_toast("已保存，下次启动生效。自定义配置须同步修改端口", cx);
                    cx.notify()
                }),
            )
            .when(sw.running, |s| {
                s.child(self.action("restart", "重启", false, cx, move |app, cx| {
                    app.toggle_service_running(&key, cx);
                    app.toggle_service_running(&key, cx);
                }))
            })
            .when(sw.running && sw.category == "web", |s| {
                s.child(self.action("browser", "浏览网站", false, cx, move |_, cx| {
                    cx.open_url(&url)
                }))
            })
            .into_any_element()
    }

    pub(super) fn service_account(&self, sw: &Software, cx: &mut Context<Self>) -> AnyElement {
        let id = sw.id.clone();
        let port = sw.default_port.unwrap_or(9000);
        let object_store = matches!(id.as_str(), "minio" | "rustfs");
        let label = if object_store {
            "访问凭据在下次启动时传给服务，控制台使用服务端口加一。"
        } else {
            "使用现有账号创建或更新本机连接档案，数据库内的用户和密码保持不变。"
        };
        let running = sw.running;
        let name = sw.name.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .my(px(8.))
            .text_size(px(12.))
            .text_color(fg_secondary())
            .child(label)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().flex_1().child(self.input_box(
                        InputId::ServiceUser,
                        "用户名 / Access Key",
                        cx,
                    )))
                    .child(div().flex_1().child(self.input_box(
                        InputId::ServicePassword,
                        "密码 / Secret Key",
                        cx,
                    )))
                    .child(self.action(
                        "save-login",
                        if object_store {
                            "保存凭据"
                        } else {
                            "保存并连接"
                        },
                        true,
                        cx,
                        move |app, cx| {
                            let f = &app.features.forms;
                            let login = crate::store::ServiceLogin {
                                username: f.service_user.trim().to_owned(),
                                password: f.service_password.clone(),
                            };
                            if object_store {
                                if login.username.is_empty() && login.password.is_empty() {
                                    app.state.logins.remove(&id);
                                } else if login.username.len() < 3 || login.password.len() < 8 {
                                    app.set_toast("访问密钥至少 3 字节，密码至少 8 字节", cx);
                                    return;
                                } else {
                                    app.state.logins.insert(id.clone(), login);
                                }
                                app.persist();
                                app.set_toast("启动凭据已保存，重启后生效", cx);
                                return;
                            }
                            app.state.logins.insert(id.clone(), login.clone());
                            let profile_id = format!("local-{id}");
                            let kind = match id.as_str() {
                                "mariadb" => "mysql",
                                "postgresql" => "postgres",
                                other => other,
                            };
                            let profile = crate::store::DbProfile {
                                transport: Default::default(),
                                id: profile_id.clone(),
                                name: format!("{name} · 本机"),
                                kind: kind.to_owned(),
                                host: "127.0.0.1".into(),
                                port: port.to_string(),
                                username: login.username,
                                password: login.password,
                                database: if kind == "postgres" {
                                    "postgres".into()
                                } else {
                                    String::new()
                                },
                                path: String::new(),
                            };
                            if let Some(old) =
                                app.state.databases.iter_mut().find(|p| p.id == profile_id)
                            {
                                *old = crate::store::DbProfile {
                                    database: old.database.clone(),
                                    ..profile
                                }
                            } else {
                                app.state.databases.push(profile)
                            }
                            app.persist();
                            app.close_overlay(cx);
                            app.go(super::Route::Database, cx);
                            app.db_select(&profile_id, cx)
                        },
                    ))
                    .when(object_store && running && port < 65535, |s| {
                        s.child(self.action(
                            "launch-console",
                            "控制台",
                            false,
                            cx,
                            move |_, cx| cx.open_url(&format!("http://127.0.0.1:{}", port + 1)),
                        ))
                    }),
            )
            .into_any_element()
    }

    pub(super) fn prepare_detail(&mut self, id: &str, tab: DetailTab, cx: &mut Context<Self>) {
        self.services.confirmation.clear();
        self.services.advanced = false;
        if let Some(sw) = self.catalog.iter().find(|s| s.id == id) {
            self.features.forms.service_port = sw.default_port.unwrap_or(8080).to_string();
        }
        let login = self.state.logins.get(id).cloned().unwrap_or_default();
        self.features.forms.service_user = login.username;
        self.features.forms.service_password = login.password;
        if tab == DetailTab::Config {
            self.read_config(id, cx);
        }
        if tab == DetailTab::Logs {
            self.services.log = "stdout.log".into();
            self.features.forms.log_search.clear();
            self.reload_log(id);
        }
    }

    fn read_config(&mut self, id: &str, cx: &mut Context<Self>) {
        self.services.config = None;
        self.features.forms.service_config.clear();
        let Some(sw) = self.catalog.iter().find(|s| s.id == id) else {
            return;
        };
        match rt::config_path(sw, self.services.advanced).and_then(|path| {
            fs::read_to_string(&path)
                .map(|s| (path, s))
                .map_err(|e| e.to_string())
        }) {
            Ok((path, text)) => {
                self.services.config = Some(path);
                self.features.forms.service_config = text
            }
            Err(e) => self.set_toast(e, cx),
        }
        cx.notify()
    }

    pub(super) fn render_detail_config(&self, sw: &Software, cx: &mut Context<Self>) -> AnyElement {
        let key = sw.id.clone();
        let mut panel = div().flex().flex_col().gap(px(10.)).w_full().flex_none();
        if matches!(
            key.as_str(),
            "nginx" | "apache" | "frankenphp" | "caddy" | "redis"
        ) {
            panel = panel.child(self.action(
                "config-mode",
                if self.services.advanced {
                    "打开服务配置"
                } else {
                    "启动参数与环境变量"
                },
                false,
                cx,
                move |app, cx| {
                    app.services.advanced = !app.services.advanced;
                    app.read_config(&key, cx)
                },
            ));
        }
        let Some(path) = self.services.config.clone() else {
            return panel.child("请先安装并选择一个版本").into_any_element();
        };
        let defaults = path.with_extension("gx-default");
        panel
            .child(
                div()
                    .text_xs()
                    .text_color(fg_secondary())
                    .child(path.display().to_string()),
            )
            .child(self.input_box(InputId::ServiceConfig, "配置内容", cx))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        self.action("save-config", "保存配置", true, cx, move |app, cx| {
                            let text = &app.features.forms.service_config;
                            if path.ends_with("launch.json")
                                && let Err(e) = serde_json::from_str::<rt::LaunchOptions>(text)
                            {
                                app.set_toast(e.to_string(), cx);
                                return;
                            }
                            match fs::copy(&path, path.with_extension("bak"))
                                .and_then(|_| fs::write(&path, text))
                            {
                                Ok(()) => app.set_toast("原文件已备份，重启服务后生效", cx),
                                Err(e) => app.set_toast(e.to_string(), cx),
                            }
                        }),
                    )
                    .child(self.action(
                        "reset-config",
                        "载入默认值",
                        false,
                        cx,
                        move |app, cx| {
                            match fs::read_to_string(&defaults) {
                                Ok(text) => app.features.forms.service_config = text,
                                Err(e) => app.set_toast(e.to_string(), cx),
                            }
                            cx.notify()
                        },
                    )),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(fg_muted())
                    .child("保存后下次启动生效。配置文件为本地明文，请勿写入敏感凭据。"),
            )
            .into_any_element()
    }

    fn reload_log(&mut self, id: &str) {
        let path = rt::runtime_dir(id).join("logs").join(&self.services.log);
        self.services.log_text = match tail(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => e.to_string(),
        };
    }

    pub(super) fn render_detail_logs(&self, sw: &Software, cx: &mut Context<Self>) -> AnyElement {
        let mut tabs = div().flex().flex_wrap().gap(px(6.));
        for name in log_names(&sw.id) {
            let key = sw.id.clone();
            tabs = tabs.child(self.action(
                format!("log-{name}"),
                name.clone(),
                self.services.log == name,
                cx,
                move |app, cx| {
                    app.services.log = name.clone();
                    app.services.confirmation.clear();
                    app.reload_log(&key);
                    cx.notify()
                },
            ));
        }
        let id = sw.id.clone();
        let key = id.clone();
        let needle = self.features.forms.log_search.to_lowercase();
        let display = self
            .services
            .log_text
            .lines()
            .filter(|line| line.to_lowercase().contains(&needle))
            .collect::<Vec<_>>()
            .join("\n");
        let copy = display.clone();
        let confirm = self.services.confirmation == "clear-log";
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .w_full()
            .flex_none()
            .child(tabs)
            .child(self.input_box(InputId::LogSearch, "筛选最近 256 KB 的日志", cx))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(
                        self.action("refresh-log", "刷新", false, cx, move |app, cx| {
                            app.reload_log(&id);
                            cx.notify()
                        }),
                    )
                    .child(self.action("copy-log", "复制", false, cx, move |_, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))
                    }))
                    .child(self.action(
                        "clear-log",
                        if confirm {
                            "确认清空文件"
                        } else {
                            "清空"
                        },
                        false,
                        cx,
                        move |app, cx| {
                            if !confirm {
                                app.services.confirmation = "clear-log".into();
                                cx.notify();
                                return;
                            }
                            app.services.confirmation.clear();
                            let path = rt::runtime_dir(&key).join("logs").join(&app.services.log);
                            if let Err(e) =
                                fs::OpenOptions::new().write(true).truncate(true).open(path)
                            {
                                app.set_toast(e.to_string(), cx)
                            }
                            app.reload_log(&key);
                            cx.notify()
                        },
                    )),
            )
            .child(
                div()
                    .font_family(MONO)
                    .text_xs()
                    .p(px(12.))
                    .bg(inset_color())
                    .child(if display.is_empty() {
                        "暂无匹配的日志".to_string()
                    } else {
                        display
                    }),
            )
            .into_any_element()
    }

    pub(super) fn start_background_checks(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this
                    .update(cx, |app, cx| {
                        let stopped: Vec<_> = app
                            .software_processes
                            .iter_mut()
                            .filter_map(|(id, child)| {
                                child.try_wait().ok().flatten().map(|_| id.clone())
                            })
                            .collect();
                        for id in stopped {
                            app.software_processes.remove(&id);
                            app.mark_stopped(&id, cx);
                        }
                        if !app.services.installs.is_empty() {
                            cx.notify()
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

#[cfg(test)]
mod tests {
    use super::{catalog, load_catalog, managed, marker, scan_catalog};
    use std::fs;

    #[test]
    fn system_cli_uses_catalog_version_and_rustup_tracks_its_own_toolchain() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_str().unwrap();
        let cli = temp.path().join("codex.cmd");
        let compiler = temp.path().join("rustc.exe");
        fs::write(&cli, []).unwrap();
        let pkg = temp.path().join("node_modules/@openai/codex");
        fs::create_dir_all(&pkg).unwrap();
        fs::write(pkg.join("package.json"), r#"{"version":"1.2.3"}"#).unwrap();
        fs::write(&compiler, []).unwrap();
        let system = |id: &str| match id {
            "codex" => Some(cli.clone()),
            "rust" => Some(compiler.clone()),
            _ => None,
        };
        let list = scan_catalog(root, &[], false, system);
        let codex = list.iter().find(|s| s.id == "codex").unwrap();
        assert_eq!(codex.active_version.as_deref(), Some("latest"));
        assert_eq!(codex.versions.len(), 1);
        assert!(codex.version_label().contains("1.2.3 · 系统 PATH"));
        assert!(!managed("codex", &codex.versions[0]));
        assert!(!list.iter().find(|s| s.id == "rust").unwrap().installed());

        let local = temp.path().join("apps/rust/rustup/cargo/bin");
        fs::create_dir_all(&local).unwrap();
        fs::write(local.join("rustc.exe"), []).unwrap();
        let rescanned = scan_catalog(root, &list, false, |_| None);
        assert!(
            !rescanned
                .iter()
                .find(|s| s.id == "codex")
                .unwrap()
                .installed()
        );
        let rust = rescanned.iter().find(|s| s.id == "rust").unwrap();
        assert_eq!(rust.active_version.as_deref(), Some("rustup"));
    }

    #[test]
    fn scan_respects_managed_installation_and_ignores_unrelated_files() {
        let temp = tempfile::tempdir().unwrap();
        let sw = load_catalog()
            .into_iter()
            .find(|s| s.id == "http-serve")
            .unwrap();
        let path = temp
            .path()
            .join("apps")
            .join(&sw.id)
            .join(&sw.versions[0].version);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("other.exe"), []).unwrap();
        let scan = || {
            catalog(temp.path().to_str().unwrap(), &[], false)
                .into_iter()
                .find(|s| s.id == sw.id)
                .unwrap()
        };
        assert!(!scan().installed());
        fs::write(path.join("miniserve.exe"), []).unwrap();
        let installed = scan();
        let active = &installed.versions[0];
        assert!(active.active && active.installed && !active.running);
        assert!(!managed(&sw.id, active));
        fs::write(marker(active), format!("http-serve/{}", active.version)).unwrap();
        assert!(managed(&sw.id, active));
        assert!(!managed("nginx", active));
    }
}

impl Drop for GxboardApp {
    fn drop(&mut self) {
        self.flush_drafts();
        for job in self.services.installs.values() {
            job.cancelled.store(true, Relaxed);
        }
        // Previews and public tunnels are scoped to the current session.
        for (id, child) in &mut self.software_processes {
            if id == "tunnel" || id.starts_with("site:") {
                rt::stop_process_tree(child)
            }
        }
    }
}
