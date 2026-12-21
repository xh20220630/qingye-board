use super::{GxboardApp, db_grid::quote, state::InputId};
use crate::theme::*;
use gpui::{prelude::*, *};

#[derive(Default)]
pub(super) struct Designer {
    op: usize,
    ty: usize,
    pk: bool,
    required: bool,
    unique: bool,
}

const ACTIONS: [&str; 15] = [
    "新建表",
    "添加列",
    "重命名列",
    "移除列",
    "创建索引",
    "唯一索引",
    "移除索引",
    "重命名表",
    "移除表",
    "创建视图",
    "移除视图",
    "修改列类型",
    "添加外键",
    "移除外键",
    "唯一约束",
];
const TYPES: [&str; 9] = [
    "INTEGER",
    "VARCHAR(255)",
    "TEXT",
    "DECIMAL(18,2)",
    "BIGINT",
    "DATE",
    "TIMESTAMP",
    "BOOLEAN",
    "BLOB",
];

fn identifier(kind: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err("请填写名称，不能包含控制字符".into());
    }
    Ok(quote(kind, name))
}

fn data_type(kind: &str, value: &str) -> Result<String, String> {
    use std::sync::OnceLock;
    static SIZED: OnceLock<regex::Regex> = OnceLock::new();
    let ty = value.to_ascii_uppercase();
    let is_sized=SIZED.get_or_init(||regex::Regex::new(r"^(?:VARCHAR|NVARCHAR|CHAR|VARCHAR2|DECIMAL|NUMERIC)\([1-9][0-9]{0,4}(?:,[0-9]{1,2})?\)$").unwrap()).is_match(&ty);
    let sql = match (kind, ty.as_str()) {
        ("oracle", "TEXT") => "CLOB",
        ("oracle", "INTEGER" | "BIGINT") => "NUMBER(19)",
        ("oracle", "BOOLEAN") => "NUMBER(1)",
        ("oracle", s) if s.starts_with("VARCHAR(") && is_sized => {
            return Ok(ty.replacen("VARCHAR", "VARCHAR2", 1));
        }
        ("postgres", "BLOB") => "BYTEA",
        ("sqlserver", "TEXT") => "NVARCHAR(MAX)",
        ("sqlserver", "TIMESTAMP") => "DATETIME2",
        ("sqlserver", "BOOLEAN") => "BIT",
        ("sqlserver", "BLOB") => "VARBINARY(MAX)",
        (
            _,
            "INTEGER" | "INT" | "SMALLINT" | "BIGINT" | "TEXT" | "REAL" | "NUMERIC" | "BLOB"
            | "DATE" | "TIME" | "TIMESTAMP" | "BOOLEAN" | "FLOAT" | "DECIMAL" | "JSON" | "UUID"
            | "DATETIME",
        ) => &ty,
        _ if is_sized => &ty,
        _ => return Err(format!("不支持的字段类型 {ty}，可在 SQL 编辑器中自定义")),
    };
    Ok(sql.to_string())
}
fn fields(kind: &str, def: &str, adding: bool) -> Result<String, String> {
    let mut seen = std::collections::HashSet::new();
    let mut columns = vec![];
    let mut keys = vec![];
    for line in def.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (name, t) = line.split_once(':').ok_or("请按 名称:类型 填写")?;
        let name = identifier(kind, name)?;
        if !seen.insert(name.to_lowercase()) {
            return Err("字段重名".into());
        }
        let mut bits = t.split_whitespace();
        let mut item = format!("{name} {}", data_type(kind, bits.next().unwrap_or(""))?);
        for opt in bits {
            match opt.to_ascii_uppercase().as_str() {
                "PK" if !adding => keys.push(name.clone()),
                "NN" => item.push_str(" NOT NULL"),
                "UNIQUE" => item.push_str(" UNIQUE"),
                _ => return Err("可用 NN、UNIQUE，新表还可选 PK".into()),
            }
        }
        columns.push(item);
    }
    if columns.is_empty() || (adding && columns.len() != 1) {
        return Err("请填写字段，添加列时一次一个".into());
    }
    if !keys.is_empty() {
        columns.push(format!("PRIMARY KEY ({})", keys.join(", ")))
    }
    Ok(columns.join(",\n  "))
}
pub(super) fn preview(
    kind: &str,
    op: usize,
    table: &str,
    field: &str,
    other: &str,
    def: &str,
) -> Result<String, String> {
    let t = identifier(kind, table)?;
    let col = || identifier(kind, field);
    let dest = || identifier(kind, other);
    let sql = match op {
        0 => format!("CREATE TABLE {t} (\n  {}\n)", fields(kind, def, false)?),
        1 => format!("ALTER TABLE {t} ADD {}", fields(kind, def, true)?),
        2 | 7 if kind == "sqlserver" => {
            let obj = if op == 2 {
                format!("{t}.{}", col()?)
            } else {
                t
            };
            dest()?;
            format!(
                "EXEC sp_rename N'{}', N'{}', N'{}'",
                obj.replace('\'', "''"),
                other.trim().replace('\'', "''"),
                if op == 2 { "COLUMN" } else { "OBJECT" }
            )
        }
        2 => format!("ALTER TABLE {t} RENAME COLUMN {} TO {}", col()?, dest()?),
        3 => format!("ALTER TABLE {t} DROP COLUMN {}", col()?),
        4 | 5 => {
            let cols = other
                .split(',')
                .map(|s| identifier(kind, s))
                .collect::<Result<Vec<_>, _>>()?;
            let unique = if op == 5 { "UNIQUE " } else { "" };
            format!(
                "CREATE {unique}INDEX {} ON {t} ({})",
                col()?,
                cols.join(", ")
            )
        }
        6 if matches!(kind, "mysql" | "mariadb" | "sqlserver") => {
            format!("DROP INDEX {} ON {t}", col()?)
        }
        6 => format!("DROP INDEX {}", col()?),
        7 => format!("ALTER TABLE {t} RENAME TO {}", dest()?),
        8 => format!("DROP TABLE {t}"),
        9 => {
            let cols = if other.trim().is_empty() || other.trim() == "*" {
                "*".into()
            } else {
                other
                    .split(',')
                    .map(|name| identifier(kind, name))
                    .collect::<Result<Vec<_>, _>>()?
                    .join(", ")
            };
            format!("CREATE VIEW {} AS SELECT {cols} FROM {t}", col()?)
        }
        10 => format!("DROP VIEW {t}"),
        11 if kind != "sqlite" => {
            let ty = data_type(kind, other.trim())?;
            let c = col()?;
            match kind {
                "postgres" => format!("ALTER TABLE {t} ALTER COLUMN {c} TYPE {ty}"),
                "sqlserver" => format!("ALTER TABLE {t} ALTER COLUMN {c} {ty}"),
                "oracle" => format!("ALTER TABLE {t} MODIFY ({c} {ty})"),
                _ => format!("ALTER TABLE {t} MODIFY COLUMN {c} {ty}"),
            }
        }
        12 if kind != "sqlite" => {
            let (parent, key) = other.split_once('.').ok_or("请填写引用表名.字段名")?;
            format!(
                "ALTER TABLE {t} ADD CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({})",
                identifier(kind, def)?,
                col()?,
                identifier(kind, parent)?,
                identifier(kind, key)?
            )
        }
        13 if kind != "sqlite" => {
            let keyword = if matches!(kind, "mysql" | "mariadb") {
                "FOREIGN KEY"
            } else {
                "CONSTRAINT"
            };
            format!("ALTER TABLE {t} DROP {keyword} {}", col()?)
        }
        14 if kind != "sqlite" => {
            let cols = other
                .split(',')
                .map(|name| identifier(kind, name))
                .collect::<Result<Vec<_>, _>>()?
                .join(", ");
            format!("ALTER TABLE {t} ADD CONSTRAINT {} UNIQUE ({cols})", col()?)
        }
        _ => return Err("请选择适用于当前数据库的操作".into()),
    };
    Ok(if kind == "oracle" {
        sql
    } else {
        format!("{sql};")
    })
}

pub(super) fn catalog(kind: &str, index: usize) -> &'static str {
    let queries = match kind {
        "sqlite" => [
            "SELECT name AS object_name, type, sql FROM sqlite_schema WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY type,name",
            "SELECT t.name AS table_name, i.name AS index_name, i.[unique], c.name AS field FROM sqlite_schema t JOIN pragma_index_list(t.name) i JOIN pragma_index_info(i.name) c WHERE t.type='table' ORDER BY t.name,i.name,c.seqno",
            "SELECT t.name AS table_name, f.[from] AS field, f.[table] AS reference_table, f.[to] AS reference_field, f.on_update, f.on_delete FROM sqlite_schema t JOIN pragma_foreign_key_list(t.name) f WHERE t.type='table'",
            "SELECT name,tbl_name,sql FROM sqlite_schema WHERE type='trigger' ORDER BY name",
        ],
        "mysql" | "mariadb" => [
            "SELECT table_name, table_type, engine, table_rows, table_comment FROM information_schema.tables WHERE table_schema=DATABASE() ORDER BY table_name",
            "SELECT table_name,index_name,non_unique,seq_in_index,column_name FROM information_schema.statistics WHERE table_schema=DATABASE() ORDER BY table_name,index_name,seq_in_index",
            "SELECT table_name,constraint_name,column_name,referenced_table_name,referenced_column_name FROM information_schema.key_column_usage WHERE table_schema=DATABASE() ORDER BY table_name,constraint_name",
            "SELECT routine_name,routine_type,routine_definition FROM information_schema.routines WHERE routine_schema=DATABASE() UNION ALL SELECT trigger_name,'TRIGGER',action_statement FROM information_schema.triggers WHERE trigger_schema=DATABASE()",
        ],
        "postgres" => [
            "SELECT table_name,table_type FROM information_schema.tables WHERE table_schema=current_schema() ORDER BY table_name",
            "SELECT tablename,indexname,indexdef FROM pg_indexes WHERE schemaname=current_schema() ORDER BY tablename,indexname",
            "SELECT conrelid::regclass AS relation,conname,pg_get_constraintdef(oid) AS definition FROM pg_constraint WHERE connamespace=current_schema()::regnamespace",
            "SELECT routine_name,routine_type,routine_definition FROM information_schema.routines WHERE routine_schema=current_schema() UNION ALL SELECT trigger_name,'TRIGGER',action_statement FROM information_schema.triggers WHERE trigger_schema=current_schema()",
        ],
        "sqlserver" => [
            "SELECT TABLE_NAME,TABLE_TYPE FROM INFORMATION_SCHEMA.TABLES WHERE TABLE_SCHEMA=SCHEMA_NAME()",
            "SELECT OBJECT_NAME(object_id) AS table_name, name, type_desc, is_unique FROM sys.indexes WHERE OBJECT_SCHEMA_NAME(object_id)=SCHEMA_NAME()",
            "SELECT TABLE_NAME,CONSTRAINT_NAME,CONSTRAINT_TYPE FROM INFORMATION_SCHEMA.TABLE_CONSTRAINTS WHERE TABLE_SCHEMA=SCHEMA_NAME()",
            "SELECT name,type_desc,OBJECT_DEFINITION(object_id) AS definition FROM sys.objects WHERE type IN ('P','FN','TF','IF','TR') AND schema_id=SCHEMA_ID()",
        ],
        _ => [
            "SELECT object_name,object_type FROM user_objects WHERE object_type IN ('TABLE','VIEW','MATERIALIZED VIEW')",
            "SELECT table_name,index_name,column_name,column_position FROM user_ind_columns ORDER BY table_name,index_name,column_position",
            "SELECT table_name,constraint_name,constraint_type,status FROM user_constraints",
            "SELECT name,type,line,text FROM user_source WHERE type IN ('PROCEDURE','FUNCTION','TRIGGER') ORDER BY name,line",
        ],
    };
    queries[index]
}

fn line() -> Div {
    div().flex().flex_wrap().items_center().gap(px(7.)).w_full()
}
impl GxboardApp {
    pub(super) fn design_existing_table(&mut self, target: &str, cx: &mut Context<Self>) {
        let db = &mut self.features.db;
        db.panel.view = 3;
        db.panel.preview = None;
        db.designer = Designer {
            op: 1,
            ..Default::default()
        };
        let f = &mut self.features.forms;
        f.ddl_table = target.to_owned();
        f.ddl_field.clear();
        f.ddl_add.clear();
        f.ddl_other.clear();
        f.ddl_constraint.clear();
        cx.notify()
    }
    pub(super) fn schema_studio(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(p) = self.selected_db_profile() else {
            return div().into_any_element();
        };
        let db = &self.features.db;
        let d = &db.designer;
        let form = &self.features.forms;
        let kind = p.kind.clone();
        let op = if kind == "sqlite" && d.op > 10 {
            0
        } else {
            d.op
        };
        let target = &form.ddl_table;
        let mut panel = div()
            .flex()
            .flex_col()
            .gap(px(11.))
            .py(px(4.))
            .text_size(px(13.))
            .text_color(fg_secondary());
        use gpui_component::menu::DropdownMenu;
        let owner = cx.weak_entity();
        let sqlite = kind == "sqlite";
        let actions = line()
            .child(super::kit_icon("table-2", 16., accent_color()))
            .child("结构变更")
            .child(
                // 结构与类型选择使用同一紧凑下拉，和表格中的字段编辑等高。
                crate::ui::form::select("ddl-op", ACTIONS[op])
                    .h(px(crate::ui::form::COMPACT))
                    .dropdown_menu(move |m, _, _| {
                        super::menus::choices(
                            m,
                            &owner,
                            &ACTIONS[..if sqlite { 11 } else { 15 }],
                            op,
                            |name| {
                                if name.starts_with("移除") {
                                    "trash"
                                } else {
                                    "table-2"
                                }
                            },
                            |a, i| {
                                let db = &mut a.features.db;
                                let f = &mut a.features.forms;
                                if i == 0 {
                                    f.ddl_table.clear()
                                } else if db.designer.op == 0 || f.ddl_table.is_empty() {
                                    f.ddl_table = db.table.clone()
                                }
                                db.designer.op = i;
                                f.ddl_field.clear();
                                f.ddl_other.clear();
                                f.ddl_constraint.clear();
                            },
                        )
                    }),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(fg_muted())
                    .child("预览 DDL 后手动执行"),
            );
        let mut inputs = line().child(div().flex_1().min_w(px(147.)).child(self.input_box(
            InputId::DdlTable,
            match op {
                0 => "新表名",
                9 => "源表名",
                10 => "目标视图名",
                _ => "目标表名",
            },
            cx,
        )));
        if op != 0 && !db.table.is_empty() {
            let current = db.table.clone();
            inputs = inputs.child(self.action(
                "ddl-current",
                "使用当前表",
                false,
                cx,
                move |a, cx| {
                    a.features.forms.ddl_table = current.clone();
                    cx.notify()
                },
            ));
        }
        if matches!(op,2..=6|9|11..=14) {
            inputs = inputs.child(div().flex_1().min_w(px(136.)).child(self.input_box(
                InputId::DdlField,
                match op {
                    4..=6 => "索引名",
                    9 => "新视图名",
                    13 | 14 => "约束名",
                    _ => "字段名",
                },
                cx,
            )));
        }
        if matches!(op, 2 | 4 | 5 | 7 | 9 | 11 | 12 | 14) {
            inputs = inputs.child(div().flex_1().min_w(px(169.)).child(self.input_box(
                InputId::DdlOther,
                match op {
                    4 | 5 | 14 => "列名，用英文逗号分隔",
                    9 => "显示列，留空为全部",
                    11 => "新类型，如 VARCHAR(120)",
                    12 => "引用表名.字段名",
                    _ => "新名称",
                },
                cx,
            )));
        }
        if op == 12 {
            inputs = inputs.child(div().flex_1().min_w(px(140.)).child(self.input_box(
                InputId::DdlConstraint,
                "外键约束名",
                cx,
            )));
        }
        panel = panel.flex_none().child(actions).child(inputs);
        if op != 0
            && let Some(cols) = db.wizard.columns.get(target)
        {
            // 字段列表沿用工作区表格的边框和间距，滚动仅发生在字段区。
            let mut grid = crate::ui::workspace::grid()
                .id("ddl-column-grid")
                .max_h(px(152.))
                .overflow_y_scroll();
            for (i, (name, ty)) in cols.iter().enumerate() {
                let field = name.clone();
                grid = grid.child(
                    div()
                        .id(("ddl-column", i))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .h(px(32.))
                        .flex_none()
                        .border_b_1()
                        .border_color(border_soft())
                        .when(matches!(op, 2 | 3 | 4 | 5 | 9 | 11 | 12 | 14), |s| {
                            s.cursor_pointer()
                                .hover(|s| s.bg(hover_fill()))
                                .on_click(cx.listener(move |a, _, _, cx| {
                                    let f = &mut a.features.forms;
                                    if matches!(op, 4 | 5 | 9 | 14) {
                                        if !f.ddl_other.split(',').any(|x| x.trim() == field) {
                                            if !f.ddl_other.is_empty() {
                                                f.ddl_other.push(',')
                                            }
                                            f.ddl_other.push_str(&field)
                                        }
                                    } else {
                                        f.ddl_field = field.clone()
                                    }
                                    cx.notify()
                                }))
                        })
                        .child(
                            div()
                                .w(px(32.))
                                .text_color(fg_muted())
                                .child((i + 1).to_string()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .font_family(MONO)
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_color(fg_muted())
                                .child(ty.clone()),
                        ),
                );
            }
            panel = panel
                .child(
                    div()
                        .text_size(px(12.))
                        .child(format!("已有字段 · {}", cols.len())),
                )
                .child(grid)
        }
        if op <= 1 {
            let mut entry = line().child(div().w(px(146.)).child(self.input_box(
                InputId::DdlField,
                "字段名",
                cx,
            )));
            let owner = cx.weak_entity();
            use gpui_component::menu::DropdownMenu;
            let selected = d.ty;
            entry = entry.child(
                crate::ui::form::select("ddl-type", TYPES[selected])
                    .h(px(crate::ui::form::COMPACT))
                    .dropdown_menu(move |m, _, _| {
                        super::menus::choices(
                            m.accessibility_label("字段类型"),
                            &owner,
                            &TYPES,
                            selected,
                            |ty| match ty {
                                "INTEGER" | "DECIMAL(18,2)" | "BIGINT" => "hash",
                                "DATE" => "calendar",
                                "TIMESTAMP" => "clock",
                                "BOOLEAN" => "toggle-left",
                                "BLOB" => "binary",
                                _ => "case-sensitive",
                            },
                            |app, i| app.features.db.designer.ty = i,
                        )
                    }),
            );
            for (i, (name, on)) in [("主键", d.pk), ("非空", d.required), ("唯一", d.unique)]
                .into_iter()
                .enumerate()
            {
                if op == 1 && i == 0 {
                    continue;
                }
                // 这些约束允许同时选择，使用复选框保留独立状态。
                entry = entry.child(
                    crate::ui::form::checkbox(format!("flag-{i}"))
                        .label(name)
                        .checked(on)
                        .on_click(cx.listener(move |a, checked: &bool, _, cx| {
                            let d = &mut a.features.db.designer;
                            match i {
                                0 => d.pk = *checked,
                                1 => d.required = *checked,
                                _ => d.unique = *checked,
                            }
                            cx.notify()
                        })),
                );
            }
            // 字段操作放在条件开关之后，使用统一的文字按钮以适应窄对话框。
            entry =
                entry.child(
                    self.action("add-field", "添加字段", false, cx, move |a, cx| {
                        let f = &mut a.features.forms;
                        let d = &mut a.features.db.designer;
                        let name = f.ddl_field.trim();
                        if name.is_empty() || name.contains([':', '\r', '\n']) {
                            a.set_toast("请填写有效字段名", cx);
                            return;
                        }
                        let spec = format!(
                            "{name}:{}{}{}{}",
                            TYPES[d.ty],
                            if d.pk && op == 0 { " PK" } else { "" },
                            if d.required { " NN" } else { "" },
                            if d.unique { " UNIQUE" } else { "" }
                        );
                        if op == 1 {
                            f.ddl_add = spec
                        } else {
                            if !f.schema_fields.is_empty() {
                                f.schema_fields.push('\n')
                            }
                            f.schema_fields.push_str(&spec)
                        }
                        f.ddl_field.clear();
                        d.pk = false;
                        d.required = false;
                        d.unique = false;
                        cx.notify()
                    }),
                );
            panel = panel.child(entry).child(if op == 0 {
                self.input_box(
                    InputId::SchemaFields,
                    "每行一个字段，例如 id:INTEGER PK",
                    cx,
                )
            } else {
                self.input_box(InputId::DdlAdd, "新列定义，例如 title:VARCHAR(255)", cx)
            });
        }
        let sql = preview(
            &kind,
            op,
            target,
            &form.ddl_field,
            &form.ddl_other,
            if op == 12 {
                &form.ddl_constraint
            } else if op == 1 {
                &form.ddl_add
            } else {
                &form.schema_fields
            },
        );
        let label = match &sql {
            Ok(s) => s.clone(),
            Err(e) => e.clone(),
        };
        panel = panel
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .child("SQL 预览"),
            )
            .child(
                // SQL 生成失败后保留相同布局，错误色只标记这块可修正的预览。
                crate::ui::workspace::code_block()
                    .border_color(if sql.is_ok() {
                        border_soft()
                    } else {
                        danger_text().opacity(0.48)
                    })
                    .text_color(if sql.is_ok() {
                        fg_color()
                    } else {
                        danger_text()
                    })
                    .child(label),
            );
        let mut footer = line().child(self.action(
            "draft-schema",
            "在新标签中预览 SQL",
            true,
            cx,
            move |a, cx| match &sql {
                Ok(s) => a.open_designer_sql(s.clone(), false, cx),
                Err(e) => a.set_toast(e.clone(), cx),
            },
        ));
        if matches!(op, 3 | 6 | 8 | 10 | 11 | 13) {
            footer = footer.child(
                div()
                    .text_color(tone(2))
                    .child("请在运行前核对备份、列属性和默认值，类型变更可能造成数据丢失。"),
            )
        }
        panel = panel.child(footer).child(
            div()
                .mt(px(3.))
                .pt(px(10.))
                .border_t_1()
                .border_color(border())
                .font_weight(WEIGHT_SEMIBOLD)
                .child("数据库对象"),
        );
        let mut objects = line();
        for (i, title) in ["表与视图", "索引", "约束与外键", "函数与触发器"]
            .into_iter()
            .enumerate()
        {
            let query = catalog(&kind, i);
            objects = objects.child(self.action(
                format!("object-{i}"),
                if kind == "sqlite" && i == 3 {
                    "触发器"
                } else {
                    title
                },
                false,
                cx,
                move |a, cx| a.open_designer_sql(query.into(), true, cx),
            ));
        }
        panel.child(objects).into_any_element()
    }

    fn open_designer_sql(&mut self, sql: String, read: bool, cx: &mut Context<Self>) {
        if self.hold_pending(cx) {
            return;
        }
        if self.features.db.busy {
            self.set_toast("请等待当前查询完成", cx);
            return;
        }
        self.new_query_tab(cx);
        self.features.forms.db_sql = sql;
        if read {
            self.execute_current_query(self.features.forms.db_sql.clone(), cx)
        } else {
            self.set_toast("已生成草稿，确认语句后按 F5 执行", cx)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{catalog, preview};
    #[test]
    fn dialects_quote_and_validate() {
        assert_eq!(
            preview("mysql", 2, "a\x60b", "value", "next", "").unwrap(),
            "ALTER TABLE \x60a\x60\x60b\x60 RENAME COLUMN \x60value\x60 TO \x60next\x60;"
        );
        assert!(
            preview("sqlserver", 0, "test", "", "", "id:INTEGER PK\nb:TEXT NN")
                .unwrap()
                .contains("NVARCHAR(MAX) NOT NULL")
        );
        assert!(
            preview("oracle", 0, "test", "", "", "x:VARCHAR(10)")
                .unwrap()
                .contains("VARCHAR2(10)")
        );
        assert!(preview("postgres", 0, "t", "", "", "a:INT;DROP").is_err());
        assert!(preview("sqlite", 0, "t", "", "", "a:INT\nA:INT").is_err());
    }
    #[test]
    fn live_sqlite_design() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        for (op, field, other, def) in [
            (0, "", "", "id:INTEGER PK\ncode:TEXT PK"),
            (1, "", "", "flag:BOOLEAN"),
            (2, "flag", "valid", ""),
            (4, "ix", "code,valid", ""),
            (6, "ix", "", ""),
            (3, "valid", "", ""),
        ] {
            let sql = preview("sqlite", op, "order", field, other, def).unwrap();
            db.execute_batch(&sql).unwrap();
        }
        for i in 0..4 {
            db.prepare(catalog("sqlite", i)).unwrap();
        }
    }
}
