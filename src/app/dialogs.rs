use super::{GxboardApp, Overlay, Route};
use gpui::{Context, Window, px};
use gpui_component::{
    WindowExt,
    dialog::{Dialog, DialogEntrance},
};

pub(super) type DialogBody =
    Box<dyn Fn(&GxboardApp, Dialog, &Window, &mut Context<GxboardApp>) -> Dialog>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Guide,
    Palette,
    Tools,
    Account,
    Server,
    Database,
    Connection,
    Software,
    InstallPath,
    Install,
    AssistantOptions,
    Rules,
    Approval,
    Review,
    Api(&'static str),
    Monitor,
    Alerts,
    Tunnel,
}

impl GxboardApp {
    fn requested_dialog(&self) -> Option<Kind> {
        use Kind::*;
        let f = &self.features;
        let ops = &f.ops.detail;
        match &self.overlay {
            _ if f.settings.guide.is_some() => Some(Guide),
            _ if f.studio.palette => Some(Palette),
            _ if f.studio.tools_editor => Some(Tools),
            _ if f.home.account => Some(Account),
            _ if !ops.wizard_kind.is_empty() => Some(Server),
            _ if f.db.adding => Some(Database),
            _ if f.home.connection_info.is_some() => Some(Connection),
            Some(Overlay::Details { .. }) => Some(Software),
            Some(Overlay::Root) => Some(InstallPath),
            Some(Overlay::Install { .. }) => Some(Install),
            _ if self.needs_approval() => Some(Approval),
            _ if self.editing_rules() => Some(Rules),
            _ if self.showing_assistant_options() => Some(AssistantOptions),
            _ if f.studio.terminal_open => None,
            _ if self.route == Route::Test && self.reviewing_request() => Some(Review),
            _ if self.route == Route::Test && f.api.tab == 1 => f.api.workbench.dialog.map(Api),
            _ if self.route == Route::Ops => match f.ops.tab {
                4 if ops.alert_form => Some(Alerts),
                4 if ops.monitor_form => Some(Monitor),
                5 if ops.tunnel_form => Some(Tunnel),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn sync_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let requested = self.requested_dialog();
        if requested.is_some()
            && let Some(message) = self.toast.take()
        {
            window.push_notification(message, cx);
        }
        if self.dialog.map(|(kind, _)| kind) == requested {
            return;
        }
        if let Some((_, id)) = self.dialog.take() {
            window.close_dialog_by_id(id, cx);
        }
        let Some(kind) = requested else { return };
        // 只在打开时决定入场方式。后续输入和移入鼠标不重置正在播放的退场时间线。
        let entrance = if kind == Kind::Palette || window.last_input_was_keyboard() {
            DialogEntrance::None
        } else if kind == Kind::Approval {
            DialogEntrance::Fade
        } else {
            DialogEntrance::FadeSlide
        };
        let body = self.dialog_body(kind);
        let owner = cx.weak_entity();
        let id = window.open_dialog(cx, move |dialog, window, cx| {
            let Some(view) = owner.upgrade() else {
                return dialog;
            };
            let close = owner.clone();
            // 所有原生弹窗共用折页背景，运行时再取主题，深浅切换无需关闭当前表单。
            let dialog = crate::theme::dialog_surface(dialog, entrance)
                // 由每种表单校验后自行处理回车，关闭不代表批准。
                .on_ok(|_, _, _| false)
                .on_close(move |_, _, cx| {
                    let _ = close.update(cx, |app, cx| {
                        if app.requested_dialog() == Some(kind) {
                            app.dialog = None;
                            app.dismiss_dialog(kind, cx);
                        }
                    });
                });
            view.update(cx, |app, cx| {
                let active = app.requested_dialog() == Some(kind);
                let pending = if active {
                    None
                } else {
                    app.features.active_input.take()
                };
                let dialog = body(app, dialog, window, cx);
                app.features.active_input = pending;
                dialog
            })
        });
        self.dialog = Some((kind, id));
    }

    // Kit keeps calling the builder until the exit transition finishes. Capture
    // the selection here so clearing the form never replaces it with an empty dialog.
    fn dialog_body(&self, kind: Kind) -> DialogBody {
        use Kind::*;
        match kind {
            Guide => {
                let step = std::cell::Cell::new(0);
                Box::new(move |a, d, _, cx| {
                    if let Some(i) = a.features.settings.guide {
                        step.set(i);
                    }
                    a.guide(d, step.get(), cx)
                })
            }
            Palette => Box::new(|a, d, _, cx| a.palette_view(d, cx)),
            Tools => Box::new(|a, d, _, cx| a.tool_picker(d, cx)),
            Account => Box::new(|a, d, _, cx| a.account_dialog(d, cx)),
            Server => {
                let protocol = self.features.ops.detail.wizard_kind.clone();
                Box::new(move |a, d, _, cx| a.render_server_wizard(d, &protocol, cx))
            }
            Database => Box::new(|a, d, _, cx| a.render_db_wizard(d, cx)),
            Connection => self.connection_dialog_body(),
            Software => {
                let Some(Overlay::Details { id, tab }) = &self.overlay else {
                    unreachable!()
                };
                let id = id.clone();
                let tab = std::cell::Cell::new(*tab);
                Box::new(move |a, d, w, cx| {
                    if let Some(Overlay::Details { tab: current, .. }) = &a.overlay {
                        tab.set(*current);
                    }
                    let height = (w.viewport_size().height - px(180.)).clamp(px(180.), px(640.));
                    a.software_details(d, &id, tab.get(), height, cx)
                })
            }
            InstallPath => Box::new(|a, d, _, cx| a.install_settings(d, cx)),
            Install => {
                let Some(Overlay::Install { id, version }) = &self.overlay else {
                    unreachable!()
                };
                let (id, version) = (id.clone(), version.clone());
                Box::new(move |a, d, _, cx| a.install_review(d, &id, &version, cx))
            }
            AssistantOptions => Box::new(|a, d, _, cx| a.assistant_options(d, cx)),
            Rules => self.rules_dialog_body(),
            Approval => self.approval_dialog_body(),
            Review => self.review_dialog_body(),
            Api(label) => Box::new(move |a, d, _, cx| a.api_dialog(d, label, cx)),
            Monitor => Box::new(|a, d, _, cx| a.monitor_form(d, cx)),
            Alerts => Box::new(|a, d, _, cx| a.alert_form(d, cx)),
            Tunnel => Box::new(|a, d, _, cx| a.tunnel_form(d, cx)),
        }
    }

    fn dismiss_dialog(&mut self, kind: Kind, cx: &mut Context<Self>) {
        use Kind::*;
        match kind {
            Guide => self.features.settings.guide = None,
            Palette => self.features.studio.palette = false,
            Tools => self.features.studio.tools_editor = false,
            Account => self.close_profile(cx),
            Server => self.close_server_wizard(cx),
            Database => self.db_cancel_draft(cx),
            Connection => self.features.home.connection_info = None,
            Software | InstallPath | Install => self.close_overlay(cx),
            AssistantOptions | Rules => self.close_assistant_dialog(),
            Approval => self.approve_batch(false, cx),
            Review => self.close_request_review(),
            Api(_) => self.features.api.workbench.dialog = None,
            Monitor => self.features.ops.detail.monitor_form = false,
            Alerts => {
                self.features.ops.detail.alert_form = false;
                self.features.forms.alert_url.clear();
            }
            Tunnel => {
                self.features.ops.detail.tunnel_form = false;
                self.features.forms.tunnel_token.clear();
            }
        }
        cx.notify();
    }
}
