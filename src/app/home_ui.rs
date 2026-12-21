use gpui::prelude::*;
use gpui::*;
use gpui_component::dialog::{Dialog, DialogFooter};

use crate::theme::*;

use super::{GxboardApp, Route};

#[derive(Clone)]
pub(super) struct ConnectionCard {
    pub id: String,
    pub name: String,
    pub address: String,
    pub label: &'static str,
    pub engine: Option<String>,
    pub connected: bool,
    local_config: bool,
}

impl GxboardApp {
    pub(super) fn connections(&self) -> Vec<ConnectionCard> {
        let db = &self.features.db;
        let servers = &self.features.ops.detail.sessions;
        let databases = self.state.databases.iter().map(|p| ConnectionCard {
            id: p.id.clone(),
            name: p.name.clone(),
            label: super::database_ui::kind_label(&p.kind),
            address: super::database_ui::db_address(p),
            engine: Some(p.kind.clone()),
            connected: db.selected.as_ref() == Some(&p.id) && db.message_ok,
            local_config: false,
        });
        databases
            .chain(self.state.ssh_profiles.iter().map(|p| ConnectionCard {
                id: p.id.clone(),
                name: p.name.clone(),
                label: match p.kind.as_str() {
                    crate::store::SshProfile::LOCAL_CONFIG => "本机 SSH",
                    "ssh-tunnel" => "SSH 隧道",
                    "rdp" => "RDP",
                    "serial" => "串口",
                    "telnet" => "Telnet",
                    _ => "SSH",
                },
                address: p.address(),
                engine: None,
                connected: servers.contains(&p.id),
                local_config: p.is_local_config(),
            }))
            .collect()
    }

    pub(super) fn home_command(&mut self, card: &ConnectionCard, op: &str, cx: &mut Context<Self>) {
        let id = &card.id;
        let db = card.engine.is_some();
        let changed = self.state.home_selected.as_ref() != Some(id);
        if changed {
            self.state.home_selected = Some(id.clone());
            self.persist();
        }
        match op {
            "打开连接" | "新建查询" | "刷新" => {
                if op != "刷新" {
                    self.go(if db { Route::Database } else { Route::Ops }, cx)
                }
                if db {
                    if self.hold_pending(cx) {
                        return;
                    }
                    if self.features.db.selected.as_ref() != Some(id)
                        || op == "刷新"
                        || self.features.db.adding
                    {
                        self.open_database(id, op == "新建查询", cx);
                    } else if op == "新建查询" {
                        self.new_query_tab(cx);
                    } else {
                        self.remember(id.clone());
                    }
                } else {
                    self.features.ops.tab = 0;
                    self.ssh_select(id, cx);
                    if op == "刷新" || !card.connected {
                        self.connect_selected(cx)
                    } else {
                        self.features.ops.detail.files = true;
                        self.show_files(cx);
                    }
                }
            }
            "关闭连接" => {
                if db {
                    if self.features.db.selected.as_ref() == Some(id) && self.hold_pending(cx) {
                        return;
                    }
                    let state = &mut self.features.db;
                    if state.selected.as_ref() == Some(id) {
                        if let Some(cancel) = &state.cancel {
                            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        state
                            .drafts
                            .insert(id.clone(), self.features.forms.db_sql.clone());
                        state.generation += 1;
                        state.busy = false;
                        state.selected = None;
                        state.tables.clear();
                        state.result_columns.clear();
                        state.result_rows.clear();
                    }
                } else {
                    self.ssh_select(id, cx);
                    self.disconnect_selected(cx)
                }
            }
            "查看" | "删除连接" => {
                self.features.home.connection_info = Some((id.clone(), op == "删除连接"))
            }
            "编辑" => {
                if db {
                    if let Some(p) = self.state.databases.iter().find(|p| p.id == *id).cloned() {
                        self.edit_db_draft(&p, cx)
                    }
                } else {
                    self.edit_server(id, cx)
                }
            }
            "复制连接名" | "复制地址" => {
                cx.write_to_clipboard(ClipboardItem::new_string(if op == "复制地址" {
                    card.address.clone()
                } else {
                    card.name.clone()
                }));
                self.set_toast("已复制", cx)
            }
            _ => {}
        }
        cx.notify()
    }

    pub(super) fn connection_dialog_body(&self) -> super::dialogs::DialogBody {
        let (id, remove) = self.features.home.connection_info.clone().unwrap();
        let card = self.connections().into_iter().find(|p| p.id == id);
        Box::new(move |app, dialog, _, cx| match &card {
            Some(card) => app.home_info(dialog, card.clone(), remove, cx),
            None => dialog.title("连接已移除"),
        })
    }
    fn home_info(
        &self,
        dialog: Dialog,
        card: ConnectionCard,
        remove: bool,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let id = card.id.clone();
        let close = |app: &mut GxboardApp, cx: &mut Context<GxboardApp>| {
            app.features.home.connection_info = None;
            cx.notify()
        };
        dialog
            .title(if remove {
                "删除连接"
            } else {
                "连接信息"
            })
            .when(remove, |d| {
                d.description("确定删除这条连接？数据库文件和服务器数据将保留。")
            })
            .child(
                div().flex().flex_col().gap_3().children(
                    [
                        ("名称", card.name.clone()),
                        ("类型", card.label.to_string()),
                        ("地址", card.address.clone()),
                    ]
                    .into_iter()
                    .map(|(k, v)| {
                        div()
                            .flex()
                            .text_size(px(13.))
                            .child(div().w(px(64.)).flex_none().text_color(fg_muted()).child(k))
                            .child(div().flex_1().child(v))
                    }),
                ),
            )
            .footer(
                DialogFooter::new()
                    .child(self.dialog_action(
                        "cancel-info",
                        if remove { "取消" } else { "关闭" },
                        false,
                        cx,
                        close,
                    ))
                    .when(!card.local_config, |footer| {
                        footer.child(self.dialog_action(
                            "accept-info",
                            if remove { "删除" } else { "编辑" },
                            true,
                            cx,
                            move |app, cx| {
                                close(app, cx);
                                if remove {
                                    app.state.home_selected = None;
                                    if card.engine.is_some() {
                                        app.db_delete_profile(&id, cx)
                                    } else {
                                        app.ssh_select(&id, cx);
                                        app.ssh_delete(cx)
                                    }
                                } else {
                                    app.home_command(&card, "编辑", cx)
                                }
                            },
                        ))
                    }),
            )
    }
}

pub(super) fn connection_menu(
    mut menu: gpui_component::menu::PopupMenu,
    owner: &WeakEntity<GxboardApp>,
    menu_card: &ConnectionCard,
) -> gpui_component::menu::PopupMenu {
    menu = menu.min_w(px(230.)).accessibility_label("连接操作");
    for (op, glyph) in [
        ("打开连接", "plug"),
        ("关闭连接", "unplug"),
        ("查看", "info"),
        ("编辑", "pencil"),
        ("刷新", "refresh-cw"),
        ("新建查询", "file-plus"),
        ("复制连接名", "copy"),
        ("复制地址", "link"),
        ("删除连接", "trash"),
    ] {
        if op == "新建查询" && matches!(menu_card.engine.as_deref(), None | Some("redis")) {
            continue;
        }
        if menu_card.local_config && matches!(op, "编辑" | "删除连接") {
            continue;
        }
        if matches!(op, "查看" | "复制连接名" | "删除连接") {
            menu = menu.separator();
        }
        let item = menu_card.clone();
        menu = menu.item(
            super::menus::command(owner, glyph, op, move |app, cx| {
                app.home_command(&item, op, cx)
            })
            .disabled(!menu_card.connected && matches!(op, "关闭连接" | "刷新")),
        );
    }
    menu
}
