use super::{GxboardApp, kit_icon, state::InputId};
use crate::theme::*;
use gpui::{prelude::*, *};
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct ResultPanel {
    pub(super) view: usize,
    history: Vec<Entry>,
    field: usize,
    descending: bool,
    csv: Option<PathBuf>,
}
struct Entry {
    connection: String,
    clock: String,
    sql: String,
    ai: bool,
}
struct Metric {
    values: Vec<(String, f64)>,
    min: f64,
    max: f64,
    avg: f64,
}
fn metric(rows: &[Vec<String>], field: usize) -> Option<Metric> {
    let mut values = vec![];
    let mut max = f64::NEG_INFINITY;
    let mut min = f64::INFINITY;
    let mut avg = 0.;
    for (idx, row) in rows.iter().enumerate() {
        let text = row.get(field)?.trim();
        if text.is_empty() || text.eq_ignore_ascii_case("NULL") {
            continue;
        }
        let value = text.parse::<f64>().ok().filter(|x| x.is_finite())?;
        let label = if field == 0 {
            format!("第 {} 行", idx + 1)
        } else {
            row.first()?.clone()
        };
        values.push((label, value));
        max = max.max(value);
        min = min.min(value);
        let n = values.len() as f64;
        avg = avg * ((n - 1.) / n) + value / n;
    }
    (!values.is_empty()).then_some(Metric {
        values,
        min,
        max,
        avg,
    })
}
fn table_markdown(columns: &[String], rows: &[Vec<String>]) -> String {
    let line = |cells: &[String]| {
        let cells = cells
            .iter()
            .take(16)
            .map(|value| {
                let mut cell = value
                    .chars()
                    .take(256)
                    .collect::<String>()
                    .replace(['\n', '\r'], " ")
                    .replace('\\', "\\\\")
                    .replace('|', "\\|")
                    .replace('[', "\\[")
                    .replace('<', "&lt;");
                if value.chars().nth(256).is_some() {
                    cell.push('…')
                }
                cell
            })
            .collect::<Vec<_>>();
        format!("| {} |\n", cells.join(" | "))
    };
    let count = rows.len().min(100);
    let width = columns.len().min(16);
    let mut text = format!("## 查询结果\n\n{} 行 × {} 列", rows.len(), columns.len());
    if count < rows.len() || width < columns.len() {
        text.push_str(&format!("，节选前 {count} 行、{width} 列"))
    }
    text.push_str("，单元格最多 256 字符\n\n");
    text.push_str(&line(columns));
    text.push_str(&line(&vec!["---".to_owned(); width]));
    for r in rows.iter().take(count) {
        text.push_str(&line(r))
    }
    text
}

fn number(x: f64) -> String {
    if x.abs() >= 1e8 || (x != 0. && x.abs() < 0.0001) {
        format!("{x:.3e}")
    } else {
        format!("{x:.4}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}
fn ident(s: &str) -> Result<String, String> {
    let name = s.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err("名称不能为空或包含控制字符".into());
    }
    Ok(format!("\"{}\"", name.replace('"', "\"\"")))
}
#[cfg(test)]
fn create_sql(table: &str, def: &str) -> Result<String, String> {
    super::designer::preview("sqlite", 0, table, "", "", def)
}
pub(super) fn import_csv(path: String, csv: PathBuf, name: &str) -> Result<usize, String> {
    let mut reader = csv::Reader::from_path(csv).map_err(|e| e.to_string())?;
    let names = reader
        .headers()
        .map_err(|e| e.to_string())?
        .iter()
        .map(ident)
        .collect::<Result<Vec<_>, _>>()?;
    if names.is_empty() {
        return Err("缺少 CSV 表头".into());
    }
    let table = ident(name)?;
    let schema = names
        .iter()
        .map(|n| format!("{n} TEXT"))
        .collect::<Vec<_>>()
        .join(",");
    let values = vec!["?"; names.len()].join(",");
    let mut conn =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    tx.execute(&format!("CREATE TABLE {table} ({schema})"), [])
        .map_err(|e| e.to_string())?;
    let mut count = 0;
    {
        let mut insert = tx
            .prepare(&format!("INSERT INTO {table} VALUES({values})"))
            .map_err(|e| e.to_string())?;
        for result in reader.records() {
            let record = result.map_err(|e| e.to_string())?;
            insert
                .execute(rusqlite::params_from_iter(record.iter()))
                .map_err(|e| e.to_string())?;
            count += 1;
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(count)
}

impl GxboardApp {
    pub(super) fn query_history(&self,id:&str)->String{
        self.features.db.panel.history.iter().filter(|e|e.connection==id).take(20).map(|e|format!("{}  {}",e.clock,e.sql)).collect::<Vec<_>>().join("\n")
    }
    pub(super) fn record_query(&mut self, sql: &str) {
        let db = &mut self.features.db;
        let Some(id) = db.selected.as_ref() else {
            return;
        };
        db.panel.view = 0;
        db.panel.field = 0;
        if sql.len() > 128 * 1024 {
            return;
        }
        db.panel
            .history
            .retain(|entry| entry.connection != *id || entry.sql != sql);
        db.panel.history.insert(
            0,
            Entry {
                connection: id.clone(),
                clock: chrono::Local::now().format("%H:%M:%S").to_string(),
                sql: sql.into(),
                ai: db.wizard.ai_drafts.contains(id),
            },
        );
        db.panel.history.truncate(50);
    }
    pub(super) fn reset_panel(&mut self) {
        self.features.db.panel.view = 0;
        self.features.db.panel.csv = None;
    }
    pub(super) fn panel_tabs(&self, sqlite: bool, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.features.db.panel.view;
        let options = [
            ("查询结果", "table"),
            ("图表", "chart-column"),
            ("历史记录", "rotate-ccw-clock"),
            ("表设计", "table-2"),
            ("导入 CSV", "file-up"),
        ];
        div()
            .flex()
            .items_center()
            .gap(px(9.))
            .flex_none()
            .border_b_1()
            .border_color(border())
            .child(
                div().flex_1().min_w_0().child(
                    super::tabs(
                        "db-results",
                        selected,
                        options
                            .into_iter()
                            .take(if sqlite {
                                5
                            } else if self
                                .selected_db_profile()
                                .is_some_and(|p| p.kind != "mongodb")
                            {
                                4
                            } else {
                                3
                            })
                            .map(|(label, icon)| {
                                gpui_component::tab::Tab::new()
                                    .prefix(kit_icon(icon, 15., fg_secondary()))
                                    .label(label)
                            }),
                        cx,
                        |a, i, _| {
                            a.features.db.panel.view = i;
                            if i == 3 && a.features.forms.schema_fields.is_empty() {
                                a.features.forms.schema_fields =
                                    "id:INTEGER PK\nname:TEXT NN".into()
                            }
                        },
                    )
                    .menu(true),
                ),
            )
            .when(
                selected < 2 && !self.features.db.result_columns.is_empty(),
                |s| {
                    s.child(self.action(
                        "results-to-notes",
                        "存为笔记",
                        false,
                        cx,
                        |app, cx| {
                            let db = &app.features.db;
                            let text = table_markdown(&db.result_columns, &db.result_rows);
                            app.store_as_note(
                                format!(
                                    "查询结果 · {}",
                                    chrono::Local::now().format("%m-%d %H:%M")
                                ),
                                text,
                                cx,
                            )
                        },
                    ))
                },
            )
            .into_any_element()
    }
    pub(super) fn result_panel(&self, results: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let db = &self.features.db;
        let p = &db.panel;
        if p.view == 0 {
            return results;
        }
        if p.view == 2 {
            let mut history = div().flex().flex_col().gap(px(6.)).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(fg_muted())
                            .child("当前连接 · 仅在本次会话中保留，选中后载入编辑器"),
                    )
                    .child(
                        self.action("clear-sql-history", "清空历史", false, cx, |a, cx| {
                            let db = &mut a.features.db;
                            db.panel
                                .history
                                .retain(|h| Some(&h.connection) != db.selected.as_ref());
                            cx.notify()
                        }),
                    ),
            );
            for (i, h) in p
                .history
                .iter()
                .enumerate()
                .filter(|(_, h)| Some(&h.connection) == db.selected.as_ref())
            {
                history = history.child(
                    div()
                        .id(format!("sql-history-{i}"))
                        .cursor_pointer()
                        .flex()
                        .gap(px(10.))
                        .rounded(px(8.))
                        .p(px(10.))
                        .bg(inset_color())
                        .hover(|s| s.bg(primary_soft()))
                        .text_size(px(13.))
                        .font_family(MONO)
                        .child(div().text_color(fg_muted()).child(h.clock.clone()))
                        .child(
                            div()
                                .min_w(px(0.))
                                .flex_1()
                                .truncate()
                                .child(h.sql.replace('\n', " ")),
                        )
                        .on_click(cx.listener(move |a, _, _, cx| {
                            let db = &mut a.features.db;
                            if let Some(h) = db.panel.history.get(i) {
                                if h.ai {
                                    db.wizard.ai_drafts.insert(h.connection.clone());
                                } else {
                                    db.wizard.ai_drafts.remove(&h.connection);
                                }
                                db.wizard.confirm = None;
                                a.features.forms.db_sql = h.sql.clone();
                                a.features.active_input = Some(InputId::DbSql);
                                db.panel.view = 0;
                                cx.notify()
                            }
                        })),
                );
            }
            return history.into_any_element();
        }
        if p.view == 3 {
            return self.schema_studio(cx);
        }
        if p.view == 4 {
            return self.csv_designer(cx);
        }
        let mut chart = div().flex().flex_col().gap(px(12.)).pt(px(7.)).w_full();
        let fields = db
            .result_columns
            .iter()
            .enumerate()
            .filter(|(i, _)| metric(&db.result_rows, *i).is_some())
            .collect::<Vec<_>>();
        if fields.is_empty() {
            return chart
                .text_color(fg_muted())
                .child("查询结果中需要至少一列数值。第一列作为标签，空值不参与计算。")
                .into_any_element();
        }
        let chosen = p.field.min(fields.len() - 1);
        let mut data = metric(&db.result_rows, fields[chosen].0).unwrap();
        let mut bar = div().flex().flex_wrap().items_center().gap(px(6.));
        for (idx, (_, col)) in fields.into_iter().enumerate() {
            bar = bar.child(self.action(
                format!("measure-{idx}"),
                col.clone(),
                idx == chosen,
                cx,
                move |a, cx| {
                    a.features.db.panel.field = idx;
                    cx.notify()
                },
            ))
        }
        if p.descending {
            data.values.sort_by(|a, b| b.1.total_cmp(&a.1))
        }
        let count = data.values.len();
        chart = chart
            .child(bar.child(div().flex_1()).child(self.action(
                "graph-order",
                if p.descending {
                    "恢复原序"
                } else {
                    "按数值降序"
                },
                false,
                cx,
                |a, cx| {
                    let p = &mut a.features.db.panel;
                    p.descending = !p.descending;
                    cx.notify()
                },
            )))
            .child(
                div().flex().gap(px(9.)).children(
                    [
                        ("有效值", count.to_string()),
                        ("最小值", number(data.min)),
                        ("平均值", number(data.avg)),
                        ("最大值", number(data.max)),
                    ]
                    .into_iter()
                    .map(|(k, v)| {
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .rounded(px(10.))
                            .px(px(14.))
                            .py(px(9.))
                            .bg(inset_color())
                            .child(div().text_color(fg_secondary()).text_size(px(12.)).child(k))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(19.))
                                    .font_weight(WEIGHT_SEMIBOLD)
                                    .child(v),
                            )
                    }),
                ),
            )
            .when(count > 50, |s| {
                s.child(
                    div()
                        .text_color(fg_muted())
                        .text_size(px(12.))
                        .child("仅绘制前 50 项"),
                )
            });
        let scale = data.min.abs().max(data.max.abs()).max(f64::MIN_POSITIVE);
        let neg = data.min.min(0.) / scale;
        let span = (data.max.max(0.) / scale - neg).max(f64::MIN_POSITIVE);
        let zero = (-neg / span) as f32;
        let motion = !self.state.settings.reduced_motion;
        for (i, (label, val)) in data.values.into_iter().take(50).enumerate() {
            let amount = (val / scale / span) as f32;
            chart = chart.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(23.))
                    .flex_none()
                    .text_size(px(13.))
                    .child(div().w(px(128.)).truncate().child(label))
                    .child(
                        div()
                            .flex_1()
                            .bg(inset_color())
                            .h(px(17.))
                            .rounded(px(5.))
                            .relative()
                            .overflow_hidden()
                            .child(
                                div()
                                    .absolute()
                                    .h_full()
                                    .rounded(px(4.))
                                    .bg(if val < 0. {
                                        rgb(0xf08a64)
                                    } else {
                                        accent_color()
                                    })
                                    .with_animation(
                                        format!("bar-{chosen}-{i}-{}", p.descending),
                                        super::studio::ease(205, motion),
                                        move |bar, t| {
                                            bar.left(relative(
                                                (zero + amount.min(0.) * t).clamp(0., 1.),
                                            ))
                                            .w(relative(amount.abs().clamp(0., 1.) * t))
                                        },
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_right()
                            .w(px(88.))
                            .font_family(MONO)
                            .child(number(val)),
                    ),
            )
        }
        chart.into_any_element()
    }

    fn csv_designer(&self, cx: &mut Context<Self>) -> AnyElement {
        let editor = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .py(px(8.))
            .child(self.input_box(InputId::SchemaName, "新表名称", cx));
        let editor = editor
            .child(
                div()
                    .text_color(fg_secondary())
                    .text_size(px(12.))
                    .child("第一行为列名。导入到新表，全部字段使用 TEXT，失败时整批回滚。"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(self.action("choose-csv", "选择 CSV", false, cx, |a, cx| {
                        a.open_file(cx, |a, path, cx| {
                            if a.features.forms.schema_name.trim().is_empty() {
                                a.features.forms.schema_name = path
                                    .file_stem()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .to_string()
                            }
                            a.features.db.panel.csv = Some(path);
                            cx.notify()
                        })
                    }))
                    .child(
                        div().text_size(px(13.)).truncate().child(
                            self.features
                                .db
                                .panel
                                .csv
                                .as_ref()
                                .map_or_else(|| "未选择文件".into(), |p| p.display().to_string()),
                        ),
                    ),
            )
            .child(
                div().child(self.action("run-import", "导入到新表", true, cx, |a, cx| {
                    let Some(p) = a.selected_db_profile().filter(|p| p.kind == "sqlite") else {
                        return;
                    };
                    let path = p.path.clone();
                    let name = a.features.forms.schema_name.clone();
                    let Some(csv) = a.features.db.panel.csv.clone() else {
                        a.set_toast("请先选择 CSV", cx);
                        return;
                    };
                    a.run_db_task(
                        "正在导入…",
                        cx,
                        move || import_csv(path, csv, &name),
                        |a, n, cx| {
                            a.reset_panel();
                            a.features.forms.schema_name.clear();
                            a.db_load_tables(cx);
                            a.set_toast(format!("已导入 {n} 行"), cx)
                        },
                    )
                })),
            );
        editor.into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::{create_sql, import_csv, metric};
    #[test]
    fn notebook_snapshot_escapes_pipes_and_limits_size() {
        let line = vec!["a|b".to_string(), "123\n456".to_string()];
        let text = super::table_markdown(&line, &vec![line.clone(); 101]);
        assert!(text.contains("a\\|b | 123 456"));
        assert_eq!(text.lines().filter(|s| s.starts_with("| ")).count(), 102);
    }
    #[test]
    fn numeric_series_rejects_nan_and_preserves_sign() {
        let rows = vec![vec!["1".into()], vec!["-5".into()], vec!["NULL".into()]];
        let s = metric(&rows, 0).unwrap();
        assert_eq!((s.min, s.max, s.avg), (-5., 1., -2.));
        assert!(metric(&[vec!["NaN".into()]], 0).is_none());
    }
    #[test]
    fn schema_quoted_and_checked() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute(
            &create_sql("customers\"2026", "id:INTEGER PK\n名称:TEXT NN").unwrap(),
            [],
        )
        .unwrap();
        assert!(create_sql("bad", "a:TEXT\na:REAL").is_err());
        assert!(create_sql("bad", "name:INTEGER);").is_err());
    }
    #[test]
    fn csv_import_is_atomic_and_preserves_leading_zeroes() {
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("test.sqlite").display().to_string();
        let conn = rusqlite::Connection::open(&db).unwrap();
        let csv = temp.path().join("test.csv");
        std::fs::write(&csv, "a,b\n1,2\n3,4,5").unwrap();
        assert!(import_csv(db.clone(), csv.clone(), "sample").is_err());
        std::fs::write(&csv, "a,b\n01,2").unwrap();
        assert_eq!(import_csv(db.clone(), csv.clone(), "sample").unwrap(), 1);
        assert!(import_csv(db, csv, "sample").is_err());
        assert_eq!(
            conn.query_row("SELECT a FROM sample", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "01"
        )
    }
}
