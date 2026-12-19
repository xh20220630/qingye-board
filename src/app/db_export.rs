use super::GxboardApp;
use crate::store::DbProfile;
use gpui::Context;
use rusqlite::{Connection, OpenFlags, types::ValueRef};
use std::{
    fs::File,
    io::{BufWriter, Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

pub(super) type Cancel = Arc<AtomicBool>;
type ExportResult = Result<(), Box<dyn std::error::Error>>;

pub(super) fn attach_cancel(conn: &mut Connection, cancel: Cancel) -> rusqlite::Result<()> {
    conn.progress_handler(1000, Some(move || cancel.load(Ordering::Relaxed)))
}

fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn write_value(w: &mut impl Write, v: ValueRef<'_>) -> std::io::Result<()> {
    match v {
        ValueRef::Null => write!(w, "NULL"),
        ValueRef::Integer(i) => write!(w, "{i}"),
        ValueRef::Real(f) if f.is_infinite() => write!(w, "{}9e999", if f < 0. { "-" } else { "" }),
        ValueRef::Real(f) => write!(w, "{f:?}"),
        ValueRef::Blob(b) => write!(w, "X'{}'", data_encoding::HEXLOWER.encode(b)),
        ValueRef::Text(b) => match std::str::from_utf8(b) {
            Ok(s) if !s.contains('\0') => write!(w, "'{}'", s.replace('\'', "''")),
            _ => write!(w, "CAST(X'{}' AS TEXT)", data_encoding::HEXLOWER.encode(b)),
        },
    }
}

fn dump_sqlite(path: &Path, writer: impl Write, cancel: &Cancel) -> ExportResult {
    let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    attach_cancel(&mut db, cancel.clone())?;
    let tx = db.transaction()?;
    let mut out = BufWriter::new(writer);
    let mut schema=tx.prepare("SELECT type,name,sql FROM sqlite_schema WHERE sql IS NOT NULL AND (substr(name,1,7)!='sqlite_' OR name='sqlite_sequence') ORDER BY CASE WHEN name='sqlite_sequence' THEN 1 WHEN type='table' THEN 0 WHEN type='index' THEN 2 WHEN type='view' THEN 3 ELSE 4 END, rowid")?;
    let mut entries = schema.query([])?;
    writeln!(out, "PRAGMA foreign_keys=OFF;\nBEGIN TRANSACTION;")?;
    while let Some(object) = entries.next()? {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消".into());
        }
        let kind: String = object.get(0)?;
        let name: String = object.get(1)?;
        let ddl: String = object.get(2)?;
        if ddl.to_uppercase().starts_with("CREATE VIRTUAL TABLE") {
            return Err(format!("虚拟表 {name} 需要对应扩展，请使用 SQLite 原生备份").into());
        }
        if name == "sqlite_sequence" {
            writeln!(out, "DELETE FROM sqlite_sequence;")?
        } else {
            writeln!(out, "{ddl};")?
        }
        if kind != "table" {
            continue;
        }
        // Generated columns are recomputed on restore and cannot appear in INSERT.
        let mut fields =
            tx.prepare("SELECT name FROM pragma_table_xinfo(?) WHERE hidden=0 ORDER BY cid")?;
        let cols = fields
            .query_map([&name], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let names = cols.iter().map(|s| ident(s)).collect::<Vec<_>>().join(",");
        let table = ident(&name);
        let mut select = tx.prepare(&format!("SELECT {names} FROM {table}"))?;
        let mut rows = select.query([])?;
        while let Some(row) = rows.next()? {
            if cancel.load(Ordering::Relaxed) {
                return Err("已取消".into());
            }
            write!(out, "INSERT INTO {table}({names}) VALUES(")?;
            for i in 0..cols.len() {
                if i != 0 {
                    write!(out, ",")?
                }
                write_value(&mut out, row.get_ref(i)?)?;
            }
            writeln!(out, ");")?
        }
    }
    writeln!(out, "COMMIT;\nPRAGMA foreign_keys=ON;")?;
    out.flush()?;
    Ok(())
}

fn dump_remote(profile: &DbProfile, file: File, cancel: &Cancel) -> ExportResult {
    let link = super::db_transport::Link::open(profile)?;
    let profile = &link.target;
    let mut cmd = match profile.kind.as_str() {
        "postgres" => {
            let mut cmd = Command::new("pg_dump.exe");
            cmd.args(["--no-password", "--no-owner", "--no-privileges"])
                .env("PGPASSWORD", &profile.password);
            if !profile.database.is_empty() {
                cmd.arg("--dbname").arg(&profile.database);
            }
            cmd.arg("--username").arg(if profile.username.is_empty() {
                "postgres"
            } else {
                &profile.username
            });
            cmd
        }
        "mysql" | "mariadb" => {
            if profile.database.trim().is_empty() || profile.database.starts_with('-') {
                return Err("请选择有效的数据库".into());
            }
            let mut cmd = Command::new("mysqldump.exe");
            cmd.args([
                "--no-defaults",
                "--single-transaction",
                "--hex-blob",
                "--triggers",
            ])
            .env("MYSQL_PWD", &profile.password);
            if profile.transport.mode == crate::store::ConnectionMode::Tls {
                let t = &profile.transport;
                cmd.arg("--ssl-mode=VERIFY_IDENTITY");
                for (flag, value) in [
                    ("--ssl-ca", &t.ca),
                    ("--ssl-cert", &t.certificate),
                    ("--ssl-key", &t.identity),
                ] {
                    if !value.is_empty() {
                        cmd.arg(flag).arg(value);
                    }
                }
            }
            cmd.arg("--user").arg(if profile.username.is_empty() {
                "root"
            } else {
                &profile.username
            });
            cmd
        }
        _ => return Err("该数据库不支持 SQL 导出".into()),
    };
    if !profile.host.is_empty() {
        cmd.arg("--host").arg(&profile.host);
    }
    if !profile.port.is_empty() {
        cmd.arg("--port").arg(&profile.port);
    }
    if matches!(profile.kind.as_str(), "mysql" | "mariadb") {
        cmd.arg(&profile.database);
    }
    let mut errors = tempfile::tempfile()?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(file)
        .stderr(errors.try_clone()?)
        .spawn()
        .map_err(|e| {
            format!(
                "无法启动 {}，请检查客户端安装和 PATH。{e}",
                cmd.get_program().to_string_lossy()
            )
        })?;
    loop {
        if let Some(status) = child.try_wait()? {
            if status.success() {
                return Ok(());
            }
            errors.rewind()?;
            let mut text = Vec::new();
            errors.take(4096).read_to_end(&mut text)?;
            return Err(format!("导出失败 {status} · {}", String::from_utf8_lossy(&text)).into());
        }
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("已取消".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub(super) fn dump_to_path(profile: &DbProfile, path: &Path, cancel: &Cancel) -> ExportResult {
    if profile.kind == "sqlite"
        && path.exists()
        && path.canonicalize()? == Path::new(&profile.path).canonicalize()?
    {
        return Err("导出目标不能是源数据库".into());
    }
    let mut out = tempfile::NamedTempFile::new_in(path.parent().ok_or("无效导出路径")?)?;
    if profile.kind == "sqlite" {
        dump_sqlite(Path::new(&profile.path), out.as_file_mut(), cancel)?
    } else {
        dump_remote(profile, out.as_file().try_clone()?, cancel)?
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    out.as_file().sync_all()?;
    out.persist(path)?;
    Ok(())
}

impl GxboardApp {
    pub(super) fn export_sql(&mut self, cx: &mut Context<Self>) {
        if self.features.db.busy {
            return;
        }
        let Some(profile) = self.selected_db_profile().cloned() else {
            return;
        };
        let dir = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dialog = cx.prompt_for_new_path(&dir, Some("database.sql"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = dialog.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                if app.features.db.busy || app.features.db.selected.as_ref() != Some(&profile.id) {
                    return;
                }
                let cancel = Cancel::default();
                app.features.db.cancel = Some(cancel.clone());
                app.run_db_task(
                    "导出整库中…",
                    cx,
                    move || {
                        dump_to_path(&profile, &path, &cancel)
                            .map(|_| path)
                            .map_err(|e| e.to_string())
                    },
                    |app, path, cx| app.set_toast(format!("已导出到 {}", path.display()), cx),
                )
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dump_round_trip_and_cancel() {
        let folder = tempfile::tempdir().unwrap();
        let db_path = folder.path().join("input.db");
        let db = Connection::open(&db_path).unwrap();
        db.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY AUTOINCREMENT,x,y,z,a AS (id+1)); INSERT INTO t(x,y,z) VALUES ('a''b'||char(0),X'f00d',NULL); CREATE VIEW v AS SELECT * FROM t; CREATE TRIGGER t_insert AFTER INSERT ON t BEGIN UPDATE t SET z=3 WHERE id=new.id; END;").unwrap();
        let mut bytes = Vec::new();
        dump_sqlite(&db_path, &mut bytes, &Cancel::default()).unwrap();
        let restored = Connection::open_in_memory().unwrap();
        restored
            .execute_batch(std::str::from_utf8(&bytes).unwrap())
            .unwrap();
        let ok = restored
            .query_row(
                "SELECT hex(x)='61276200' AND hex(y)='F00D' AND z IS NULL AND a=2 FROM v",
                [],
                |r| r.get::<_, bool>(0),
            )
            .unwrap();
        assert!(ok);
        let file = folder.path().join("out.sql");
        std::fs::write(&file, "previous").unwrap();
        let profile = DbProfile {
            path: db_path.display().to_string(),
            kind: "sqlite".into(),
            ..Default::default()
        };
        assert!(dump_to_path(&profile, &file, &Arc::new(AtomicBool::new(true))).is_err());
        assert_eq!(std::fs::read_to_string(file).unwrap(), "previous");
        assert!(dump_to_path(&profile, &db_path, &Cancel::default()).is_err());
    }
}
