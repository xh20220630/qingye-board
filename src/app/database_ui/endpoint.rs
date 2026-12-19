use serde_json::Value;
use std::net::IpAddr;

pub(in crate::app) struct Endpoint {
    pub host: String,
    pub port: String,
    pub hint: &'static str,
}

pub(in crate::app) fn engine(image: &str, ports: &str) -> Option<&'static str> {
    let repo = image
        .rsplit('/')
        .next()?
        .split([':', '@'])
        .next()?
        .to_ascii_lowercase();
    let kind = match repo.as_str() {
        "mysql" | "mysql-server" | "percona" | "percona-server" => "mysql",
        "mariadb" | "mariadb-server" => "mariadb",
        "postgres" | "postgresql" | "postgis" | "timescaledb" | "pgvector" => "postgres",
        "redis" | "redis-stack" | "redis-stack-server" | "valkey" | "keydb" => "redis",
        "mongo" | "mongodb" | "mongodb-community-server" => "mongodb",
        "mssql-server" | "azure-sql-edge" => "sqlserver",
        "server" if image.contains("/mssql/") => "sqlserver",
        "oracle-xe" | "oracle-free" => "oracle",
        _ => {
            let mut candidates = ports.split(',').filter_map(|binding| {
                let tcp = binding.trim().strip_suffix("/tcp")?.rsplit("->").next()?;
                super::DB_KINDS.iter().find_map(|&(kind, _)| {
                    (!tcp.is_empty() && super::default_port(kind) == tcp).then_some(kind)
                })
            });
            let first = candidates.next()?;
            if candidates.any(|other| other != first) {
                return None;
            }
            first
        }
    };
    Some(kind)
}

fn binding(bindings: &Value) -> Option<(String, String)> {
    bindings
        .as_array()?
        .iter()
        .filter_map(|binding| {
            let port = binding["HostPort"].as_str()?.parse::<u16>().ok()?;
            if port == 0 {
                return None;
            }
            let ip = binding["HostIp"].as_str()?.parse::<IpAddr>().ok()?;
            let host = match ip {
                IpAddr::V4(v) if v.is_unspecified() => "127.0.0.1".into(),
                IpAddr::V6(v) if v.is_unspecified() => "::1".into(),
                _ => ip.to_string(),
            };
            Some((
                (!ip.is_loopback() && !ip.is_unspecified(), ip.is_ipv6()),
                host,
                port.to_string(),
            ))
        })
        .min_by_key(|entry| entry.0)
        .map(|(_, host, port)| (host, port))
}

pub(in crate::app) fn container(kind: &str, network: &Value) -> Endpoint {
    let default = super::default_port(kind);
    let mut port = default.to_string();
    let ports = network["Ports"].as_object();
    if let Some(ports) = ports {
        let mut tcp = ports.iter().filter_map(|(key, value)| {
            let number = key.strip_suffix("/tcp")?.parse::<u16>().ok()?;
            // MySQL X Protocol is not the classic SQL endpoint.
            (number != 0 && !(kind == "mysql" && number == 33060))
                .then_some((number.to_string(), value))
        });
        let explicit = ports.get(&format!("{default}/tcp"));
        let choice = if let Some(bindings) = explicit {
            Some((port.clone(), bindings))
        } else {
            let first = tcp.next();
            first.filter(|_| tcp.next().is_none())
        };
        if let Some((inner, bindings)) = choice {
            if let Some((host, port)) = binding(bindings) {
                return Endpoint {
                    host,
                    port,
                    hint: "使用 Docker 映射到服务器的端口",
                };
            }
            port = inner;
        }
    }
    if let Some(nets) = network["Networks"].as_object() {
        if nets.contains_key("host") {
            return Endpoint {
                host: "127.0.0.1".into(),
                port,
                hint: "宿主机网络，请核对数据库端口",
            };
        }
        let ip = nets
            .values()
            .flat_map(|net| [&net["IPAddress"], &net["GlobalIPv6Address"]])
            .filter_map(|v| v.as_str()?.parse::<IpAddr>().ok())
            .filter(|ip| !ip.is_unspecified() && !ip.is_loopback() && !ip.is_multicast())
            .min_by_key(IpAddr::is_ipv6);
        if let Some(ip) = ip {
            return Endpoint {
                host: ip.to_string(),
                port,
                hint: "使用容器内网地址，重建容器后地址可能变化",
            };
        }
    }
    Endpoint {
        host: String::new(),
        port,
        hint: "未找到可用地址，请填写服务器能访问的数据库地址",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_database_not_published_host_port() {
        assert_eq!(
            engine("registry:5000/library/postgres:16", ""),
            Some("postgres")
        );
        assert_eq!(
            engine("mcr.microsoft.com/mssql/server:2022-latest", ""),
            Some("sqlserver")
        );
        assert_eq!(engine("custom", "127.0.0.1:6379->8080/tcp"), None);
        assert_eq!(
            engine("custom", "0.0.0.0:3310->3306/tcp, :::3310->3306/tcp"),
            Some("mysql")
        );
        assert_eq!(engine("custom", "3306/tcp, 6379/tcp"), None);
        assert_eq!(engine("redis-commander", "8081/tcp"), None);
    }
    #[test]
    fn uses_published_port_on_ssh_host() {
        let endpoint = container(
            "mysql",
            &json!({"Ports":{"33060/tcp":null,"3306/tcp":[
            {"HostIp":"::","HostPort":"13306"},{"HostIp":"0.0.0.0","HostPort":"13306"}
        ]},"Networks":{"bridge":{"IPAddress":"172.17.0.3"}}}),
        );
        assert_eq!(endpoint.host, "127.0.0.1");
        assert_eq!(endpoint.port, "13306");
        assert_eq!(
            container(
                "redis",
                &json!({"Ports":{"6380/tcp":[{"HostIp":"127.0.0.2","HostPort":"7000"}]}})
            )
            .host,
            "127.0.0.2"
        );
    }
    #[test]
    fn internal_targets_do_not_guess_an_unrelated_localhost() {
        let target = container(
            "postgres",
            &json!({"Networks":{"project":{"IPAddress":"172.19.0.2"}}}),
        );
        assert_eq!(target.host, "172.19.0.2");
        assert_eq!(target.port, "5432");
        assert_eq!(
            container("redis", &json!({"Networks":{"host":{}}})).host,
            "127.0.0.1"
        );
        assert!(container("mysql", &json!({})).host.is_empty());
    }
}
