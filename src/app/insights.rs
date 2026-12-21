use super::{GxboardApp, kit_icon, state::InputId};
use crate::theme::*;
use gpui::{prelude::*, *};
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct ResultPanel {
    pub(super) view: usize,
    pub preview: Option<String>,
    pub details: bool,
    history: Vec<Entry>,
    field: usize,
    dimension: Option<usize>,
    aggregate: usize,
    show_more: bool,
    descending: bool,
    csv: Option<PathBuf>,
}
impl ResultPanel {
    pub(super) fn reset_chart(&mut self) {
        self.field = 0;
        self.dimension = None;
        self.aggregate = 0;
    }
}
pub(super) struct Source {
    pub sql: String,
    pub editor: String,
    pub name: String,
    pub start: usize,
    pub time: String,
}
impl Source {
    fn position(&self, error: &str) -> Option<(usize, usize, usize)> {
        let offset = error
            .rsplit_once(" at offset ")
            .and_then(|(_, x)| x.split_whitespace().next()?.parse::<usize>().ok())
            .or_else(|| {
                let token = error
                    .split_once("near \"")
                    .and_then(|(_, s)| s.split('"').next())
                    .or_else(|| {
                        ["no such table: ", "no such column: "]
                            .into_iter()
                            .find_map(|p| error.split_once(p)?.1.split_whitespace().next())
                    })?;
                self.sql.find(token)
            })?;
        let i = self.start.checked_add(offset)?;
        let prev = self.editor.get(..i)?;
        Some((
            i,
            prev.matches('\n').count() + 1,
            prev.rsplit('\n').next()?.chars().count() + 1,
        ))
    }
    fn snapshot(&self, fields: &[String], rows: &[Vec<String>]) -> String {
        let sql = self
            .sql
            .lines()
            .map(|line| format!("    {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let limit = if rows.len() >= 2000 {
            "\n\n已达查询上限，可能还有更多数据。"
        } else {
            ""
        };
        format!(
            "来源 · {}  \n执行于 {}{limit}\n\n## 执行语句\n\n{sql}\n\n{}",
            self.name,
            self.time,
            table_markdown(fields, rows)
        )
    }
}
fn query_hint(error: &str) -> &'static str {
    let e = error.to_lowercase();
    if e.contains("no such table")
        || e.contains("doesn't exist")
        || e.contains("relation") && e.contains("does not exist")
    {
        "找不到表。请检查连接、库和表名，或从左侧选择已有的表。"
    } else if e.contains("no such column")
        || e.contains("unknown column")
        || e.contains("column") && e.contains("does not exist")
    {
        "找不到字段。请核对列名和别名，字符串请使用单引号。"
    } else if e.contains("syntax")
        || e.contains("incomplete input")
        || e.contains("unrecognized token")
    {
        "语法不完整或有误。请检查关键字、逗号、引号和括号。"
    } else if e.contains("constraint") {
        "写入未通过约束检查。请核对唯一值、非空字段和关联记录。"
    } else {
        super::feedback::connection_hint(error)
    }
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
fn numeric_field(rows: &[Vec<String>], field: usize) -> bool {
    let mut found = false;
    for row in rows {
        let Some(v) = row.get(field) else {
            return false;
        };
        let s = v.trim();
        if s.is_empty() || s.eq_ignore_ascii_case("null") {
            continue;
        }
        if !s.parse::<f64>().is_ok_and(f64::is_finite) {
            return false;
        }
        found = true;
    }
    found
}
fn series(rows: &[Vec<String>], dim: usize, field: Option<usize>, agg: usize) -> Option<Metric> {
    let mut values: Vec<(String, f64)> = vec![];
    let mut groups = std::collections::HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        let label = row
            .get(dim)
            .cloned()
            .unwrap_or_else(|| format!("第 {} 行", i + 1));
        let val = if agg == 3 {
            1.
        } else {
            let s = row.get(field?)?.trim();
            if s.is_empty() || s.eq_ignore_ascii_case("null") {
                continue;
            }
            s.parse::<f64>().ok().filter(|v| v.is_finite())?
        };
        if agg == 0 {
            values.push((label, val));
            continue;
        }
        let (idx, n) = groups.entry(label.clone()).or_insert_with(|| {
            values.push((label, 0.));
            (values.len() - 1, 0usize)
        });
        *n += 1;
        let x = &mut values[*idx].1;
        *x = if agg == 2 {
            *x * ((*n - 1) as f64 / *n as f64) + val / *n as f64
        } else {
            *x + val
        };
        if !x.is_finite() {
            return None;
        }
    }
    let (mut min, mut max, mut avg) = (f64::INFINITY, f64::NEG_INFINITY, 0.);
    for (i, (_, v)) in values.iter().enumerate() {
        min = min.min(*v);
        max = max.max(*v);
        let n = (i + 1) as f64;
        avg = avg * ((n - 1.) / n) + *v / n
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
    pub(super) fn query_history(&self, id: &str) -> String {
        self.features
            .db
            .panel
            .history
            .iter()
            .filter(|e| e.connection == id)
            .take(20)
            .map(|e| format!("{}  {}", e.clock, e.sql))
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub(super) fn record_query(&mut self, sql: &str) {
        let db = &mut self.features.db;
        let Some(id) = db.selected.as_ref() else {
            return;
        };
        db.panel.view = 0;
        db.panel.reset_chart();
        db.grid_x.set_offset(Default::default());
        db.grid_y.set_offset(Default::default());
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
    pub(super) fn stale_rows(&self) -> bool {
        let db = &self.features.db;
        !db.result_columns.is_empty()
            && db
                .source
                .as_ref()
                .is_none_or(|s| s.editor != self.features.forms.db_sql)
    }
    pub(super) fn result_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let db = &self.features.db;
        if db.message.is_empty() {
            return None;
        }
        if db.message_ok {
            let part = if db.source.as_ref().is_some_and(|s| s.sql != s.editor.trim()) {
                "选区 · "
            } else {
                ""
            };
            return Some(
                div()
                    .text_color(success_text_color())
                    .text_size(px(13.))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .child(format!("{part}{}", db.message))
                    .into_any_element(),
            );
        }
        let can_repair = db.result_columns.is_empty()
            && db
                .source
                .as_ref()
                .is_some_and(|s| s.editor == self.features.forms.db_sql)
            && self
                .selected_db_profile()
                .is_some_and(|p| p.kind != "mongodb");
        let pos = db
            .source
            .as_ref()
            .filter(|s| s.editor == self.features.forms.db_sql)
            .and_then(|s| s.position(&db.message));
        let label = pos
            .map(|(_, row, col)| format!("定位 {row} 行 {col} 列"))
            .unwrap_or("返回编辑器".into());
        Some(
            div()
                .w_full()
                .flex_none()
                .child(
                    super::feedback::notice(true, "执行失败", query_hint(&db.message))
                        .child(self.action(
                            "query-detail",
                            if db.panel.details {
                                "收起详情"
                            } else {
                                "技术详情"
                            },
                            false,
                            cx,
                            |a, cx| {
                                a.features.db.panel.details ^= true;
                                cx.notify()
                            },
                        ))
                        .when(can_repair, |s| {
                            s.child(
                                self.action("ai-repair", "AI 修复", false, cx, |a, cx| {
                                    a.generate_sql(true, cx)
                                })
                                .tooltip(
                                    "发送失败的 SQL、错误信息和表字段名，在新标签中生成修复草稿",
                                ),
                            )
                        })
                        .child(self.action("query-fix", label, true, cx, move |a, cx| {
                            a.features.panes.expanded = false;
                            a.features.active_input = Some(InputId::DbSql);
                            if let Some((i, _, _)) = pos
                                && let Some(editor) = a
                                    .features
                                    .db
                                    .editor
                                    .borrow()
                                    .as_ref()
                                    .and_then(|e| e.upgrade())
                            {
                                editor.update(cx, |s, cx| {
                                    if s.value().as_ref() == a.features.forms.db_sql.as_str() {
                                        s.set_selections(vec![(i..i, false)], cx)
                                    }
                                })
                            }
                            cx.notify()
                        })),
                )
                .when(db.panel.details, |s| {
                    s.child(
                        div()
                            .p_2()
                            .font_family(MONO)
                            .text_color(fg_secondary())
                            .text_size(px(13.))
                            .child(db.message.clone()),
                    )
                })
                .into_any_element(),
        )
    }
    pub(super) fn reset_panel(&mut self) {
        self.features.db.panel.preview = None;
        self.features.db.panel.details = false;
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
                        |a, i, cx| {
                            a.features.db.panel.preview = None;
                            a.features.db.panel.view = i;
                            if i == 3
                                && !a.features.db.table.is_empty()
                                && a.features.forms.ddl_table.is_empty()
                            {
                                let table = a.features.db.table.clone();
                                a.design_existing_table(&table, cx)
                            }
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
                            if let Some(origin) = &db.source {
                                app.features.forms.result_title =
                                    format!("{} · {}", origin.name, origin.time);
                                app.features.db.panel.preview =
                                    Some(origin.snapshot(&db.result_columns, &db.result_rows));
                                app.features.active_input = Some(InputId::ResultTitle);
                                cx.notify()
                            }
                        },
                    ))
                },
            )
            .into_any_element()
    }
    fn save_snapshot(&mut self, cx: &mut Context<Self>) {
        let name = self.features.forms.result_title.trim().to_owned();
        if name.is_empty() {
            self.validate_fields(vec![(InputId::ResultTitle, "请输入笔记标题")], cx);
            return;
        }
        if let Some(body) = self.features.db.panel.preview.take() {
            self.store_as_note(name, body, cx)
        }
    }
    pub(super) fn result_panel(&self, results: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let db = &self.features.db;
        let p = &db.panel;
        if let Some(preview) = &p.preview {
            let bar = div()
                .flex()
                .gap_2()
                .items_center()
                .child(div().flex_1().min_w_0().child(self.input_box(
                    InputId::ResultTitle,
                    "笔记标题",
                    cx,
                )))
                .child(self.action("cancel-snapshot", "取消", false, cx, |a, cx| {
                    a.features.db.panel.preview = None;
                    cx.notify()
                }))
                .child(self.action("save-snapshot", "保存笔记", true, cx, Self::save_snapshot));
            let note = "预览 · 最多 100 行 × 16 列，每格 256 字。请检查语句中的敏感信息。";
            return div()
                .flex()
                .flex_col()
                .gap_2()
                .w_full()
                .flex_none()
                .child(bar)
                .child(
                    div()
                        .text_color(fg_secondary())
                        .text_size(px(13.))
                        .child(note),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(21.))
                        .bg(inset_color())
                        .p_3()
                        .rounded_md()
                        .font_family(MONO)
                        .child(preview.clone()),
                )
                .into_any_element();
        }
        if p.view == 0 {
            return results;
        }
        if p.view == 2 {
            use super::studio::mini;
            let search = self.features.forms.db_history.trim().to_lowercase();
            let mut history = div().flex().flex_col().w_full().flex_none().child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pb_2()
                    .child(div().flex_1().min_w_0().child(self.input_box(
                        InputId::DbHistory,
                        "搜索本次会话的 SQL",
                        cx,
                    )))
                    .child(self.action(
                        "clear-history",
                        "清空当前连接历史",
                        false,
                        cx,
                        |a, cx| {
                            let db = &mut a.features.db;
                            db.panel
                                .history
                                .retain(|h| Some(&h.connection) != db.selected.as_ref());
                            cx.notify()
                        },
                    )),
            );
            let mut found = false;
            for (i, h) in p.history.iter().enumerate().filter(|(_, h)| {
                Some(&h.connection) == db.selected.as_ref()
                    && h.sql.to_lowercase().contains(&search)
            }) {
                found = true;
                let sql = h.sql.clone();
                let copy = sql.clone();
                let ai = h.ai;
                history =
                    history.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .h(px(40.))
                            .flex_none()
                            .border_b_1()
                            .border_color(border_soft())
                            .hover(|s| s.bg(inset_color()))
                            .text_size(px(12.))
                            .child(div().text_color(fg_muted()).child(h.clock.clone()))
                            .child(kit_icon(
                                if ai { "sparkles" } else { "file-code" },
                                14.,
                                fg_secondary(),
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(MONO)
                                    .truncate()
                                    .child(sql.replace(['\n', '\r'], " ")),
                            )
                            .child(mini(("copy-history", i), "copy", "复制 SQL").on_click(
                                cx.listener(move |a, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                    a.set_toast("已复制 SQL", cx)
                                }),
                            ))
                            .child(
                                mini(("open-history", i), "plus", "在新标签中打开").on_click(
                                    cx.listener(move |a, _, _, cx| {
                                        if a.features.db.busy || a.hold_pending(cx) {
                                            return;
                                        }
                                        a.new_query_tab(cx);
                                        if ai && let Some(id) = a.features.db.selected.clone() {
                                            a.features.db.wizard.ai_drafts.insert(id);
                                        }
                                        a.features.forms.db_sql = sql.clone();
                                        cx.notify()
                                    }),
                                ),
                            ),
                    );
            }
            return history
                .when(!found, |s| {
                    s.child(
                        div()
                            .p_3()
                            .text_color(fg_muted())
                            .child(if search.is_empty() {
                                "当前连接还没有查询记录"
                            } else {
                                "没有匹配的查询"
                            }),
                    )
                })
                .into_any_element();
        }
        if p.view == 3 {
            return self.schema_studio(cx);
        }
        if p.view == 4 {
            return self.csv_designer(cx);
        }
        let mut chart = div().flex().flex_col().flex_none().gap(px(9.)).w_full();
        if db.result_rows.is_empty() || db.result_columns.is_empty() {
            return chart
                .p_3()
                .text_color(fg_muted())
                .child("执行查询后，可按字段统计数量、合计或平均值。")
                .into_any_element();
        }
        let names = &db.result_columns;
        let numeric = (0..names.len())
            .filter(|&i| numeric_field(&db.result_rows, i))
            .collect::<Vec<_>>();
        let dim = p
            .dimension
            .filter(|&i| i <= names.len())
            .unwrap_or_else(|| {
                (0..names.len())
                    .find(|i| !numeric.contains(i))
                    .unwrap_or(if names.len() > 1 { 0 } else { names.len() })
            });
        let chosen = if p.field == 0 {
            numeric
                .iter()
                .copied()
                .find(|&i| i != dim && !names[i].to_ascii_lowercase().ends_with("id"))
                .or_else(|| numeric.iter().copied().find(|&i| i != dim))
                .or_else(|| numeric.first().copied())
        } else {
            numeric.iter().copied().find(|&i| i + 1 == p.field)
        };
        let count_only = chosen.is_none() || p.aggregate == 3;
        let agg = if count_only { 3 } else { p.aggregate };
        let Some(mut data) = series(&db.result_rows, dim, chosen, agg) else {
            return chart.child("没有有效数值，请更换指标").into_any_element();
        };
        let label = if count_only {
            "记录数".to_string()
        } else {
            names[chosen.unwrap()].clone()
        };
        let unit = if count_only { "行" } else { "原始值" };
        let mut dims = names.clone();
        dims.push("行号".into());
        let mut bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(self.chart_picker(0, "维度", dims.into_iter().enumerate().collect(), dim, cx));
        if !numeric.is_empty() {
            bar = bar
                .child(self.chart_picker(
                    1,
                    "指标",
                    numeric.iter().map(|&i| (i, names[i].clone())).collect(),
                    chosen.unwrap_or(numeric[0]),
                    cx,
                ))
                .child(
                    self.chart_picker(
                        2,
                        "统计",
                        ["逐行", "合计", "平均", "计数"]
                            .into_iter()
                            .enumerate()
                            .map(|(i, x)| (i, x.to_owned()))
                            .collect(),
                        agg,
                        cx,
                    ),
                );
        }
        let limit = if p.show_more { 50 } else { 10 };
        if data.values.len() > 10 {
            bar = bar.child(self.action(
                "chart-limit",
                if p.show_more {
                    "前 10 项"
                } else {
                    "前 50 项"
                },
                false,
                cx,
                |a, cx| {
                    a.features.db.panel.show_more ^= true;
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
            .when(count > limit, |s| {
                s.child(
                    div()
                        .text_color(fg_muted())
                        .text_size(px(12.))
                        .child(format!(
                            "共 {count} 项 · 绘制前 {limit} 项，统计基于全部有效数据"
                        )),
                )
            });
        let scale = data.min.abs().max(data.max.abs()).max(f64::MIN_POSITIVE);
        let neg = data.min.min(0.) / scale;
        let span = (data.max.max(0.) / scale - neg).max(f64::MIN_POSITIVE);
        let zero = (-neg / span) as f32;
        chart = chart
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(fg_secondary())
                    .child(format!(
                        "{}   ·   单位 {}   ·   {}",
                        label,
                        unit,
                        if p.descending {
                            "↓ 数值降序"
                        } else {
                            "查询原序"
                        }
                    )),
            )
            .child(
                div()
                    .flex()
                    .pl(px(140.))
                    .pr(px(100.))
                    .justify_between()
                    .text_size(px(12.))
                    .font_family(MONO)
                    .text_color(fg_secondary())
                    .children(
                        (0..=4)
                            .take(if data.max == 0. && data.min == 0. {
                                1
                            } else {
                                5
                            })
                            .map(|i| {
                                let t = i as f64 / 4.;
                                div()
                                    .border_l_1()
                                    .border_color(border())
                                    .pl_1()
                                    .child(number(
                                        data.min.min(0.) * (1. - t) + data.max.max(0.) * t,
                                    ))
                            }),
                    ),
            );
        let motion = !self.state.settings.reduced_motion;
        for (i, (label, val)) in data.values.into_iter().take(limit).enumerate() {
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
                                        format!("bar-{chosen:?}-{dim}-{agg}-{i}-{}", p.descending),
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

    fn chart_picker(
        &self,
        slot: usize,
        label: &'static str,
        options: Vec<(usize, String)>,
        selected: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use gpui_component::menu::{DropdownMenu, PopupMenuItem};
        let owner = cx.weak_entity();
        let current = options
            .iter()
            .find(|(i, _)| *i == selected)
            .map(|(_, s)| s.as_str())
            .unwrap_or("");
        super::command_button(("chart-choice", slot), false)
            .child(
                div()
                    .max_w(px(156.))
                    .truncate()
                    .child(format!("{label} · {current}")),
            )
            .child(kit_icon("chevron-down", 12., fg_muted()))
            .dropdown_menu(move |mut m, _, _| {
                for (i, name) in &options {
                    let i = *i;
                    let owner = owner.clone();
                    m = m.item(
                        PopupMenuItem::new(name.clone())
                            .checked(i == selected)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |a, cx| {
                                    let p = &mut a.features.db.panel;
                                    match slot {
                                        0 => p.dimension = Some(i),
                                        1 => {
                                            p.field = i + 1;
                                            if p.aggregate == 3 {
                                                p.aggregate = 0
                                            }
                                        }
                                        _ => p.aggregate = i,
                                    };
                                    cx.notify()
                                });
                            }),
                    );
                }
                m
            })
            .into_any_element()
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
    use super::{create_sql, import_csv, numeric_field, series};
    #[test]
    fn notebook_snapshot_escapes_pipes_and_limits_size() {
        let line = vec!["a|b".to_string(), "123\n456".to_string()];
        let text = super::table_markdown(&line, &vec![line.clone(); 101]);
        assert!(text.contains("a\\|b | 123 456"));
        assert_eq!(text.lines().filter(|s| s.starts_with("| ")).count(), 102);
    }
    #[test]
    fn query_positions_and_note_metadata_track_the_executed_fragment() {
        let sql = "SELECT 名称 FROM missing".to_string();
        let source = super::Source {
            name: "示例 (sqlite)".into(),
            time: "12:00".into(),
            editor: format!("-- 测试\n  {sql}"),
            start: "-- 测试\n  ".len(),
            sql: sql.clone(),
        };
        let at = sql.find("missing").unwrap();
        assert_eq!(
            source
                .position(&format!("syntax error at offset {at}"))
                .unwrap()
                .1,
            2
        );
        assert_eq!(source.position("no such table: missing").unwrap().2, 18);
        assert_eq!(source.position("at offset 9999"), None);
        let note = source.snapshot(&["值".into()], &[vec!["42".into()]]);
        assert!(note.contains(&sql) && note.contains("示例 (sqlite)") && note.contains("12:00"));
    }

    #[test]
    fn grouped_metrics() {
        let rows = vec![
            vec!["a".into(), "2".into()],
            vec!["b".into(), "NULL".into()],
            vec!["a".into(), "4".into()],
        ];
        assert_eq!(
            series(&rows, 0, Some(1), 1).unwrap().values,
            vec![("a".to_owned(), 6.)]
        );
        assert_eq!(series(&rows, 0, Some(1), 2).unwrap().avg, 3.);
        assert_eq!(
            series(&rows, 0, None, 3).unwrap().values,
            vec![("a".to_owned(), 2.), ("b".to_owned(), 1.)]
        );
    }
    #[test]
    fn numeric_series_rejects_nan_and_preserves_sign() {
        let rows = vec![vec!["1".into()], vec!["-5".into()], vec!["NULL".into()]];
        assert!(numeric_field(&rows, 0));
        assert!(!numeric_field(&[vec!["NaN".into()]], 0));
        let s = series(&rows, 1, Some(0), 0).unwrap();
        assert_eq!((s.min, s.max, s.avg), (-5., 1., -2.));
        assert!(series(&[vec!["NaN".into()]], 1, Some(0), 0).is_none());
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
