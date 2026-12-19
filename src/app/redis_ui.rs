//! Redis workspace inside the Database page: database selector, SCAN keys,
//! type/TTL/value inspection, string editor, SET and DEL.

use gpui::prelude::*;
use gpui::*;
use gpui_component::button::ButtonVariants;

use crate::store::DbProfile;
use crate::theme::*;

use super::GxboardApp;
use super::state::InputId;

type Action = (&'static str, &'static str, &'static str, &'static str);

fn operations(kind: &str) -> Vec<Action> {
    let mut items = vec![("命令", "", "", "")];
    if !kind.is_empty() {
        items.extend([
            ("过期时间", "EXPIRE", "秒数（正整数）", ""),
            ("移除过期", "PERSIST", "", ""),
            ("重命名", "RENAMENX", "未占用的新键名", ""),
        ]);
    }
    for (ty, add, remove) in [
        (
            "hash",
            ("写入字段", "HSET", "字段名", "字段值"),
            ("移除字段", "HDEL", "字段名", ""),
        ),
        (
            "set",
            ("添加成员", "SADD", "成员", ""),
            ("移除成员", "SREM", "成员", ""),
        ),
        (
            "list",
            ("尾部追加", "RPUSH", "新元素", ""),
            ("替换元素", "LSET", "下标", "新值"),
        ),
        (
            "zset",
            ("写入有序集", "ZADD", "分数", "成员"),
            ("移除有序成员", "ZREM", "成员", ""),
        ),
        (
            "stream",
            ("添加消息", "XADD", "字段名", "字段值"),
            ("删除消息", "XDEL", "消息 ID", ""),
        ),
    ] {
        if kind.is_empty() || kind == ty {
            items.push(add)
        }
        if kind == ty {
            items.push(remove)
        }
    }
    items
}
fn build_operation(action: Action, first: &str, second: &str, raw: &str) -> Result<String, String> {
    let (_, cmd, key, value) = action;
    if cmd.is_empty() {
        return Ok(raw.to_owned());
    }
    if !key.is_empty() && first.is_empty() {
        return Err(format!("请填写{key}"));
    }
    if cmd == "EXPIRE" && !first.parse::<u64>().is_ok_and(|v| v > 0) {
        return Err("请输入正整数秒数".into());
    }
    if cmd == "ZADD" && !first.parse::<f64>().is_ok_and(|v| v.is_finite()) {
        return Err("请输入有效分数".into());
    }
    if cmd == "LSET" && first.parse::<i64>().is_err() {
        return Err("请输入整数下标".into());
    }
    let mut args = vec![cmd];
    if cmd == "XADD" {
        args.push("*")
    }
    if !key.is_empty() {
        args.push(first)
    }
    if !value.is_empty() {
        args.push(second)
    }
    shlex::try_join(args).map_err(|_| "参数包含无效字符".into())
}

#[cfg(test)]
mod tests {
    use super::{build_operation, operations};
    #[test]
    fn structured_action_preserves_value_boundaries() {
        let run = |kind, cmd, first, second| {
            let op = operations(kind)
                .into_iter()
                .find(|action| action.1 == cmd)
                .unwrap();
            build_operation(op, first, second, "")
        };
        let hash = run("hash", "HSET", "first name", "O'Connor").unwrap();
        assert_eq!(
            shlex::split(&hash).unwrap(),
            ["HSET", "first name", "O'Connor"]
        );
        let stream = run("stream", "XADD", "field", "mixed contents").unwrap();
        assert_eq!(
            shlex::split(&stream).unwrap(),
            ["XADD", "*", "field", "mixed contents"]
        );
        assert!(run("string", "EXPIRE", "0", "").is_err());
        assert!(run("zset", "ZADD", "NaN", "member").is_err());
        assert!(!operations("list").iter().any(|action| action.1 == "HSET"));
    }
}
impl GxboardApp {
    pub(super) fn render_redis_workspace(
        &self,
        profile: &DbProfile,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let db = self.features.db.redis_db;
        let selected = self.features.db.redis_selected.clone();
        let keys = self.features.db.redis_keys.clone();
        let key_rows = keys
            .iter()
            .enumerate()
            .map(|(index, key)| {
                let key_owned = key.clone();
                let active = selected.as_deref() == Some(key.as_str());
                div()
                    .id(format!("redis-key-{index}"))
                    .w_full()
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .when(active, |s| s.bg(primary_soft()))
                    .cursor_pointer()
                    .hover(|s| s.bg(primary_soft()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.redis_select_key(key_owned.clone(), cx)
                    }))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_family(MONO)
                            .text_color(if active { fg_color() } else { fg_secondary() })
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(key.clone()),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();

        let db_buttons = (0..16u8)
            .map(|index| {
                self.action(
                    format!("redis-db-{index}"),
                    index.to_string(),
                    index == db,
                    cx,
                    move |a, cx| a.redis_select_db(index, cx),
                )
                .w(px(30.))
                .px_0()
            })
            .collect::<Vec<_>>();
        let message = if self.features.db.message.is_empty() {
            div().into_any_element()
        } else {
            div()
                .w_full()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(6.0))
                .bg(if self.features.db.message_ok {
                    rgba(0x10b9811a)
                } else {
                    rgba(0xdc26261a)
                })
                .text_size(px(11.0))
                .text_color(if self.features.db.message_ok {
                    success_text_color()
                } else {
                    rgb(0xb91c1c)
                })
                .child(self.features.db.message.clone())
                .into_any_element()
        };

        let detail: AnyElement = if let Some(key) = selected {
            let ttl = self.features.db.redis_ttl;
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(0.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .font_family(MONO)
                                .text_size(px(14.0))
                                .font_weight(WEIGHT_SEMIBOLD)
                                .text_color(fg_color())
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(key),
                        )
                        .child(
                            div()
                                .h(px(21.0))
                                .px(px(7.0))
                                .rounded(px(5.0))
                                .bg(primary_soft())
                                .flex()
                                .items_center()
                                .text_size(px(11.0))
                                .text_color(fg_secondary())
                                .child(if self.features.db.redis_kind.is_empty() {
                                    "type".to_string()
                                } else {
                                    self.features.db.redis_kind.clone()
                                }),
                        )
                        .child(div().text_size(px(11.0)).text_color(fg_muted()).child(
                            if ttl < 0 {
                                "TTL：永不过期".to_string()
                            } else {
                                format!("TTL：{ttl} 秒")
                            },
                        )),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(fg_muted())
                        .child("字符串保存时保留 TTL。集合只预览部分成员，可使用下方表单管理。"),
                )
                .child(self.input_box_enabled(
                    InputId::RedisValue,
                    "Redis 值",
                    self.features.db.redis_kind == "string",
                    cx,
                ))
                .child(self.redis_actions(cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .when(self.features.db.redis_kind == "string", |s| {
                            s.child(
                                crate::app::command_button("redis-save-value", true)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.redis_save_value(cx)),
                                    )
                                    .child("保存字符串值"),
                            )
                        })
                        .child(
                            crate::app::command_button("redis-refresh-key", false)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.redis_refresh_selected(cx)),
                                )
                                .child("重读值"),
                        )
                        .child(
                            crate::app::command_button("redis-delete-key", false)
                                .ghost()
                                .text_color(rgb(0xd24843))
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.redis_delete_selected(cx)),
                                )
                                .child(if self.features.db.redis_delete.is_some() {
                                    "确认删除键"
                                } else {
                                    "删除键"
                                }),
                        ),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(WEIGHT_SEMIBOLD)
                        .text_color(fg_color())
                        .child("新建 Redis 键"),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(fg_muted())
                        .child("从左侧选择已有键查看/编辑，或输入新键名和字符串值后点击 SET。"),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(fg_muted())
                        .child("键名"),
                )
                .child(self.input_box(InputId::RedisKey, "例如 user:1", cx))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(fg_muted())
                        .child("字符串值"),
                )
                .child(self.input_box(InputId::RedisValue, "要写入的字符串", cx))
                .child(self.redis_actions(cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            crate::app::command_button("redis-set-new", true)
                                .on_click(cx.listener(|this, _, _, cx| this.redis_save_value(cx)))
                                .child("SET 新键"),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(fg_muted())
                                .child("创建时保留已有同名键"),
                        ),
                )
                .into_any_element()
        };

        let list_panel = div()
            .w(px(265.0))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .px(px(10.0))
            .py(px(10.0))
            .border_r_1()
            .border_color(border_soft())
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
                            .child(format!("键（{}）", keys.len())),
                    )
                    .child(
                        crate::app::command_button("redis-new-key", true)
                            .on_click(cx.listener(|this, _, _, cx| this.redis_new_key(cx)))
                            .child("＋ 新建键"),
                    ),
            )
            .child(
                div()
                    .id("redis-key-list")
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .when(key_rows.is_empty(), |s| {
                        s.child(
                            div()
                                .mt(px(6.0))
                                .text_size(px(11.0))
                                .text_color(fg_muted())
                                .child("没有匹配的键。调整匹配模式后点击「扫描键」。"),
                        )
                    })
                    .children(key_rows),
            );

        let detail_panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .h_full()
            .gap(px(8.0))
            .px(px(14.0))
            .py(px(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(fg_muted())
                            .child("逻辑数据库"),
                    )
                    .children(db_buttons),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w(px(0.0)).child(self.input_box(
                        InputId::RedisFilter,
                        "键名匹配，例如 user:*",
                        cx,
                    )))
                    .child(
                        crate::app::command_button("redis-scan", false)
                            .on_click(cx.listener(|this, _, _, cx| this.redis_load(cx)))
                            .child("扫描键"),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(fg_muted())
                            .child("SCAN 最多 1000 个"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(11.0))
                    .text_color(fg_muted())
                    .child(format!(
                        "Redis · {}:{} · 使用 redis 驱动",
                        profile.host, profile.port
                    ))
                    .child(
                        crate::app::command_button("redis-test-saved", false)
                            .ghost()
                            .on_click(cx.listener(|this, _, _, cx| this.db_test_selected(cx)))
                            .child("测试连接"),
                    ),
            )
            .child(message)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .child(list_panel)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .id("redis-details-scroll")
                            .min_h(px(0.))
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_y_scroll()
                            .child(detail),
                    ),
            );

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .min_h(px(0.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .px(px(16.0))
                    .pt(px(14.0))
                    .pb(px(10.0))
                    .border_b_1()
                    .border_color(border_soft())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(WEIGHT_SEMIBOLD)
                                    .text_color(fg_color())
                                    .child(if profile.name.is_empty() {
                                        "(未命名)".to_string()
                                    } else {
                                        profile.name.clone()
                                    }),
                            )
                            .child(
                                div()
                                    .h(px(20.0))
                                    .px(px(7.0))
                                    .rounded(px(5.0))
                                    .bg(primary_soft())
                                    .flex()
                                    .items_center()
                                    .text_size(px(11.0))
                                    .text_color(fg_secondary())
                                    .child("Redis"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(fg_muted())
                                    .child(format!("{}:{}", profile.host, profile.port)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                crate::app::command_button("redis-refresh-keys", false)
                                    .on_click(cx.listener(|this, _, _, cx| this.redis_load(cx)))
                                    .child("刷新键"),
                            )
                            .child(
                                crate::app::command_button("redis-edit-profile", false)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.db_edit_selected(cx)),
                                    )
                                    .child("编辑连接"),
                            ),
                    ),
            )
            .child(detail_panel)
            .into_any_element()
    }

    pub(super) fn redis_load(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.selected_redis_profile() else {
            return;
        };
        let pattern = if self.features.forms.redis_filter.trim().is_empty() {
            "*".to_string()
        } else {
            self.features.forms.redis_filter.trim().to_string()
        };
        let db = self.features.db.redis_db;
        self.features.db.redis_delete = None;
        self.run_db_task(
            "扫描 Redis 键…",
            cx,
            move || {
                let keys = super::db_engines::redis_load_keys(&profile, db, &pattern)?;
                let total = super::db_engines::redis_db_size(&profile, db).ok();
                Ok((keys, total))
            },
            |app, (keys, total), _| {
                let db = &mut app.features.db;
                db.message = format!("匹配 {} 个键 · 最多显示 1000 个", keys.len());
                if let Some(n) = total {
                    db.message.push_str(&format!(" · 全库 {n} 个键"))
                }
                if db
                    .redis_selected
                    .as_ref()
                    .is_some_and(|k| !keys.contains(k))
                {
                    db.redis_op = 0;
                    db.redis_selected = None;
                    db.redis_kind.clear();
                    db.redis_value.clear();
                    app.features.forms.redis_value.clear();
                }
                db.redis_keys = keys;
            },
        );
    }

    fn selected_redis_profile(&self) -> Option<DbProfile> {
        let id = self.features.db.selected.as_deref()?;
        self.state
            .databases
            .iter()
            .find(|profile| profile.id == id && profile.kind == "redis")
            .cloned()
    }

    fn redis_select_db(&mut self, database: u8, cx: &mut Context<Self>) {
        if self.features.db.busy {
            return;
        }
        self.features.db.redis_delete = None;
        self.features.forms.redis_key.clear();
        self.features.forms.redis_value.clear();
        self.reset_redis_editor();
        self.features.db.redis_db = database;
        self.features.db.redis_selected = None;
        self.features.db.redis_kind.clear();
        self.features.db.redis_value.clear();
        self.features.db.redis_keys.clear();
        self.features.active_input = None;
        self.redis_load(cx);
    }

    fn redis_new_key(&mut self, cx: &mut Context<Self>) {
        self.reset_redis_editor();
        if self.features.db.busy {
            return;
        }
        self.features.db.redis_delete = None;
        self.features.db.redis_selected = None;
        self.features.db.redis_kind.clear();
        self.features.db.redis_value.clear();
        self.features.forms.redis_key.clear();
        self.features.forms.redis_value.clear();
        self.features.active_input = Some(InputId::RedisKey);
        cx.notify();
    }

    pub(super) fn redis_select_key(&mut self, key: String, cx: &mut Context<Self>) {
        let Some(profile) = self.selected_redis_profile() else {
            return;
        };
        let db = self.features.db.redis_db;
        self.features.db.redis_delete = None;
        self.run_db_task(
            "读取 Redis 值…",
            cx,
            move || {
                super::db_engines::redis_key_details(&profile, db, &key)
                    .map(|details| (key, details))
            },
            |app, (key, (kind, value, ttl)), _| {
                app.reset_redis_editor();
                app.features.db.redis_selected = Some(key);
                app.features.db.redis_kind = kind;
                app.features.db.redis_value = value.clone();
                app.features.db.redis_ttl = ttl;
                app.features.forms.redis_value = value;
                app.features.active_input = None;
            },
        );
    }

    fn redis_refresh_after_write(&mut self, key: String, cx: &mut Context<Self>) {
        let Some(profile) = self.selected_redis_profile() else {
            return;
        };
        let db = self.features.db.redis_db;
        let pattern = self.features.forms.redis_filter.clone();
        self.features.db.redis_selected = None;
        self.features.db.redis_kind.clear();
        self.features.db.redis_value.clear();
        self.features.forms.redis_key.clear();
        self.features.forms.redis_value.clear();
        self.features.db.redis_delete = None;
        self.run_db_task(
            "刷新 Redis…",
            cx,
            move || super::db_engines::redis_load_keys(&profile, db, &pattern),
            move |app, keys, cx| {
                let exists = keys.contains(&key);
                app.features.db.redis_keys = keys;
                if exists {
                    app.redis_select_key(key, cx)
                }
            },
        )
    }

    fn redis_refresh_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.features.db.redis_selected.clone() {
            self.redis_select_key(key, cx);
        }
    }

    pub(super) fn reset_redis_editor(&mut self) {
        self.features.db.redis_op = 0;
        self.features.forms.redis_first.clear();
        self.features.forms.redis_second.clear();
        self.features.forms.redis_arg.clear();
    }
    fn redis_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let items = operations(&self.features.db.redis_kind);
        let chosen = self.features.db.redis_op.min(items.len() - 1);
        let (_, op, first, second) = items[chosen];
        div()
            .flex()
            .flex_col()
            .p(px(10.))
            .gap(px(9.))
            .rounded(px(12.))
            .bg(inset_color())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(items.iter().enumerate().map(|(index, (name, _, _, _))| {
                        self.action(
                            format!("redis-op-{index}"),
                            *name,
                            index == chosen,
                            cx,
                            move |a, cx| {
                                if a.features.db.redis_op != index {
                                    a.features.db.redis_op = index;
                                    a.features.forms.redis_first.clear();
                                    a.features.forms.redis_second.clear();
                                    cx.notify()
                                }
                            },
                        )
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(op.is_empty(), |s| {
                        s.child(div().flex_1().min_w(px(0.)).child(self.input_box(
                            InputId::RedisArg,
                            "不含键名，例如 EXPIRE 60 或 HSET name Alice",
                            cx,
                        )))
                    })
                    .when(!op.is_empty(), |s| {
                        s.child(
                            div()
                                .font_family(MONO)
                                .text_size(px(12.))
                                .text_color(accent_color())
                                .child(op),
                        )
                    })
                    .when(!first.is_empty(), |s| {
                        s.child(div().flex_1().min_w(px(0.)).child(self.input_box(
                            InputId::RedisFirst,
                            first,
                            cx,
                        )))
                    })
                    .when(!second.is_empty(), |s| {
                        s.child(div().flex_1().min_w(px(0.)).child(self.input_box(
                            InputId::RedisSecond,
                            second,
                            cx,
                        )))
                    })
                    .when(op == "PERSIST", |s| {
                        s.child(
                            div()
                                .flex_1()
                                .text_size(px(12.))
                                .child("保留当前键，取消自动过期"),
                        )
                    })
                    .child(self.action("redis-modify", "执行", true, cx, Self::apply_redis_op)),
            )
            .into_any_element()
    }
    fn apply_redis_op(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.selected_redis_profile() else {
            return;
        };
        let d = &self.features.db;
        let f = &self.features.forms;
        let key = d
            .redis_selected
            .clone()
            .unwrap_or_else(|| f.redis_key.trim().to_owned());
        let Some(action) = operations(&d.redis_kind).get(d.redis_op).copied() else {
            self.reset_redis_editor();
            cx.notify();
            return;
        };
        let arg = match build_operation(action, &f.redis_first, &f.redis_second, &f.redis_arg) {
            Ok(cmd) => cmd,
            Err(e) => {
                self.set_toast(e, cx);
                return;
            }
        };
        let db = d.redis_db;
        self.run_db_task(
            "执行中…",
            cx,
            move || super::db_engines::redis_modify(&p, db, &key, &arg),
            |app, key, cx| {
                app.reset_redis_editor();
                app.redis_refresh_after_write(key, cx);
                app.set_toast("Redis 命令已执行", cx)
            },
        )
    }
    fn redis_save_value(&mut self, cx: &mut Context<Self>) {
        if self.features.db.redis_selected.is_some() && self.features.db.redis_kind != "string" {
            self.set_toast("非字符串键请使用成员操作", cx);
            return;
        }
        let Some(profile) = self.selected_redis_profile() else {
            return;
        };
        let key = if let Some(selected) = self.features.db.redis_selected.clone() {
            selected
        } else {
            self.features.forms.redis_key.trim().to_string()
        };
        if key.is_empty() {
            self.features.db.message = "请填写键名".to_string();
            self.features.db.message_ok = false;
            cx.notify();
            return;
        }
        let value = self.features.forms.redis_value.clone();
        let previous = self
            .features
            .db
            .redis_selected
            .as_ref()
            .map(|_| self.features.db.redis_value.clone());
        let db = self.features.db.redis_db;
        self.run_db_task(
            "保存中…",
            cx,
            move || {
                super::db_engines::redis_set_string(&profile, db, &key, &value, previous.as_deref())
                    .map(|_| key)
            },
            |app, key, cx| {
                app.redis_refresh_after_write(key, cx);
                app.set_toast("已保存到 Redis", cx)
            },
        )
    }

    fn redis_delete_selected(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.selected_redis_profile() else {
            return;
        };
        let Some(key) = self.features.db.redis_selected.clone() else {
            return;
        };
        if self.features.db.redis_delete.as_ref() != Some(&key) {
            self.features.db.redis_delete = Some(key);
            self.set_toast("再次点击确认删除当前键", cx);
            return;
        }
        self.features.db.redis_delete = None;
        let db = self.features.db.redis_db;
        self.run_db_task(
            "删除中…",
            cx,
            move || super::db_engines::redis_delete_key(&profile, db, &key),
            |app, _, cx| {
                app.redis_new_key(cx);
                app.redis_load(cx);
                app.set_toast("已删除当前键", cx)
            },
        )
    }
}
