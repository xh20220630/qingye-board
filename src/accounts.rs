use crate::store::{Note, PersistentState};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
};
use subtle::ConstantTimeEq;

mod checkout;
const MAX_REQUEST: usize = 3 * 1024 * 1024;
const DAY: i64 = 86_400;
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    pub action: String,
    pub name: String,
    pub password: String,
    pub token: String,
    pub code: String,
    pub revision: i64,
    pub notes: Vec<Note>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Reply {
    pub name: String,
    pub token: String,
    pub expires: i64,
    pub revision: i64,
    pub notes: Option<Vec<Note>>,
    pub checkout_url: String,
    pub payments: bool,
    pub error: String,
}
fn db_error(e: rusqlite::Error) -> String {
    eprintln!("GXboard account database: {e}");
    "账号存储不可用，请检查目录权限或重试".into()
}
fn directory() -> PathBuf {
    std::env::var_os("GXBOARD_ACCOUNT_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PersistentState::store_dir().join("accounts"))
}
fn open(dir: &Path) -> Result<Connection> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let db = Connection::open(dir.join("members.sqlite")).map_err(db_error)?;
    db.execute_batch("
    PRAGMA foreign_keys=ON;
    CREATE TABLE IF NOT EXISTS users(
        name TEXT PRIMARY KEY,salt TEXT NOT NULL,hash BLOB NOT NULL,expires INTEGER NOT NULL DEFAULT 0,
        revision INTEGER NOT NULL DEFAULT 0,notes TEXT NOT NULL DEFAULT '[]');
    CREATE TABLE IF NOT EXISTS sessions(token BLOB PRIMARY KEY,name TEXT NOT NULL REFERENCES users(name),until_at INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS vouchers(code BLOB PRIMARY KEY,days INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS orders(id TEXT PRIMARY KEY,name TEXT NOT NULL REFERENCES users(name),url TEXT NOT NULL,redeemed INTEGER NOT NULL DEFAULT 0,created INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS failures(name TEXT PRIMARY KEY,attempts INTEGER,until_at INTEGER);").map_err(db_error)?;
    Ok(db)
}
fn random() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
fn digest(s: &str) -> Vec<u8> {
    Sha256::digest(s.as_bytes()).to_vec()
}
fn password_hash(password: &str, salt: &str) -> [u8; 32] {
    let mut hash = [0; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt.as_bytes(), 600_000, &mut hash);
    hash
}
fn issue(db: &Connection, days: i64) -> Result<String> {
    if !(1..=3650).contains(&days) {
        return Err("请指定 1 至 3650 天".into());
    }
    let code = random();
    db.execute(
        "INSERT INTO vouchers VALUES(?1,?2)",
        params![digest(&code), days],
    )
    .map_err(db_error)?;
    Ok(code)
}
fn extend(db: &Connection, name: &str, days: i64, now: i64) -> Result<()> {
    db.execute(
        "UPDATE users SET expires=MAX(expires,?1)+?2 WHERE name=?3",
        params![now, days * DAY, name],
    )
    .map_err(db_error)?;
    Ok(())
}
fn process(dir: &Path, req: Request, server: bool) -> Result<Reply> {
    let mut db = open(dir)?;
    let now = chrono::Utc::now().timestamp();
    let mut reply = Reply {
        payments: server && checkout::configured(),
        ..Default::default()
    };
    let action = req.action.as_str();
    let name = if matches!(action, "login" | "register") {
        let name = req.name.trim().to_lowercase();
        if !(3..=64).contains(&name.chars().count())
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || "._-@".contains(c))
        {
            return Err("账号需为 3 至 64 位，可用字母、数字、汉字和 . _ - @".into());
        }
        if req.password.chars().count() < 10 || req.password.len() > 512 {
            return Err("密码至少 10 个字符，最多 512 字节".into());
        }
        if server
            && action == "register"
            && std::env::var("GXBOARD_REGISTRATION").as_deref() == Ok("closed")
        {
            return Err("服务端已关闭注册".into());
        }
        db.execute("DELETE FROM failures WHERE until_at<=?1", [now])
            .map_err(db_error)?;
        let attempts: i64 = db
            .query_row(
                "SELECT coalesce(sum(attempts),0) FROM failures WHERE name=?1",
                [&name],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        if attempts >= 6 {
            return Err("登录失败次数过多，请 5 分钟后重试".into());
        }
        if action == "register" {
            let salt = random();
            let hash = password_hash(&req.password, &salt);
            if db
                .execute(
                    "INSERT OR IGNORE INTO users(name,salt,hash) VALUES(?1,?2,?3)",
                    params![name, salt, hash.as_slice()],
                )
                .map_err(db_error)?
                != 1
            {
                return Err("该账号已注册".into());
            }
        } else {
            let credentials: Option<(String, Vec<u8>)> = db
                .query_row("SELECT salt,hash FROM users WHERE name=?1", [&name], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()
                .map_err(db_error)?;
            let (salt, stored) = credentials.unwrap_or_else(|| (random(), vec![0; 32]));
            if !bool::from(
                password_hash(&req.password, &salt)
                    .as_slice()
                    .ct_eq(&stored),
            ) {
                db.execute("INSERT INTO failures VALUES(?1,1,?2) ON CONFLICT(name) DO UPDATE SET attempts=attempts+1",params![name,now+300]).map_err(db_error)?;
                return Err("账号或密码不正确".into());
            }
        }
        db.execute("DELETE FROM failures WHERE name=?1", [&name])
            .map_err(db_error)?;
        db.execute("DELETE FROM sessions WHERE until_at<=?1", [now])
            .map_err(db_error)?;
        reply.token = random() + &random();
        db.execute(
            "INSERT INTO sessions VALUES(?1,?2,?3)",
            params![digest(&reply.token), name, now + 30 * DAY],
        )
        .map_err(db_error)?;
        name
    } else {
        let name: String = db
            .query_row(
                "SELECT name FROM sessions WHERE token=? AND until_at>?",
                params![digest(&req.token), now],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_error)?
            .ok_or("登录已过期，请退出后重新登录")?;
        match action {
            "logout" => {
                db.execute("DELETE FROM sessions WHERE token=?1", [digest(&req.token)])
                    .map_err(db_error)?;
                return Ok(reply);
            }
            "redeem" => {
                let tx = db.transaction().map_err(db_error)?;
                let days: i64 = tx
                    .query_row(
                        "DELETE FROM vouchers WHERE code=?1 RETURNING days",
                        [digest(req.code.trim())],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(db_error)?
                    .ok_or("兑换码无效或已使用")?;
                extend(&tx, &name, days, now)?;
                tx.commit().map_err(db_error)?;
            }
            "checkout" if reply.payments => {
                reply.checkout_url = checkout::start(&mut db, &name, now)?
            }
            "verify" if reply.payments => checkout::verify(&mut db, &name, now)?,
            "push" => {
                let data = serde_json::to_string(&req.notes).map_err(|e| e.to_string())?;
                if req.notes.is_empty() {
                    return Err("请先保存笔记".into());
                }
                let quota:i64=db.query_row("SELECT CASE WHEN expires>?1 THEN 2048 ELSE 256 END FROM users WHERE name=?2",params![now,name],|r|r.get(0)).map_err(db_error)?;
                if data.len() > quota as usize * 1024 {
                    return Err(format!("笔记超过当前额度 {quota} KiB"));
                }
                if db.execute("UPDATE users SET notes=?1,revision=revision+1 WHERE name=?2 AND revision=?3",params![data,name,req.revision]).map_err(db_error)?!=1{return Err("其他设备已更新，请先拉取合并再上传".into())}
                reply.revision = req.revision + 1;
            }
            "pull" => {
                let (data, rev): (String, i64) = db
                    .query_row(
                        "SELECT notes,revision FROM users WHERE name=?",
                        [&name],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .map_err(db_error)?;
                reply.notes = Some(serde_json::from_str(&data).map_err(|e| e.to_string())?);
                reply.revision = rev;
            }
            "me" => {}
            _ => return Err("该服务未启用此功能".into()),
        }
        name
    };
    reply.expires = db
        .query_row("SELECT expires FROM users WHERE name=?", [&name], |r| {
            r.get(0)
        })
        .map_err(db_error)?;
    reply.name = name;
    Ok(reply)
}

fn respond(mut request: tiny_http::Request, dir: &Path) {
    let result = (|| -> Result<Reply> {
        if request.method() != &tiny_http::Method::Post
            || request.url() != "/v1/account"
            || !request.headers().iter().any(|h| {
                h.field.equiv("Content-Type")
                    && h.value.as_str().split(';').next() == Some("application/json")
            })
        {
            return Err("需要 POST /v1/account 和 JSON 请求正文".into());
        }
        if request.body_length().is_none_or(|size| size > MAX_REQUEST) {
            return Err("需要有效的正文长度，最大 3 MiB".into());
        }
        let mut body = Vec::new();
        request
            .as_reader()
            .take(MAX_REQUEST as u64)
            .read_to_end(&mut body)
            .map_err(|e| e.to_string())?;
        process(
            dir,
            serde_json::from_slice(&body).map_err(|_| "无效 JSON")?,
            true,
        )
    })();
    let reply = result.unwrap_or_else(|error| Reply {
        error,
        ..Default::default()
    });
    let status = if reply.error.is_empty() { 200 } else { 400 };
    let _ = request.respond(
        tiny_http::Response::from_string(serde_json::to_string(&reply).unwrap())
            .with_header(tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap())
            .with_header(tiny_http::Header::from_bytes("Cache-Control", "no-store").unwrap())
            .with_status_code(status),
    );
}
pub fn service_mode() -> bool {
    let action = std::env::args().nth(1).unwrap_or_default();
    let dir = directory();
    let result = match action.as_str() {
        "--serve-accounts" => (|| -> Result<()> {
            let port = std::env::var("GXBOARD_ACCOUNT_PORT")
                .unwrap_or_else(|_| "17891".into())
                .parse::<u16>()
                .map_err(|_| "无效端口")?;
            open(&dir)?;
            let server = tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| e.to_string())?;
            println!("GXboard accounts http://{}", server.server_addr());
            for request in server.incoming_requests() {
                respond(request, &dir)
            }
            Ok(())
        })(),
        "--issue-code" => open(&dir)
            .and_then(|db| {
                issue(
                    &db,
                    std::env::args()
                        .nth(2)
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0),
                )
            })
            .map(|code| println!("{code}")),
        _ => return false,
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1)
    }
    true
}
pub fn send(endpoint: &str, req: Request) -> Result<Reply> {
    if endpoint.is_empty() {
        return process(&directory(), req, false);
    }
    let url = url::Url::parse(endpoint).map_err(|_| "请指定 HTTPS 服务地址")?;
    if !(url.scheme() == "https"
        || url.scheme() == "http"
            && matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost")))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_some()
        || url.host().is_none()
    {
        return Err("仅支持 HTTPS 或本机回环地址，不含账号和参数".into());
    }
    let body = serde_json::to_vec(&req).map_err(|e| e.to_string())?;
    if body.len() > MAX_REQUEST {
        return Err("请求超过 3 MiB".into());
    }
    let target = format!("{}/v1/account", url.as_str().trim_end_matches('/'));
    let response = crate::net::request_bytes(
        "POST",
        &target,
        "Content-Type: application/json",
        &body,
        35,
        false,
    );
    if let Some(err) = response.error {
        return Err(err);
    }
    let reply: Reply =
        serde_json::from_str(&response.body).map_err(|_| "账号服务没有返回有效数据")?;
    if !reply.error.is_empty() {
        return Err(reply.error);
    }
    if response.status != Some(200) || req.action != "logout" && reply.name.is_empty() {
        return Err("账号服务拒绝请求".into());
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authenticated_sync_over_http() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(dir.path()).unwrap();
        let code = issue(&db, 30).unwrap();
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", server.server_addr());
        let path = dir.path().to_owned();
        let thread = std::thread::spawn(move || {
            while let Some(r) = server
                .recv_timeout(std::time::Duration::from_secs(6))
                .unwrap()
            {
                if r.url() == "/shutdown" {
                    r.respond(tiny_http::Response::empty(204)).unwrap();
                    break;
                }
                respond(r, &path)
            }
        });
        let mut req = Request {
            name: "gx-qa".into(),
            password: random(),
            ..Default::default()
        };
        let call = |action: &str, req: &Request| {
            send(
                &endpoint,
                Request {
                    action: action.into(),
                    ..req.clone()
                },
            )
        };
        assert!(send("http://example.com", req.clone()).is_err());
        let first = call("register", &req).unwrap();
        assert_ne!(first.token, "");
        assert!(call("register", &req).is_err());
        assert!(
            call(
                "login",
                &Request {
                    password: random(),
                    ..req.clone()
                }
            )
            .is_err()
        );
        let second = call("login", &req).unwrap();
        req.token = first.token;
        req.password.clear();
        req.code = code;
        assert!(call("redeem", &req).unwrap().expires > chrono::Utc::now().timestamp() + 29 * DAY);
        assert!(call("redeem", &req).is_err());
        let note = Note {
            id: "1".into(),
            title: "中文同步".into(),
            body: "x".repeat(300 * 1024),
            quiet_xml: None,
        };
        req.notes = vec![note.clone()];
        assert_eq!(call("push", &req).unwrap().revision, 1);
        req.notes.clear();
        let other = call(
            "register",
            &Request {
                name: "gx-other".into(),
                password: random(),
                ..Default::default()
            },
        )
        .unwrap();
        let isolated = Request {
            token: other.token,
            ..Default::default()
        };
        assert!(call("pull", &isolated).unwrap().notes.unwrap().is_empty());
        assert!(
            call(
                "push",
                &Request {
                    notes: vec![note.clone()],
                    ..isolated
                }
            )
            .is_err()
        );
        call("logout", &req).unwrap();
        assert!(call("me", &req).is_err());
        req.token = second.token;
        req.notes = vec![note.clone()];
        assert!(call("push", &req).is_err());
        req.notes.clear();
        let fetched = call("pull", &req).unwrap();
        assert_eq!(fetched.notes.unwrap(), vec![note]);
        assert_eq!(fetched.revision, 1);
        crate::net::request_bytes("POST", &format!("{endpoint}/shutdown"), "", &[], 3, false);
        thread.join().unwrap();
    }
}
