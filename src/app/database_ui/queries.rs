use super::*;
use crate::app::{kit_icon, studio::mini};
use std::collections::HashMap;

#[derive(Default)]
struct Query {
    source: Option<crate::app::insights::Source>,
    text: String,
    table: String,
    ai: bool,
    fields: Vec<String>,
    rows: Vec<Vec<String>>,
    page: usize,
    scroll_x: ScrollHandle,
    scroll_y: ScrollHandle,
    browsed: bool,
    status: String,
    ok: bool,
    sort: Option<(usize, bool)>,
}

#[derive(Default)]
struct Book {
    items: Vec<Query>,
    active: usize,
}

#[derive(Default)]
pub(in crate::app) struct Queries {
    books: HashMap<String, Book>,
}

impl GxboardApp {
    pub(in crate::app) fn new_query_tab(&mut self, cx: &mut Context<Self>) {
        self.change_query(None, false, cx);
    }
    fn change_query(&mut self, index: Option<usize>, close: bool, cx: &mut Context<Self>) {
        if self.hold_pending(cx) {
            return;
        }
        let db = &mut self.features.db;
        let Some(id) = db.selected.clone() else {
            return;
        };
        if db.busy {
            self.set_toast("请等待当前操作完成", cx);
            return;
        }
        let book = db.queries.books.entry(id.clone()).or_default();
        if book.items.is_empty() {
            book.items.push(Query::default());
        }
        if index.is_some_and(|i| i >= book.items.len()) {
            return;
        }
        if !close && index == Some(book.active) {
            self.features.active_input = Some(InputId::DbSql);
            cx.notify();
            return;
        }
        book.items[book.active] = Query {
            source: db.source.take(),
            text: std::mem::take(&mut self.features.forms.db_sql),
            ai: db.wizard.ai_drafts.remove(&id),
            fields: std::mem::take(&mut db.result_columns),
            rows: std::mem::take(&mut db.result_rows),
            page: db.page,
            scroll_x: std::mem::take(&mut db.grid_x),
            scroll_y: std::mem::take(&mut db.grid_y),
            table: std::mem::take(&mut db.table),
            status: std::mem::take(&mut db.message),
            ok: db.message_ok,
            browsed: db.browsed,
            sort: self.features.panes.sort.take(),
        };
        if close {
            let i = index.unwrap_or(book.active);
            book.items.remove(i);
            if book.items.is_empty() {
                book.items.push(Query::default());
            }
            book.active = book
                .active
                .saturating_sub(usize::from(i < book.active))
                .min(book.items.len() - 1);
        } else if let Some(i) = index {
            book.active = i;
        } else {
            book.active = book.items.len();
            book.items.push(Query::default());
        }
        let q = std::mem::take(&mut book.items[book.active]);
        self.features.forms.db_sql = q.text;
        if q.ai {
            db.wizard.ai_drafts.insert(id);
        }
        db.wizard.confirm = None;
        db.source = q.source;
        db.panel.details = false;
        db.panel.preview = None;
        db.result_columns = q.fields;
        db.result_rows = q.rows;
        db.table = q.table;
        db.message = q.status;
        db.message_ok = q.ok;
        db.browsed = q.browsed;
        db.page = q.page;
        db.grid_x = q.scroll_x;
        db.grid_y = q.scroll_y;
        db.panel.reset_chart();
        self.features.panes.sort = q.sort;
        db.edit = None;
        db.panel.view = 0;
        self.features.panes.expanded = false;
        self.features.active_input = Some(InputId::DbSql);
        cx.notify()
    }

    pub(super) fn query_tabs(&self, profile: &DbProfile, cx: &mut Context<Self>) -> AnyElement {
        let book = self.features.db.queries.books.get(&profile.id);
        let count = book.map_or(1, |b| b.items.len().max(1));
        let current = book.map_or(0, |b| b.active);
        let items = (0..count)
            .map(|i| {
                let table = if i == current {
                    self.features.db.table.as_str()
                } else {
                    &book.unwrap().items[i].table
                };
                let name = if table.is_empty() {
                    format!("查询 {}", i + 1)
                } else {
                    table.to_string()
                };
                gpui_component::tab::Tab::new()
                    .label(name)
                    .prefix(kit_icon(
                        if table.is_empty() {
                            "file-code"
                        } else {
                            "table-2"
                        },
                        15.,
                        fg_secondary(),
                    ))
                    .when(count > 1, |t| {
                        t.suffix(
                            mini(("close-query", i), "x", "关闭标签")
                                .size(px(20.))
                                .on_click(cx.listener(move |a, _, _, cx| {
                                    cx.stop_propagation();
                                    a.change_query(Some(i), true, cx)
                                })),
                        )
                    })
            })
            .collect::<Vec<_>>();
        let tabs = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(5.))
            .child(div().flex_1().min_w_0().child(crate::app::session_tabs(
                "query-tabs",
                current,
                items,
                cx,
                |a, i, _, cx| a.change_query(Some(i), false, cx),
            )));
        div()
            .flex()
            .h(px(41.))
            .items_center()
            .gap(px(6.))
            .px(px(9.))
            .flex_none()
            .bg(inset_color())
            .border_b_1()
            .border_color(border())
            .child(
                mini("db-tree", "panel-left", "显示或隐藏连接列表").on_click(cx.listener(
                    |a, _, _, cx| {
                        a.features.panes.db_hidden = !a.features.panes.db_hidden;
                        cx.notify()
                    },
                )),
            )
            .child(
                tabs.child(
                    mini("new-query", "plus", "新建查询  Ctrl+T")
                        .on_click(cx.listener(|a, _, _, cx| a.new_query_tab(cx))),
                ),
            )
            .child(engine_icon(&profile.kind, 16.))
            .child(
                div()
                    .text_size(px(12.))
                    .truncate()
                    .max_w(px(150.))
                    .child(profile.name.clone()),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(fg_muted())
                    .child(kind_label(&profile.kind)),
            )
            .into_any_element()
    }

    pub(in crate::app) fn save_query(&mut self, cx: &mut Context<Self>) {
        self.save_file(
            "query.sql",
            self.features.forms.db_sql.as_bytes().to_vec(),
            cx,
        );
    }
    pub(in crate::app) fn copy_rows(&mut self, cx: &mut Context<Self>) {
        let db = &self.features.db;
        if db.result_columns.is_empty() {
            self.set_toast("请先执行查询", cx);
            return;
        }
        let mut writer = csv::WriterBuilder::new()
            .delimiter(b'\t')
            .from_writer(Vec::new());
        let result = writer.write_record(&db.result_columns).and_then(|_| {
            db.result_rows
                .iter()
                .try_for_each(|r| writer.write_record(r))
        });
        if result.is_ok()
            && let Ok(bytes) = writer.into_inner()
        {
            cx.write_to_clipboard(ClipboardItem::new_string(
                String::from_utf8_lossy(&bytes).into_owned(),
            ));
            self.set_toast("已复制查询结果，可粘贴到表格", cx)
        } else {
            self.set_toast("复制失败", cx)
        }
    }
    pub(super) fn sort_results(&mut self, column: usize, cx: &mut Context<Self>) {
        if self.hold_pending(cx) {
            return;
        }
        let db = &mut self.features.db;
        if db.busy || db.edit.is_some() {
            self.set_toast("请先完成当前操作", cx);
            return;
        }
        if db.result_rows.iter().any(|row| column >= row.len()) {
            return;
        }
        let desc = self.features.panes.sort == Some((column, false));
        sort_column(&mut db.result_rows, column, desc);
        db.page = 0;
        self.features.panes.sort = Some((column, desc));
        cx.notify()
    }
    pub(in crate::app) fn format_query(&mut self, cx: &mut Context<Self>) {
        let mongo = self
            .selected_db_profile()
            .is_some_and(|p| p.kind == "mongodb");
        let input = &self.features.forms.db_sql;
        if input.trim().is_empty() {
            self.set_toast("请输入查询内容", cx);
            return;
        }
        let formatted = if mongo {
            let Ok(data) = serde_json::from_str::<serde_json::Value>(input) else {
                self.set_toast("请检查 JSON 语法", cx);
                return;
            };
            serde_json::to_string_pretty(&data).unwrap_or_else(|_| input.clone())
        } else {
            sqlformat::format(
                input,
                &sqlformat::QueryParams::None,
                &sqlformat::FormatOptions::default(),
            )
        };
        self.features.forms.db_sql = formatted;
        self.features.db.wizard.confirm = None;
        self.features.active_input = Some(InputId::DbSql);
        self.set_toast("已格式化查询", cx)
    }
}

fn sort_column(rows: &mut [Vec<String>], col: usize, desc: bool) {
    let integral = rows.iter().all(|row| row[col].parse::<i128>().is_ok());
    let numeric = !integral
        && rows
            .iter()
            .all(|row| row[col].parse::<f64>().is_ok_and(|n| n.is_finite()));
    rows.sort_by(|a, b| {
        let ord = if integral {
            a[col]
                .parse::<i128>()
                .unwrap()
                .cmp(&b[col].parse::<i128>().unwrap())
        } else if numeric {
            a[col]
                .parse::<f64>()
                .unwrap()
                .total_cmp(&b[col].parse::<f64>().unwrap())
        } else {
            a[col].cmp(&b[col])
        };
        if desc { ord.reverse() } else { ord }
    });
}

#[cfg(test)]
mod tests {
    use super::sort_column;
    #[test]
    fn sort_retains_all_bits_of_bigint_keys() {
        let mut keys = vec![
            vec!["9007199254740993".into()],
            vec!["9007199254740992".into()],
        ];
        sort_column(&mut keys, 0, false);
        assert_eq!(keys[0][0], "9007199254740992");
    }

    #[test]
    fn sorting_keeps_row_identity_and_uses_numeric_values() {
        let mut rows = vec![
            vec!["2".into(), "a".into()],
            vec!["10".into(), "b".into()],
            vec!["-4".into(), "c".into()],
        ];
        sort_column(&mut rows, 0, false);
        assert_eq!(rows[0][1], "c");
        sort_column(&mut rows, 0, true);
        assert_eq!(rows[0][1], "b");
    }
}
