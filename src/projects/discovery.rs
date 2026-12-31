//! 只根据仍在监听的进程和项目清单恢复启动方式。扫描本身不运行任何脚本。
use super::{Category, Hint, Listener, PortSettings, Snapshot, Target, shell_path, windows};
use std::{
    collections::{BTreeSet, HashMap},
    fs::File,
    io::Read,
    path::Path,
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

fn valid_word(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= 128
        && !word.starts_with('-')
        && word
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._:-".contains(&c))
}

fn safe_file(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with(['-', '/', '\\'])
        && s.len() <= 512
        && s.split(['/', '\\'])
            .all(|part| !matches!(part, "." | "..") && valid_word(part) && !part.contains(':'))
}

fn safe_options(mut args: &[&str]) -> bool {
    while !args.is_empty() {
        args = match args {
            ["--strictPort" | "--reload", rest @ ..] => rest,
            ["--port" | "-p", value, rest @ ..] if value.parse::<u16>().is_ok_and(|p| p > 0) => {
                rest
            }
            ["--host", value, rest @ ..] if valid_word(value) => rest,
            ["--mode", value, rest @ ..] if valid_word(value) => rest,
            ["--host", rest @ ..] => rest,
            [option, rest @ ..]
                if option.split_once('=').is_some_and(|(k, v)| match k {
                    "--port" => v.parse::<u16>().is_ok_and(|p| p > 0),
                    "--host" | "--mode" => valid_word(v),
                    _ => false,
                }) =>
            {
                rest
            }
            _ => return false,
        };
    }
    true
}

// 远端返回的数据也要检查。只保留可用固定形式重建的命令，避免复制任意 Shell 文本。
fn allowed(command: &str) -> bool {
    if command.is_empty() || command.len() > 1024 {
        return false;
    }
    let args = command.split(' ').collect::<Vec<_>>();
    match args.as_slice() {
        ["npm" | "pnpm" | "yarn", "run", script, rest @ ..] => {
            valid_word(script)
                && (rest.is_empty() || rest.strip_prefix(&["--"]).is_some_and(safe_options))
        }
        ["python" | "python3", "-m", "uvicorn", module, rest @ ..]
        | ["uvicorn", module, rest @ ..] => valid_word(module) && safe_options(rest),
        [bin, file, rest @ ..] if matches!(*bin, "node" | "python" | "python3") => {
            safe_file(file)
                && (if *bin == "node" {
                    file.ends_with(".js") || file.ends_with(".mjs") || file.ends_with(".cjs")
                } else {
                    file.ends_with(".py")
                })
                && safe_options(rest)
        }
        ["java", "-jar", file] => safe_file(file) && file.ends_with(".jar"),
        [bin] => bin
            .strip_prefix("./target/")
            .or_else(|| bin.strip_prefix(r".\target\"))
            .and_then(|path| path.split_once(['/', '\\']))
            .is_some_and(|(profile, name)| {
                matches!(profile, "debug" | "release") && valid_word(name) && !name.contains(':')
            }),
        _ => false,
    }
}

impl Listener {
    pub(super) fn launch(&self) -> Option<&str> {
        (self.birth != 0
            && self.pid > 1
            && self.category() != Category::Hidden
            && !self.cwd.is_empty()
            && !self.cwd.chars().any(char::is_control)
            && allowed(&self.restart))
        .then_some(&self.restart)
    }

    pub fn project_name(&self) -> &str {
        &self.project_name
    }
}

impl Snapshot {
    pub(super) fn single_owner(&self, port: u16) -> Option<&Listener> {
        let mut owners = self.listeners.iter().filter(|l| l.port == port);
        let first = owners.next()?;
        (first.pid > 1
            && first.birth != 0
            && owners.all(|l| (l.pid, l.birth) == (first.pid, first.birth)))
        .then_some(first)
    }

    pub fn unique_project_name(&self, port: u16) -> Option<&str> {
        self.single_owner(port)
            .map(Listener::project_name)
            .filter(|s| !s.is_empty())
    }

    pub(super) fn matches_project(&self, p: &PortSettings) -> bool {
        p.ports
            .first()
            .and_then(|port| self.single_owner(*port))
            .is_some_and(|l| {
                !l.cwd.is_empty() && l.cwd == p.directory && l.category() != Category::Hidden
            })
    }

    pub fn remember(&self, target: &Target, saved: &mut Vec<PortSettings>) -> bool {
        let mut changed = false;
        let ports: BTreeSet<_> = self
            .listeners
            .iter()
            .filter(|l| !l.restart.is_empty())
            .map(|l| l.port)
            .collect();
        for port in ports {
            let Some(l) = self.single_owner(port) else {
                continue;
            };
            let Some(start) = l.launch() else { continue };
            let valid_dir = match target {
                Target::Local => Path::new(&l.cwd).is_absolute() && !l.cwd.starts_with(r"\\"),
                Target::Ssh { .. } => l.cwd.starts_with('/') && !l.cwd.starts_with("//"),
            };
            if !valid_dir
                || l.project_name.len() > 512
                || l.project_name.is_empty()
                || l.project_name.chars().any(char::is_control)
            {
                continue;
            }
            let existing = saved
                .iter_mut()
                .find(|p| &p.target == target && p.ports.contains(&port));
            if let Some(p) = existing {
                if !p.automatic {
                    // 不把推测出的目录用作已有自定义命令的工作目录。
                    if p.ports.first() != Some(&port)
                        || !p.start.is_empty()
                        || (!p.directory.is_empty() && p.directory != l.cwd)
                        || (p.directory.is_empty() && !p.stop.is_empty())
                    {
                        continue;
                    }
                    if p.name.is_empty() || (p.name == l.name && p.directory.is_empty()) {
                        p.name.clone_from(&l.project_name);
                    }
                } else {
                    if p.name == l.project_name
                        && p.directory == l.cwd
                        && p.start == start
                        && p.detected == Some(l.category())
                    {
                        continue;
                    }
                    p.name.clone_from(&l.project_name);
                }
                p.directory.clone_from(&l.cwd);
                p.start = start.into();
                p.detected = Some(l.category());
            } else {
                saved.push(PortSettings {
                    target: target.clone(),
                    ports: vec![port],
                    automatic: true,
                    name: l.project_name.clone(),
                    directory: l.cwd.clone(),
                    start: start.into(),
                    detected: Some(l.category()),
                    category: None,
                    stop: String::new(),
                    url: String::new(),
                });
            }
            changed = true;
        }
        changed
    }
}

fn read_package(dir: &Path) -> Option<serde_json::Value> {
    let path = dir.join("package.json");
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return None;
    }
    let mut text = String::new();
    File::open(path)
        .ok()?
        .take(1024 * 1024 + 1)
        .read_to_string(&mut text)
        .ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

fn manager_args(args: &[String]) -> Option<(&'static str, &[String])> {
    args.iter().take(2).enumerate().find_map(|(i, arg)| {
        let file = arg.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
        let tool = match file.as_str() {
            "npm" | "npm.cmd" | "npm-cli.js" => "npm",
            "pnpm" | "pnpm.cmd" | "pnpm.cjs" | "pnpm.js" => "pnpm",
            "yarn" | "yarn.cmd" | "yarn.js" => "yarn",
            _ => return None,
        };
        Some((tool, &args[i + 1..]))
    })
}

fn package_command(args: &[String], package: &serde_json::Value) -> Option<String> {
    let (manager, tail) = manager_args(args)?;
    let tail = match tail.first()?.as_str() {
        "run" | "run-script" => &tail[1..],
        "start" | "dev" | "serve" | "preview" => tail,
        _ => return None,
    };
    let (script, extra) = tail.split_first()?;
    if !valid_word(script) || package["scripts"].get(script)?.as_str()?.trim().is_empty() {
        return None;
    }
    let mut command = format!("{manager} run {script}");
    if !extra.is_empty() {
        command.push_str(" -- ");
        command.push_str(&extra[usize::from(extra[0] == "--")..].join(" "));
    }
    allowed(&command).then_some(command)
}

fn args_of(p: &sysinfo::Process) -> Vec<String> {
    p.cmd()
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect()
}

fn direct_command(dir: &Path, args: &[String], hint: Hint) -> Option<String> {
    let (program, args) = args.split_first()?;
    let relative = |file: &str| {
        let path = Path::new(file);
        let file = path
            .strip_prefix(dir)
            .unwrap_or(path)
            .to_str()?
            .trim_start_matches(r".\")
            .trim_start_matches("./");
        (safe_file(file) && dir.join(file).is_file()).then(|| file.to_string())
    };
    if hint == Hint::Rust && args.is_empty() && dir.join("Cargo.toml").is_file() {
        let cmd = format!(r".\{}", relative(program)?);
        return allowed(&cmd).then_some(cmd);
    }
    let name = Path::new(program)
        .file_stem()?
        .to_str()?
        .to_ascii_lowercase();
    let mut tokens = args.to_vec();
    let file_index = match name.as_str() {
        "java" if tokens.first()?.as_str() == "-jar" => Some(1),
        "node" | "python" | "python3" if !tokens.first()?.starts_with('-') => Some(0),
        "uvicorn" | "python" | "python3" => None,
        _ => return None,
    };
    if let Some(i) = file_index {
        tokens[i] = relative(tokens.get(i)?)?;
        if tokens[i].contains("node_modules") {
            return None;
        }
    }
    let command = format!("{name} {}", tokens.join(" "));
    allowed(&command).then_some(command)
}

fn identify(processes: &System, pid: Pid, hint: Hint) -> Option<(String, String, String)> {
    let p = processes.process(pid)?;
    let raw = shell_path(p.cwd()?.to_str()?);
    if raw.starts_with(r"\\") || !Path::new(raw).is_absolute() {
        return None;
    }
    let dir = Path::new(raw);
    let folder = dir.file_name()?.to_str()?;
    let args = args_of(p);
    let package = matches!(
        p.name().to_string_lossy().to_ascii_lowercase().as_str(),
        "node.exe" | "node" | "bun.exe" | "pnpm.exe" | "yarn.exe"
    )
    .then(|| read_package(dir))
    .flatten();
    let name = package
        .as_ref()
        .and_then(|v| v["name"].as_str())
        .filter(|s| !s.trim().is_empty() && s.len() <= 180 && !s.chars().any(char::is_control))
        .unwrap_or(folder)
        .to_owned();
    let mut start = None;
    if let Some(package) = &package {
        let mut current = p;
        for _ in 0..6 {
            let parent_args = args_of(current);
            if manager_args(&parent_args).is_some() {
                // 包管理器的参数不明确时，不能降级为直接运行脚本，绕过原有生命周期。
                start = Some(package_command(&parent_args, package).unwrap_or_default());
                break;
            }
            let Some(parent) = current.parent().and_then(|id| processes.process(id)) else {
                break;
            };
            if parent.start_time() > current.start_time() {
                break;
            }
            current = parent;
        }
    }
    let start = start
        .or_else(|| direct_command(dir, &args, hint))
        .unwrap_or_default();
    Some((
        dir.components()
            .collect::<std::path::PathBuf>()
            .to_str()?
            .to_owned(),
        name,
        start,
    ))
}

pub(super) fn inspect(data: &mut Snapshot) {
    let pids: BTreeSet<_> = data
        .listeners
        .iter()
        .filter(|l| l.can_stop && matches!(l.category(), Category::Frontend | Category::Backend))
        .map(|l| Pid::from_u32(l.pid))
        .collect();
    if pids.is_empty() {
        return;
    }
    let mut system = System::new();
    let mut next = pids.iter().copied().collect::<Vec<_>>();
    let fields = ProcessRefreshKind::new()
        .with_cwd(UpdateKind::Always)
        .with_cmd(UpdateKind::Always);
    // Windows 上 npm 与监听进程之间经常还有 cmd.exe。沿启动链查找，不采集环境变量。
    for _ in 0..6 {
        system.refresh_processes_specifics(ProcessesToUpdate::Some(&next), fields);
        next = next
            .iter()
            .filter_map(|id| system.process(*id))
            .filter(|p| {
                matches!(
                    p.name().to_string_lossy().to_ascii_lowercase().as_str(),
                    "node.exe" | "node" | "cmd.exe" | "bun.exe" | "pnpm.exe" | "yarn.exe"
                )
            })
            .filter_map(|p| p.parent())
            .filter(|pid| system.process(*pid).is_none())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if next.is_empty() {
            break;
        }
    }
    let mut found = HashMap::new();
    for l in &mut data.listeners {
        let id = Pid::from_u32(l.pid);
        if !pids.contains(&id) {
            continue;
        }
        let entry = found.entry(id).or_insert_with(|| {
            let info = identify(&system, id, l.hint)?;
            windows::same_instance(l.pid, l.birth).then_some(info)
        });
        if let Some((cwd, name, command)) = entry {
            l.cwd.clone_from(cwd);
            l.project_name.clone_from(name);
            l.restart.clone_from(command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::{Change, run};
    use std::{fs, sync::atomic::AtomicBool, time::Duration};

    #[test]
    fn only_rebuilds_known_scripts_and_safe_arguments() {
        let manifest = serde_json::json!({"scripts":{"dev":"vite","serve:ui":"npm run dev","bad&name":"vite"}});
        let parse = |line: &str| {
            package_command(
                &line
                    .split_whitespace()
                    .map(str::to_string)
                    .collect::<Vec<_>>(),
                &manifest,
            )
        };
        assert_eq!(
            parse(r"node C:\nvm\npm-cli.js run dev").as_deref(),
            Some("npm run dev")
        );
        assert_eq!(
            parse("pnpm run serve:ui -- --port 8123").as_deref(),
            Some("pnpm run serve:ui -- --port 8123")
        );
        for line in [
            "npm run other",
            "npm run bad&name",
            "npm run dev -- --token private",
            "npm run dev -- & whoami",
        ] {
            assert!(parse(line).is_none());
        }
        for line in [
            "java -jar server.jar",
            "python web.py",
            "python3 -m uvicorn api:app --reload",
            "./target/release/service",
        ] {
            assert!(allowed(line), "{line}");
        }
        for line in [
            "npm run dev && exit",
            "node ../bad.js",
            "python @args",
            "java -jar app.jar --key secret",
            "npm run --help",
        ] {
            assert!(!allowed(line), "{line}");
        }
    }

    fn sample() -> Snapshot {
        serde_json::from_value(serde_json::json!({
            "identity":"abc", "listeners":[{
                "ip":"127.0.0.1","port":5173,"pid":331,"birth":811,"name":"node",
                "cwd":"/srv/demo","can_stop":true,"hint":"Vite","project_name":"web","restart":"npm run dev"
            }]
        })).unwrap()
    }

    #[test]
    fn only_one_verified_owner_can_supply_a_restart_command() {
        let target = Target::Ssh {
            id: "example".into(),
            host: "qa".into(),
            port: "22".into(),
            user: "tester".into(),
        };
        let mut data = sample();
        let mut saved = vec![];
        let mut other = data.listeners[0].clone();
        other.pid += 1;
        data.listeners.push(other);
        assert!(!data.remember(&target, &mut saved));
        data.listeners.pop();
        data.listeners[0].restart = "npm run dev & other".into();
        assert!(!data.remember(&target, &mut saved));
        data.listeners[0].restart = "npm run dev".into();
        assert!(data.remember(&target, &mut saved));
        assert!(!data.remember(&target, &mut saved));
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].directory, "/srv/demo");
        let mut idle = Snapshot::default();
        idle.identity.clone_from(&data.identity);
        let row = idle.rows(&target, &saved)[0];
        let action = Change::new(&idle, row.ports(&saved), row.config(&saved)).unwrap();
        assert!(action.starting());
        assert_eq!(action.command, "npm run dev");
        assert_eq!(action.directory, "/srv/demo");
        assert!(idle.rows(&Target::Local, &saved).is_empty());
        // 同号端口转给其他程序时，旧项目不得冒充正在监听的进程。
        data.listeners[0].cwd = "/srv/other".into();
        data.listeners[0].restart.clear();
        assert!(data.rows(&target, &saved)[0].project.is_none());
        assert!(!data.remember(&target, &mut saved));
        assert_eq!(saved[0].directory, "/srv/demo");
    }

    #[test]
    fn manual_commands_and_directories_take_priority() {
        let mut data = sample();
        data.listeners[0].cwd = r"D:\source\demo".into();
        let mut saved = vec![];
        assert!(data.remember(&Target::Local, &mut saved));
        saved[0].automatic = false;
        saved[0].name = "自定义名称".into();
        saved[0].start = "custom launch".into();
        assert!(!data.remember(&Target::Local, &mut saved));
        assert_eq!(saved[0].start, "custom launch");
        saved[0].start.clear();
        saved[0].directory = r"D:\source\elsewhere".into();
        assert!(!data.remember(&Target::Local, &mut saved));
        saved[0].directory.clear();
        assert!(data.remember(&Target::Local, &mut saved));
        assert_eq!(saved[0].name, "自定义名称");
        assert_eq!(saved[0].start, "npm run dev");
    }

    #[test]
    fn direct_backend_launchers_require_an_existing_entrypoint() {
        let temp = tempfile::tempdir().unwrap();
        for (file, command) in [
            ("service.py", "python service.py"),
            ("api.jar", "java -jar api.jar"),
            ("server.js", "node server.js"),
        ] {
            let tokens = command
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            assert!(direct_command(temp.path(), &tokens, Hint::None).is_none());
            fs::write(temp.path().join(file), "").unwrap();
            assert_eq!(
                direct_command(temp.path(), &tokens, Hint::None).as_deref(),
                Some(command)
            );
        }
        fs::write(temp.path().join("Cargo.toml"), "").unwrap();
        let binary = temp.path().join(r"target\debug\api.exe");
        fs::create_dir_all(binary.parent().unwrap()).unwrap();
        fs::write(&binary, "").unwrap();
        assert_eq!(
            direct_command(temp.path(), &[binary.display().to_string()], Hint::Rust).as_deref(),
            Some(r".\target\debug\api.exe")
        );
    }

    #[test]
    #[ignore = "需要 Node.js 和 npm，仅启动临时目录中的回环服务"]
    fn npm_dev_can_restart_after_original_process_exits() {
        let tmp = tempfile::Builder::new()
            .prefix("TCP 示例 ")
            .tempdir()
            .unwrap();
        let dir = tmp.path();
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let manifest = r#"{"name":"@demo/my-web","scripts":{"dev":"node server.js"}}"#;
        fs::write(dir.join("package.json"), manifest).unwrap();
        fs::write(dir.join("server.js"), format!(r#"
            const server = require('net').createServer();
            server.listen({port}, '127.0.0.1', () => require('fs').writeFileSync('pid', String(process.pid)));
            setTimeout(() => server.close(), 15000);
        "#)).unwrap();
        let cancel = AtomicBool::default();
        let mut saved = vec![];
        let mut data = Snapshot::default();
        let seed = PortSettings {
            target: Target::Local,
            ports: vec![port],
            name: String::new(),
            category: None,
            detected: None,
            automatic: false,
            directory: dir.display().to_string(),
            url: String::new(),
            start: "npm run dev".into(),
            stop: String::new(),
        };
        for round in 0..2 {
            let source = if round == 0 { &seed } else { &saved[0] };
            let start = Change::new(&data, &[port], Some(source)).unwrap();
            assert!(start.starting());
            let running = run(None, Some(&start), &cancel).unwrap();
            let pid = fs::read_to_string(dir.join("pid"))
                .expect("npm 未能启动回环服务")
                .parse::<u32>()
                .unwrap();
            let owner = running.single_owner(port).unwrap();
            assert_eq!(owner.pid, pid);
            assert_eq!(owner.project_name, "@demo/my-web");
            assert_eq!(Path::new(&owner.cwd), dir);
            assert_eq!(owner.restart, "npm run dev");
            assert_eq!(running.remember(&Target::Local, &mut saved), round == 0);
            assert_eq!(saved.len(), 1);
            assert!(saved[0].automatic);
            // 模拟工作台重新加载持久化配置，第二次启动只使用自动识别的记录。
            saved = serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
            let stop = Change::new(&running, &[port], Some(&saved[0])).unwrap();
            assert_eq!(stop.pid, Some(pid));
            assert_eq!(stop.ports, [port]);
            data = run(None, Some(&stop), &cancel).unwrap();
            assert!(data.at(&[port]).is_empty());
            std::thread::sleep(Duration::from_millis(200));
        }
        assert_eq!(
            fs::read_to_string(dir.join("package.json")).unwrap(),
            manifest
        );
    }
}
