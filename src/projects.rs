//! 配置按主机保存。端口监听只说明当前占用情况，不能证明进程就是配置中的项目。
mod classify;
mod discovery;
mod windows;
pub use classify::Category;
use classify::Hint;

use crate::store::SshProfile;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, net::IpAddr, sync::atomic::AtomicBool};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Local,
    Ssh {
        id: String,
        host: String,
        port: String,
        user: String,
    },
}

impl Target {
    pub fn ssh(profile: &SshProfile) -> Self {
        Self::Ssh {
            id: profile.id.clone(),
            host: profile.host.clone(),
            port: profile.port.clone(),
            user: profile.username.clone(),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Local => format!("本机 · {}", std::env::var("USERNAME").unwrap_or_default()),
            Self::Ssh {
                host, port, user, ..
            } => {
                let login = if user.is_empty() {
                    String::new()
                } else {
                    format!("{user}@")
                };
                let suffix = if port.is_empty() {
                    String::new()
                } else {
                    format!(":{port}")
                };
                format!("{login}{host}{suffix}")
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PortSettings {
    pub target: Target,
    pub name: String,
    pub ports: Vec<u16>,
    #[serde(default)]
    pub category: Option<Category>,
    #[serde(default)]
    detected: Option<Category>,
    #[serde(default)]
    pub automatic: bool,
    pub directory: String,
    #[serde(with = "crate::secrets")]
    pub url: String,
    #[serde(with = "crate::secrets")]
    pub start: String,
    #[serde(with = "crate::secrets")]
    pub stop: String,
}

impl std::fmt::Debug for PortSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PortSettings")
            .field("ports", &self.ports)
            .finish_non_exhaustive()
    }
}

// Windows 文件选择器可能返回扩展路径。cmd 对普通盘符路径不接受这个前缀。
pub fn shell_path(path: &str) -> &str {
    path.strip_prefix(r"\\?\")
        .filter(|p| p.as_bytes().get(1) == Some(&b':'))
        .unwrap_or(path)
}

pub fn ports_text(ports: &[u16]) -> String {
    ports
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn valid_url(value: &str) -> bool {
    value
        .split_once("://")
        .is_some_and(|(_, tail)| !tail.starts_with('/'))
        && !value.chars().any(char::is_whitespace)
        && !value.contains(['\\', '\r', '\n', '\t'])
        && url::Url::parse(value).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https" | "tcp")
                && url.host().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.port() != Some(0)
                && (url.scheme() != "tcp" || url.port().is_some())
        })
}

pub fn web_link(value: &str) -> bool {
    valid_url(value)
        && value
            .split_once(':')
            .is_some_and(|(scheme, _)| !scheme.eq_ignore_ascii_case("tcp"))
}

#[derive(Clone, Debug, Deserialize)]
pub struct Listener {
    pub ip: IpAddr,
    pub port: u16,
    pub pid: u32,
    pub birth: u64,
    pub name: String,
    #[serde(default)]
    pub cwd: String,
    pub can_stop: bool,
    #[serde(default)]
    hint: Hint,
    #[serde(default)]
    project_name: String,
    #[serde(default)]
    restart: String,
}

#[derive(Default, Deserialize)]
pub struct Snapshot {
    pub identity: String,
    pub listeners: Vec<Listener>,
    #[serde(default)]
    pub message: String,
}

impl Snapshot {
    pub fn at(&self, ports: &[u16]) -> Vec<&Listener> {
        self.listeners
            .iter()
            .filter(|l| ports.contains(&l.port))
            .collect()
    }

    pub fn endpoint(&self, target: &Target, port: u16) -> Endpoint {
        let ip = self
            .listeners
            .iter()
            .filter(|l| l.port == port)
            .min_by_key(|l| {
                (
                    *target != Target::Local && l.ip.to_canonical().is_loopback(),
                    l.ip.is_ipv6(),
                )
            })
            .map(|l| l.ip);
        endpoint(target, port, ip)
    }

    pub fn related_ports(&self, pid: u32) -> Vec<u16> {
        self.listeners
            .iter()
            .filter(|l| l.pid == pid)
            .map(|l| l.port)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    // 同一进程常同时监听 IPv4、IPv6。只在全部监听属于一个可核实的实例时提供直接停止。
    pub fn stoppable(&self, ports: &[u16]) -> Option<u32> {
        let rows = self.at(ports);
        let first = rows.first()?;
        rows.iter()
            .all(|l| {
                l.can_stop
                    && l.pid > 0
                    && l.birth > 0
                    && (l.pid, l.birth) == (first.pid, first.birth)
            })
            .then_some(first.pid)
    }

    pub fn peer_ports(&self, port: u16) -> Vec<u16> {
        let listeners = self.at(&[port]);
        let Some(first) = listeners.first() else {
            return vec![];
        };
        if first.birth == 0
            || listeners
                .iter()
                .any(|l| l.pid != first.pid || l.birth != first.birth)
        {
            return vec![];
        }
        self.related_ports(first.pid)
            .into_iter()
            .filter(|other| {
                *other != port
                    && self
                        .at(&[*other])
                        .iter()
                        .all(|l| l.pid == first.pid && l.birth == first.birth)
            })
            .collect()
    }

    pub fn rows(&self, target: &Target, projects: &[PortSettings]) -> Vec<Row> {
        let mut ports = std::collections::BTreeMap::new();
        for listener in &self.listeners {
            let kind = listener.category();
            ports
                .entry(listener.port)
                .and_modify(|old: &mut Category| *old = old.merge(kind))
                .or_insert(kind);
        }
        let mut rows = Vec::new();
        for (index, project) in projects
            .iter()
            .enumerate()
            .filter(|(_, p)| &p.target == target)
        {
            let Some(&port) = project.ports.first() else {
                continue;
            };
            // 端口被其他程序占用时，不把以前自动记住的项目套到新进程上。
            if project.automatic && ports.contains_key(&port) && !self.matches_project(project) {
                continue;
            }
            let live = project
                .ports
                .iter()
                .filter_map(|p| ports.remove(p))
                .reduce(Category::merge);
            let detected = live
                .filter(|kind| *kind != Category::Hidden)
                .or_else(|| classify::startup(&project.start))
                .or(project.detected)
                .unwrap_or(Category::Other);
            rows.push(Row {
                port,
                project: Some(index),
                category: project.category.unwrap_or(detected),
                detected,
            });
        }
        rows.extend(ports.into_iter().map(|(port, category)| Row {
            port,
            project: None,
            category,
            detected: category,
        }));
        rows
    }
}

#[derive(Clone, Copy)]
pub struct Row {
    pub port: u16,
    pub project: Option<usize>,
    pub category: Category,
    detected: Category,
}

impl Row {
    pub fn settings(
        &self,
        target: &Target,
        saved: &[PortSettings],
        data: &Snapshot,
    ) -> PortSettings {
        if let Some(p) = self.config(saved) {
            let mut settings = p.clone();
            settings.detected = Some(self.detected);
            return settings;
        }
        let listeners = data.at(&[self.port]);
        let cwd = listeners
            .first()
            .filter(|first| listeners.iter().all(|l| l.cwd == first.cwd))
            .map(|l| l.cwd.clone())
            .unwrap_or_default();
        PortSettings {
            target: target.clone(),
            ports: vec![self.port],
            category: None,
            detected: (self.detected != Category::Hidden).then_some(self.detected),
            automatic: false,
            name: data
                .single_owner(self.port)
                .map(|l| l.project_name.clone())
                .unwrap_or_default(),
            directory: cwd,
            url: String::new(),
            start: data
                .single_owner(self.port)
                .and_then(Listener::launch)
                .unwrap_or_default()
                .into(),
            stop: String::new(),
        }
    }

    pub fn directory<'a>(&self, saved: &'a [PortSettings], data: &'a Snapshot) -> Option<&'a str> {
        self.config(saved)
            .map(|p| p.directory.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                data.single_owner(self.port)
                    .filter(|l| !l.project_name.is_empty() && !l.cwd.is_empty())
                    .map(|l| l.cwd.as_str())
            })
    }

    pub fn config<'a>(&self, projects: &'a [PortSettings]) -> Option<&'a PortSettings> {
        self.project.and_then(|i| projects.get(i))
    }
    pub fn ports<'a>(&'a self, projects: &'a [PortSettings]) -> &'a [u16] {
        self.config(projects)
            .map(|p| p.ports.as_slice())
            .unwrap_or(std::slice::from_ref(&self.port))
    }
}

pub struct Endpoint {
    pub address: String,
    pub remote_only: bool,
}

pub fn endpoint(target: &Target, port: u16, ip: Option<IpAddr>) -> Endpoint {
    let scheme = match port {
        443 | 8443 => "https",
        80 | 3000 | 4200 | 5000 | 5173 | 8000 | 8080 | 8888 => "http",
        _ => "tcp",
    };
    let ip = ip.map(|v| v.to_canonical());
    let remote_only = matches!(target, Target::Ssh { .. }) && ip.is_some_and(|v| v.is_loopback());
    let host = match (target, ip) {
        (Target::Ssh { host, .. }, _) if !remote_only => host.clone(),
        (_, Some(v)) if !v.is_unspecified() => v.to_string(),
        (_, Some(IpAddr::V6(_))) => "::1".into(),
        _ => "127.0.0.1".into(),
    };
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host
    };
    Endpoint {
        address: format!("{scheme}://{host}:{port}"),
        remote_only,
    }
}

#[derive(Serialize)]
pub struct Change {
    pub ports: Vec<u16>,
    pub directory: String,
    pub command: String,
    pub pid: Option<u32>,
    identity: String,
    expected: Vec<(u16, u32, u64)>,
}

impl Change {
    pub fn new(snapshot: &Snapshot, ports: &[u16], project: Option<&PortSettings>) -> Option<Self> {
        if ports.is_empty() || ports.contains(&0) {
            return None;
        }
        let expected = owners(snapshot, ports);
        let command = project
            .map(|p| {
                if expected.is_empty() {
                    &p.start
                } else {
                    &p.stop
                }
            })
            .cloned()
            .unwrap_or_default();
        let pid = if command.is_empty() {
            Some(snapshot.stoppable(ports)?)
        } else {
            None
        };
        let ports = pid
            .map(|pid| snapshot.related_ports(pid))
            .unwrap_or_else(|| ports.to_vec());
        if pid.is_some() && snapshot.stoppable(&ports) != pid {
            return None;
        }
        Some(Self {
            expected: owners(snapshot, &ports),
            identity: snapshot.identity.clone(),
            ports,
            pid,
            command,
            directory: project.map(|p| p.directory.clone()).unwrap_or_default(),
        })
    }

    pub fn starting(&self) -> bool {
        self.expected.is_empty()
    }

    fn check(&self, snapshot: &Snapshot) -> Result<(), String> {
        if snapshot.identity != self.identity
            || owners(snapshot, &self.ports) != self.expected
            || self.pid.is_some_and(|pid| {
                snapshot.stoppable(&self.ports) != Some(pid)
                    || snapshot.related_ports(pid) != self.ports
            })
        {
            return Err("端口占用或进程身份已变化，操作已取消，请刷新".into());
        }
        Ok(())
    }
}

fn owners(snapshot: &Snapshot, ports: &[u16]) -> Vec<(u16, u32, u64)> {
    snapshot
        .at(ports)
        .into_iter()
        .map(|l| (l.port, l.pid, l.birth))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub fn run(
    profile: Option<&SshProfile>,
    change: Option<&Change>,
    cancel: &AtomicBool,
) -> Result<Snapshot, String> {
    let Some(profile) = profile else {
        return windows::run(change, cancel);
    };
    let raw = crate::remote::python_request(
        profile,
        include_str!("remote/projects.py"),
        serde_json::json!({"change": change, "rules": classify::remote_rules()}),
        cancel,
    )?;
    serde_json::from_str(&raw).map_err(|_| {
        serde_json::from_str::<serde_json::Value>(&raw)
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_owned))
            .unwrap_or_else(|| "采集结果不完整，请检查 Linux、Python 3.8+ 和 SSH 登录输出".into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, time::Duration};

    fn remote() -> Target {
        Target::ssh(&SshProfile {
            id: "qa".into(),
            host: "qa.test".into(),
            username: "dev".into(),
            port: "22".into(),
            ..Default::default()
        })
    }

    fn listener(port: u16) -> Listener {
        Listener {
            ip: "0.0.0.0".parse().unwrap(),
            port,
            pid: 42,
            birth: 100,
            name: "demo".into(),
            cwd: "/srv/demo".into(),
            can_stop: true,
            hint: Hint::None,
            project_name: String::new(),
            restart: String::new(),
        }
    }

    #[test]
    fn dev_runtimes_and_explicit_tools_outweigh_port_numbers() {
        for (name, executable, command, port, expected) in [
            (
                "node.exe",
                "",
                r#"node "D:\demo ui\node_modules\vite\bin\vite.js""#,
                9876,
                Category::Frontend,
            ),
            (
                "node",
                "",
                "node /srv/app/node_modules/next/dist/bin/next dev",
                9000,
                Category::Frontend,
            ),
            ("node", "", "node server.js", 3000, Category::Backend),
            ("node.exe", "", "", 5173, Category::Frontend),
            ("java.exe", "", "java -jar api.jar", 5173, Category::Backend),
            (
                "python3.12",
                "",
                "python -m uvicorn app:app",
                3000,
                Category::Backend,
            ),
            ("uvicorn", "", "", 5000, Category::Backend),
            (
                "orders.exe",
                r"D:\app\target\debug\orders.exe",
                "",
                4567,
                Category::Backend,
            ),
            ("nginx", "", "", 443, Category::Other),
            (
                "node.exe",
                "",
                r"node C:\home\.vscode\extensions\service.js",
                5173,
                Category::Hidden,
            ),
            ("QQ.exe", "", "", 8080, Category::Hidden),
            ("svchost.exe", "", "", 80, Category::Hidden),
            ("vmware-authd.exe", "", "", 443, Category::Hidden),
            ("进程不可读", "", "", 3000, Category::Hidden),
        ] {
            let mut item = listener(port);
            item.name = name.into();
            item.hint = classify::process_hint(name, executable, || command.into());
            assert_eq!(item.category(), expected, "{name} {command}");
        }
        assert_eq!(classify::startup("npm run dev"), Some(Category::Frontend));
        assert_eq!(
            classify::startup("pnpm run backend"),
            Some(Category::Backend)
        );
        assert_eq!(
            classify::startup("cargo run --release"),
            Some(Category::Backend)
        );
        assert_eq!(
            classify::startup("python -m flask run"),
            Some(Category::Backend)
        );
    }

    #[test]
    fn remote_tool_hints_round_trip_and_match_windows_detection() {
        let rules = classify::remote_rules();
        for item in rules["web"].as_array().unwrap() {
            let tool = item[0].as_str().unwrap();
            let hint: Hint = serde_json::from_value(item[1].clone()).unwrap();
            let actual = classify::process_hint("node.exe", "", || format!("node bin/{tool} dev"));
            assert_eq!(actual, hint, "{tool}");
        }
    }

    #[test]
    fn classification_survives_stopping_and_can_be_overridden_per_host() {
        let mut local = listener(9000);
        local.hint = Hint::Rust;
        let data = Snapshot {
            listeners: vec![local],
            ..Default::default()
        };
        let mut settings = data.rows(&Target::Local, &[])[0].settings(&Target::Local, &[], &data);
        let stopped = Snapshot::default();
        let kind =
            |p: &PortSettings| stopped.rows(&Target::Local, std::slice::from_ref(p))[0].category;
        assert_eq!(kind(&settings), Category::Backend);
        settings.category = Some(Category::Frontend);
        let saved: PortSettings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(kind(&saved), Category::Frontend);
        assert_eq!(
            data.rows(&remote(), std::slice::from_ref(&saved))[0].category,
            Category::Backend
        );
        settings.category = Some(Category::Hidden);
        assert_eq!(kind(&settings), Category::Hidden);
        settings.category = None;
        assert_eq!(kind(&settings), Category::Backend);
        let mut legacy = serde_json::to_value(&settings).unwrap();
        legacy.as_object_mut().unwrap().remove("category");
        legacy.as_object_mut().unwrap().remove("detected");
        let mut old: PortSettings = serde_json::from_value(legacy).unwrap();
        assert_eq!(kind(&old), Category::Other);
        old.start = "npm run dev".into();
        assert_eq!(kind(&old), Category::Frontend);
    }

    #[test]
    fn bindings_are_scoped_and_survive_missing_listeners() {
        let mut data = Snapshot {
            listeners: vec![listener(80), listener(443), listener(443)],
            ..Default::default()
        };
        assert_eq!(data.rows(&remote(), &[]).len(), 2);
        assert_eq!(data.peer_ports(80), vec![443]);
        let mut p = data.rows(&remote(), &[])[0].settings(&remote(), &[], &data);
        assert_eq!(p.directory, "/srv/demo");
        p.ports.push(443);
        p.start = "launch-command".into();
        p.stop = "stop-command".into();
        p.url = "https://qa.test/api".into();
        let settings = vec![p];
        assert_eq!(data.rows(&remote(), &settings).len(), 1);
        assert_eq!(data.rows(&Target::Local, &settings).len(), 2);
        assert_eq!(
            data.rows(&remote(), &settings)[0].ports(&settings),
            &[80, 443]
        );
        data.listeners.clear();
        assert_eq!(data.rows(&remote(), &settings).len(), 1);
        assert!(data.rows(&Target::Local, &settings).is_empty());
        let text = serde_json::to_string(&settings).unwrap();
        assert!(
            !text.contains("launch-command")
                && !text.contains("stop-command")
                && !text.contains("https://qa.test")
        );
        let loaded: Vec<PortSettings> = serde_json::from_str(&text).unwrap();
        assert_eq!(loaded[0].start, "launch-command");
    }

    #[test]
    fn addresses_preserve_protocol_and_remote_scope() {
        assert_eq!(
            endpoint(&Target::Local, 80, Some(listener(80).ip)).address,
            "http://127.0.0.1:80"
        );
        assert_eq!(
            endpoint(&remote(), 443, None).address,
            "https://qa.test:443"
        );
        let v6 = endpoint(&remote(), 7000, Some("::1".parse().unwrap()));
        assert!(v6.remote_only);
        assert_eq!(v6.address, "tcp://[::1]:7000");
        assert!(valid_url(&v6.address) && !web_link(&v6.address));
        assert!(web_link("https://api.test/demo?q=123"));
        for value in [
            "file:///sample",
            "tcp://example.test",
            "http://user:password@example.test",
            "javascript:alert(1)",
            "http:bad",
        ] {
            assert!(!valid_url(value));
        }
    }

    #[test]
    fn direct_stop_covers_all_ports_and_refuses_stale_or_shared_owners() {
        let mut data = Snapshot {
            listeners: vec![listener(80), listener(443)],
            ..Default::default()
        };
        let stop = Change::new(&data, &[443], None).unwrap();
        assert_eq!(stop.ports, [80, 443]);
        assert_eq!(stop.pid, Some(42));
        assert!(stop.check(&data).is_ok());
        data.listeners.push(listener(3000));
        assert!(stop.check(&data).is_err());
        data.listeners.pop();
        data.listeners[0].birth += 1;
        assert!(stop.check(&data).is_err());
        data.listeners[0].can_stop = false;
        assert!(Change::new(&data, &[80], None).is_none());
        data.listeners.push(Listener {
            pid: 77,
            ..listener(443)
        });
        assert!(Change::new(&data, &[443], None).is_none());
        assert!(data.peer_ports(443).is_empty());
    }

    #[test]
    fn commands_require_matching_host_and_fresh_occupancy() {
        let mut data = Snapshot::default();
        data.listeners.push(listener(8080));
        let row = data.rows(&remote(), &[])[0];
        let mut p = row.settings(&remote(), &[], &data);
        p.start = "start".into();
        p.stop = "stop".into();
        let stop = Change::new(&data, &p.ports, Some(&p)).unwrap();
        assert_eq!(stop.command, "stop");
        assert!(stop.pid.is_none());
        data.identity = "other".into();
        assert!(stop.check(&data).is_err());
        data.listeners.clear();
        assert!(Change::new(&data, &p.ports, None).is_none());
        let start = Change::new(&data, &p.ports, Some(&p)).unwrap();
        assert_eq!(start.command, "start");
        data.listeners.push(listener(8080));
        assert!(start.check(&data).is_err());
    }

    #[test]
    fn windows_discovers_local_listener_but_protects_current_process() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap().port();
        let data = run(None, None, &AtomicBool::default()).unwrap();
        assert!(data.listeners.iter().any(|l| l.port == port
            && l.ip.is_loopback()
            && l.pid == std::process::id()
            && l.birth > 0
            && !l.can_stop));
    }

    // 仅在独立的测试进程中短暂监听回环地址，不启动桌面程序。测试中断时自行退出。
    #[test]
    fn loopback_child() {
        let Ok(port) = std::env::var("GXBOARD_TEST_TCP_PORT") else {
            return;
        };
        let _socket = TcpListener::bind(("127.0.0.1", port.parse::<u16>().unwrap())).unwrap();
        std::fs::write("listener.pid", std::process::id().to_string()).unwrap();
        std::thread::sleep(Duration::from_secs(15));
    }

    #[test]
    fn windows_launches_in_bound_directory_and_stops_only_the_test_child() {
        let dir = tempfile::Builder::new()
            .prefix("tcp 测试 ")
            .tempdir()
            .unwrap();
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let cancel = AtomicBool::default();
        let mut p = PortSettings {
            target: Target::Local,
            name: "test".into(),
            ports: vec![port],
            category: None,
            detected: None,
            automatic: false,
            directory: dir.path().display().to_string(),
            url: String::new(),
            stop: String::new(),
            start: format!(
                r#"set "GXBOARD_TEST_TCP_PORT={port}" && "{}" --exact projects::tests::loopback_child"#,
                shell_path(&std::env::current_exe().unwrap().to_string_lossy())
            ),
        };
        let start = Change::new(&Snapshot::default(), &p.ports, Some(&p)).unwrap();
        let data = run(None, Some(&start), &cancel).unwrap();
        assert!(data.message.is_empty(), "{}", data.message);
        let pid: u32 = std::fs::read_to_string(dir.path().join("listener.pid"))
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            data.at(&p.ports)
                .iter()
                .any(|l| l.pid == pid && l.ip.is_loopback())
        );
        assert!(run(None, Some(&start), &cancel).is_err());
        if data.stoppable(&p.ports) == Some(pid) {
            let stop = Change::new(&data, &p.ports, Some(&p)).unwrap();
            assert_eq!(stop.pid, Some(pid));
            assert_eq!(stop.ports, vec![port]);
            let stopped = run(None, Some(&stop), &cancel).unwrap();
            assert!(stopped.at(&p.ports).is_empty());
            p.start = "exit /b 7".into();
            let fail = Change::new(&stopped, &p.ports, Some(&p)).unwrap();
            assert!(
                run(None, Some(&fail), &cancel)
                    .unwrap()
                    .message
                    .contains("异常")
            );
        }
    }
}
