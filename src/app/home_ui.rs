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
    pub connected: bool,
    local_config: bool,
}

impl GxboardApp {
    pub(super) fn connections(&self) -> Vec<ConnectionCard> {
        let servers = &self.features.ops.detail.sessions;
        self.state
            .ssh_profiles
            .iter()
            .map(|p| ConnectionCard {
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
                connected: servers.contains(&p.id),
                local_config: p.is_local_config(),
            })
            .collect()
    }

    pub(super) fn home_command(&mut self, card: &ConnectionCard, op: &str, cx: &mut Context<Self>) {
        let id = &card.id;
        let changed = self.state.home_selected.as_ref() != Some(id);
        if changed {
            self.state.home_selected = Some(id.clone());
            self.persist();
        }
        match op {
            "打开连接" | "刷新" => {
                if op != "刷新" {
                    self.go(Route::Ops, cx);
                }
                self.features.ops.tab = 0;
                self.ssh_select(id, cx);
                if op == "刷新" || !card.connected {
                    self.connect_selected(cx)
                }
            }
            "关闭连接" => {
                self.ssh_select(id, cx);
                self.disconnect_selected(cx)
            }
            "查看" | "删除连接" => {
                self.features.home.connection_info = Some((id.clone(), op == "删除连接"))
            }
            "编辑" => self.edit_server(id, cx),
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
                d.description(if self.state.tcp_settings.iter().any(|p| {
                    matches!(&p.target, crate::projects::Target::Ssh { id: owner, .. } if owner == &id)
                }) {
                    "此连接的本地端口设置将一并清除。服务器上的进程和源码将保留。"
                } else {
                    "确定删除这条连接？服务器数据将保留。"
                })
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
                    ).icon(super::menus::icon("x")))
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
                                    app.ssh_select(&id, cx);
                                    app.ssh_delete(cx)
                                } else {
                                    app.home_command(&card, "编辑", cx)
                                }
                            },
                        ).icon(super::menus::icon(if remove { "trash" } else { "pencil" })))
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
        ("复制连接名", "copy"),
        ("复制地址", "link"),
        ("删除连接", "trash"),
    ] {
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
