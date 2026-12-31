use super::{
    classify::blocked,
    model::{Action, Activity, Category, Source},
};
use crate::listeners::{creation_time, process, sockets};
use std::{
    collections::{BTreeMap, BTreeSet},
    os::windows::io::AsRawHandle,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows_sys::Win32::System::{
    RemoteDesktop::ProcessIdToSessionId, Threading::QueryFullProcessImageNameW,
};

pub(super) fn image_name(pid: u32) -> Option<String> {
    let handle = process(pid, 0)?;
    let mut buf = [0u16; 2048];
    let mut len = buf.len() as u32;
    if unsafe { QueryFullProcessImageNameW(handle.as_raw_handle(), 0, buf.as_mut_ptr(), &mut len) }
        == 0
    {
        return None;
    }
    let path = String::from_utf16_lossy(&buf[..len as usize]);
    Some(Path::new(&path).file_stem()?.to_str()?.to_lowercase())
}

fn identify(pid: u32, port: u16, since: u64) -> Option<Activity> {
    let (mut current, mut session) = (0, 0);
    if unsafe {
        ProcessIdToSessionId(std::process::id(), &mut current) == 0
            || ProcessIdToSessionId(pid, &mut session) == 0
            || current != session
            || session == 0
    } {
        return None;
    }
    let handle = process(pid, 0)?;
    let birth = creation_time(&handle)?;
    if birth < since {
        return None;
    }
    let exe = image_name(pid)?;
    if exe.trim().is_empty() || exe.chars().count() > 128 || blocked(&exe, "") {
        return None;
    }
    let runtime = matches!(
        exe.as_str(),
        "node"
            | "bun"
            | "deno"
            | "python"
            | "python3"
            | "pythonw"
            | "java"
            | "javaw"
            | "uvicorn"
            | "php"
            | "dotnet"
            | "ruby"
    );
    // 只对新监听者查询工作目录，不采集启动命令、环境块或文件内容。
    let mut system = System::new();
    let id = Pid::from_u32(pid);
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[id]),
        ProcessRefreshKind::new().with_cwd(UpdateKind::Always),
    );
    let dir = system.process(id)?.cwd()?;
    let path = dir.to_str()?;
    let dir = Path::new(path.strip_prefix(r"\\?\").unwrap_or(path));
    if !dir.is_absolute() || dir.to_str()?.starts_with(r"\\") || dir.to_str()?.starts_with("UNC\\")
    {
        return None;
    }
    let name = dir.file_name()?.to_str()?;
    if name.len() > 160 || name.chars().any(char::is_control) || blocked(&exe, name) {
        return None;
    }
    let marker = [
        "package.json",
        "Cargo.toml",
        "pyproject.toml",
        "requirements.txt",
        "go.mod",
        "pom.xml",
        "build.gradle",
        "composer.json",
        "deno.json",
        "Gemfile",
        "manage.py",
    ]
    .iter()
    .any(|file| dir.join(file).is_file());
    if !(marker || (runtime && dir.join(".git").exists()))
        || creation_time(&process(pid, 0)?)? != birth
    {
        return None;
    }
    let mut activity = Activity::new(
        Action::ProjectStarted,
        Category::Development,
        Source::TcpListener,
        &exe,
    );
    activity.project = Some(name.to_owned());
    activity.port = Some(port);
    Some(activity)
}

pub(super) struct Projects {
    since: u64,
    known: BTreeSet<u32>,
}

impl Projects {
    pub fn new() -> Self {
        // Windows FILETIME 以 1601 年起的 100 ns 为单位。恢复时重新设基线，排除暂停期间启动的服务。
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Self {
            since: 116_444_736_000_000_000 + (now.as_nanos() / 100) as u64,
            known: BTreeSet::new(),
        }
    }

    pub fn poll(&mut self) -> Result<Vec<Activity>, ()> {
        let mut active = BTreeMap::<u32, u16>::new();
        for (_, port, pid) in sockets().map_err(|_| ())? {
            if pid > 4 && pid != std::process::id() {
                active
                    .entry(pid)
                    .and_modify(|p| *p = (*p).min(port))
                    .or_insert(port);
            }
        }
        let nodes = active
            .iter()
            .filter(|(pid, _)| !self.known.contains(pid))
            .filter_map(|(&pid, &port)| identify(pid, port, self.since))
            .collect();
        self.known = active.into_keys().collect();
        Ok(nodes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::Read,
        net::TcpListener,
        process::{Command, Stdio},
        thread,
        time::Duration,
    };

    #[test]
    fn project_child() {
        if std::env::var_os("QINGYE_ACTIVITY_FIXTURE").is_none() {
            return;
        }
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        fs::write("port", listener.local_addr().unwrap().port().to_string()).unwrap();
        let _ = std::io::stdin().read(&mut [0]);
    }

    #[test]
    fn detects_a_new_local_project_once_and_ignores_preexisting_listeners() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("activity-fixture");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("Cargo.toml"), "[package]").unwrap();
        let mut watcher = Projects::new();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .current_dir(&project)
            .env("QINGYE_ACTIVITY_FIXTURE", "1")
            .args(["--exact", "activity::projects::tests::project_child"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let port = (0..150)
            .find_map(|_| {
                thread::sleep(Duration::from_millis(20));
                fs::read_to_string(project.join("port"))
                    .ok()?
                    .parse::<u16>()
                    .ok()
            })
            .expect("loopback listener ready");
        let results = watcher.poll().unwrap();
        let second = watcher.poll().unwrap();
        let after_pause = Projects::new().poll().unwrap();
        drop(child.stdin.take());
        child.wait().unwrap();
        let same = |node: &Activity| node.port == Some(port);
        assert!(
            results
                .iter()
                .any(|a| same(a) && a.project.as_deref() == Some("activity-fixture"))
        );
        assert!(!second.iter().any(same));
        assert!(!after_pause.iter().any(same));
    }
}
