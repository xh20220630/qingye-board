use super::{GxboardApp, state::InputId};
use crate::{store::DbProfile, theme::*};
use gpui::{prelude::*, *};
use rusqlite::Connection;

fn result_file(names: &[String], rows: &[Vec<String>], json: bool) -> Result<Vec<u8>, String> {
    if names.is_empty() {
        return Err("请先执行查询".into());
    }
    if json {
        return serde_json::to_vec_pretty(&serde_json::json!({"columns":names,"rows":rows}))
            .map_err(|e| e.to_string());
    }
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record(names).map_err(|e| e.to_string())?;
    for row in rows {
        writer.write_record(row).map_err(|e| e.to_string())?
    }
    writer.into_inner().map_err(|e| e.to_string())
}

fn excel_file(
    names: &[String],
    rows: &[Vec<String>],
) -> Result<Vec<u8>, rust_xlsxwriter::XlsxError> {
    use rust_xlsxwriter::{Format, Workbook};
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    sheet.set_name("查询结果")?;
    sheet.set_freeze_panes(1, 0)?;
    let header = Format::new().set_bold();
    for (i, name) in names.iter().enumerate() {
        sheet.write_string_with_format(0, i as u16, name, &header)?;
    }
    for (row, values) in rows.iter().enumerate() {
        for (column, value) in values.iter().enumerate() {
            // Preserve leading zeros and never evaluate database text as a spreadsheet formula.
            sheet.write_string((row + 1) as u32, column as u16, value)?;
        }
    }
    sheet.autofit();
    book.save_to_buffer()
}

fn identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

use super::db_grid::Change;
#[cfg(test)]
fn edit_sqlite(
    path: &str,
    table: &str,
    names: &[String],
    row: &[String],
    column: usize,
    replacement: &str,
) -> Result<(), String> {
    apply_changes(
        path,
        table,
        names,
        &[Change {
            original: row.to_vec(),
            column,
            text: replacement.to_owned(),
        }],
    )
}

pub(super) fn apply_changes(
    path: &str,
    table: &str,
    names: &[String],
    edits: &[Change],
) -> Result<(), String> {
    let mut conn = Connection::open(path).map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let mut pk = Vec::new();
    {
        let mut stmt = tx
            .prepare("SELECT name FROM pragma_table_info(?) WHERE pk>0 ORDER BY pk")
            .map_err(|e| e.to_string())?;
        for key in stmt
            .query_map([table], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
        {
            let key = key.map_err(|e| e.to_string())?;
            pk.push(
                names
                    .iter()
                    .position(|n| *n == key)
                    .ok_or("查询未包含主键")?,
            );
        }
    }
    if pk.is_empty() {
        return Err("只允许编辑有主键的表".into());
    }
    for change in edits {
        let column = change.column;
        let row = &change.original;
        let replacement = change.text.as_str();
        if column >= names.len() || row.len() != names.len() {
            return Err("数据列已变化，请重新加载".into());
        }
        if pk.contains(&column) {
            return Err("请使用 SQL 显式修改主键".into());
        }
        let field = identifier(&names[column]);
        let mut filters = vec![format!("CAST({field} AS TEXT)=?")];
        let mut params = vec![replacement, &row[column]];
        for &index in &pk {
            filters.push(format!("{}=?", identifier(&names[index])));
            params.push(&row[index]);
        }
        let sql = format!(
            "UPDATE {} SET {field}=? WHERE {}",
            identifier(table),
            filters.join(" AND ")
        );
        let changed = tx
            .execute(&sql, rusqlite::params_from_iter(params))
            .map_err(|e| e.to_string())?;
        if changed != 1 {
            return Err("数据已变化或值为 NULL，请重读后使用 SQL 修改".into());
        }
    }
    tx.commit().map_err(|e| e.to_string())
}

impl GxboardApp {
    pub(super) fn run_db_task<R: Send + 'static>(
        &mut self,
        title: &str,
        cx: &mut Context<Self>,
        run: impl FnOnce() -> Result<R, String> + Send + 'static,
        apply: impl FnOnce(&mut Self, R, &mut Context<Self>) + 'static,
    ) {
        let db = &mut self.features.db;
        if db.busy {
            self.set_toast("请等待当前数据库操作结束", cx);
            return;
        }
        db.generation += 1;
        let token = db.generation;
        db.busy = true;
        db.message = title.into();
        db.message_ok = true;
        cx.notify();
        let task = cx.background_spawn(async move { run() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                let db = &mut app.features.db;
                if db.generation != token {
                    return;
                }
                db.busy = false;
                let cancelled = db
                    .cancel
                    .take()
                    .is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed));
                if cancelled && result.is_err() {
                    db.message = "操作已取消，已提交的语句仍然生效".into();
                    cx.notify();
                    return;
                }
                db.message.clear();
                match result {
                    Ok(value) => apply(app, value, cx),
                    Err(e) => {
                        db.message = e.clone();
                        db.message_ok = false;
                        app.set_toast(e, cx)
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(super) fn hold_pending(&mut self, cx: &mut Context<Self>) -> bool {
        if self.features.db.pending.is_empty() {
            return false;
        }
        self.features.db.panel.view = 0;
        self.set_toast("请先提交或放弃待修改的单元格", cx);
        true
    }
    fn commit_pending(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.selected_db_profile().cloned() else {
            return;
        };
        let db = &self.features.db;
        if !db.browsed || db.busy || db.pending.is_empty() {
            return;
        }
        let names = db.result_columns.clone();
        let table = db.table.clone();
        let mut edits = Vec::new();
        for (&(row, column), text) in &db.pending {
            let Some(original) = db.result_rows.get(row).cloned() else {
                self.set_toast("数据行已变化，请重新加载", cx);
                return;
            };
            edits.push(Change {
                original,
                column,
                text: text.clone(),
            });
        }
        let count = edits.len();
        self.run_db_task(
            "正在提交批量修改…",
            cx,
            move || super::db_grid::apply(&profile, &table, &names, &edits).map(|_| table),
            move |app, table, cx| {
                app.features.db.pending.clear();
                app.db_select_table(&table, cx);
                app.set_toast(format!("已提交 {count} 处修改"), cx)
            },
        )
    }
    pub(super) fn select_cell(
        &mut self,
        row: usize,
        column: usize,
        editable: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self
            .features
            .db
            .result_rows
            .get(row)
            .and_then(|r| r.get(column))
            .cloned()
        else {
            return;
        };
        if editable {
            if self.features.db.busy {
                return;
            }
            self.features.db.edit = Some((row, column));
            self.features.forms.edit_cell = self
                .features
                .db
                .pending
                .get(&(row, column))
                .cloned()
                .unwrap_or(text);
            self.features.active_input = Some(InputId::EditCell);
            cx.notify()
        } else {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.set_toast("已复制单元格", cx)
        }
    }

    pub(super) fn db_pager(&self, editable: bool, cx: &mut Context<Self>) -> AnyElement {
        let db = &self.features.db;
        let pages = db.result_rows.len().div_ceil(100).max(1);
        if let Some((row, col)) = db.edit {
            return div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(db.result_columns[col].clone())
                .child(
                    div()
                        .flex_1()
                        .child(self.input_box(InputId::EditCell, "新值", cx)),
                )
                .child(self.action(
                    "stage-cell",
                    "加入批次",
                    !db.pending.is_empty(),
                    cx,
                    move |app, cx| {
                        let db = &mut app.features.db;
                        if db.busy {
                            return;
                        }
                        let text = app.features.forms.edit_cell.clone();
                        if db.result_rows.get(row).and_then(|r| r.get(col)) == Some(&text) {
                            db.pending.remove(&(row, col));
                        } else {
                            db.pending.insert((row, col), text);
                        }
                        db.edit = None;
                        cx.notify()
                    },
                ))
                .when(db.pending.is_empty(), |s| {
                    s.child(self.action(
                        "save-cell",
                        "保存单元格",
                        true,
                        cx,
                        move |app, cx| {
                            let Some(p) = app.selected_db_profile().cloned() else {
                                return;
                            };
                            let db = &app.features.db;
                            if !db.browsed {
                                return;
                            }
                            let table = db.table.clone();
                            let names = db.result_columns.clone();
                            let Some(values) = db.result_rows.get(row).cloned() else {
                                return;
                            };
                            let text = app.features.forms.edit_cell.clone();
                            app.run_db_task(
                                "保存中…",
                                cx,
                                move || {
                                    super::db_grid::apply(
                                        &p,
                                        &table,
                                        &names,
                                        &[Change {
                                            original: values,
                                            column: col,
                                            text,
                                        }],
                                    )
                                    .map(|_| table)
                                },
                                |app, table, cx| app.db_select_table(&table, cx),
                            );
                        },
                    ))
                })
                .child(self.action(
                    "copy-original-cell",
                    "复制原值",
                    false,
                    cx,
                    move |a, cx| {
                        if let Some(v) = a.features.db.result_rows.get(row).and_then(|r| r.get(col))
                        {
                            cx.write_to_clipboard(ClipboardItem::new_string(v.clone()));
                            a.set_toast("已复制", cx)
                        }
                    },
                ))
                .child(self.action("cancel-cell", "取消", false, cx, |app, cx| {
                    app.features.db.edit = None;
                    cx.notify()
                }))
                .into_any_element();
        }
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_xs()
            .text_color(fg_secondary())
            .child(if editable {
                "点击单元格编辑 · 需主键"
            } else {
                "点击单元格复制"
            })
            .child(div().flex_1())
            .when(editable && !db.pending.is_empty(), |s| {
                s.child(
                    self.action("discard-batch", "放弃修改", false, cx, |a, cx| {
                        if !a.features.db.busy {
                            a.features.db.pending.clear();
                            cx.notify()
                        }
                    }),
                )
                .child(self.action(
                    "commit-batch",
                    format!("提交 {} 处修改", db.pending.len()),
                    true,
                    cx,
                    Self::commit_pending,
                ))
            })
            .when(pages > 1, |s| {
                s.child(self.action("db-back", "上一页", false, cx, |app, cx| {
                    app.features.db.page = app.features.db.page.saturating_sub(1);
                    cx.notify()
                }))
                .child(format!("{} / {pages}", db.page + 1))
                .child(self.action(
                    "db-next",
                    "下一页",
                    false,
                    cx,
                    move |app, cx| {
                        app.features.db.page = (app.features.db.page + 1).min(pages - 1);
                        cx.notify()
                    },
                ))
            })
            .into_any_element()
    }

    pub(super) fn db_actions(&self, profile: &DbProfile, cx: &mut Context<Self>) -> AnyElement {
        use super::menus::{command, icon};
        use gpui_component::{
            Side,
            menu::{DropdownMenu, PopupMenu, PopupMenuItem},
        };
        let db = &self.features.db;
        if db.busy
            && let Some(cancel) = db.cancel.clone()
        {
            return self
                .action("cancel-task", "取消执行", false, cx, move |_, cx| {
                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    cx.notify()
                })
                .into_any_element();
        }
        let sqlite = profile.kind == "sqlite";
        let relational = matches!(
            profile.kind.as_str(),
            "sqlite" | "mysql" | "mariadb" | "postgres"
        );
        let owner = cx.weak_entity();
        super::command_button("more-db", false)
            .accessibility_label("更多查询操作")
            .child(super::kit_icon("ellipsis", 15., fg_secondary()))
            .child("更多")
            .dropdown_menu(move |m, window, cx| {
                let (has_results, ai) = owner
                    .read_with(cx, |app, _| {
                        (
                            !app.features.db.result_columns.is_empty(),
                            app.features.db.ai_prompt,
                        )
                    })
                    .unwrap_or_default();
                let results = PopupMenu::build(window, cx, |mut list, _, _| {
                    for (label, glyph, filename) in [
                        ("CSV", "table-2", "results.csv"),
                        ("Excel", "file-spreadsheet", "results.xlsx"),
                        ("JSON", "file-braces", "results.json"),
                    ] {
                        list = list.item(command(&owner, glyph, label, move |app, cx| {
                            app.export_result(label, filename, cx)
                        }));
                    }
                    list.min_w(px(158.))
                });
                m.min_w(px(226.))
                    .check_side(Side::Right)
                    .accessibility_label("查询操作")
                    .item(command(
                        &owner,
                        "folder-open",
                        "打开脚本",
                        Self::open_sql_file,
                    ))
                    .item(command(&owner, "save", "保存脚本", |app, cx| {
                        app.save_file(
                            "query.sql",
                            app.features.forms.db_sql.clone().into_bytes(),
                            cx,
                        )
                    }))
                    .when(sqlite, |m| {
                        m.item(command(&owner, "file-play", "执行脚本", |app, cx| {
                            if !app.request_sql_confirmation(true, cx) {
                                app.run_sqlite_batch(cx)
                            }
                        }))
                    })
                    .separator()
                    .item(
                        PopupMenuItem::submenu("导出结果", results)
                            .icon(icon("download"))
                            .disabled(!has_results),
                    )
                    .when(relational, |m| {
                        m.item(command(&owner, "file-code", "导出 DDL", Self::export_ddl))
                            .item(command(&owner, "database", "整库导出", Self::export_sql))
                    })
                    .separator()
                    .item(
                        command(&owner, "sparkles", "AI 辅助", |app, _| {
                            app.features.db.ai_prompt = !app.features.db.ai_prompt;
                        })
                        .checked(ai),
                    )
            })
            .into_any_element()
    }

    fn open_sql_file(&mut self, cx: &mut Context<Self>) {
        self.open_file(cx, |app, path, cx| match std::fs::read_to_string(path) {
            Ok(text) => {
                if let Some(id) = &app.features.db.selected {
                    app.features.db.wizard.ai_drafts.remove(id);
                }
                app.features.db.wizard.confirm = None;
                app.features.forms.db_sql = text;
            }
            Err(e) => app.set_toast(e.to_string(), cx),
        })
    }

    fn export_ddl(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.selected_db_profile().cloned() else {
            return;
        };
        let table = self.features.db.table.clone();
        self.run_db_task(
            "读取结构…",
            cx,
            move || super::db_engines::ddl(&p, &table),
            |app, text, cx| app.save_file("schema.sql", text.into_bytes(), cx),
        )
    }

    fn export_result(
        &mut self,
        label: &'static str,
        filename: &'static str,
        cx: &mut Context<Self>,
    ) {
        let db = &self.features.db;
        if db.result_columns.is_empty() {
            self.set_toast("请先执行查询", cx);
            return;
        }
        let names = db.result_columns.clone();
        let rows = db.result_rows.clone();
        let job = cx.background_spawn(async move {
            if label == "Excel" {
                excel_file(&names, &rows).map_err(|e| e.to_string())
            } else {
                result_file(&names, &rows, label == "JSON")
            }
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(bytes) => app.save_file(filename, bytes, cx),
                Err(e) => app.set_toast(e, cx),
            });
        })
        .detach();
    }

    fn run_sqlite_batch(&mut self, cx: &mut Context<Self>) {
        if self.hold_pending(cx) {
            return;
        }
        let Some(p) = self.selected_db_profile().cloned() else {
            return;
        };
        let script = self.features.forms.db_sql.clone();
        if self.features.db.busy {
            return;
        }
        let cancel = super::db_export::Cancel::default();
        self.features.db.cancel = Some(cancel.clone());
        self.run_db_task(
            "执行脚本…",
            cx,
            move || {
                Connection::open(p.path)
                    .and_then(|mut db| {
                        super::db_export::attach_cancel(&mut db, cancel)?;
                        db.execute_batch(&script)
                    })
                    .map_err(|e| e.to_string())
            },
            move |app, _, cx| {
                app.db_select(&p.id, cx);
                app.set_toast("脚本执行成功", cx)
            },
        )
    }

    pub(super) fn request_sql_confirmation(&mut self, batch: bool, cx: &mut Context<Self>) -> bool {
        let sql = if batch {
            self.features.forms.db_sql.clone()
        } else {
            self.selected_query(cx)
        };
        let db = &mut self.features.db;
        let Some(id) = &db.selected else { return true };
        if !db.wizard.ai_drafts.contains(id) {
            return false;
        }
        if !needs_confirmation(&sql, &self.state.settings) {
            db.wizard.confirm = None;
            return false;
        }
        db.wizard.confirm = Some((id.clone(), sql, batch));
        cx.notify();
        true
    }

    pub(super) fn sql_confirm_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(8.))
            .bg(primary_soft())
            .text_size(px(12.))
            .child("请核对 AI 生成的语句，确认后将在当前数据库中执行。")
            .child(
                self.action("sql-confirm-cancel", "取消", false, cx, |app, cx| {
                    app.features.db.wizard.confirm = None;
                    cx.notify()
                }),
            )
            .child(
                self.action("sql-confirm-run", "确认执行", true, cx, |app, cx| {
                    let Some((id, text, batch)) = app.features.db.wizard.confirm.take() else {
                        return;
                    };
                    if app.features.db.selected.as_ref() != Some(&id)
                        || (if batch {
                            app.features.forms.db_sql.clone()
                        } else {
                            app.selected_query(cx)
                        }) != text
                    {
                        app.set_toast("连接或 SQL 已改变，请重新核对", cx);
                        return;
                    }
                    if batch {
                        app.run_sqlite_batch(cx)
                    } else {
                        app.execute_current_query(text, cx)
                    }
                }),
            )
            .into_any_element()
    }

    pub(super) fn sql_assistant(&self, cx: &mut Context<Self>) -> AnyElement {
        div().flex().gap(px(6.)).items_center()
            .child(div().flex_1().child(self.input_box(InputId::DbPrompt,"描述表结构和需求，仅发送此描述和数据库类型",cx)))
            .child(self.action("draft-sql","生成草稿",true,cx,|app,cx|{
                let Some(p)=app.selected_db_profile() else{return};
                let prompt=app.features.forms.db_prompt.trim();
                let cfg=app.state.settings.clone();
                if (!cfg.ai_configured&&cfg.ai_api_key.trim().is_empty())||prompt.is_empty(){app.set_toast("请配置 AI 服务并填写需求",cx);return}
                let instruction=format!("Generate only a {} query, no markdown. {}",p.kind,prompt);
                let before=app.features.forms.db_sql.clone();
                app.run_db_task("生成查询草稿…",cx,move||{
                    let mut url=cfg.ai_base_url.trim_end_matches('/').to_owned();
                    if !url.ends_with("/chat/completions"){url.push_str("/chat/completions")}
                    let mut headers=String::from("Content-Type: application/json");
                    let key=cfg.ai_api_key.trim();
                    if !key.is_empty(){headers.push_str(&format!("\nAuthorization: Bearer {key}"))}
                    let data=serde_json::json!({"model":cfg.ai_model,"messages":[{"role":"user","content":instruction}]});
                    let response=crate::net::http_request("POST",&url,&headers,&data.to_string(),90);
                    if let Some(e)=response.error{return Err(e)}
                    let value:serde_json::Value=serde_json::from_str(&response.body).map_err(|e|e.to_string())?;
                    let sql=value["choices"][0]["message"]["content"].as_str().ok_or("未返回查询")?.trim();
                    let sql=if sql.starts_with("```"){sql.split_once('\n').map_or(sql,|(_,sql)|sql.trim_end_matches("```"))}else{sql};
                    Ok(sql.trim().to_owned())
                },move|app,sql,cx|{
                    if app.features.forms.db_sql!=before{app.set_toast("编辑器内容已改变，保留当前内容",cx);return}
                    if let Some(id)=app.features.db.selected.clone(){app.features.db.wizard.ai_drafts.insert(id);}
                    app.features.db.wizard.confirm=None;
                    app.features.forms.db_sql=sql;app.set_toast("已生成草稿，请检查后手动执行",cx);
                })
            })).into_any_element()
    }
}

fn needs_confirmation(sql: &str, cfg: &crate::store::Settings) -> bool {
    // Conservatively classify compound statements and data-changing CTEs.
    let mut classified = false;
    for token in sql.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        let ask = match token.to_ascii_uppercase().as_str() {
            "DELETE" | "DROP" | "TRUNCATE" | "REMOVE" => cfg.ai_confirm_delete,
            "UPDATE" | "ALTER" | "MERGE" | "REPLACE" => cfg.ai_confirm_update,
            "INSERT" | "CREATE" | "UPSERT" => cfg.ai_confirm_insert,
            "SELECT" | "SHOW" | "EXPLAIN" | "FIND" | "DESCRIBE" => cfg.ai_confirm_query,
            _ => continue,
        };
        if ask {
            return true;
        }
        classified = true;
    }
    !classified
        && (cfg.ai_confirm_query
            || cfg.ai_confirm_insert
            || cfg.ai_confirm_update
            || cfg.ai_confirm_delete)
}

#[cfg(test)]
mod tests {
    #[test]
    fn excel_export_returns_an_ooxml_package() {
        let data = super::excel_file(
            &["编号".into(), "原文".into()],
            &[vec!["007".into(), "=1+1".into()]],
        )
        .unwrap();
        assert!(data.starts_with(b"PK\x03\x04"));
        assert!(
            data.windows(24)
                .any(|name| name == b"xl/worksheets/sheet1.xml")
        );
    }
    #[test]
    fn ai_queries_require_configured_confirmation() {
        let mut cfg = crate::store::Settings::default();
        assert!(!super::needs_confirmation("select 1", &cfg));
        assert!(super::needs_confirmation(
            "WITH t AS (SELECT 1) DELETE FROM demo",
            &cfg
        ));
        assert!(super::needs_confirmation(
            "SELECT 1; UPDATE demo SET x=1",
            &cfg
        ));
        cfg.ai_confirm_query = true;
        assert!(super::needs_confirmation("select 1", &cfg));
    }
    use super::{edit_sqlite, result_file};
    #[test]
    fn batch_update_rolls_back_when_second_row_changed() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_str().unwrap();
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute_batch("CREATE TABLE demo(id INTEGER PRIMARY KEY,label TEXT);INSERT INTO demo VALUES(1,'a'),(2,'b');").unwrap();
        let names = vec!["id".to_string(), "label".to_string()];
        let mut edits = vec![
            super::Change {
                original: vec!["1".into(), "a".into()],
                column: 1,
                text: "A".into(),
            },
            super::Change {
                original: vec!["2".into(), "stale".into()],
                column: 1,
                text: "B".into(),
            },
        ];
        let read = || {
            db.query_row(
                "SELECT group_concat(label, '') FROM (SELECT label FROM demo ORDER BY id)",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
        };
        assert!(super::apply_changes(path, "demo", &names, &edits).is_err());
        assert_eq!(read(), "ab");
        edits[1].original[1] = "b".into();
        super::apply_changes(path, "demo", &names, &edits).unwrap();
        assert_eq!(read(), "AB");
    }
    #[test]
    fn edit_only_original_row() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_str().unwrap();
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute_batch("CREATE TABLE demo(id INTEGER PRIMARY KEY,name TEXT); INSERT INTO demo VALUES(1,'abc'),(2,'xyz');").unwrap();
        let fields = ["id".into(), "name".into()];
        let row = ["1".into(), "abc".into()];
        edit_sqlite(path, "demo", &fields, &row, 1, "中文'").unwrap();
        assert!(edit_sqlite(path, "demo", &fields, &row, 1, "oops").is_err());
        assert!(edit_sqlite(path, "demo", &fields, &row, 0, "4").is_err());
        assert_eq!(
            db.query_row("SELECT name FROM demo WHERE id=1", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "中文'"
        );
        assert!(
            super::super::db_engines::ddl(
                &crate::store::DbProfile {
                    kind: "sqlite".into(),
                    path: path.into(),
                    ..Default::default()
                },
                "demo"
            )
            .unwrap()
            .contains("PRIMARY KEY")
        );
    }
    #[test]
    fn csv_round_trip() {
        let body = result_file(&["x".into()], &[vec!["a,\nb".into()]], false).unwrap();
        assert_eq!(
            &csv::Reader::from_reader(body.as_slice())
                .records()
                .next()
                .unwrap()
                .unwrap()[0],
            "a,\nb"
        );
    }
}
