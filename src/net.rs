//! Thin bridge to system tools that ship with Windows.
//!
//! GXboard deliberately keeps its backend dependency-light: HTTP requests use
//! the Windows-supplied `curl.exe`, and remote shell commands use the
//! Windows-supplied OpenSSH client. Both are executed off the GPUI thread and
//! their results are returned as plain data.

use std::process::{Command, Stdio};
use std::time::Instant;

#[derive(Clone, Debug, Default)]
pub struct HttpResponse {
    pub status: Option<u16>,
    pub headers: String,
    pub body: String,
    pub elapsed_ms: u128,
    pub error: Option<String>,
}

fn truncate_text(text: String, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text
    } else {
        let mut out: String = text.chars().take(max_chars).collect();
        out.push_str(&format!("\n…（内容已截断，仅显示前 {max_chars} 个字符）"));
        out
    }
}

/// Performs one HTTP request with `curl.exe`.
///
/// The blocking call is intended to be invoked from
/// `cx.background_spawn(async move { ... })`.
pub fn http_request(
    method: &str,
    url: &str,
    headers_text: &str,
    body_text: &str,
    timeout_secs: u64,
) -> HttpResponse {
    request_bytes(
        method,
        url,
        headers_text,
        body_text.as_bytes(),
        timeout_secs,
        true,
    )
}

pub fn request_bytes(
    method: &str,
    url: &str,
    headers_text: &str,
    body: &[u8],
    timeout_secs: u64,
    follow_redirects: bool,
) -> HttpResponse {
    use std::os::windows::process::CommandExt;
    let started = Instant::now();
    let mut response = HttpResponse::default();
    let url = url.trim();
    if !url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https")) {
        response.error = Some("请输入 HTTP 或 HTTPS URL".to_string());
        return response;
    }
    let tmp = match tempfile::Builder::new().prefix("gxboard-http-").tempdir() {
        Ok(tmp) => tmp,
        Err(error) => {
            response.error = Some(format!("无法创建请求目录：{error}"));
            return response;
        }
    };
    let dir = tmp.path();
    let headers_path = dir.join("response.headers");
    let body_path = dir.join("response.body");
    let request_body_path = dir.join("request.body");

    let mut command = Command::new("curl.exe");
    command
        .creation_flags(0x08000000)
        .arg("--disable")
        .arg("--max-filesize")
        .arg("33554432");
    if follow_redirects {
        command.arg("-L");
    }
    if url::Url::parse(url)
        .is_ok_and(|u| matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
    {
        command.args(["--noproxy", "*"]);
    }
    command
        .arg("--globoff")
        .arg("-sS")
        .arg("--compressed")
        .arg("--max-time")
        .arg(timeout_secs.clamp(1, 300).to_string())
        .arg("-D")
        .arg(&headers_path)
        .arg("-o")
        .arg(&body_path)
        .arg("-w")
        .arg("%{http_code}")
        .arg("--user-agent")
        .arg(concat!("GXboard/", env!("CARGO_PKG_VERSION")))
        .arg("--proto")
        .arg("=http,https")
        .arg("--url")
        .arg(url);

    if method.eq_ignore_ascii_case("HEAD") {
        command.arg("--head");
    } else {
        command.arg("-X").arg(method.trim().to_uppercase());
    }
    // Avoid exposing authorization headers in the curl process command line.
    let headers = headers_text
        .lines()
        .map(str::trim)
        .filter(|s| !s.starts_with('@') && s.contains(':'))
        .collect::<Vec<_>>()
        .join("\r\n");
    if !headers.is_empty() {
        let path = dir.join("request.headers");
        if let Err(e) = std::fs::write(&path, headers) {
            response.error = Some(e.to_string());
            return response;
        }
        command.arg("--header").arg(format!("@{}", path.display()));
    }
    if !body.is_empty() && !method.eq_ignore_ascii_case("HEAD") {
        if let Err(error) = std::fs::write(&request_body_path, body) {
            response.error = Some(format!("无法写入请求体：{error}"));
            return response;
        }
        command
            .arg("--data-binary")
            .arg(format!("@{}", request_body_path.display()));
    }

    command.stdin(Stdio::null());
    match command.output() {
        Ok(output) => {
            response.elapsed_ms = started.elapsed().as_millis();
            let status_text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            response.status = status_text.parse::<u16>().ok();
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                response.error = Some(if stderr.is_empty() {
                    format!("curl 退出码：{}", output.status)
                } else {
                    stderr
                });
            }
            response.headers = std::fs::read(&headers_path)
                .map(|bytes| truncate_text(String::from_utf8_lossy(&bytes).into_owned(), 30_000))
                .unwrap_or_default();
            response.body = std::fs::read(&body_path)
                .map(|bytes| {
                    truncate_text(
                        String::from_utf8_lossy(&bytes).into_owned(),
                        if follow_redirects {
                            120_000
                        } else {
                            4 * 1024 * 1024
                        },
                    )
                })
                .unwrap_or_default();
        }
        Err(error) => {
            response.elapsed_ms = started.elapsed().as_millis();
            response.error = Some(format!(
                "无法启动 curl.exe。Windows 10 1803 及以上通常自带 curl：{error}"
            ));
        }
    }
    response
}

#[derive(Clone, Debug, Default)]
pub struct CommandResult {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub error: Option<String>,
    pub elapsed_ms: u128,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::Duration,
    };

    #[test]
    fn webdav_put_sends_exact_bytes_and_conditional_header() {
        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = server.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            let mut request = Vec::new();
            let mut block = [0u8; 1024];
            while !request.ends_with(b"\x00\xff\x01\x02") {
                let n = stream.read(&mut block).unwrap();
                assert!(n > 0);
                request.extend_from_slice(&block[..n]);
            }
            let head = String::from_utf8_lossy(&request);
            assert!(head.starts_with("PUT /test HTTP/1.1"));
            assert!(head.contains("If-None-Match: *"));
            assert!(head.contains("Authorization: Basic dTpw"));
            stream.write_all(b"HTTP/1.1 201 Created\r\nETag: \"a\"\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK").unwrap();
        });
        let res = request_bytes(
            "PUT",
            &format!("http://{addr}/test"),
            "If-None-Match: *\nAuthorization: Basic dTpw",
            b"\x00\xff\x01\x02",
            6,
            false,
        );
        assert_eq!(res.error, None);
        worker.join().unwrap();
        assert_eq!(res.status, Some(201));
        assert_eq!(res.body, "OK");
        assert!(res.headers.contains("ETag: \"a\""));
    }

    #[test]
    fn local_file_urls_are_rejected() {
        assert!(
            http_request("GET", "file:///test", "", "", 5)
                .error
                .is_some()
        );
    }
}
