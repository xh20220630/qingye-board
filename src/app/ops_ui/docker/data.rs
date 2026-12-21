use serde_json::Value;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Resource {
    #[default]
    Containers,
    Images,
    Compose,
    Volumes,
    Networks,
    Stats,
    Disk,
    Version,
}

use Resource::*;

pub(super) const TABS: [(Resource, &str, &str); 8] = [
    (Containers, "容器", "box"),
    (Images, "镜像", "layers"),
    (Compose, "Compose", "boxes"),
    (Volumes, "存储卷", "database"),
    (Networks, "网络", "network"),
    (Stats, "资源监控", "activity"),
    (Disk, "磁盘占用", "hard-drive"),
    (Version, "版本", "info"),
];

impl Resource {
    pub fn command(self) -> &'static str {
        match self {
            Containers => r#"docker ps -a --format "{{json .}}""#,
            Images => r#"docker images --format "{{json .}}""#,
            Compose => "docker compose ls --format json",
            Volumes => r#"docker volume ls --format "{{json .}}""#,
            Networks => r#"docker network ls --format "{{json .}}""#,
            Stats => r#"docker stats --no-stream --format "{{json .}}""#,
            Disk => r#"docker system df --format "{{json .}}""#,
            Version => "docker version",
        }
    }

    pub fn columns(self) -> [&'static str; 3] {
        match self {
            Containers => ["容器名称", "镜像", "运行状态"],
            Images => ["镜像仓库", "标签", "大小"],
            Compose => ["项目", "配置文件", "状态"],
            Volumes => ["存储卷", "驱动", "作用域"],
            Networks => ["网络", "驱动", "作用域"],
            Stats => ["容器名称", "内存用量 / 限制", "CPU"],
            Disk => ["资源类型", "占用空间", "可回收"],
            Version => ["", "", ""],
        }
    }

    pub fn index(self) -> usize {
        TABS.iter().position(|t| t.0 == self).unwrap()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Start,
    Restart,
    Stop,
}
impl Action {
    pub fn operation(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Start => "启动",
            Self::Stop => "停止",
            Self::Restart => "重启",
        }
    }
}

pub(super) struct Row {
    pub id: String,
    pub name: String,
    pub middle: String,
    pub detail: String,
    pub state: String,
    pub note: String,
}

impl Row {
    pub fn usage(&self, memory: bool) -> f64 {
        if !memory {
            return self.detail.trim_end_matches('%').parse().unwrap_or(-1.);
        }
        let used = self.middle.split('/').next().unwrap_or("").trim();
        let n = used
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(used.len());
        let unit = used[n..].trim().to_ascii_lowercase();
        let radix: f64 = if unit.contains('i') { 1024. } else { 1000. };
        let power = match unit.chars().next() {
            Some('k') => 1,
            Some('m') => 2,
            Some('g') => 3,
            Some('t') => 4,
            _ => 0,
        };
        used[..n]
            .parse::<f64>()
            .map_or(-1., |n| n * radix.powi(power))
    }
    pub fn allows(&self, action: Action) -> bool {
        match action {
            Action::Start => matches!(self.state.as_str(), "created" | "exited"),
            Action::Stop | Action::Restart => self.state == "running",
        }
    }

    pub fn status(&self) -> &str {
        if self.detail.contains("(unhealthy)") {
            return "健康异常";
        }
        match self.state.as_str() {
            "running" => "运行中",
            "exited" => "已停止",
            "created" => "已创建",
            "paused" => "已暂停",
            "restarting" => "重启中",
            "removing" => "移除中",
            "dead" => "异常",
            _ => &self.detail,
        }
    }

    pub fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || [
                &self.id,
                &self.name,
                &self.middle,
                &self.detail,
                &self.state,
                &self.note,
            ]
            .iter()
            .any(|s| s.to_lowercase().contains(query))
            || self.status().contains(query)
    }

    fn parse(resource: Resource, value: &Value) -> Option<Self> {
        let field = |key: &str| match value.get(key) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        let (name, middle, detail) = match resource {
            Containers => (field("Names"), field("Image"), field("Status")),
            Images => (field("Repository"), field("Tag"), field("Size")),
            Compose => (field("Name"), field("ConfigFiles"), field("Status")),
            Networks | Volumes => (field("Name"), field("Driver"), field("Scope")),
            Stats => (field("Name"), field("MemUsage"), field("CPUPerc")),
            Disk => (
                match field("Type").as_str() {
                    "Images" => "镜像",
                    "Containers" => "容器",
                    "Local Volumes" | "Volumes" => "存储卷",
                    "Build Cache" => "构建缓存",
                    other => other,
                }
                .to_owned(),
                field("Size"),
                field("Reclaimable"),
            ),
            Version => return None,
        };
        let id = field("ID");
        if name.is_empty() || (resource == Containers && id.is_empty()) {
            return None;
        }
        let mut state = field("State");
        if resource == Containers && state.is_empty() {
            state = if detail.contains("(Paused)") {
                "paused"
            } else if detail.starts_with("Up ") {
                "running"
            } else if detail.starts_with("Exited") {
                "exited"
            } else {
                ""
            }
            .into();
        }
        let note = match resource {
            Containers => field("Ports"),
            Images => field("CreatedSince"),
            Stats => field("NetIO"),
            Disk => format!("使用中 {} / {}", field("Active"), field("TotalCount")),
            _ => String::new(),
        };
        Some(Self {
            id,
            name,
            middle,
            detail,
            state,
            note,
        })
    }
}

pub(super) fn parse_rows(resource: Resource, text: &str) -> Option<Vec<Row>> {
    if resource == Version {
        return None;
    }
    let mut rows = Vec::new();
    for obj in serde_json::Deserializer::from_str(text).into_iter::<Value>() {
        let value = obj.ok()?;
        if let Some(items) = value.as_array() {
            for item in items {
                rows.push(Row::parse(resource, item)?);
            }
        } else {
            rows.push(Row::parse(resource, &value)?);
        }
    }
    Some(rows)
}

pub(super) fn brand_key(image: &str) -> &str {
    let key = image
        .rsplit('/')
        .next()
        .unwrap_or("")
        .split([':', '@'])
        .next()
        .unwrap_or("");
    match key {
        "postgres" => "postgresql",
        "mongo" => "mongodb",
        "httpd" => "apache",
        _ => key,
    }
}

pub(super) fn overview(text: &str) -> Option<Vec<(&'static str, String)>> {
    let data: Value = serde_json::from_str(text).ok()?;
    let item = data.as_array()?.first()?.as_object()?;
    let mut fields = Vec::new();
    let mut push = |label, value: &str| {
        if !value.is_empty() {
            fields.push((label, value.to_string()))
        }
    };
    let config = item.get("Config")?;
    push("镜像", config["Image"].as_str()?);
    if let Some(state) = item.get("State") {
        push(
            "启动时间",
            state["StartedAt"]
                .as_str()
                .filter(|s| !s.starts_with("0001-"))
                .unwrap_or_default(),
        );
        push(
            "健康检查",
            state["Health"]["Status"].as_str().unwrap_or_default(),
        );
    }
    if let Some(host) = item.get("HostConfig") {
        push(
            "重启策略",
            host["RestartPolicy"]["Name"].as_str().unwrap_or_default(),
        );
    }
    if let Some(net) = item.get("NetworkSettings") {
        if let Some(ports) = net["Ports"].as_object() {
            for (port, bindings) in ports {
                if let Some(bindings) = bindings.as_array() {
                    for bind in bindings {
                        let ip = bind["HostIp"].as_str().unwrap_or("");
                        let host = bind["HostPort"].as_str().unwrap_or("");
                        let ip = if ip.contains(':') {
                            format!("[{ip}]")
                        } else {
                            ip.into()
                        };
                        push("端口映射", &format!("{ip}:{host}  →  {port}"));
                    }
                } else {
                    push("暴露端口", port)
                }
            }
        }
        if let Some(networks) = net["Networks"].as_object() {
            for (name, link) in networks {
                let ip = link["IPAddress"].as_str().unwrap_or("");
                push("网络", &format!("{name}  {ip}"));
            }
        }
    }
    if let Some(mounts) = item.get("Mounts").and_then(Value::as_array) {
        for mount in mounts {
            if let (Some(from), Some(to)) =
                (mount["Source"].as_str(), mount["Destination"].as_str())
            {
                push("挂载", &format!("{from}  →  {to}"));
            }
        }
    }
    push(
        "工作目录",
        config["WorkingDir"].as_str().unwrap_or_default(),
    );
    Some(fields)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_and_actions_follow_container_state() {
        let rows = parse_rows(Containers, r#"
            {"ID":"abc","Names":"web","State":"running","Image":"NGINX:latest","Status":"Up 4 days","Ports":"8080"}
            {"ID":"def","Names":"db","Status":"Exited (1)"}
            {"ID":"ghi","Names":"cache","Status":"Up 5 seconds (Paused)"}
        "#).unwrap();
        assert!(rows[0].matches("nginx") && rows[0].matches("8080"));
        assert!(rows[0].allows(Action::Stop) && !rows[0].allows(Action::Start));
        assert!(!rows[1].allows(Action::Restart) && rows[1].allows(Action::Start));
        assert!(!rows[2].allows(Action::Start) && !rows[2].allows(Action::Stop));
    }
    #[test]
    fn summary_only_includes_display_fields() {
        let rows = overview(
            r#"[{
            "Config":{"Image":"nginx","Env":["TOKEN=hidden"]},
            "NetworkSettings":{"Ports":{"80/tcp":[{"HostIp":"::","HostPort":"8080"}]}}
        }]"#,
        )
        .unwrap();
        assert_eq!(
            rows,
            vec![
                ("镜像", "nginx".into()),
                ("端口映射", "[::]:8080  →  80/tcp".into())
            ]
        );
        assert!(overview("[]").is_none());
    }

    #[test]
    fn stats_sort_on_bytes_and_percentage_not_lexical_order() {
        let rows=parse_rows(Stats,"{\"Name\":\"web\",\"MemUsage\":\"1 GiB / 2 GiB\",\"CPUPerc\":\"9.8%\"}\n{\"Name\":\"db\",\"MemUsage\":\"750MiB / 1GiB\",\"CPUPerc\":\"70%\"}").unwrap();
        assert!(rows[0].usage(true) > rows[1].usage(true));
        assert!(rows[0].usage(false) < rows[1].usage(false));
        let disk = parse_rows(
            Disk,
            r#"{"Type":"Local Volumes","Active":4,"TotalCount":10}"#,
        )
        .unwrap();
        assert_eq!(disk[0].name, "存储卷");
        assert!(disk[0].note.contains("4 / 10"));
    }
    #[test]
    fn resource_columns_match_the_cli_fields() {
        for (kind, text, middle, detail) in [
            (
                Networks,
                r#"{"Name":"bridge","Driver":"bridge","Scope":"local"}"#,
                "bridge",
                "local",
            ),
            (
                Volumes,
                r#"{"Name":"data","Driver":"local","Scope":"local"}"#,
                "local",
                "local",
            ),
            (
                Stats,
                r#"{"Name":"web","MemUsage":"8 MiB / 1 GiB","CPUPerc":"1%"}"#,
                "8 MiB / 1 GiB",
                "1%",
            ),
            (
                Disk,
                r#"{"Type":"Images","Size":"3GB","Reclaimable":"1GB"}"#,
                "3GB",
                "1GB",
            ),
        ] {
            let rows = parse_rows(kind, text).unwrap();
            assert_eq!(rows[0].middle, middle);
            assert_eq!(rows[0].detail, detail);
        }
        assert!(parse_rows(Version, "Client: Docker").is_none());
    }

    #[test]
    fn formats_and_invalid_data() {
        assert!(parse_rows(Images, "").unwrap().is_empty());
        assert!(parse_rows(Containers, "not json").is_none());
        assert!(parse_rows(Containers, r#"{"Names":"missing id"}"#).is_none());
        assert_eq!(
            parse_rows(
                Compose,
                r#"[{"Name":"web","Status":"running(2)","ConfigFiles":"/srv/compose.yml"}]"#
            )
            .unwrap()[0]
                .name,
            "web"
        );
        assert_eq!(
            parse_rows(
                Images,
                r#"{"ID":"abc","Repository":"db","Tag":"v1","Size":"4MB"}"#
            )
            .unwrap()[0]
                .middle,
            "v1"
        );
        assert_eq!(brand_key("registry:5000/library/postgres:16"), "postgresql");
        assert_eq!(brand_key("mongo@sha256:abc"), "mongodb");
    }
}
