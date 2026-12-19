//! Lightweight local HTTP capture proxy for the Test → 抓包调试 tab.
//!
//! It is a real HTTP proxy listening on 127.0.0.1:8888. Plain HTTP requests
//! and responses are forwarded and recorded; HTTPS CONNECT requests are
//! tunnelled transparently and only the CONNECT host is recorded.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct Flow {
    pub method: String,
    pub url: String,
    pub status: String,
    pub elapsed_ms: u128,
    pub request: String,
    pub response: String,
}

static RUNNING: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);

pub fn paused() -> bool {
    PAUSED.load(Ordering::Relaxed)
}
pub fn pause(value: bool) {
    PAUSED.store(value, Ordering::Relaxed)
}
static PORT: AtomicU16 = AtomicU16::new(8888);
static FLOWS: Mutex<Vec<Flow>> = Mutex::new(Vec::new());
static ERROR: Mutex<Option<String>> = Mutex::new(None);

pub fn is_running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

#[allow(dead_code)]
pub fn port() -> u16 {
    PORT.load(Ordering::Relaxed)
}

pub fn snapshot() -> (bool, Vec<Flow>, Option<String>) {
    let flows = FLOWS.lock().map(|flow| flow.clone()).unwrap_or_default();
    let error = ERROR.lock().ok().and_then(|error| error.clone());
    (is_running(), flows, error)
}

pub fn clear() {
    if let Ok(mut flows) = FLOWS.lock() {
        flows.clear();
    }
}

pub fn stop() {
    RUNNING.store(false, Ordering::Relaxed);
}

pub fn start(port: u16) -> Result<(), String> {
    if RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("抓包代理已经在运行".to_string());
    }
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => listener,
        Err(error) => {
            RUNNING.store(false, Ordering::Relaxed);
            return Err(format!("无法监听 127.0.0.1:{port}：{error}"));
        }
    };
    if let Err(error) = listener.set_nonblocking(true) {
        RUNNING.store(false, Ordering::Relaxed);
        return Err(error.to_string());
    }
    PORT.store(port, Ordering::Relaxed);
    pause(false);
    clear();
    if let Ok(mut error) = ERROR.lock() {
        *error = None;
    }
    std::thread::Builder::new()
        .name("gxboard-http-proxy".to_string())
        .spawn(move || {
            while RUNNING.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        std::thread::spawn(move || handle_client(stream));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    Err(error) => {
                        if let Ok(mut message) = ERROR.lock() {
                            *message = Some(error.to_string());
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        })
        .map_err(|error| {
            RUNNING.store(false, Ordering::Relaxed);
            error.to_string()
        })?;
    Ok(())
}

fn preview(bytes: &[u8], max: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    if text.chars().count() <= max {
        text.into_owned()
    } else {
        format!("{}…", text.chars().take(max).collect::<String>())
    }
}

fn record(flow: Flow) {
    if paused() {
        return;
    }
    if let Ok(mut flows) = FLOWS.lock() {
        flows.push(flow);
        if flows.len() > 250 {
            let overflow = flows.len() - 250;
            flows.drain(0..overflow);
        }
    }
}

fn find_header_end(buffer: &[u8]) -> Option<usize> {
    buffer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|index| index + 4)
}

fn read_request(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let mut buffer = Vec::new();
    let mut temporary = [0u8; 8192];
    let mut expected = None;
    loop {
        match stream.read(&mut temporary) {
            Ok(0) => break,
            Ok(read) => {
                buffer.extend_from_slice(&temporary[..read]);
                if expected.is_none() {
                    if let Some(header_end) = find_header_end(&buffer) {
                        expected = Some(header_end);
                    }
                }
                if expected.is_some() {
                    break;
                }
                if buffer.len() > 512 * 1024 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    if buffer.is_empty() {
        None
    } else {
        Some(buffer)
    }
}

fn header_value(head: &str, name: &str) -> Option<String> {
    for line in head.split("\r\n").skip(1) {
        if let Some((key, value)) = line.split_once(':') {
            if key.trim().eq_ignore_ascii_case(name) {
                return Some(value.trim().to_string());
            }
        }
    }
    None
}

fn handle_client(mut client: TcpStream) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(12)));
    let _ = client.set_write_timeout(Some(Duration::from_secs(12)));
    let Some(buffer) = read_request(&mut client) else {
        return;
    };
    let Some(header_end) = find_header_end(&buffer) else {
        return;
    };
    let head = String::from_utf8_lossy(&buffer[..header_end - 4]).into_owned();
    let Some(first_line) = head.lines().next() else {
        return;
    };
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let version = parts.next().unwrap_or("HTTP/1.1").to_string();
    let started = Instant::now();

    if method.eq_ignore_ascii_case("CONNECT") {
        let address = if target.contains(':') {
            target.clone()
        } else {
            format!("{target}:443")
        };
        record(Flow {
            method: "CONNECT".to_string(),
            url: address.clone(),
            status: "TUNNEL · HTTPS 不解密".to_string(),
            elapsed_ms: 0,
            request: "(HTTPS CONNECT；仅记录目标主机)".to_string(),
            response: String::new(),
        });
        let Ok(mut upstream) = TcpStream::connect(&address) else {
            let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n");
            return;
        };
        if client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .is_err()
        {
            return;
        }
        let _ = client.set_read_timeout(None);
        let _ = client.set_write_timeout(None);
        let _ = upstream.set_read_timeout(None);
        let _ = upstream.set_write_timeout(None);
        if let Ok(mut client_read) = client.try_clone() {
            if let Ok(mut upstream_write) = upstream.try_clone() {
                let _ = std::thread::spawn(move || {
                    let _ = std::io::copy(&mut client_read, &mut upstream_write);
                    let _ = upstream_write.shutdown(Shutdown::Write);
                });
            }
        }
        let _ = std::io::copy(&mut upstream, &mut client);
        let _ = client.shutdown(Shutdown::Both);
        return;
    }

    let (host_header, path) = if let Some(rest) = target.strip_prefix("http://") {
        let (host, path) = match rest.split_once('/') {
            Some((host, path)) => (host.to_string(), format!("/{path}")),
            None => (rest.to_string(), "/".to_string()),
        };
        (host, path)
    } else {
        (
            header_value(&head, "host").unwrap_or_default(),
            target.clone(),
        )
    };
    if host_header.is_empty() {
        record(Flow {
            method,
            url: target.clone(),
            status: "缺少 Host".to_string(),
            elapsed_ms: 0,
            request: preview(&buffer, 4000),
            response: String::new(),
        });
        let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n");
        return;
    }
    let address = if host_header.contains(':') {
        host_header.clone()
    } else {
        format!("{host_header}:80")
    };
    let mut upstream = match TcpStream::connect(&address) {
        Ok(stream) => stream,
        Err(error) => {
            record(Flow {
                method: method.clone(),
                url: target.clone(),
                status: format!("连接失败：{error}"),
                elapsed_ms: started.elapsed().as_millis(),
                request: preview(&buffer, 4000),
                response: String::new(),
            });
            let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n");
            return;
        }
    };
    let _ = upstream.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = upstream.set_write_timeout(Some(Duration::from_secs(12)));

    let mut forwarded = format!("{method} {path} {version}\r\n");
    for line in head.lines().skip(1) {
        if line.trim().is_empty() {
            continue;
        }
        let lower = line.to_lowercase();
        if lower.starts_with("proxy-connection:")
            || lower.starts_with("connection:")
            || lower.starts_with("keep-alive:")
        {
            continue;
        }
        forwarded.push_str(line);
        forwarded.push_str("\r\n");
    }
    forwarded.push_str("Connection: close\r\n\r\n");
    if upstream.write_all(forwarded.as_bytes()).is_err() {
        return;
    }
    if header_end < buffer.len() && upstream.write_all(&buffer[header_end..]).is_err() {
        return;
    }

    let mut response = Vec::new();
    let mut temporary = [0u8; 8192];
    loop {
        match upstream.read(&mut temporary) {
            Ok(0) => break,
            Ok(read) => {
                response.extend_from_slice(&temporary[..read]);
                if response.len() > 2 * 1024 * 1024 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let _ = client.write_all(&response);
    let response_text = String::from_utf8_lossy(&response);
    let status = response_text
        .lines()
        .next()
        .unwrap_or("(无响应)")
        .trim()
        .to_string();
    record(Flow {
        method,
        url: target,
        status,
        elapsed_ms: started.elapsed().as_millis(),
        request: format!("{forwarded}{}", preview(&buffer[header_end..], 1500)),
        response: preview(&response, 8000),
    });
}
