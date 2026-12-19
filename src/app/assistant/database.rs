use super::*;
use crate::store::DbProfile;
use database_ui::windows_db;
use db_engines::{self as engines, QueryOutcome};

pub(super) fn table(header: &[String], rows: &[Vec<String>]) -> String {
    let cells = |values: &[String]| {
        format!(
            "| {} |\n",
            values
                .iter()
                .take(24)
                .map(|v| clip(v, 300).replace('|', "\\|").replace(['\n', '\r'], " "))
                .collect::<Vec<_>>()
                .join(" | ")
        )
    };
    let mut out = format!(
        "{}{}",
        cells(header),
        cells(&vec!["---".into(); header.len().min(24)])
    );
    let tail = format!("\n已取 {} 行 · 最多展示 100 行，24 列\n", rows.len());
    for row in rows.iter().take(100) {
        out.push_str(&cells(row));
        if out.len() > 64000 {
            break;
        }
    }
    out.push_str(&tail);
    out
}

fn read_only_sql(s: &str) -> bool {
    let q = s
        .trim()
        .strip_suffix(';')
        .unwrap_or(s.trim())
        .to_ascii_lowercase();
    if !q.starts_with("select ") && !q.starts_with("select\n") {
        return false;
    }
    if [";", "/*", "--", "#", ":=", "@", "\\", "\"", "`"]
        .iter()
        .any(|a| q.contains(a))
    {
        return false;
    }
    let words: Vec<_> = q
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .collect();
    if words.iter().any(|w| {
        matches!(
            *w,
            "into"
                | "outfile"
                | "dumpfile"
                | "for"
                | "lock"
                | "procedure"
                | "execute"
                | "update"
                | "delete"
                | "insert"
                | "call"
                | "copy"
                | "attach"
                | "pragma"
                | "replace"
                | "load"
                | "do"
                | "drop"
                | "create"
                | "alter"
                | "nextval"
                | "setval"
        )
    }) {
        return false;
    }
    for (i, _) in q.match_indices('(') {
        let part = q[..i].trim_end();
        let name = part
            .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next()
            .unwrap_or_default();
        if !matches!(
            name,
            "" | "select"
                | "where"
                | "and"
                | "or"
                | "not"
                | "in"
                | "exists"
                | "as"
                | "from"
                | "count"
                | "max"
                | "min"
                | "sum"
                | "avg"
                | "round"
                | "length"
                | "upper"
                | "lower"
                | "coalesce"
                | "date"
        ) {
            return false;
        }
    }
    true
}
fn sqlite(p: &DbProfile, sql: &str, read: bool, stop: Stop) -> Output {
    use rusqlite::{Connection, OpenFlags};
    let flags = if read {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    };
    let mut db = Connection::open_with_flags(&p.path, flags).map_err(|e| e.to_string())?;
    db_export::attach_cancel(&mut db, stop).map_err(|e| e.to_string())?;
    let mut stmt = db.prepare(sql).map_err(|e| e.to_string())?;
    if read && !stmt.readonly() {
        return Err("只读查询禁止写入".into());
    }
    if stmt.column_count() == 0 {
        return db
            .execute(sql, [])
            .map(|n| format!("变更 {n} 行"))
            .map_err(|e| e.to_string());
    }
    let columns: Vec<_> = stmt.column_names().map(|s| s.to_string()).collect();
    let rows = stmt
        .query_map([], |row| {
            (0..columns.len().min(24))
                .map(|n| row.get_ref(n).map(database_ui::value_to_string))
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(|e| e.to_string())?
        .take(101)
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    Ok(table(&columns, &rows))
}
pub(super) fn run(p: DbProfile, op: &str, s: &str, stop: Stop) -> Output {
    let windows = matches!(p.kind.as_str(), "oracle" | "sqlserver");
    match op {
        "tables" if p.kind == "sqlite" => sqlite(
            &p,
            "SELECT name,type FROM sqlite_schema WHERE type IN ('table','view') ORDER BY name",
            true,
            stop,
        ),
        "tables" if windows => windows_db::tables(&p)
            .map(|v| v.into_iter().map(|(n, _)| n).collect::<Vec<_>>().join("\n")),
        "tables" => engines::load_tables(&p).map(|v| v.join("\n")),
        "schema" if p.kind == "sqlite" => sqlite(
            &p,
            &format!(
                "SELECT sql FROM sqlite_schema WHERE tbl_name='{}'",
                s.replace('\'', "''")
            ),
            true,
            stop,
        ),
        "schema" => engines::ddl(&p, s),
        "query" | "sql" => {
            let read = op == "query";
            if read
                && (!read_only_sql(s)
                    || !matches!(p.kind.as_str(), "sqlite" | "mysql" | "mariadb" | "postgres"))
            {
                return Err("只读模式仅接受受限 SELECT。其他语句或引擎请用 /sql 预览并授权".into());
            }
            if p.kind == "sqlite" {
                return sqlite(&p, s, read, stop);
            }
            match if windows {
                windows_db::run(&p, s)
            } else {
                engines::run_statement(&p, s, read)
            }? {
                QueryOutcome::Rows(cols, rows) => Ok(table(&cols, &rows)),
                QueryOutcome::Changed(text) => Ok(text),
            }
        }
        _ if p.kind == "redis" => {
            let (num, key) = s.split_once(' ').ok_or("请提供库号和键名")?;
            let db = num.parse::<u8>().map_err(|_| "库号无效")?;
            match op {
                "redis_keys" => engines::redis_load_keys(&p, db, key).map(|v| v.join("\n")),
                "redis_get" => engines::redis_key_details(&p, db, key)
                    .map(|(k, v, t)| format!("{k} · TTL {t}\n{v}")),
                "redis_delete" => engines::redis_delete_key(&p, db, key).map(|_| "已经删除".into()),
                "redis_set" => {
                    let (k, v) = key.split_once(' ').ok_or("请提供键和值")?;
                    engines::redis_set_string(&p, db, k, v, None).map(|_| "已写入".into())
                }
                _ => Err("操作不适用于 Redis".into()),
            }
        }
        _ => Err("请选择 Redis 连接".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{DbProfile, Stop, read_only_sql, run};
    #[test]
    fn guarded_select() {
        for sql in [
            "SELECT 1; DELETE FROM t",
            "select load_file ('x')",
            "select * into outfile 'x' from y",
            "select /*xx*/ 1",
            "select pg_sleep(10)",
            "select * for update",
        ] {
            assert!(!read_only_sql(sql), "{sql}")
        }
        assert!(read_only_sql("SELECT count(*) FROM sales;"));
    }
    #[test]
    fn sqlite_round_trip() {
        let path = tempfile::NamedTempFile::new().unwrap();
        let p = DbProfile {
            kind: "sqlite".into(),
            path: path.path().to_str().unwrap().into(),
            ..Default::default()
        };
        let db = rusqlite::Connection::open(&p.path).unwrap();
        db.execute_batch("CREATE TABLE a(x text); INSERT INTO a VALUES ('hello');")
            .unwrap();
        assert!(run(p.clone(), "query", "DELETE FROM a", Stop::default()).is_err());
        assert!(
            run(p.clone(), "query", "SELECT * FROM a", Stop::default())
                .unwrap()
                .contains("hello")
        );
        assert!(
            run(p, "sql", "DELETE FROM a", Stop::default())
                .unwrap()
                .contains('1')
        );
    }
}
