use super::{database_ui::windows_db, db_engines, db_transport};
use crate::store::DbProfile;
use mysql::prelude::Queryable;

#[derive(serde::Serialize)]
pub(super) struct Change {
    pub original: Vec<String>,
    pub column: usize,
    pub text: String,
}

pub(super) fn quote(kind: &str, name: &str) -> String {
    match kind {
        "mysql" | "mariadb" => format!("\x60{}\x60", name.replace('\x60', "\x60\x60")),
        "sqlserver" => format!("[{}]", name.replace(']', "]]")),
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    }
}

fn positions(names: &[String], keys: Vec<String>) -> Result<Vec<usize>, String> {
    if keys.is_empty() {
        return Err("只允许编辑有主键的表".into());
    }
    keys.iter()
        .map(|key| {
            names
                .iter()
                .position(|x| x == key)
                .ok_or_else(|| "查询未包含主键".to_owned())
        })
        .collect()
}

pub(super) fn apply(
    profile: &DbProfile,
    table: &str,
    names: &[String],
    edits: &[Change],
) -> Result<(), String> {
    if table.is_empty()
        || names.is_empty()
        || edits.is_empty()
        || edits
            .iter()
            .any(|e| e.column >= names.len() || e.original.len() != names.len())
    {
        return Err("表或数据列已变化，请重新读取".into());
    }
    if profile.kind == "sqlite" {
        return super::db_actions::apply_changes(&profile.path, table, names, edits);
    }
    if matches!(profile.kind.as_str(), "sqlserver" | "oracle") {
        return windows_db::batch(profile, table, names, edits);
    }
    let link = db_transport::Link::open(profile)?;
    let p = &link.target;
    let q = |name: &str| quote(&p.kind, name);
    let target = q(table);
    let stale = "原值已变化、为空或不支持编辑，整批已回滚，请刷新后重试";
    let key_err = "不能在表格中修改主键";
    let err = |e: mysql::Error| e.to_string();
    match p.kind.as_str() {
        "mysql" | "mariadb" => {
            let mut db = db_engines::mysql_connection(p)?;
            let mut tx = db
                .start_transaction(mysql::TxOpts::default())
                .map_err(err)?;
            let engine:Option<String>=tx.exec_first("SELECT ENGINE FROM information_schema.tables WHERE table_schema=DATABASE() AND table_name=?",(table,)).map_err(err)?;
            if !engine.is_some_and(|s| s.eq_ignore_ascii_case("InnoDB")) {
                return Err("批量修改仅支持事务型 InnoDB 表".into());
            }
            let keys:Vec<String>=tx.exec("SELECT column_name FROM information_schema.key_column_usage WHERE table_schema=DATABASE() AND table_name=? AND constraint_name='PRIMARY' ORDER BY ordinal_position",(table,)).map_err(err)?;
            let keys = positions(names, keys)?;
            for e in edits {
                if keys.contains(&e.column) {
                    return Err(key_err.into());
                }
                let mut params = vec![mysql::Value::from(e.text.as_str())];
                let mut filters = Vec::new();
                for &i in keys.iter().chain(std::iter::once(&e.column)) {
                    filters.push(format!(
                        "BINARY CAST({} AS CHAR CHARACTER SET utf8mb4) = BINARY ?",
                        q(&names[i])
                    ));
                    params.push(mysql::Value::from(e.original[i].as_str()));
                }
                let sql = format!(
                    "UPDATE {target} SET {}=? WHERE {}",
                    q(&names[e.column]),
                    filters.join(" AND ")
                );
                tx.exec_drop(sql, mysql::Params::Positional(params))
                    .map_err(err)?;
                if tx.affected_rows() != 1 {
                    return Err(stale.into());
                }
            }
            tx.commit().map_err(err)
        }
        "postgres" => {
            let mut db = db_engines::postgres_connect(p)?;
            let err = |e: postgres::Error| {
                e.as_db_error()
                    .map(|d| d.message().to_owned())
                    .unwrap_or_else(|| e.to_string())
            };
            let mut tx = db.transaction().map_err(err)?;
            let rows=tx.query("SELECT a.attname::text FROM pg_catalog.pg_index i JOIN pg_catalog.pg_attribute a ON a.attrelid=i.indrelid AND a.attnum=ANY(i.indkey) WHERE i.indrelid=to_regclass($1) AND i.indisprimary", &[&target]).map_err(err)?;
            let keys = positions(names, rows.iter().map(|r| r.get(0)).collect())?;
            for e in edits {
                if keys.contains(&e.column) {
                    return Err(key_err.into());
                }
                let name = &names[e.column];
                let field = q(name);
                let mut params: Vec<&(dyn postgres::types::ToSql + Sync)> = vec![&e.text, name];
                let mut filters = Vec::new();
                for &i in keys.iter().chain(std::iter::once(&e.column)) {
                    params.push(&e.original[i]);
                    filters.push(format!(
                        "{}::text COLLATE \"C\" = ${}::text",
                        q(&names[i]),
                        params.len()
                    ));
                }
                // Let the table's row type parse the bound input, including numeric and date fields.
                let sql = format!(
                    "UPDATE {target} SET {field}=(json_populate_record(NULL::{target},json_build_object($2::text,$1::text))).{field} WHERE {}",
                    filters.join(" AND ")
                );
                if tx.execute(&sql, &params).map_err(err)? != 1 {
                    return Err(stale.into());
                }
            }
            tx.commit().map_err(err)
        }
        _ => Err("该连接使用专用编辑器".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "isolated PostgreSQL, MariaDB or MySQL instance"]
    fn network_grid_round_trip() {
        let kind = std::env::var("GX_TEST_ENGINE").unwrap();
        let mut p = DbProfile {
            kind: kind.clone(),
            host: "127.0.0.1".into(),
            port: std::env::var("GX_TEST_PORT").unwrap(),
            database: std::env::var("GX_TEST_DB").unwrap(),
            username: std::env::var("GX_TEST_USER").unwrap(),
            password: std::env::var("GX_TEST_PASSWORD").unwrap(),
            ..Default::default()
        };
        if let Ok(method) = std::env::var("GX_TEST_DB_TUNNEL") {
            p.transport = crate::store::DbTransport {
                mode: crate::store::ConnectionMode::Ssh,
                host: "127.0.0.1".into(),
                port: "56393".into(),
                user: "gxqa".into(),
                ..Default::default()
            };
            if method == "password" {
                p.transport.password = std::env::var("GX_TEST_SSH_PASSWORD").unwrap()
            } else {
                p.transport.identity = std::env::var("GX_TEST_KEY").unwrap()
            }
        }
        let t = format!("gx_test_{}", uuid::Uuid::new_v4().simple());
        let q = |sql: &str| db_engines::run_query(&p, sql).unwrap();
        // This fixture writes Chinese text even when a local MariaDB defaults to latin1.
        let storage = if matches!(kind.as_str(), "mysql" | "mariadb") {
            " ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"
        } else {
            ""
        };
        q(&format!(
            "CREATE TABLE {t} (a INTEGER, b INTEGER, label VARCHAR(80), amount INTEGER, PRIMARY KEY(a,b)){storage}"
        ));
        q(&format!(
            "INSERT INTO {t} VALUES (1,1,'first',20),(1,2,'second',30)"
        ));
        for index in 0..4 {
            q(super::super::designer::catalog(&kind, index));
        }
        for (op, field, extra, def) in [
            (1, "", "", "flag:INTEGER"),
            (11, "flag", "BIGINT", ""),
            (9, "gx_test_view", "a,b,label", ""),
            (4, "gx_sample_ix", "flag", ""),
            (6, "gx_sample_ix", "", ""),
            (3, "flag", "", ""),
        ] {
            q(&super::super::designer::preview(&kind, op, &t, field, extra, def).unwrap());
        }
        q("SELECT * FROM gx_test_view");
        q(&super::super::designer::preview(&kind, 10, "gx_test_view", "", "", "").unwrap());
        let parent = format!("{t}_p");
        q(&format!("CREATE TABLE {parent} (id BIGINT PRIMARY KEY)"));
        q(&super::super::designer::preview(&kind, 1, &t, "", "", "link:BIGINT").unwrap());
        q(&super::super::designer::preview(
            &kind,
            12,
            &t,
            "link",
            &format!("{parent}.id"),
            "gx_fk",
        )
        .unwrap());
        assert!(db_engines::run_query(&p, &format!("UPDATE {t} SET link=404 WHERE a=1")).is_err());
        q(&super::super::designer::preview(&kind, 13, &t, "gx_fk", "", "").unwrap());
        q(&super::super::designer::preview(&kind, 3, &t, "link", "", "").unwrap());
        q(&format!("DROP TABLE {parent}"));
        q(&super::super::designer::preview(&kind, 14, &t, "gx_unique", "label", "").unwrap());
        let read = || match q(&format!("SELECT * FROM {t} ORDER BY b")) {
            db_engines::QueryOutcome::Rows(cols, rows) => (cols, rows),
            _ => panic!(),
        };
        let (cols, rows) = read();
        let mut changes = vec![
            Change {
                original: rows[0].clone(),
                column: 2,
                text: "测试 O'Brien".into(),
            },
            Change {
                original: rows[1].clone(),
                column: 3,
                text: "32".into(),
            },
        ];
        changes[1].original[3] = "99".into();
        let error = apply(&p, &t, &cols, &changes).unwrap_err();
        assert!(error.contains("回滚"), "{error}");
        assert_eq!(read().1, rows);
        changes[1].original[3] = "30".into();
        apply(&p, &t, &cols, &changes).unwrap();
        let updated = read().1;
        assert_eq!(updated[1][3], "32");
        assert_eq!(updated[0][2], "测试 O'Brien");
        changes[0].column = 0;
        assert!(apply(&p, &t, &cols, &changes).unwrap_err().contains("主键"));
        q(&format!("DROP TABLE {t}"));
    }
}
