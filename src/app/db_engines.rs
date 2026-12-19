//! Real database engine adapters for GXboard's Database workspace.
//!
//! Each function is synchronous (called from a GPUI action or a background
//! task). SQLite's driver lives in `database_ui.rs`; this module adds MySQL,
//! PostgreSQL, Redis and MongoDB.

use std::collections::HashSet;

use mysql::prelude::Queryable;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value as JsonValue;

use crate::store::DbProfile;

pub enum QueryOutcome {
    Rows(Vec<String>, Vec<Vec<String>>),
    Changed(String),
}

pub(super) fn mysql_connection(p: &DbProfile) -> Result<mysql::Conn, String> {
    let opts = mysql::OptsBuilder::new()
        .ip_or_hostname(Some(p.host.trim()))
        .tcp_port(if p.port.is_empty() {
            3306
        } else {
            p.port.parse().map_err(|_| "MySQL 端口无效")?
        })
        .user(Some(if p.username.trim().is_empty() {
            "root"
        } else {
            p.username.trim()
        }))
        .pass(Some(&p.password))
        .db_name((!p.database.is_empty()).then_some(&p.database))
        .prefer_socket(false)
        .tcp_connect_timeout(Some(std::time::Duration::from_secs(10)));
    let opts = if p.transport.mode == crate::store::ConnectionMode::Tls {
        use std::path::PathBuf;
        let t = &p.transport;
        let ssl = mysql::SslOpts::default()
            .with_root_cert_path((!t.ca.is_empty()).then(|| PathBuf::from(&t.ca)))
            .with_client_identity((!t.certificate.is_empty()).then(|| {
                mysql::ClientIdentity::new(
                    PathBuf::from(&t.certificate),
                    PathBuf::from(&t.identity),
                )
            }));
        opts.ssl_opts(ssl)
    } else {
        opts
    };
    mysql::Conn::new(opts).map_err(|e| e.to_string())
}

fn mysql_value(value: &mysql::Value) -> String {
    match value {
        mysql::Value::NULL => String::new(),
        mysql::Value::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        mysql::Value::Int(value) => value.to_string(),
        mysql::Value::UInt(value) => value.to_string(),
        mysql::Value::Float(value) => value.to_string(),
        mysql::Value::Double(value) => value.to_string(),
        mysql::Value::Date(year, month, day, hour, minute, second, _) => {
            format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
        }
        mysql::Value::Time(negative, days, hours, minutes, seconds, _) => {
            format!(
                "{}{}d {:02}:{:02}:{:02}",
                if *negative { "-" } else { "" },
                days,
                hours,
                minutes,
                seconds
            )
        }
    }
}

fn postgres_config(profile: &DbProfile) -> Result<postgres::Config, String> {
    let port = if profile.port.trim().is_empty() {
        5432
    } else {
        profile
            .port
            .trim()
            .parse::<u16>()
            .map_err(|_| "PostgreSQL 端口不是有效数字".to_string())?
    };
    let mut config = postgres::Config::new();
    config
        .host(profile.host.trim())
        .port(port)
        .user(if profile.username.trim().is_empty() {
            "postgres"
        } else {
            profile.username.trim()
        });
    if !profile.password.is_empty() {
        config.password(&profile.password);
    }
    if !profile.database.trim().is_empty() {
        config.dbname(profile.database.trim());
    }
    Ok(config)
}

pub(super) fn postgres_connect(profile: &DbProfile) -> Result<postgres::Client, String> {
    postgres_config(profile)?
        .connect(postgres::NoTls)
        .map_err(|error| error.to_string())
}

fn redis_url(profile: &DbProfile, database: u8) -> String {
    let port = if profile.port.trim().is_empty() {
        "6379"
    } else {
        profile.port.trim()
    };
    let auth = if profile.password.is_empty() && profile.username.is_empty() {
        String::new()
    } else {
        format!(
            "{}:{}@",
            utf8_percent_encode(profile.username.trim(), NON_ALPHANUMERIC),
            utf8_percent_encode(&profile.password, NON_ALPHANUMERIC)
        )
    };
    format!("redis://{auth}{}:{port}/{database}", profile.host.trim())
}

fn redis_connect(profile: &DbProfile, database: u8) -> Result<redis::Connection, String> {
    let client =
        redis::Client::open(redis_url(profile, database)).map_err(|error| error.to_string())?;
    let timeout = Some(std::time::Duration::from_secs(10));
    let connection = client
        .get_connection_with_timeout(std::time::Duration::from_secs(8))
        .map_err(|e| e.to_string())?;
    connection
        .set_read_timeout(timeout)
        .map_err(|e| e.to_string())?;
    connection
        .set_write_timeout(timeout)
        .map_err(|e| e.to_string())?;
    Ok(connection)
}

fn redis_value_text(value: &redis::Value) -> String {
    match value {
        redis::Value::Nil => "(nil)".to_string(),
        redis::Value::Int(value) => value.to_string(),
        redis::Value::BulkString(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        redis::Value::SimpleString(text) => text.clone(),
        redis::Value::Okay => "OK".to_string(),
        redis::Value::Double(value) => value.to_string(),
        redis::Value::Boolean(value) => value.to_string(),
        redis::Value::Array(values) | redis::Value::Set(values) => values
            .iter()
            .map(redis_value_text)
            .collect::<Vec<_>>()
            .join("\n"),
        redis::Value::Map(pairs) => pairs
            .iter()
            .map(|(key, value)| format!("{}: {}", redis_value_text(key), redis_value_text(value)))
            .collect::<Vec<_>>()
            .join("\n"),
        redis::Value::BigNumber(value) => value.to_string(),
        redis::Value::VerbatimString { text, .. } => text.clone(),
        other => format!("{other:?}"),
    }
}

pub fn redis_load_keys(
    profile: &DbProfile,
    database: u8,
    pattern: &str,
) -> Result<Vec<String>, String> {
    let link = super::db_transport::Link::open(profile)?;
    let mut connection = redis_connect(&link.target, database)?;
    let pattern = if pattern.trim().is_empty() {
        "*"
    } else {
        pattern.trim()
    };
    let mut cursor = 0u64;
    let mut keys = Vec::new();
    loop {
        let (next, batch): (u64, Vec<String>) = redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg(pattern)
            .arg("COUNT")
            .arg(200)
            .query(&mut connection)
            .map_err(|error| error.to_string())?;
        keys.extend(batch);
        if next == 0 || keys.len() >= 1000 {
            break;
        }
        cursor = next;
    }
    keys.sort();
    keys.dedup();
    keys.truncate(1000);
    Ok(keys)
}

pub fn redis_key_details(
    profile: &DbProfile,
    database: u8,
    key: &str,
) -> Result<(String, String, i64), String> {
    let link = super::db_transport::Link::open(profile)?;
    let mut connection = redis_connect(&link.target, database)?;
    let kind: String = redis::cmd("TYPE")
        .arg(key)
        .query(&mut connection)
        .map_err(|error| error.to_string())?;
    let ttl: i64 = redis::cmd("TTL")
        .arg(key)
        .query(&mut connection)
        .map_err(|error| error.to_string())?;
    let value: redis::Value = match kind.as_str() {
        "string" => {
            let value: Option<Vec<u8>> = redis::cmd("GETRANGE")
                .arg(key)
                .arg(0)
                .arg(1024 * 1024)
                .query(&mut connection)
                .map_err(|e| e.to_string())?;
            let value = value.ok_or("键已过期")?;
            if value.len() > 1024 * 1024 {
                return Ok((
                    "string（只读）".into(),
                    "内容超过 1 MiB，不在这里编辑".into(),
                    ttl,
                ));
            }
            return match String::from_utf8(value) {
                Ok(text) => Ok((kind, text, ttl)),
                Err(e) => Ok((
                    "binary（只读）".into(),
                    format!("非 UTF-8 数据，{} 字节", e.as_bytes().len()),
                    ttl,
                )),
            };
        }
        "hash" => redis::cmd("HSCAN")
            .arg(key)
            .arg(0)
            .arg("COUNT")
            .arg(200)
            .query(&mut connection)
            .map_err(|error| error.to_string())?,
        "list" => redis::cmd("LRANGE")
            .arg(key)
            .arg(0)
            .arg(199)
            .query(&mut connection)
            .map_err(|error| error.to_string())?,
        "set" => redis::cmd("SSCAN")
            .arg(key)
            .arg(0)
            .arg("COUNT")
            .arg(200)
            .query(&mut connection)
            .map_err(|error| error.to_string())?,
        "zset" => redis::cmd("ZRANGE")
            .arg(key)
            .arg(0)
            .arg(199)
            .arg("WITHSCORES")
            .query(&mut connection)
            .map_err(|error| error.to_string())?,
        "stream" => redis::cmd("XRANGE")
            .arg(key)
            .arg("-")
            .arg("+")
            .arg("COUNT")
            .arg(50)
            .query(&mut connection)
            .map_err(|error| error.to_string())?,
        "none" => return Err("键不存在或已过期".to_string()),
        _ => return Ok((kind, "(该类型暂不支持预览)".to_string(), ttl)),
    };
    let text = match &value {
        redis::Value::Array(values)
            if matches!(kind.as_str(), "hash" | "set") && values.len() == 2 =>
        {
            redis_value_text(&values[1])
        }
        _ => redis_value_text(&value),
    };
    let text = if text.chars().count() > 20_000 {
        format!("{}…", text.chars().take(20_000).collect::<String>())
    } else {
        text
    };
    Ok((kind, text, ttl))
}

pub fn redis_set_string(
    profile: &DbProfile,
    database: u8,
    key: &str,
    value: &str,
    previous: Option<&str>,
) -> Result<(), String> {
    if value.len() > 1024 * 1024 {
        return Err("编辑器支持最大 1 MiB 的字符串".into());
    }
    let link = super::db_transport::Link::open(profile)?;
    let mut conn = redis_connect(&link.target, database)?;
    if let Some(expected) = previous {
        redis::cmd("WATCH")
            .arg(key)
            .query::<()>(&mut conn)
            .map_err(|e| e.to_string())?;
        let current = redis::cmd("GET")
            .arg(key)
            .query::<Option<Vec<u8>>>(&mut conn)
            .map_err(|e| e.to_string())?;
        if current.as_deref() != Some(expected.as_bytes()) {
            return Err("内容已变更或过期，请刷新后再保存".into());
        }
        let saved = redis::pipe()
            .atomic()
            .cmd("SET")
            .arg(key)
            .arg(value)
            .arg("XX")
            .arg("KEEPTTL")
            .query::<Option<(Option<String>,)>>(&mut conn)
            .map_err(|e| e.to_string())?;
        if !matches!(saved, Some((Some(_),))) {
            return Err("键已被其他客户端修改，请刷新".into());
        }
    } else {
        let saved = redis::cmd("SET")
            .arg(key)
            .arg(value)
            .arg("NX")
            .query::<Option<String>>(&mut conn)
            .map_err(|e| e.to_string())?;
        if saved.is_none() {
            return Err("同名键已经存在，请选择后再编辑".into());
        }
    }
    Ok(())
}

pub fn redis_delete_key(profile: &DbProfile, database: u8, key: &str) -> Result<(), String> {
    let link = super::db_transport::Link::open(profile)?;
    let mut connection = redis_connect(&link.target, database)?;
    redis::cmd("DEL")
        .arg(key)
        .query::<i64>(&mut connection)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub fn redis_db_size(profile: &DbProfile, database: u8) -> Result<u64, String> {
    let link = super::db_transport::Link::open(profile)?;
    let mut connection = redis_connect(&link.target, database)?;
    redis::cmd("DBSIZE")
        .query(&mut connection)
        .map_err(|error| error.to_string())
}

fn mongodb_uri(profile: &DbProfile) -> String {
    let port = if profile.port.trim().is_empty() {
        "27017"
    } else {
        profile.port.trim()
    };
    let auth = if profile.username.is_empty() && profile.password.is_empty() {
        String::new()
    } else {
        format!(
            "{}:{}@",
            utf8_percent_encode(profile.username.trim(), NON_ALPHANUMERIC),
            utf8_percent_encode(&profile.password, NON_ALPHANUMERIC)
        )
    };
    let database = if profile.database.trim().is_empty() {
        ""
    } else {
        profile.database.trim()
    };
    format!("mongodb://{auth}{}:{port}/{database}", profile.host.trim())
}

fn mongodb_client(profile: &DbProfile) -> Result<mongodb::sync::Client, String> {
    mongodb::sync::Client::with_uri_str(mongodb_uri(profile)).map_err(|error| error.to_string())
}

fn mongo_database(profile: &DbProfile) -> String {
    if profile.database.trim().is_empty() {
        "test".to_string()
    } else {
        profile.database.trim().to_string()
    }
}

fn mongo_json_to_document(text: &str) -> Result<mongodb::bson::Document, String> {
    let value: JsonValue = serde_json::from_str(text).map_err(|error| error.to_string())?;
    mongodb::bson::to_document(&value).map_err(|error| error.to_string())
}

fn bson_display(value: &mongodb::bson::Bson) -> String {
    use mongodb::bson::Bson;
    match value {
        Bson::String(value) => value.clone(),
        Bson::Null => "null".to_string(),
        Bson::Boolean(value) => value.to_string(),
        Bson::Int32(value) => value.to_string(),
        Bson::Int64(value) => value.to_string(),
        Bson::Double(value) => value.to_string(),
        Bson::ObjectId(value) => value.to_hex(),
        other => serde_json::to_string(other).unwrap_or_else(|_| format!("{other:?}")),
    }
}

fn mongo_docs_outcome(docs: &[mongodb::bson::Document]) -> QueryOutcome {
    let mut columns: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for document in docs {
        for key in document.keys() {
            if seen.insert(key.clone()) {
                columns.push(key.clone());
            }
        }
    }
    if columns.is_empty() {
        columns.push("result".to_string());
    }
    let rows = docs
        .iter()
        .map(|document| {
            columns
                .iter()
                .map(|column| document.get(column).map(bson_display).unwrap_or_default())
                .collect()
        })
        .collect();
    QueryOutcome::Rows(columns, rows)
}

/// Loads table/collection names for the selected database.
pub fn table_metadata(profile: &DbProfile) -> Result<Vec<(String, String)>, String> {
    let link = super::db_transport::Link::open(profile)?;
    let profile = &link.target;
    match profile.kind.as_str(){
        "mysql" | "mariadb" => mysql_connection(profile)?.query("SELECT table_name,COALESCE(table_comment,'') FROM information_schema.tables WHERE table_schema=DATABASE() ORDER BY table_name").map_err(|e|e.to_string()),
        "postgres"=>postgres_connect(profile)?.query("SELECT c.relname,COALESCE(obj_description(c.oid,'pg_class'),'') FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname=current_schema() AND c.relkind IN ('r','p','v','m','f') ORDER BY c.relname",&[])
            .map(|rows|rows.iter().map(|row|(row.get(0),row.get(1))).collect()).map_err(|e|e.to_string()),
        _=>load_tables(profile).map(|names|names.into_iter().map(|name|(name,String::new())).collect())
    }
}

pub fn load_tables(profile: &DbProfile) -> Result<Vec<String>, String> {
    let link = super::db_transport::Link::open(profile)?;
    let profile = &link.target;
    match profile.kind.as_str() {
        "mysql" | "mariadb" => {
            let mut connection = mysql_connection(profile)?;
            let names: Vec<String> = connection
                .query("SHOW TABLES")
                .map_err(|error| error.to_string())?;
            Ok(names)
        }
        "postgres" => {
            let mut client = postgres_connect(profile)?;
            let rows = client
                .query(
                    "SELECT tablename FROM pg_tables WHERE schemaname = current_schema() ORDER BY tablename",
                    &[],
                )
                .map_err(|error| error.to_string())?;
            Ok(rows
                .into_iter()
                .map(|row| row.get::<_, String>(0))
                .collect())
        }
        "mongodb" => {
            let client = mongodb_client(profile)?;
            let names = client
                .database(&mongo_database(profile))
                .list_collection_names()
                .run()
                .map_err(|error| error.to_string())?;
            Ok(names)
        }
        _ => Err("该数据库类型不使用表列表".to_string()),
    }
}

/// Runs a SQL statement (MySQL / PostgreSQL) or a MongoDB JSON command.
pub fn run_query(profile: &DbProfile, sql: &str) -> Result<QueryOutcome, String> {
    run_statement(profile, sql, false)
}
pub(super) fn run_statement(
    profile: &DbProfile,
    sql: &str,
    read_only: bool,
) -> Result<QueryOutcome, String> {
    let link = super::db_transport::Link::open(profile)?;
    let profile = &link.target;
    match profile.kind.as_str() {
        "mysql" | "mariadb" => {
            let mut connection = mysql_connection(profile)?;
            if read_only {
                connection
                    .query_drop("START TRANSACTION READ ONLY")
                    .map_err(|e| e.to_string())?;
            }
            let sql = sql.trim();
            let mut result = connection
                .query_iter(sql)
                .map_err(|error| error.to_string())?;
            let columns: Vec<String> = result
                .columns()
                .as_ref()
                .iter()
                .map(|column| column.name_str().to_string())
                .collect();
            if columns.is_empty() {
                let count = result.affected_rows();
                return Ok(QueryOutcome::Changed(format!(
                    "执行成功 · 影响了 {count} 行"
                )));
            }
            let mut rows = Vec::new();
            for row in result.by_ref() {
                let row = row.map_err(|error| error.to_string())?;
                let values = (0..columns.len())
                    .map(|index| mysql_value(&row[index]))
                    .collect::<Vec<_>>();
                rows.push(values);
                if rows.len() >= 2000 {
                    break;
                }
            }
            Ok(QueryOutcome::Rows(columns, rows))
        }
        "postgres" => {
            let mut client = postgres_connect(profile)?;
            if read_only {
                client
                    .batch_execute("BEGIN READ ONLY; SET LOCAL statement_timeout='30s'")
                    .map_err(|e| e.to_string())?;
            }
            let messages = client
                .simple_query(sql)
                .map_err(|error| error.to_string())?;
            let mut columns: Vec<String> = Vec::new();
            let mut rows: Vec<Vec<String>> = Vec::new();
            let mut changed: Option<u64> = None;
            let mut have_columns = false;
            for message in messages {
                match message {
                    postgres::SimpleQueryMessage::RowDescription(fields) if columns.is_empty() => {
                        columns = fields.iter().map(|f| f.name().to_owned()).collect();
                        have_columns = true;
                    }
                    postgres::SimpleQueryMessage::Row(row) => {
                        if !have_columns {
                            columns = row
                                .columns()
                                .iter()
                                .map(|column| column.name().to_string())
                                .collect();
                            have_columns = true;
                        }
                        rows.push(
                            (0..row.len())
                                .map(|index| row.get(index).unwrap_or("").to_string())
                                .collect(),
                        );
                    }
                    postgres::SimpleQueryMessage::CommandComplete(count) => {
                        changed = Some(count);
                    }
                    _ => {}
                }
            }
            if have_columns {
                rows.truncate(2000);
                Ok(QueryOutcome::Rows(columns, rows))
            } else {
                Ok(QueryOutcome::Changed(format!(
                    "执行成功 · 影响/处理行数 {}",
                    changed.unwrap_or(0)
                )))
            }
        }
        "mongodb" => {
            let client = mongodb_client(profile)?;
            let db = client.database(&mongo_database(profile));
            let raw = mongo_json_to_document(sql)?;
            let (collection, command) = if let Ok(collection) = raw.get_str("collection") {
                let mut command = mongodb::bson::Document::new();
                command.insert("find", collection.to_string());
                if let Ok(filter) = raw.get_document("filter") {
                    command.insert("filter", filter.clone());
                }
                for key in ["projection", "sort", "limit", "skip"] {
                    if let Some(value) = raw.get(key) {
                        command.insert(key, value.clone());
                    }
                }
                (Some(collection.to_string()), command)
            } else {
                (None, raw)
            };
            let response = db
                .run_command(command)
                .run()
                .map_err(|error| error.to_string())?;
            let docs: Vec<mongodb::bson::Document> = if collection.is_some() {
                if let Ok(cursor) = response.get_document("cursor") {
                    let mut found = Vec::new();
                    if let Ok(batch) = cursor.get_array("firstBatch") {
                        found.extend(
                            batch
                                .iter()
                                .filter_map(|value| value.as_document().cloned()),
                        );
                    }
                    if found.is_empty()
                        && let Ok(batch) = cursor.get_array("nextBatch")
                    {
                        found.extend(
                            batch
                                .iter()
                                .filter_map(|value| value.as_document().cloned()),
                        );
                    }
                    found
                } else {
                    vec![response.clone()]
                }
            } else {
                vec![response.clone()]
            };
            Ok(mongo_docs_outcome(&docs))
        }
        _ => Err("该数据库类型不走查询适配器".to_string()),
    }
}

pub fn test_connection(profile: &DbProfile) -> Result<String, String> {
    let link = super::db_transport::Link::open(profile)?;
    let profile = &link.target;
    match profile.kind.as_str() {
        "mysql" | "mariadb" => {
            let mut connection = mysql_connection(profile)?;
            connection
                .query_drop("SELECT 1")
                .map_err(|error| error.to_string())?;
            Ok("MySQL 连接成功（SELECT 1）".to_string())
        }
        "postgres" => {
            let mut client = postgres_connect(profile)?;
            client
                .simple_query("SELECT 1")
                .map_err(|error| error.to_string())?;
            Ok("PostgreSQL 连接成功（SELECT 1）".to_string())
        }
        "redis" => {
            let mut connection = redis_connect(profile, 0)?;
            let pong: String = redis::cmd("PING")
                .query(&mut connection)
                .map_err(|error| error.to_string())?;
            Ok(format!("Redis 连接成功（PING → {pong}）"))
        }
        "mongodb" => {
            let client = mongodb_client(profile)?;
            let db = client.database(&mongo_database(profile));
            let command = mongo_json_to_document(r#"{"ping":1}"#)?;
            db.run_command(command)
                .run()
                .map_err(|error| error.to_string())?;
            Ok("MongoDB 连接成功（ping）".to_string())
        }
        _ => Err("不是已适配的远程数据库类型".to_string()),
    }
}

pub fn ddl(p: &DbProfile, table: &str) -> Result<String, String> {
    let link = super::db_transport::Link::open(p)?;
    let p = &link.target;
    match p.kind.as_str() {
        "sqlite" => {
            let db = rusqlite::Connection::open(&p.path).map_err(|e| e.to_string())?;
            let mut stmt=db.prepare("SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' AND (?1='' OR tbl_name=?1) ORDER BY CASE type WHEN 'table' THEN 0 WHEN 'view' THEN 1 ELSE 2 END").map_err(|e|e.to_string())?;
            let lines = stmt
                .query_map([table], |row| row.get::<_, String>(0))
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            if lines.is_empty() {
                return Err("没有可导出的表结构".into());
            }
            Ok(format!("{};\n", lines.join(";\n\n")))
        }
        "mysql" | "mariadb" => {
            let mut db = mysql_connection(p)?;
            let names = if table.is_empty() {
                load_tables(p)?
            } else {
                vec![table.to_string()]
            };
            let mut out = String::new();
            for name in names {
                let row: Option<mysql::Row> = db
                    .query_first(format!("SHOW CREATE TABLE `{}`", name.replace('`', "``")))
                    .map_err(|e| e.to_string())?;
                let text = row
                    .and_then(|row| row.get::<String, _>(1))
                    .ok_or("未返回 DDL")?;
                out.push_str(&format!("{text};\n\n"));
            }
            Ok(out)
        }
        "postgres" => {
            let mut cmd = std::process::Command::new("pg_dump.exe");
            cmd.args([
                "--schema-only",
                "--no-password",
                "--no-owner",
                "--no-privileges",
            ])
            .env("PGPASSWORD", &p.password);
            for (flag, value) in [
                ("--dbname", &p.database),
                ("--host", &p.host),
                ("--port", &p.port),
                ("--username", &p.username),
            ] {
                if !value.is_empty() {
                    cmd.arg(flag).arg(value);
                }
            }
            if !table.is_empty() {
                cmd.arg("--table")
                    .arg(format!("\"{}\"", table.replace('"', "\"\"")));
            }
            let output = cmd
                .output()
                .map_err(|e| format!("需要 pg_dump.exe · {e}"))?;
            if !output.status.success() {
                return Err(String::from_utf8_lossy(&output.stderr).to_string());
            }
            Ok(String::from_utf8_lossy(&output.stdout).to_string())
        }
        _ => Err("该数据库没有 SQL DDL".into()),
    }
}

pub fn redis_modify(
    profile: &DbProfile,
    database: u8,
    key: &str,
    line: &str,
) -> Result<String, String> {
    if key.is_empty() {
        return Err("请先选择或填写键名".into());
    }
    let parts = shlex::split(line).ok_or("参数引号不匹配")?;
    let (op, args) = parts.split_first().ok_or("请输入命令和参数")?;
    let op = op.to_ascii_uppercase();
    let allowed = match op.as_str() {
        "EXPIRE" => args.len() == 1 && args[0].parse::<u64>().is_ok_and(|s| s > 0),
        "PERSIST" => args.is_empty(),
        "RENAMENX" => args.len() == 1 && !args[0].is_empty(),
        "HSET" | "ZADD" => args.len() >= 2 && args.len() % 2 == 0,
        "SADD" | "SREM" | "HDEL" | "LPUSH" | "RPUSH" | "ZREM" | "XDEL" => !args.is_empty(),
        "LSET" | "LREM" => args.len() == 2,
        "XADD" => args.len() >= 3 && args.len() % 2 == 1,
        _ => false,
    };
    if !allowed {
        return Err("命令或参数不正确，请参考操作示例".into());
    }
    let link = super::db_transport::Link::open(profile)?;
    let mut connection = redis_connect(&link.target, database)?;
    let result = redis::cmd(&op)
        .arg(key)
        .arg(args)
        .query::<redis::Value>(&mut connection)
        .map_err(|e| e.to_string())?;
    if op == "RENAMENX" {
        if matches!(result, redis::Value::Int(0)) {
            return Err("目标键已经存在".into());
        }
        return Ok(args[0].clone());
    }
    Ok(key.to_owned())
}
