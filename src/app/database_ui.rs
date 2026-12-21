//! Saved database connections, query editor, schema browser and results.

use gpui::prelude::*;
use gpui::*;
use gpui_component::button::ButtonVariants;
use rusqlite::Connection;
use rusqlite::types::ValueRef;

use crate::brand_assets::ui_icon;
use crate::store::DbProfile;
use crate::theme::*;

use super::state::InputId;
use super::{GxboardApp, welcome_glow};

mod completion;
pub(super) mod endpoint;
mod queries;
pub(super) use completion::SqlProvider;
use gpui_component::menu::ContextMenuExt;
pub(super) use queries::Queries;
pub(super) mod windows_db;
mod wizard;
pub(super) use wizard::Wizard;

pub(super) const DB_KINDS: &[(&str, &str)] = &[
    ("mysql", "MySQL"),
    ("postgres", "PostgreSQL"),
    ("sqlserver", "SQL Server"),
    ("oracle", "Oracle"),
    ("sqlite", "SQLite"),
    ("mariadb", "MariaDB"),
    ("mongodb", "MongoDB"),
    ("redis", "Redis"),
];
const SERVER_KINDS: &[(&str, &str)] = &[
    ("ssh", "SSH"),
    ("ssh-tunnel", "SSH 隧道"),
    ("rdp", "RDP"),
    ("telnet", "Telnet"),
    ("serial", "串口"),
];

pub(super) fn kind_label(kind: &str) -> &'static str {
    DB_KINDS
        .iter()
        .chain(SERVER_KINDS)
        .find(|(id, _)| *id == kind)
        .map(|(_, label)| *label)
        .unwrap_or("MySQL")
}
fn default_port(kind: &str) -> &'static str {
    match kind {
        "mysql" | "mariadb" => "3306",
        "postgres" => "5432",
        "sqlserver" => "1433",
        "oracle" => "1521",
        "redis" => "6379",
        "mongodb" => "27017",
        _ => "",
    }
}

fn icon(name: &str, size: f32, color: Rgba) -> Svg {
    svg()
        .size(px(size))
        .data(ui_icon(name).as_bytes())
        .text_color(color)
}

pub(super) fn engine_icon(kind: &str, size: f32) -> AnyElement {
    macro_rules! image_bytes{
        ($($name:literal),+)=>{match kind{
            $($name=>include_bytes!(concat!("../../assets/database/",$name,".svg")).as_slice(),)+
            _=>return icon("dev",size,fg_secondary()).into_any_element()
        }}
    }
    let bytes = image_bytes!(
        "mysql",
        "mariadb",
        "sqlite",
        "sqlserver",
        "oracle",
        "postgres",
        "mongodb",
        "redis"
    );
    let color = match kind {
        "mysql" => 0x28d43b,
        "postgres" => 0x3b78e8,
        "sqlserver" => 0xffb000,
        "oracle" => 0xff3347,
        "sqlite" => 0x20c4c8,
        "mariadb" => 0xb08968,
        "mongodb" => 0xd4893a,
        _ => 0xf26d7d,
    };
    let scale = if kind == "redis" { 0.62 } else { 0.68 };
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(size * 0.22))
        .bg(rgb(color))
        .flex()
        .items_center()
        .justify_center()
        .child(
            svg()
                .size(px(size * scale))
                .data(bytes)
                .text_color(rgb(0xffffff)),
        )
        .into_any_element()
}

fn test_profile(profile: &DbProfile) -> Result<String, String> {
    if profile.kind == "sqlite" {
        return Connection::open_with_flags(
            &profile.path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .and_then(|conn| {
            conn.query_row(
                "SELECT sqlite_version(), count(*) FROM sqlite_schema",
                [],
                |row| row.get::<_, String>(0),
            )
        })
        .map(|v| format!("SQLite {v} 连接成功"))
        .map_err(|e| format!("SQLite 打开失败：{e}"));
    }
    if matches!(profile.kind.as_str(), "sqlserver" | "oracle") {
        let query = if profile.kind == "oracle" {
            "SELECT 1 FROM dual"
        } else {
            "SELECT 1"
        };
        windows_db::run(profile, query)?;
        return Ok(format!("{} 连接成功", kind_label(&profile.kind)));
    }
    super::db_engines::test_connection(profile)
}

pub(super) fn db_address(profile: &DbProfile) -> String {
    if profile.kind == "sqlite" {
        profile.path.clone()
    } else {
        format!("{}:{}", profile.host, profile.port)
    }
}

impl GxboardApp {
    pub(super) fn render_database_workspace(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tree = !self.features.panes.db_hidden
            || self.selected_db_profile().is_none_or(|p| p.kind == "redis");
        div()
            .flex()
            .size_full()
            .min_h(px(0.))
            .min_w(px(0.))
            .bg(surface_color())
            .overflow_hidden()
            .when(tree, |s| s.child(self.render_db_sidebar(cx)))
            .child(self.render_db_main(window, cx))
            .into_any_element()
    }

    fn render_db_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        use gpui_component::button::ButtonVariants;
        let db = &self.features.db;
        let filter = self.features.forms.db_search.trim().to_lowercase();
        let profiles = &self.state.databases;
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut visible = 0;
        for profile in profiles {
            let address = db_address(profile);
            let id = profile.id.clone();
            let active = db.selected.as_ref() == Some(&id);
            let profile_match =
                format!("{} {} {}", profile.name, kind_label(&profile.kind), address)
                    .to_lowercase()
                    .contains(&filter);
            if !profile_match
                && !(active && db.tables.iter().any(|n| self.table_matches(n, &filter)))
            {
                continue;
            }
            let selected =
                active || db.selected.is_none() && db.wizard.highlight.as_ref() == Some(&id);
            let dot = if active && db.busy {
                rgb(0xf59e0b)
            } else if active && db.message_ok {
                success_color()
            } else {
                rgb(0xd1d5db)
            };
            let owner = cx.weak_entity();
            let menu_id = id.clone();
            let redis = profile.kind == "redis";
            let item = div()
                .id(format!("db-profile-{id}"))
                .flex()
                .flex_none()
                .w_full()
                .h(px(52.))
                .px(px(7.))
                .gap(px(6.))
                .items_center()
                .rounded(px(8.))
                .border_1()
                .border_color(if selected {
                    primary_ring()
                } else {
                    transparent()
                })
                .when(selected, |s| s.bg(primary_soft()))
                .hover(|s| s.bg(inset_color()))
                .cursor_pointer()
                .on_click(cx.listener(move |app, event: &ClickEvent, _, cx| {
                    if active {
                        if event.click_count() > 1 {
                            let w = &mut app.features.db.wizard;
                            w.collapsed = !w.collapsed;
                            cx.notify()
                        }
                    } else if event.click_count() > 1 || app.features.db.selected.is_some() {
                        app.db_select(&id, cx)
                    } else {
                        app.features.db.wizard.highlight = Some(id.clone());
                        cx.notify()
                    }
                }))
                .child(
                    div()
                        .size(px(18.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(active, |s| {
                            s.child(
                                div()
                                    .id("db-tree-chevron")
                                    .cursor_pointer()
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        cx.stop_propagation();
                                        let w = &mut app.features.db.wizard;
                                        w.collapsed = !w.collapsed;
                                        cx.notify()
                                    }))
                                    .child(if db.wizard.collapsed { "▸" } else { "▾" }),
                            )
                        }),
                )
                .child(
                    div()
                        .relative()
                        .size(px(26.))
                        .flex_none()
                        .mr(px(4.))
                        .child(engine_icon(&profile.kind, 26.))
                        .child(
                            div()
                                .absolute()
                                .bottom(px(-1.))
                                .right(px(-1.))
                                .size(px(9.))
                                .border_1()
                                .border_color(surface_color())
                                .rounded_full()
                                .bg(dot),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(WEIGHT_SEMIBOLD)
                                .text_color(fg_color())
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(profile.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_family(MONO)
                                .text_color(fg_secondary())
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(address),
                        ),
                );
            rows.push(
                item.context_menu(move |m, _, _| {
                    use super::menus::command;
                    let open = menu_id.clone();
                    let edit = menu_id.clone();
                    let test = menu_id.clone();
                    let remove = menu_id.clone();
                    m.min_w(px(186.))
                        .item(command(
                            &owner,
                            "database",
                            if active {
                                "刷新对象树"
                            } else {
                                "打开连接"
                            },
                            move |a, cx| {
                                if a.features.db.selected.as_ref() != Some(&open) {
                                    a.db_select(&open, cx)
                                } else if redis {
                                    a.redis_load(cx)
                                } else {
                                    a.db_load_tables(cx)
                                }
                            },
                        ))
                        .when(!redis, |m| {
                            let query = menu_id.clone();
                            m.item(command(
                                &owner,
                                "file-code",
                                "新建查询",
                                move |a, cx| {
                                    if a.features.db.selected.as_ref() == Some(&query) {
                                        a.new_query_tab(cx)
                                    } else {
                                        a.open_database(&query, true, cx)
                                    }
                                },
                            ))
                        })
                        .separator()
                        .item(command(&owner, "plug", "测试连接", move |a, cx| {
                            if let Some(p) =
                                a.state.databases.iter().find(|p| p.id == test).cloned()
                            {
                                a.set_toast(format!("正在测试 {}", p.name), cx);
                                let job = cx.background_spawn(async move { test_profile(&p) });
                                cx.spawn(async move |this, cx| {
                                    let msg = job.await.unwrap_or_else(|e| e);
                                    let _ = this.update(cx, |a, cx| a.set_toast(msg, cx));
                                })
                                .detach()
                            }
                        }))
                        .item(command(&owner, "pencil", "编辑连接", move |a, cx| {
                            if let Some(p) =
                                a.state.databases.iter().find(|p| p.id == edit).cloned()
                            {
                                a.edit_db_draft(&p, cx)
                            }
                        }))
                        .separator()
                        .item(command(&owner, "trash", "删除连接", move |a, _| {
                            a.features.home.connection_info = Some((remove.clone(), true))
                        }))
                })
                .into_any_element(),
            );
            visible += 1;
            if active && profile.kind != "redis" && !db.wizard.collapsed {
                rows.push(self.schema_tree(&filter, !profile_match, cx));
            }
        }
        if rows.is_empty() {
            let empty_filter = filter.is_empty();
            rows.push(
                div()
                    .id("db-empty-connect")
                    .flex_none()
                    .w_full()
                    .h(px(45.))
                    .rounded(px(8.))
                    .border_1()
                    .border_dashed()
                    .border_color(border())
                    .bg(inset_color())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(fg_muted())
                    .cursor_pointer()
                    .hover(|s| {
                        s.bg(primary_soft())
                            .text_color(accent_color())
                            .border_color(primary_ring())
                    })
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if empty_filter {
                            app.db_new_draft(cx)
                        } else {
                            app.features.forms.db_search.clear();
                            cx.notify()
                        }
                    }))
                    .child(if empty_filter {
                        "点击新建添加连接"
                    } else {
                        "未找到匹配项，清空搜索"
                    })
                    .into_any_element(),
            )
        }
        div()
            .w(px(248.))
            .min_w(px(180.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(border())
            .bg(surface_color())
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .gap(px(6.))
                    .px(px(10.))
                    .pt(px(10.))
                    .pb(px(8.))
                    .border_b_1()
                    .border_color(border_soft())
                    .child(div().flex_1().min_w(px(0.)).child(self.input_box(
                        InputId::DbSearch,
                        "连接、表或字段",
                        cx,
                    )))
                    .child(
                        self.action("db-new-profile", "＋  新建", false, cx, Self::db_new_draft)
                            .secondary()
                            .h(px(28.))
                            .w(px(72.)),
                    ),
            )
            .when(!profiles.is_empty(), |s| {
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(16.))
                        .pt(px(12.))
                        .pb(px(2.))
                        .text_size(px(12.))
                        .text_color(fg_secondary())
                        .child(format!("数据库连接 · {visible}"))
                        .child(format!("已连接 {}", usize::from(db.selected.is_some()))),
                )
            })
            .child(
                div()
                    .id("db-connections-scroll")
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .flex_col()
                    .gap(px(4.))
                    .pl(px(8.))
                    .pr(px(12.))
                    .py(px(8.))
                    .children(rows),
            )
            .into_any_element()
    }

    fn render_db_main(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        use gpui_component::button::{Button, ButtonVariants};
        if let Some(profile) = self.selected_db_profile() {
            if profile.kind == "redis" {
                return self.render_redis_workspace(profile, cx);
            }
            return self.render_db_workspace(profile, window, cx);
        }
        let preview = self
            .features
            .db
            .wizard
            .highlight
            .as_ref()
            .and_then(|id| self.state.databases.iter().find(|p| &p.id == id))
            .or_else(|| self.state.databases.first());
        let mut start = div()
            .w(px(382.))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .text_color(fg_color())
            .child(super::studio::network_art().w(px(207.)).h(px(120.)))
            .child(
                div()
                    .mt(px(21.))
                    .text_size(px(21.))
                    .line_height(px(32.))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .child("数据库工作台"),
            )
            .child(
                div()
                    .mt(px(4.))
                    .mb(px(12.))
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(fg_secondary())
                    .child(if preview.is_some() {
                        "选择左侧连接，开始浏览和管理数据"
                    } else {
                        "新建连接，开始浏览数据和编写查询"
                    }),
            );
        if let Some(p) = preview {
            let id = p.id.clone();
            let edit = p.clone();
            start = start
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .bg(surface_color())
                        .border_1()
                        .border_color(border())
                        .px(px(18.))
                        .py(px(16.))
                        .shadow_sm()
                        .rounded(px(14.))
                        .child(engine_icon(&p.kind, 32.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.))
                                .child(
                                    div()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .overflow_hidden()
                                        .text_size(px(14.))
                                        .font_weight(WEIGHT_SEMIBOLD)
                                        .child(p.name.clone()),
                                )
                                .child(
                                    div()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .overflow_hidden()
                                        .text_size(px(12.))
                                        .font_family(MONO)
                                        .text_color(fg_secondary())
                                        .child(db_address(p)),
                                ),
                        )
                        .child(
                            Button::new("db-connect")
                                .primary()
                                .label("连接  →")
                                .on_click(cx.listener(move |app, _, _, cx| app.db_select(&id, cx))),
                        ),
                )
                .child(
                    div()
                        .mt(px(14.))
                        .flex()
                        .gap(px(10.))
                        .child(
                            self.action(
                                "db-edit-main",
                                "编辑连接",
                                false,
                                cx,
                                move |app, cx| app.edit_db_draft(&edit, cx),
                            )
                            .ghost(),
                        )
                        .child(
                            self.action(
                                "db-new-main",
                                "＋  新建连接",
                                false,
                                cx,
                                Self::db_new_draft,
                            )
                            .ghost(),
                        ),
                );
        } else {
            start = start.child(
                div().mt(px(14.)).child(
                    Button::new("db-new-main")
                        .label("＋  新建连接")
                        .primary()
                        .w(px(108.))
                        .h(px(34.))
                        .on_click(cx.listener(|app, _, _, cx| app.db_new_draft(cx))),
                ),
            )
        }
        start = start.child(
            div().mt(px(16.)).child(
                self.action(
                    "lab-from-browser",
                    "打开 SQL 练习场",
                    false,
                    cx,
                    Self::sql_lab,
                )
                .ghost(),
            ),
        );
        div()
            .relative()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .child(welcome_glow())
            .child(start)
            .into_any_element()
    }

    fn table_matches(&self, name: &str, query: &str) -> bool {
        name.to_lowercase().contains(query)
            || self
                .features
                .db
                .table_comments
                .get(name)
                .is_some_and(|comment| comment.to_lowercase().contains(query))
    }

    fn schema_tree(&self, query: &str, filter_results: bool, cx: &mut Context<Self>) -> AnyElement {
        let tables = &self.features.db.tables;
        let table_rows = tables
            .iter()
            .filter(|table| !filter_results || self.table_matches(table, query))
            .map(|table| {
                let table_name = table.clone();
                let target = table.clone();
                let owner = cx.weak_entity();
                let relational = self
                    .selected_db_profile()
                    .is_some_and(|p| p.kind != "mongodb");
                let node = div()
                    .id(format!("db-table-{table}"))
                    .w_full()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(12.0))
                    .text_color(fg_secondary())
                    .cursor_pointer()
                    .when(self.features.db.table == *table, |s| {
                        s.bg(primary_soft()).text_color(accent_color())
                    })
                    .hover(|s| s.bg(primary_soft()).text_color(fg_color()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.db_select_table(&table_name, cx);
                    }))
                    .child(super::kit_icon("table-2", 14.0, fg_muted()))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(table.clone())
                            .when(self.state.settings.show_table_comments, |s| {
                                s.when_some(
                                    self.features
                                        .db
                                        .table_comments
                                        .get(table)
                                        .filter(|text| !text.is_empty()),
                                    |s, text| {
                                        s.child(
                                            div()
                                                .text_size(px(10.))
                                                .text_color(fg_muted())
                                                .text_ellipsis()
                                                .overflow_hidden()
                                                .child(text.clone()),
                                        )
                                    },
                                )
                            }),
                    )
                    .context_menu(move |m, _, _| {
                        use super::menus::command;
                        let browse = target.clone();
                        let copy = target.clone();
                        let design = target.clone();
                        m.item(command(&owner, "table-2", "浏览数据", move |a, cx| {
                            a.db_select_table(&browse, cx)
                        }))
                        .when(relational, |m| {
                            m.item(command(&owner, "pencil", "设计表", move |a, cx| {
                                a.design_existing_table(&design, cx)
                            }))
                        })
                        .item(command(
                            &owner,
                            "copy",
                            "复制名称",
                            move |_, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))
                            },
                        ))
                    })
                    .into_any_element();
                let metadata = self.features.db.wizard.columns.get(table);
                div()
                    .flex()
                    .flex_col()
                    .child(node)
                    .when(self.features.db.table == *table, |s| {
                        s.when_some(metadata, |s, columns| {
                            s.child(div().flex().flex_col().pl(px(24.)).children(
                                columns.iter().map(|(name, ty)| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .py(px(3.))
                                        .gap(px(6.))
                                        .text_size(px(11.))
                                        .text_color(fg_secondary())
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .child(name.clone()),
                                        )
                                        .when(self.state.settings.show_field_types, |s| {
                                            s.child(
                                                div()
                                                    .max_w(px(84.))
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .text_ellipsis()
                                                    .text_color(fg_muted())
                                                    .child(ty.clone()),
                                            )
                                        })
                                }),
                            ))
                        })
                    })
                    .into_any_element()
            })
            .collect::<Vec<_>>();

        div()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .pl(px(26.0))
            .py(px(4.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .text_color(fg_secondary())
                            .child(format!("表 / 视图 · {}", table_rows.len())),
                    )
                    .child(
                        crate::app::command_button("db-refresh-tables", false)
                            .ghost()
                            .size(px(29.))
                            .p_0()
                            .on_click(cx.listener(|this, _, _, cx| this.db_load_tables(cx)))
                            .child(icon("refresh", 14.0, fg_muted())),
                    ),
            )
            .when(table_rows.is_empty(), |s| {
                s.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(fg_muted())
                        .child("暂无数据"),
                )
            })
            .children(table_rows)
            .into_any_element()
    }

    fn render_db_workspace(
        &self,
        profile: &DbProfile,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_sqlite = profile.kind == "sqlite";
        let sql = profile.kind != "mongodb";
        let result_message = self.result_status(cx);
        let result_area: AnyElement =
            if self.features.db.panel.view != 0 || self.features.db.panel.preview.is_some() {
                div().into_any_element()
            } else if self.features.db.result_columns.is_empty() {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .w_full()
                    .items_center()
                    .pt(px(9.))
                    .when(self.features.db.message.is_empty(), |s| {
                        s.child(super::studio::illustration(1).w(px(126.)).h(px(79.)))
                    })
                    .when_some(result_message, |s, message| s.child(message))
                    .when(self.features.db.message.is_empty(), |s| {
                        s.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(fg_muted())
                                .child("执行一条 SQL 后，结果会显示在这里。"),
                        )
                    })
                    .into_any_element()
            } else {
                let db = &self.features.db;
                let widths = db
                    .result_columns
                    .iter()
                    .enumerate()
                    .map(|(i, name)| {
                        let size = db
                            .result_rows
                            .iter()
                            .take(32)
                            .filter_map(|row| row.get(i))
                            .map(|v| {
                                v.chars()
                                    .take(32)
                                    .map(|c| if c.is_ascii() { 8 } else { 14 })
                                    .sum::<usize>()
                            })
                            .max()
                            .unwrap_or(0);
                        (size.max(name.chars().count() * 11 + 20) + 20).clamp(82, 280) as f32
                    })
                    .collect::<Vec<_>>();
                let total = widths.iter().sum::<f32>() + 52.;
                let gutter = |text: String| {
                    div()
                        .flex_none()
                        .w(px(52.))
                        .flex()
                        .items_center()
                        .justify_end()
                        .pr_2()
                        .bg(inset_color())
                        .border_b_1()
                        .border_r_1()
                        .border_color(border_soft())
                        .text_size(px(11.))
                        .font_family(MONO)
                        .text_color(fg_muted())
                        .child(text)
                };
                let columns = self
                    .features
                    .db
                    .result_columns
                    .iter()
                    .enumerate()
                    .map(|(i, name)| {
                        div()
                            .min_w(px(widths[i]))
                            .flex_1()
                            .px(px(7.0))
                            .py(px(9.0))
                            .bg(inset_color())
                            .border_b_1()
                            .border_color(border())
                            .text_size(px(13.0))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .text_color(fg_secondary())
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .id(("column", i))
                            .cursor_pointer()
                            .hover(|s| s.bg(picked_color()))
                            .active(|s| s.opacity(0.72))
                            .on_click(cx.listener(move |a, _, _, cx| a.sort_results(i, cx)))
                            .child(format!(
                                "{}  {}",
                                name,
                                match self.features.panes.sort {
                                    Some((idx, desc)) if idx == i =>
                                        if desc {
                                            "↓"
                                        } else {
                                            "↑"
                                        },
                                    _ => "↕",
                                }
                            ))
                            .into_any_element()
                    })
                    .collect::<Vec<_>>();
                let offset = self.features.db.page * 100;
                let editable = self.features.db.browsed
                    && !self.stale_rows()
                    && matches!(
                        profile.kind.as_str(),
                        "sqlite" | "mysql" | "mariadb" | "postgres" | "sqlserver" | "oracle"
                    );
                let rows = self
                    .features
                    .db
                    .result_rows
                    .iter()
                    .enumerate()
                    .skip(offset)
                    .take(100)
                    .map(|(r, row)| {
                        let cells = row
                            .iter()
                            .enumerate()
                            .map(|(col, cell)| {
                                let staged = self.features.db.pending.get(&(r, col));
                                let cell = staged.unwrap_or(cell);
                                let text = if cell.chars().count() > 60 {
                                    format!("{}…", cell.chars().take(60).collect::<String>())
                                } else {
                                    cell.clone()
                                };
                                div()
                                    .min_w(px(widths[col]))
                                    .flex_1()
                                    .px(px(7.0))
                                    .py(px(7.0))
                                    .border_b_1()
                                    .border_color(border_soft())
                                    .text_size(px(13.0))
                                    .font_family(MONO)
                                    .text_color(fg_color())
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .id(format!("cell-{r}-{col}"))
                                    .when(db.edit == Some((r, col)), |s| {
                                        s.bg(picked_color()).border_1().border_color(accent_color())
                                    })
                                    .when(staged.is_some(), |s| {
                                        s.bg(primary_soft())
                                            .text_color(accent_color())
                                            .font_weight(WEIGHT_SEMIBOLD)
                                    })
                                    .cursor_pointer()
                                    .hover(|s| s.bg(primary_soft()))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.select_cell(r, col, editable, cx)
                                    }))
                                    .child(text)
                                    .into_any_element()
                            })
                            .collect::<Vec<_>>();
                        div()
                            .flex()
                            .w_full()
                            .flex_none()
                            .min_w(px(total))
                            .when(r % 2 == 1, |s| s.bg(inset_color()))
                            .hover(|s| s.bg(primary_soft()))
                            .child(gutter((r + 1).to_string()))
                            .children(cells)
                            .into_any_element()
                    })
                    .collect::<Vec<_>>();
                use gpui_component::scroll::Scrollbar;
                div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_none()
                            .px_2()
                            .py_1()
                            .when_some(result_message, |s, m| s.child(m))
                            .child(self.db_pager(editable, cx)),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .child(
                                div()
                                    .id("db-result-scroll-x")
                                    .size_full()
                                    .overflow_x_scroll()
                                    .restrict_scroll_to_axis()
                                    .track_scroll(&db.grid_x)
                                    .child(
                                        div()
                                            .w_full()
                                            .min_w(px(total))
                                            .h_full()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_none()
                                                    .w_full()
                                                    .child(gutter("#".into()))
                                                    .children(columns),
                                            )
                                            .child(
                                                div()
                                                    .id("db-grid-body")
                                                    .flex_1()
                                                    .min_h_0()
                                                    .w_full()
                                                    .overflow_y_scroll()
                                                    .restrict_scroll_to_axis()
                                                    .track_scroll(&db.grid_y)
                                                    .pb_3()
                                                    .children(rows),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top(px(38.))
                                    .bottom(px(10.))
                                    .left_0()
                                    .right_0()
                                    .child(Scrollbar::vertical(&db.grid_y)),
                            )
                            .child(Scrollbar::horizontal(&db.grid_x)),
                    )
                    .into_any_element()
            };
        use super::studio::mini;
        let panes = &self.features.panes;
        let db = &self.features.db;
        let h = panes.height(false, window, self.state.settings.layout == "side");
        let expanded = panes.expanded && db.wizard.confirm.is_none() && !db.ai_prompt;
        let header = self.query_tabs(profile, cx);
        let actions = div()
            .flex()
            .items_center()
            .flex_none()
            .gap(px(7.))
            .h(px(42.))
            .border_b_1()
            .border_color(border_soft())
            .px(px(12.))
            .child(
                self.action(
                    "db-run-sql",
                    if db.busy {
                        "处理中…"
                    } else {
                        "运行   F5"
                    },
                    true,
                    cx,
                    Self::db_run_sql,
                )
                .h(px(31.))
                .rounded(px(5.))
                .child(super::kit_icon("play", 13., on_accent())),
            )
            .when(!db.busy, |s| {
                s.child(
                    mini("save-query", "save", "保存查询")
                        .on_click(cx.listener(|a, _, _, cx| a.save_query(cx))),
                )
                .child(
                    mini("format-query", "align-left", "格式化 SQL")
                        .on_click(cx.listener(|a, _, _, cx| a.format_query(cx))),
                )
                .child(self.db_actions(profile, cx))
            })
            .when(db.busy && db.cancel.is_some(), |s| {
                s.child(self.db_actions(profile, cx))
            })
            .child(div().flex_1())
            .when(sql, |s| {
                s.child(
                    self.action("ai-query", "生成 SQL", db.ai_prompt, cx, |a, cx| {
                        a.features.db.ai_prompt = !a.features.db.ai_prompt;
                        if a.features.db.ai_prompt {
                            a.features.active_input = Some(InputId::DbPrompt)
                        }
                        cx.notify()
                    })
                    .child(super::kit_icon(
                        "sparkles",
                        14.,
                        if db.ai_prompt {
                            on_accent()
                        } else {
                            fg_secondary()
                        },
                    )),
                )
                .child(
                    self.action(
                        "ai-inline",
                        if db.inline_sql {
                            "Tab 补全已开"
                        } else {
                            "AI Tab"
                        },
                        db.inline_sql,
                        cx,
                        |a, cx| {
                            if !a.state.settings.ai_acp.is_empty() {
                                a.set_toast("Tab 补全需要 API 模式，ACP 可使用生成和修复", cx);
                                return;
                            }
                            if !a.features.db.inline_sql
                                && !a.state.settings.ai_configured
                                && a.state.settings.ai_api_key.trim().is_empty()
                            {
                                a.set_toast("请先配置 AI 模型", cx);
                                return;
                            }
                            a.features.db.inline_sql = !a.features.db.inline_sql;
                            cx.notify()
                        },
                    )
                    .tooltip("开启后，输入暂停时将 SQL 和表字段名发送给当前模型，按 Tab 采纳"),
                )
            });
        let tabs = div()
            .flex()
            .items_center()
            .flex_none()
            .px(px(10.))
            .gap(px(5.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .child(self.panel_tabs(is_sqlite, cx)),
            )
            .when(!db.result_columns.is_empty(), |s| {
                s.child(
                    mini("db-copy", "copy", "复制全部结果")
                        .on_click(cx.listener(|a, _, _, cx| a.copy_rows(cx))),
                )
            })
            .child(
                mini(
                    "db-expand",
                    if expanded { "minimize-2" } else { "maximize-2" },
                    "展开或还原结果",
                )
                .on_click(cx.listener(|a, _, _, cx| {
                    a.features.panes.expanded = !a.features.panes.expanded;
                    cx.notify();
                })),
            );
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .min_h(px(0.))
            .child(header)
            .when(!expanded, |s| {
                s.child(actions)
                    .child(
                        div()
                            .px(px(12.))
                            .h(px(h))
                            .flex_none()
                            .overflow_hidden()
                            .child(self.input_box(
                                InputId::DbSql,
                                if profile.kind == "mongodb" {
                                    "MongoDB JSON 命令"
                                } else {
                                    "输入 SQL，选中一段可单独执行"
                                },
                                cx,
                            )),
                    )
                    .when(db.wizard.confirm.is_some(), |s| {
                        s.child(self.sql_confirm_bar(cx))
                    })
                    .when(db.ai_prompt, |s| s.child(self.sql_assistant(cx)))
                    .child(self.splitter(false, h, cx))
            })
            .child(tabs)
            .when(self.stale_rows() && db.panel.view < 2, |s| {
                s.child(
                    super::feedback::notice(
                        false,
                        "结果已过期",
                        format!(
                            "编辑器内容已变化。下方仍是 {} 的执行结果。",
                            db.source
                                .as_ref()
                                .map(|s| s.time.as_str())
                                .unwrap_or("上一次")
                        ),
                    )
                    .child(self.action(
                        "rerun-query",
                        "重新运行",
                        true,
                        cx,
                        Self::db_run_sql,
                    )),
                )
            })
            .child(
                div()
                    .id("db-result-scroll-y")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .when(
                        db.panel.view == 0
                            && db.panel.preview.is_none()
                            && !db.result_columns.is_empty(),
                        |s| s.overflow_hidden(),
                    )
                    .when(
                        db.panel.view != 0
                            || db.panel.preview.is_some()
                            || db.result_columns.is_empty(),
                        |s| s.p(px(12.)).overflow_y_scroll(),
                    )
                    .child(self.result_panel(result_area, cx))
                    .with_animation(
                        format!("results-view-{}", db.panel.view),
                        super::studio::ease(130, !self.state.settings.reduced_motion),
                        |el, v| el.opacity(0.68 + v * 0.32),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn selected_db_profile(&self) -> Option<&DbProfile> {
        let id = self.features.db.selected.as_deref()?;
        self.state.databases.iter().find(|profile| profile.id == id)
    }

    pub(super) fn db_select(&mut self, id: &str, cx: &mut Context<Self>) {
        self.open_database(id, false, cx);
    }

    pub(super) fn open_database(&mut self, id: &str, new_query: bool, cx: &mut Context<Self>) {
        if self.hold_pending(cx) {
            return;
        }
        self.features.panes.sort = None;
        self.features.panes.expanded = false;
        self.remember(id.to_string());
        self.reset_panel();
        let db = &mut self.features.db;
        if let Some(previous) = &db.selected {
            db.drafts
                .insert(previous.clone(), self.features.forms.db_sql.clone());
        }
        self.features.forms.db_sql = db.drafts.get(id).cloned().unwrap_or_default();
        if let Some(cancel) = db.cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed)
        }
        db.wizard.highlight = None;
        db.wizard.collapsed = false;
        db.wizard.columns.clear();
        db.inline_sql = false;
        self.features.forms.db_history.clear();
        db.ai_prompt = false;
        self.features.forms.db_prompt.clear();
        db.wizard.confirm = None;
        db.generation += 1;
        db.busy = false;
        db.page = 0;
        db.table.clear();
        db.edit = None;
        db.browsed = false;
        self.features.db.selected = Some(id.to_string());
        self.features.db.adding = false;
        self.features.db.message.clear();
        self.features.db.tables.clear();
        self.features.db.source = None;
        self.features.db.panel.preview = None;
        self.features.db.panel.details = false;
        self.features.db.result_columns.clear();
        self.features.db.result_rows.clear();
        let kind = self
            .state
            .databases
            .iter()
            .find(|profile| profile.id == id)
            .map(|profile| profile.kind.clone())
            .unwrap_or_default();
        if self.features.forms.db_sql.trim().is_empty() {
            self.features.forms.db_sql = match kind.as_str() {
                "sqlite" => "SELECT name, sql FROM sqlite_master WHERE type IN ('table','view') ORDER BY name;",
                "mysql" | "mariadb" => "SHOW TABLES;",
                "sqlserver" => "SELECT TABLE_NAME FROM INFORMATION_SCHEMA.TABLES ORDER BY TABLE_NAME;",
                "oracle" => "SELECT table_name FROM user_tables ORDER BY table_name",
                "postgres" => "SELECT tablename FROM pg_tables WHERE schemaname = current_schema();",
                "mongodb" => "{\"collection\":\"users\",\"filter\":{},\"limit\":100}",
                _ => "",
            }
            .to_string();
        }
        self.features.active_input = None;
        if kind == "redis" {
            self.reset_redis_editor();
            self.features.forms.redis_key.clear();
            self.features.forms.redis_value.clear();
            self.features.db.redis_db = self
                .selected_db_profile()
                .and_then(|p| p.database.parse().ok())
                .unwrap_or(0);
            self.features.db.redis_selected = None;
            self.features.db.redis_kind.clear();
            self.features.db.redis_value.clear();
            self.features.db.redis_keys.clear();
            if self.features.forms.redis_filter.trim().is_empty() {
                self.features.forms.redis_filter = "*".to_string();
            }
            self.redis_load(cx);
        } else {
            if new_query {
                self.new_query_tab(cx);
            }
            self.db_load_tables(cx);
        }
        cx.notify();
    }

    pub(super) fn db_delete_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.features.db.selected.as_deref() == Some(id) && self.hold_pending(cx) {
            return;
        }
        self.state.databases.retain(|profile| profile.id != id);
        if self.features.db.selected.as_deref() == Some(id) {
            self.features.db.generation += 1;
            self.features.db.busy = false;
            self.features.db.selected = None;
            self.features.db.tables.clear();
            self.features.db.source = None;
            self.features.db.panel.preview = None;
            self.features.db.panel.details = false;
            self.features.db.result_columns.clear();
            self.features.db.result_rows.clear();
        }
        self.persist();
        self.set_toast("连接档案已删除", cx);
        cx.notify();
    }

    pub(super) fn db_test_selected(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.selected_db_profile().cloned() else {
            return;
        };
        self.run_db_task(
            "正在测试连接",
            cx,
            move || test_profile(&profile),
            |app, message, _| app.features.db.message = message,
        );
    }

    pub(super) fn db_load_tables(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.selected_db_profile().cloned() else {
            return;
        };
        if profile.kind == "redis" {
            return;
        }
        self.run_db_task("读取表和集合…",cx,move||{
            let tables=match profile.kind.as_str(){
                "sqlserver"|"oracle"=>windows_db::tables(&profile)?,
                "sqlite"=>{
                    let conn=Connection::open(&profile.path).map_err(|e|e.to_string())?;
                    let mut stmt=conn.prepare("SELECT name FROM sqlite_master WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY name").map_err(|e|e.to_string())?;
                    let names=stmt.query_map([],|row|Ok((row.get::<_,String>(0)?,String::new()))).map_err(|e|e.to_string())?;
                    names.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?
                },
                _=>super::db_engines::table_metadata(&profile)?
            };
            let columns=column_metadata(&profile).unwrap_or_default();
            Ok((tables,columns))
        },|app,(tables,columns),_|{
            app.features.db.message=format!("已加载 {} 个表或集合",tables.len());
            app.features.db.tables=tables.iter().map(|(name,_)|name.clone()).collect();
            app.features.db.table_comments=tables.into_iter().collect();
            app.features.db.wizard.columns=columns;
        })
    }

    pub(super) fn db_select_table(&mut self, table: &str, cx: &mut Context<Self>) {
        if self.hold_pending(cx) {
            return;
        }
        if self.features.db.busy {
            return;
        }
        let kind = self
            .selected_db_profile()
            .map(|profile| profile.kind.clone())
            .unwrap_or_default();
        let sql = if kind == "mongodb" {
            let safe = table.replace('\\', "\\\\").replace('"', "\\\"");
            format!("{{\"collection\":\"{safe}\",\"filter\":{{}},\"limit\":100}}")
        } else if kind == "sqlserver" {
            format!("SELECT TOP (100) * FROM [{}];", table.replace(']', "]]"))
        } else if kind == "oracle" {
            format!(
                "SELECT * FROM \"{}\" FETCH NEXT 100 ROWS ONLY",
                table.replace('"', "\"\"")
            )
        } else if matches!(kind.as_str(), "mysql" | "mariadb") {
            format!("SELECT * FROM `{}` LIMIT 100;", table.replace('`', "``"))
        } else {
            format!(
                "SELECT * FROM \"{}\" LIMIT 100;",
                table.replace('"', "\"\"")
            )
        };
        if !self.features.forms.db_sql.trim().is_empty()
            && (self.features.db.table != table || self.features.forms.db_sql != sql)
        {
            self.new_query_tab(cx);
        }
        self.features.db.table = table.to_owned();
        self.features.forms.db_sql = sql;
        self.features.active_input = None;
        if let Some(id) = &self.features.db.selected {
            self.features.db.wizard.ai_drafts.remove(id);
        }
        self.features.db.wizard.confirm = None;
        self.execute_current_query(self.features.forms.db_sql.clone(), cx);
        self.features.db.browsed = true;
    }

    pub(super) fn selected_query(&self, cx: &App) -> String {
        let sql = &self.features.forms.db_sql;
        if let Some(editor) = self
            .features
            .db
            .editor
            .borrow()
            .as_ref()
            .and_then(|e| e.upgrade())
        {
            let state = editor.read(cx);
            if state.value().as_ref() == sql.as_str() && !state.selected_range().is_empty() {
                return state.selected_text().to_string();
            }
        }
        sql.clone()
    }

    pub(super) fn db_run_sql(&mut self, cx: &mut Context<Self>) {
        if self.features.db.busy
            || self.prompt_if_natural(cx)
            || self.request_sql_confirmation(false, cx)
        {
            return;
        }
        self.execute_current_query(self.selected_query(cx), cx)
    }

    pub(super) fn execute_current_query(&mut self, sql: String, cx: &mut Context<Self>) {
        if self.hold_pending(cx) {
            return;
        }
        let Some(profile) = self.selected_db_profile().cloned() else {
            return;
        };
        if self.features.db.busy {
            return;
        }
        let sql = sql.trim().to_string();
        if sql.is_empty() {
            self.features.db.message = "请输入 SQL 或 MongoDB JSON 命令".to_string();
            self.features.db.message_ok = false;
            cx.notify();
            return;
        }
        self.features.db.message.clear();
        self.features.db.source = None;
        self.features.db.panel.preview = None;
        self.features.db.panel.details = false;
        self.features.db.result_columns.clear();
        self.features.db.result_rows.clear();
        self.features.db.edit = None;
        self.features.db.browsed = false;
        self.features.db.page = 0;
        self.features.panes.sort = None;
        self.record_query(&sql);
        let editor = self.features.forms.db_sql.clone();
        let start = self
            .features
            .db
            .editor
            .borrow()
            .as_ref()
            .and_then(|e| e.upgrade())
            .and_then(|e| {
                let range = e.read(cx).selected_range();
                let raw = editor.get(range.clone())?;
                (raw.trim() == sql).then(|| range.start + raw.len() - raw.trim_start().len())
            })
            .unwrap_or_else(|| editor.find(&sql).unwrap_or(0));
        self.features.db.source = Some(super::insights::Source {
            sql: sql.clone(),
            editor,
            start,
            name: format!("{} ({})", profile.name, profile.kind),
            time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        });
        let started = std::time::Instant::now();
        let cancel = super::db_export::Cancel::default();
        if profile.kind == "sqlite" {
            self.features.db.cancel = Some(cancel.clone())
        }
        self.run_db_task(
            "查询中…",
            cx,
            move || {
                if profile.kind == "sqlite" {
                    match run_sqlite_query(&profile.path, &sql, cancel) {
                        Ok(QueryOutcome::Rows(columns, rows)) => {
                            Ok(super::db_engines::QueryOutcome::Rows(columns, rows))
                        }
                        Ok(QueryOutcome::Changed(count)) => {
                            Ok(super::db_engines::QueryOutcome::Changed(format!(
                                "执行成功 · 影响了 {count} 行"
                            )))
                        }
                        Err(error) => Err(error),
                    }
                } else {
                    if matches!(profile.kind.as_str(), "sqlserver" | "oracle") {
                        return windows_db::run(&profile, &sql);
                    }
                    super::db_engines::run_query(&profile, &sql)
                }
            },
            move |app, outcome, cx| match outcome {
                super::db_engines::QueryOutcome::Rows(columns, rows) => {
                    app.features.db.message = format!(
                        "已获取 {} 行    ·    {} ms    ·    上限 2000 行",
                        rows.len(),
                        started.elapsed().as_millis()
                    );
                    app.features.db.result_columns = columns;
                    app.features.db.result_rows = rows;
                }
                super::db_engines::QueryOutcome::Changed(message) => {
                    app.db_load_tables(cx);
                    app.set_toast(message, cx);
                }
            },
        );
    }
}

type Columns = std::collections::HashMap<String, Vec<(String, String)>>;

fn column_metadata(p: &DbProfile) -> Result<Columns, String> {
    let sql = match p.kind.as_str() {
        "sqlite" => {
            "SELECT t.name,f.name,f.type FROM sqlite_schema t JOIN pragma_table_info(t.name) f WHERE t.type IN ('table','view') AND t.name NOT LIKE 'sqlite_%' ORDER BY t.name,f.cid"
        }
        "mysql" | "mariadb" => {
            "SELECT table_name,column_name,column_type FROM information_schema.columns WHERE table_schema=DATABASE() ORDER BY table_name,ordinal_position"
        }
        "postgres" => {
            "SELECT table_name,column_name,data_type FROM information_schema.columns WHERE table_schema=current_schema() ORDER BY table_name,ordinal_position"
        }
        "sqlserver" => {
            "SELECT TABLE_NAME,COLUMN_NAME,DATA_TYPE FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_SCHEMA=SCHEMA_NAME() ORDER BY TABLE_NAME,ORDINAL_POSITION"
        }
        "oracle" => {
            "SELECT table_name,column_name,data_type FROM user_tab_columns ORDER BY table_name,column_id"
        }
        _ => return Ok(Columns::new()),
    };
    let rows = match p.kind.as_str() {
        "sqlite" => match run_sqlite_query(&p.path, sql, Default::default())? {
            QueryOutcome::Rows(_, rows) => rows,
            _ => return Ok(Columns::new()),
        },
        kind => {
            let result = if matches!(kind, "sqlserver" | "oracle") {
                windows_db::run(p, sql)?
            } else {
                super::db_engines::run_query(p, sql)?
            };
            match result {
                super::db_engines::QueryOutcome::Rows(_, rows) => rows,
                _ => return Ok(Columns::new()),
            }
        }
    };
    let mut columns = Columns::new();
    for row in rows {
        if let [table, name, ty] = row.as_slice() {
            columns
                .entry(table.clone())
                .or_default()
                .push((name.clone(), ty.clone()));
        }
    }
    Ok(columns)
}

enum QueryOutcome {
    Rows(Vec<String>, Vec<Vec<String>>),
    Changed(usize),
}

pub(super) fn value_to_string(value: ValueRef<'_>) -> String {
    match value {
        ValueRef::Null => String::new(),
        ValueRef::Integer(number) => number.to_string(),
        ValueRef::Real(number) => format!("{number}"),
        ValueRef::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        ValueRef::Blob(bytes) => format!("<blob {} bytes>", bytes.len()),
    }
}

fn run_sqlite_query(
    path: &str,
    sql: &str,
    cancel: super::db_export::Cancel,
) -> Result<QueryOutcome, String> {
    let mut conn = Connection::open(path).map_err(|error| error.to_string())?;
    super::db_export::attach_cancel(&mut conn, cancel).map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare(sql).map_err(|error| error.to_string())?;
    let column_count = stmt.column_count();
    if column_count == 0 {
        drop(stmt);
        let changed = conn.execute(sql, []).map_err(|error| error.to_string())?;
        return Ok(QueryOutcome::Changed(changed));
    }
    let columns: Vec<String> = stmt
        .column_names()
        .into_iter()
        .map(|name| name.to_string())
        .collect();
    let mut rows = stmt.query([]).map_err(|error| error.to_string())?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().map_err(|error| error.to_string())? {
        let mut values = Vec::with_capacity(column_count);
        for index in 0..column_count {
            let value = row.get_ref(index).map_err(|error| error.to_string())?;
            values.push(value_to_string(value));
        }
        out.push(values);
        if out.len() >= 2000 {
            break;
        }
    }
    Ok(QueryOutcome::Rows(columns, out))
}
