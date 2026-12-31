use html5ever::{parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{NodeData, RcDom};
use std::{
    io::Read,
    net::{IpAddr, Ipv4Addr, ToSocketAddrs},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
};
use url::{Host, Url};

const LIMIT: usize = 1024 * 1024;

fn public_ip(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !ip.is_private()
        && !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_documentation()
        && a != 0
        && a < 224
        && !matches!(
            (a, b, c),
            (100, 64..=127, _) | (192, 0, 0) | (192, 88, 99) | (198, 18..=19, _)
        )
}

fn public_url(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let Host::Domain(name) = url.host()? else {
        return None;
    };
    let tld = name.rsplit_once('.')?.1;
    (url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && !matches!(
            tld,
            "" | "local" | "internal" | "localhost" | "lan" | "home" | "onion" | "invalid" | "test"
        ))
    .then_some(url)
}

pub fn supported(raw: &str) -> bool {
    public_url(raw).is_some()
}

pub fn summary(raw: &str) -> Result<String, &'static str> {
    let url = public_url(raw).ok_or("只支持公开 HTTPS 网站")?;
    let host = url.host_str().ok_or("网址无效")?;
    let addr = (host, 443)
        .to_socket_addrs()
        .map_err(|_| "无法解析域名")?
        .find_map(|a| match a.ip() {
            IpAddr::V4(ip) if public_ip(ip) => Some(ip),
            _ => None,
        })
        .ok_or("未找到公开 IPv4 地址")?;
    let curl = PathBuf::from(std::env::var_os("SystemRoot").ok_or("系统目录不可用")?)
        .join("System32/curl.exe");
    // 固定解析结果，禁用代理、重定向和用户配置，避免跳向其他站点或内网。
    let mut child = Command::new(curl)
        .creation_flags(0x08000000)
        .args([
            "-q",
            "--silent",
            "--globoff",
            "--fail",
            "--noproxy",
            "*",
            "--proto",
            "=https",
            "--max-time",
            "10",
            "--connect-timeout",
            "5",
            "--max-filesize",
            "1048576",
            "--resolve",
            &format!("{host}:443:{addr}"),
            "--write-out",
            "\n%{http_code} %{content_type}",
            "--url",
            url.as_str(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "无法启动系统网页读取工具")?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .unwrap()
        .take((LIMIT + 1024) as u64)
        .read_to_end(&mut bytes);
    let status = child.wait().map_err(|_| "读取网页失败")?;
    if read.is_err() || !status.success() {
        return Err("网页读取失败、超时或内容过大");
    }
    let response = String::from_utf8_lossy(&bytes);
    let (html, meta) = response.rsplit_once('\n').ok_or("网页响应无效")?;
    if html.len() > LIMIT || !meta.to_ascii_lowercase().starts_with("200 text/html") {
        return Err("仅支持直接返回的 HTML 页面，不跟随重定向");
    }
    extract(html).ok_or("未找到可读的页面摘要，已保留网址引用")
}

fn extract(html: &str) -> Option<String> {
    let dom = parse_document(RcDom::default(), Default::default()).one(html);
    let mut stack = vec![(dom.document.clone(), "")];
    let mut lines = Vec::new();
    let mut remaining = 1800usize;
    while let Some((node, section)) = stack.pop() {
        let mut section = section;
        let mut text = None;
        match &node.data {
            NodeData::Element { name, attrs, .. } => {
                let attrs = attrs.borrow();
                let attr = |key: &str| {
                    attrs
                        .iter()
                        .find(|a| a.name.local.as_ref() == key)
                        .map(|a| a.value.to_string())
                        .unwrap_or_default()
                };
                if attrs.iter().any(|a| a.name.local.as_ref() == "hidden")
                    || attr("aria-hidden") == "true"
                {
                    continue;
                }
                match name.local.as_ref() {
                    "script" | "style" | "noscript" | "template" | "svg" | "iframe" | "form" => {
                        continue;
                    }
                    "title" => section = "标题",
                    "h1" | "h2" | "h3" => section = "标题层级",
                    "nav" => section = "导航",
                    "button" => section = "按钮",
                    "p" => section = "正文",
                    "meta" => {
                        section = match attr("name").to_lowercase().as_str() {
                            "description" => "描述",
                            "theme-color" => "主题色",
                            _ => continue,
                        };
                        text = Some(attr("content"));
                    }
                    _ => {}
                }
            }
            NodeData::Text { contents } if !section.is_empty() => {
                text = Some(contents.borrow().to_string())
            }
            _ => {}
        }
        if let Some(text) = text {
            let trimmed = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if !trimmed.is_empty() {
                let line = format!(
                    "{section} · {}",
                    trimmed.chars().take(240).collect::<String>()
                );
                if !lines.contains(&line) {
                    remaining = remaining.saturating_sub(line.chars().count() + 1);
                    lines.push(line);
                    if remaining < 100 || lines.len() >= 24 {
                        break;
                    }
                }
            }
        }
        stack.extend(
            node.children
                .borrow()
                .iter()
                .rev()
                .map(|child| (child.clone(), section)),
        );
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bookmark_summary_disallows_local_targets_and_credentials() {
        for bad in [
            "http://example.com",
            "https://127.0.0.1",
            "https://[::1]",
            "https://login:pw@example.com",
            "https://printer.local",
            "https://example.com:8443",
            "https://example.com/?token=abc",
        ] {
            assert!(!supported(bad));
        }
        for ip in [
            "127.0.0.1",
            "169.254.169.254",
            "100.64.1.1",
            "10.10.2.4",
            "172.20.5.4",
            "192.168.0.1",
            "0.0.0.0",
            "224.1.1.1",
            "198.19.1.1",
        ] {
            assert!(!public_ip(ip.parse().unwrap()));
        }
        assert!(supported("https://example.com/docs"));
    }

    #[test]
    fn bookmark_static_summary_skips_scripts_and_hidden_content() {
        let summary = extract(
            r#"
            <title>UI &amp; UX</title><meta name="theme-color" content="navy">
            <script>secretJS</script>
            <body><nav>作品</nav><h1>近期 <b>案例</b></h1><p hidden>secretA</p>
            <form><button>secretB</button></form><p>详情</p></body>"#,
        )
        .unwrap();
        assert!(
            summary.contains("UI & UX")
                && summary.contains("作品")
                && summary.contains("navy")
                && summary.contains("案例")
        );
        assert!(!summary.contains("secret"));
        assert!(extract("<body><div id='app'></div></body>").is_none());
    }
}
