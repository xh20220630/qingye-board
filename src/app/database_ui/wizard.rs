use super::*;
use crate::app::Route;
use crate::store::{ConnectionMode, DbTransport, SshProfile};
use gpui_component::dialog::{Dialog, DialogFooter};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::{
    Disableable, Sizable, button::ButtonVariants, checkbox::Checkbox, radio::Radio,
};

#[derive(Default)]
pub(in crate::app) struct Wizard {
    pub(super) highlight: Option<String>,
    pub(super) collapsed: bool,
    pub(in crate::app) columns: std::collections::HashMap<String, Vec<(String, String)>>,
    pub(in crate::app) ai_drafts: std::collections::HashSet<String>,
    pub(in crate::app) confirm: Option<(String, String, bool)>,
    remote_hint: Option<String>,
    remote_matches: Vec<String>,
    step_two: bool,
    uri: bool,
    sqlite_mode: usize,
    save_password: bool,
    pub(in crate::app) report: Option<Result<String, String>>,
    details: bool,
    testing: bool,
    request: u64,
    tab: &'static str,
    mode: ConnectionMode,
}

impl Wizard {
    pub(in crate::app) fn invalidate(&mut self) {
        self.request = self.request.wrapping_add(1);
        self.report = None;
        self.testing = false;
        self.details = false
    }
}
fn default_profile(kind: &str) -> DbProfile {
    let user = match kind {
        "mysql" | "mariadb" => "root",
        "postgres" => "postgres",
        "oracle" => "system",
        "sqlserver" => "sa",
        _ => "",
    };
    DbProfile {
        kind: kind.to_owned(),
        name: kind_label(kind).to_owned(),
        host: if kind == "sqlite" {
            String::new()
        } else {
            "127.0.0.1".into()
        },
        port: default_port(kind).to_owned(),
        username: user.into(),
        password: if matches!(kind, "mysql" | "mariadb") {
            "root".into()
        } else {
            String::new()
        },
        database: if kind == "redis" {
            "0".into()
        } else {
            String::new()
        },
        ..Default::default()
    }
}

fn same_ssh_server(p: &DbProfile, server: &SshProfile) -> bool {
    let t = &p.transport;
    let port = if server.port.is_empty() {
        "22"
    } else {
        server.port.as_str()
    };
    t.mode == ConnectionMode::Ssh
        && t.host.eq_ignore_ascii_case(&server.host)
        && t.port == port
        && t.user == server.username
        && t.jump == server.options.get("jump").map_or("", String::as_str)
}

fn matching_databases(
    profiles: &[DbProfile],
    server: &SshProfile,
    target: &DbProfile,
) -> Vec<String> {
    profiles
        .iter()
        .filter(|p| {
            same_ssh_server(p, server)
                && p.kind == target.kind
                && !p.host.is_empty()
                && p.host == target.host
                && p.port == target.port
        })
        .map(|p| p.id.clone())
        .collect()
}

impl GxboardApp {
    pub(in crate::app) fn server_database_button(
        &self,
        server: &SshProfile,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let server_id = server.id.clone();
        let saved = self
            .state
            .databases
            .iter()
            .filter(|p| same_ssh_server(p, server))
            .map(|p| {
                (
                    p.id.clone(),
                    format!("{}  ·  {}:{}", p.name, p.host, p.port),
                )
            })
            .collect::<Vec<_>>();
        crate::app::command_button("server-database", false)
            .ghost()
            .accessibility_label("连接服务器上的数据库")
            .gap_1()
            .child(crate::app::kit_icon("database", 15., fg_secondary()))
            .child("数据库")
            .child(crate::app::kit_icon("chevron-down", 13., fg_secondary()))
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.min_w(px(218.)).accessibility_label("服务器数据库");
                if !saved.is_empty() {
                    menu = menu.label("已保存的连接");
                    for (id, title) in &saved {
                        let id = id.clone();
                        let owner = owner.clone();
                        menu = menu.item(
                            PopupMenuItem::new(title.clone())
                                .icon(crate::app::menus::icon("database"))
                                .on_click(move |_, _, cx| {
                                    let _ =
                                        owner.update(cx, |a, cx| a.open_saved_remote_db(&id, cx));
                                }),
                        );
                    }
                    menu = menu.separator();
                }
                menu = menu.label("通过 SSH 新建连接");
                for &(kind, title) in DB_KINDS.iter().filter(|(k, _)| *k != "sqlite") {
                    let id = server_id.clone();
                    menu = menu.item(crate::app::menus::command(
                        &owner,
                        "plus",
                        title,
                        move |a, cx| {
                            a.remote_db_draft(&id, kind, None, cx);
                        },
                    ));
                }
                menu
            })
    }

    fn open_saved_remote_db(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.hold_pending(cx) || !self.state.databases.iter().any(|p| p.id == id) {
            return;
        }
        if self.features.db.adding {
            self.db_cancel_draft(cx);
        }
        self.go(Route::Database, cx);
        self.db_select(id, cx)
    }

    pub(in crate::app) fn remote_db_draft(
        &mut self,
        server_id: &str,
        kind: &str,
        container: Option<(&str, endpoint::Endpoint)>,
        cx: &mut Context<Self>,
    ) {
        if self.hold_pending(cx) || self.features.db.adding {
            return;
        }
        let Some(server) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| p.id == server_id && matches!(p.kind.as_str(), "" | "ssh"))
        else {
            return;
        };
        let mut profile = default_profile(kind);
        profile.password.clear();
        profile.transport = DbTransport {
            mode: ConnectionMode::Ssh,
            host: server.host.clone(),
            port: if server.port.is_empty() {
                "22".into()
            } else {
                server.port.clone()
            },
            user: server.username.clone(),
            password: server.password.clone(),
            identity: server.identity_file.clone(),
            jump: server.options.get("jump").cloned().unwrap_or_default(),
            ..Default::default()
        };
        let mut matches = Vec::new();
        let hint = if let Some((name, target)) = container {
            profile.name = format!("{} · {name}", server.name);
            profile.host = target.host;
            profile.port = target.port;
            matches = matching_databases(&self.state.databases, server, &profile);
            if let [id] = matches.as_slice() {
                self.open_saved_remote_db(id, cx);
                return;
            }
            format!("SSH · {}  /  {name}    {}", server.name, target.hint)
        } else {
            profile.name = format!("{} · {}", server.name, kind_label(kind));
            format!(
                "SSH · {}    数据库地址以服务器为准，请填写数据库账号和密码",
                server.name
            )
        };
        self.features.db.editing_id = None;
        self.features.forms.db_uri.clear();
        self.load_db_draft(&profile, cx);
        self.features.db.wizard.remote_hint = Some(hint);
        self.features.db.wizard.remote_matches = matches;
        self.features.active_input = Some(if profile.host.is_empty() {
            InputId::DbHost
        } else {
            InputId::DbPassword
        });
    }
}

fn parse_uri(raw: &str) -> Result<DbProfile, String> {
    let raw = raw.trim();
    if let Some(path) = raw.strip_prefix("sqlite:") {
        let path = path
            .strip_prefix("///")
            .or_else(|| path.strip_prefix("//"))
            .unwrap_or(path);
        if path.is_empty() {
            return Err("请选择 SQLite 文件".into());
        }
        let mut p = default_profile("sqlite");
        p.path = path.into();
        p.name = path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("SQLite")
            .to_owned();
        return Ok(p);
    }
    let url = url::Url::parse(raw)
        .map_err(|_| "无法解析 URI，请使用 mysql://user:pass@host:3306/db 这类格式")?;
    let kind = match url.scheme() {
        "postgresql" | "postgres" => "postgres",
        "mssql" | "sqlserver" => "sqlserver",
        "mongo" | "mongodb" => "mongodb",
        "mysql" | "mariadb" | "oracle" | "redis" => url.scheme(),
        _ => return Err("无法识别 URI 的数据库类型".into()),
    };
    let mut p = default_profile(kind);
    let decode = |s: &str| {
        percent_encoding::percent_decode_str(s)
            .decode_utf8()
            .map(|s| s.into_owned())
            .map_err(|e| e.to_string())
    };
    p.host = url.host_str().ok_or("请填写主机")?.into();
    p.name = format!("{} {}", p.name, p.host);
    if let Some(port) = url.port() {
        p.port = port.to_string()
    }
    if !url.username().is_empty() {
        p.username = decode(url.username())?
    }
    p.password = decode(url.password().unwrap_or_default())?;
    let db = decode(url.path().trim_start_matches('/'))?;
    if !db.is_empty() {
        p.database = db
    }
    Ok(p)
}

fn server_icon(kind: &str, size: f32) -> AnyElement {
    let (color, symbol) = match kind {
        "ssh-tunnel" => (0x0d9488, "git-fork"),
        "rdp" => (0x2563eb, "monitor"),
        "telnet" => (0xca8a04, "square-terminal"),
        "serial" => (0x7c3aed, "cpu"),
        _ => (0x16a34a, "square-terminal"),
    };
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(size * 0.22))
        .bg(rgb(color))
        .flex()
        .items_center()
        .justify_center()
        .child(super::super::kit_icon(
            symbol,
            if size > 20. { 16. } else { 13. },
            rgb(0xffffff),
        ))
        .into_any_element()
}

fn matches_filter(kind: &str, query: &str) -> bool {
    kind_label(kind).to_lowercase().contains(query)
}

impl GxboardApp {
    pub(in crate::app) fn db_new_draft(&mut self, cx: &mut Context<Self>) {
        self.features.issues.clear();
        self.features.db.wizard.report = None;
        if self.hold_pending(cx) {
            return;
        }
        self.features.db.kind = "mysql".into();
        self.features.db.adding = true;
        self.features.db.editing_id = None;
        let f = &mut self.features.forms;
        f.db_kind_search.clear();
        f.db_uri.clear();
        f.db_password.clear();
        let wizard = &mut self.features.db.wizard;
        wizard.remote_hint = None;
        wizard.remote_matches.clear();
        wizard.step_two = false;
        wizard.uri = false;
        wizard.testing = false;
        wizard.request += 1;
        self.features.active_input = None;
        cx.notify()
    }

    pub(in crate::app) fn db_cancel_draft(&mut self, cx: &mut Context<Self>) {
        self.features.db.wizard.remote_hint = None;
        self.features.db.wizard.remote_matches.clear();
        self.features.db.adding = false;
        self.features.db.editing_id = None;
        self.features.db.wizard.request += 1;
        self.features.forms.db_uri.clear();
        self.features.forms.db_password.clear();
        self.features.forms.db_proxy_password.clear();
        self.features.forms.db_jump_password.clear();
        self.features.active_input = None;
        cx.notify()
    }

    fn wizard_kind(&self) -> Option<&'static str> {
        let query = self.features.forms.db_kind_search.trim().to_lowercase();
        let mut matches = DB_KINDS
            .iter()
            .chain(SERVER_KINDS)
            .map(|(id, _)| *id)
            .filter(|id| matches_filter(id, &query));
        matches
            .clone()
            .find(|id| *id == self.features.db.kind)
            .or_else(|| matches.next())
    }

    fn remember_kind(&mut self, kind: &str) {
        let recent = &mut self.state.recent_connections;
        recent.retain(|id| id != kind);
        recent.insert(0, kind.into());
        recent.truncate(8);
        self.persist()
    }

    pub(in crate::app) fn db_next_kind(&mut self, cx: &mut Context<Self>) {
        let Some(kind) = self.wizard_kind() else {
            return;
        };
        self.remember_kind(kind);
        if SERVER_KINDS.iter().any(|(id, _)| *id == kind) {
            self.db_cancel_draft(cx);
            self.new_server_wizard(kind, cx);
        } else {
            self.load_db_draft(&default_profile(kind), cx);
        }
    }

    pub(in crate::app) fn db_parse_uri(&mut self, cx: &mut Context<Self>) {
        match parse_uri(&self.features.forms.db_uri) {
            Ok(p) => {
                self.features.db.wizard.uri = false;
                self.features.forms.db_uri.clear();
                self.remember_kind(&p.kind);
                self.load_db_draft(&p, cx);
            }
            Err(e) => self.set_toast(e, cx),
        }
    }

    fn load_db_draft(&mut self, p: &DbProfile, cx: &mut Context<Self>) {
        self.features.issues.clear();
        self.features.db.wizard.report = None;
        let f = &mut self.features.forms;
        let t = &p.transport;
        let ssh = t.mode == ConnectionMode::Ssh;
        let http = t.mode == ConnectionMode::Http;
        f.db_jump_proxy = if ssh { t.jump.clone() } else { String::new() };
        f.db_jump = if ssh { t.host.clone() } else { String::new() };
        f.db_jump_port = if ssh { t.port.clone() } else { "22".into() };
        f.db_jump_user = if ssh { t.user.clone() } else { "root".into() };
        f.db_jump_key = if ssh {
            t.identity.clone()
        } else {
            String::new()
        };
        f.db_proxy = if http { t.host.clone() } else { String::new() };
        f.db_proxy_port = if http { t.port.clone() } else { "8080".into() };
        f.db_proxy_user = if http { t.user.clone() } else { String::new() };
        f.db_proxy_password = if t.mode == ConnectionMode::Http {
            t.password.clone()
        } else {
            String::new()
        };
        f.db_jump_password = if ssh {
            t.password.clone()
        } else {
            String::new()
        };
        f.db_cert = t.certificate.clone();
        f.db_ca = t.ca.clone();
        f.db_cert_key = if t.mode == ConnectionMode::Tls {
            t.identity.clone()
        } else {
            String::new()
        };
        f.db_name = p.name.clone();
        f.db_host = p.host.clone();
        f.db_port = p.port.clone();
        f.db_user = p.username.clone();
        f.db_password = p.password.clone();
        f.db_database = p.database.clone();
        f.db_path = p.path.clone();
        self.features.db.kind = p.kind.clone();
        self.features.db.adding = true;
        let w = &mut self.features.db.wizard;
        w.remote_hint = None;
        w.remote_matches.clear();
        w.step_two = true;
        w.sqlite_mode = 0;
        w.testing = false;
        w.request += 1;
        w.save_password = true;
        w.tab = "常规";
        w.mode = t.mode;
        self.features.active_input = None;
        cx.notify()
    }

    pub(in crate::app) fn edit_db_draft(&mut self, p: &DbProfile, cx: &mut Context<Self>) {
        if self.hold_pending(cx) {
            return;
        }
        self.features.db.editing_id = Some(p.id.clone());
        self.load_db_draft(p, cx)
    }

    pub(in crate::app) fn db_edit_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.selected_db_profile().cloned() {
            self.edit_db_draft(&p, cx)
        }
    }

    fn kind_card(&self, kind: &'static str, recent: bool, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.wizard_kind() == Some(kind);
        let server = SERVER_KINDS.iter().any(|(id, _)| *id == kind);
        let size = if recent { 20. } else { 30. };
        let icon_view = if server {
            server_icon(kind, size)
        } else {
            engine_icon(kind, size)
        };
        div()
            .id(format!("kind-{kind}-{recent}"))
            .flex()
            .items_center()
            .flex_none()
            .when(!recent, |s| s.w(px(if server { 124. } else { 158.25 })))
            .h(px(if recent { 34. } else { 54. }))
            .px(px(if server && !recent { 7. } else { 10. }))
            .gap(px(if recent {
                7.
            } else if server {
                6.
            } else {
                9.
            }))
            .font_weight(WEIGHT_MEDIUM)
            .text_size(px(if recent { 12. } else { 12.5 }))
            .rounded(px(if recent { 8. } else { 10. }))
            .border_1()
            .border_color(if selected { accent_color() } else { border() })
            .bg(if selected {
                primary_soft()
            } else {
                surface_color()
            })
            .cursor_pointer()
            .hover(|s| s.bg(inset_color()).border_color(primary_ring()))
            .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                app.features.db.kind = kind.into();
                if e.click_count() > 1 {
                    app.db_next_kind(cx)
                } else {
                    cx.notify()
                }
            }))
            .child(icon_view)
            .child(div().when(!recent, |s| s.flex_1()).child(kind_label(kind)))
            .when(selected, |s| {
                s.child(
                    div()
                        .size(px(14.))
                        .flex_none()
                        .rounded_full()
                        .bg(accent_color())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(super::super::kit_icon("check", 11., on_accent())),
                )
            })
            .into_any_element()
    }

    fn wizard_choices(&self, cx: &mut Context<Self>) -> AnyElement {
        let query = self.features.forms.db_kind_search.trim().to_lowercase();
        let mut pane = div().flex().flex_col().px(px(2.)).child(self.input_box(
            InputId::DbKindSearch,
            "搜索连接类型，如 MySQL、SSH",
            cx,
        ));
        let recent = self
            .state
            .recent_connections
            .iter()
            .filter_map(|id| {
                DB_KINDS
                    .iter()
                    .chain(SERVER_KINDS)
                    .find(|(kind, _)| *kind == id.as_str())
                    .copied()
            })
            .take(8)
            .collect::<Vec<_>>();
        for (name, options) in [
            ("最近使用", recent.as_slice()),
            ("数据库", DB_KINDS),
            ("服务器", SERVER_KINDS),
        ] {
            let recent = name == "最近使用";
            if recent && !query.is_empty() {
                continue;
            }
            let cards = options
                .iter()
                .filter(|(id, _)| matches_filter(id, &query))
                .map(|(id, _)| self.kind_card(id, recent, cx))
                .collect::<Vec<_>>();
            if cards.is_empty() {
                continue;
            }
            pane = pane
                .child(
                    div()
                        .mt(px(if name == "服务器" { 19. } else { 18. }))
                        .mb(px(9.))
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .font_weight(WEIGHT_SEMIBOLD)
                        .child(name),
                )
                .child(
                    div()
                        .flex()
                        .w_full()
                        .when(name != "服务器", |s| s.flex_wrap())
                        .gap(px(if name == "服务器" { 10. } else { 9. }))
                        .children(cards),
                );
        }
        pane.when(self.wizard_kind().is_none(), |s| {
            s.child(
                div()
                    .flex()
                    .justify_center()
                    .py(px(52.))
                    .text_color(fg_secondary())
                    .child("未找到匹配的连接类型"),
            )
        })
        .when(self.features.db.wizard.uri, |s| {
            s.child(
                div()
                    .mt(px(12.))
                    .flex()
                    .gap(px(8.))
                    .items_center()
                    .child(div().flex_1().min_w(px(0.)).child(self.input_box(
                        InputId::DbUri,
                        "mysql://root:root@127.0.0.1:3306/db  或 redis://:pass@127.0.0.1:6379/0",
                        cx,
                    )))
                    .child(self.action("db-parse", "解析", true, cx, Self::db_parse_uri)),
            )
        })
        .into_any_element()
    }

    pub(in crate::app) fn render_db_wizard(
        &self,
        dialog: Dialog,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let db = &self.features.db;
        let w = &db.wizard;
        let edit = db.editing_id.is_some();

        let mysql = matches!(db.kind.as_str(), "mysql" | "mariadb");
        let title = if !w.step_two {
            "新建连接".to_owned()
        } else if edit && !mysql {
            "编辑连接".to_owned()
        } else {
            format!(
                "{} {} 连接",
                if edit { "编辑" } else { "新建" },
                kind_label(&db.kind)
            )
        };
        let width = if !w.step_two {
            712.
        } else if mysql {
            640.
        } else {
            560.
        };
        let body = if w.step_two {
            self.wizard_form(cx)
        } else {
            self.wizard_choices(cx)
        };
        let first = if w.step_two {
            self.dialog_action(
                "db-test",
                if w.testing {
                    "测试中…"
                } else {
                    "测试连接"
                },
                false,
                cx,
                Self::db_test_draft,
            )
            .disabled(w.testing)
        } else {
            self.dialog_action("db-uri", "", false, cx, |app, cx| {
                let w = &mut app.features.db.wizard;
                w.uri = !w.uri;
                app.features.active_input = w.uri.then_some(InputId::DbUri);
                cx.notify()
            })
            .ghost()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(super::super::kit_icon("link-2", 15., fg_color()))
                    .child("通过 URI 新建"),
            )
        };
        let footer = DialogFooter::new()
            .child(first)
            .child(div().flex_1())
            .when(w.step_two && !edit && w.remote_hint.is_none(), |s| {
                s.child(
                    self.dialog_action("db-prev", "上一步", false, cx, |app, cx| {
                        app.features.db.wizard.step_two = false;
                        app.features.db.wizard.request += 1;
                        app.features.db.wizard.testing = false;
                        app.features.forms.db_password.clear();
                        cx.notify()
                    }),
                )
            })
            .child(self.dialog_action("db-cancel", "取消", false, cx, Self::db_cancel_draft))
            .child(if w.step_two {
                self.dialog_action(
                    "db-save",
                    if w.remote_hint.is_some() {
                        "保存并连接"
                    } else {
                        "保存"
                    },
                    true,
                    cx,
                    Self::db_save_draft,
                )
            } else {
                self.dialog_action("db-next", "下一步", true, cx, Self::db_next_kind)
                    .disabled(self.wizard_kind().is_none())
            });
        dialog
            .title(title)
            .w(px(width))
            .child(body)
            .when_some(w.report.as_ref(), |s, r| match r {
                Ok(v) => s.child(
                    div()
                        .py_2()
                        .text_size(px(14.))
                        .text_color(success_text_color())
                        .child(format!("✓ {v}")),
                ),
                Err(e) => s
                    .child(
                        crate::app::feedback::notice(
                            true,
                            "连接失败",
                            crate::app::feedback::connection_hint(e),
                        )
                        .child(self.dialog_action(
                            "db-test-info",
                            if w.details {
                                "收起详情"
                            } else {
                                "技术详情"
                            },
                            false,
                            cx,
                            |a, cx| {
                                a.features.db.wizard.details ^= true;
                                cx.notify()
                            },
                        )),
                    )
                    .when(w.details, |s| {
                        s.child(
                            div()
                                .id("db-error")
                                .max_h(px(88.))
                                .overflow_y_scroll()
                                .p_2()
                                .text_size(px(13.))
                                .font_family(MONO)
                                .child(e.clone()),
                        )
                    }),
            })
            .footer(footer)
    }

    fn transport_options(&self, cx: &mut Context<Self>) -> Div {
        let w = &self.features.db.wizard;
        let (mode, title, explain) = match w.tab {
            "SSL" => (
                ConnectionMode::Tls,
                "使用 SSL / TLS 直连",
                "校验证书链和数据库主机名。开启后关闭 SSH 与 HTTP 隧道。",
            ),
            "HTTP" => (
                ConnectionMode::Http,
                "使用 HTTP CONNECT 代理",
                "仅适用于可信网络。代理认证与数据库流量未经 TLS 加密。开启后关闭 SSL 与 SSH。",
            ),
            _ => (
                ConnectionMode::Ssh,
                "使用 SSH 隧道",
                "通过跳板机访问常规页中的数据库。请先核对主机指纹，支持私钥、SSH Agent 和密码。",
            ),
        };
        let enabled = w.mode == mode;
        let mut fields = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .mt(px(16.))
            .when(!enabled, |s| s.opacity(0.55));
        let entries: &[(InputId, &str, &str, Option<InputId>, bool)] = match mode {
            ConnectionMode::Tls => &[
                (InputId::DbCa, "CA 证书", "可选，PEM 或 DER", None, true),
                (
                    InputId::DbCert,
                    "客户端证书",
                    "可选，客户端证书",
                    None,
                    true,
                ),
                (
                    InputId::DbCertKey,
                    "客户端私钥",
                    "与客户端证书配对",
                    None,
                    true,
                ),
            ],
            ConnectionMode::Http => &[
                (
                    InputId::DbProxy,
                    "代理主机",
                    "proxy.example.com",
                    Some(InputId::DbProxyPort),
                    false,
                ),
                (
                    InputId::DbProxyUser,
                    "用户名",
                    "可选，Basic 认证",
                    None,
                    false,
                ),
                (
                    InputId::DbProxyPassword,
                    "代理密码",
                    "随连接保存",
                    None,
                    false,
                ),
            ],
            _ => &[
                (
                    InputId::DbJump,
                    "主机",
                    "SSH 服务器 IP 或域名",
                    Some(InputId::DbJumpPort),
                    false,
                ),
                (InputId::DbJumpUser, "用户名", "root", None, false),
                (
                    InputId::DbJumpProxy,
                    "前置跳板机",
                    "可选，user@host:port",
                    None,
                    false,
                ),
                (
                    InputId::DbJumpKey,
                    "私钥",
                    "留空使用 SSH Agent 或默认私钥",
                    None,
                    true,
                ),
                (
                    InputId::DbJumpPassword,
                    "密码或口令",
                    "留空使用密钥或 SSH Agent",
                    None,
                    false,
                ),
            ],
        };
        for &(id, label, hint, extra, file) in entries {
            fields = fields.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().w(px(88.)).text_right().child(label))
                    .child(
                        div()
                            .min_w(px(0.))
                            .flex_1()
                            .child(self.input_box_enabled(id, hint, enabled, cx)),
                    )
                    .when_some(extra, |s, port| {
                        s.child(":").child(
                            div()
                                .w(px(80.))
                                .child(self.input_box_enabled(port, "端口", enabled, cx)),
                        )
                    })
                    .when(file, |s| {
                        s.child(
                            self.action(
                                format!("db-browse-{id:?}"),
                                "选择",
                                false,
                                cx,
                                move |app, cx| {
                                    app.open_file(cx, move |app, path, _| {
                                        app.features.db.wizard.invalidate();
                                        app.features.issues.retain(|v| v.0 != id);
                                        *app.input_value_mut(id) = path.display().to_string();
                                    })
                                },
                            )
                            .disabled(!enabled),
                        )
                    }),
            );
        }
        div()
            .min_h(px(264.))
            .child(
                div()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(border())
                    .bg(inset_color())
                    .px(px(16.))
                    .py(px(14.))
                    .child(
                        Checkbox::new("transport-enabled")
                            .label(title)
                            .checked(enabled)
                            .on_click(cx.listener(move |app, checked: &bool, _, cx| {
                                app.features.db.wizard.invalidate();
                                app.features.issues.clear();
                                app.features.db.wizard.mode = if *checked {
                                    mode
                                } else {
                                    ConnectionMode::Direct
                                };
                                cx.notify()
                            })),
                    )
                    .child(
                        div()
                            .pl(px(24.))
                            .mt(px(5.))
                            .text_size(px(12.))
                            .text_color(fg_secondary())
                            .child(explain),
                    ),
            )
            .child(fields)
    }

    fn draft_transport(&self) -> DbTransport {
        let f = &self.features.forms;
        let mode = self.features.db.wizard.mode;
        match mode {
            ConnectionMode::Direct => Default::default(),
            ConnectionMode::Tls => DbTransport {
                mode,
                ca: f.db_ca.trim().into(),
                certificate: f.db_cert.trim().into(),
                identity: f.db_cert_key.trim().into(),
                ..Default::default()
            },
            ConnectionMode::Ssh => DbTransport {
                mode,
                jump: f.db_jump_proxy.trim().into(),
                host: f.db_jump.trim().into(),
                port: f.db_jump_port.trim().into(),
                user: f.db_jump_user.trim().into(),
                identity: f.db_jump_key.trim().into(),
                password: f.db_jump_password.clone(),
                ..Default::default()
            },
            ConnectionMode::Http => DbTransport {
                mode,
                host: f.db_proxy.trim().into(),
                port: f.db_proxy_port.trim().into(),
                user: f.db_proxy_user.trim().into(),
                password: f.db_proxy_password.clone(),
                ..Default::default()
            },
        }
    }

    fn wizard_form(&self, cx: &mut Context<Self>) -> AnyElement {
        let db = &self.features.db;
        let w = &db.wizard;
        let f = &self.features.forms;
        let mysql = matches!(db.kind.as_str(), "mysql" | "mariadb");
        let sqlite = db.kind == "sqlite";
        let redis = db.kind == "redis";
        let oracle = db.kind == "oracle";
        let mut pane = div()
            .flex()
            .flex_col()
            .pt(px(8.))
            .text_size(px(13.))
            .when_some(w.remote_hint.as_ref(), |pane, hint| {
                pane.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .mb_2()
                        .text_size(px(12.))
                        .text_color(fg_secondary())
                        .child(super::super::kit_icon("server", 15., fg_secondary()).flex_none())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(if w.mode == ConnectionMode::Ssh {
                                    hint.clone()
                                } else {
                                    "SSH 隧道已关闭，请核对直连地址".into()
                                }),
                        ),
                )
            });
        if !w.remote_matches.is_empty() && w.tab == "常规" {
            let saved = self
                .state
                .databases
                .iter()
                .filter(|p| w.remote_matches.contains(&p.id));
            pane = pane.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .mb_2()
                    .child("使用已保存的账号")
                    .children(saved.map(|p| {
                        let id = p.id.clone();
                        let title = [p.name.as_str(), p.username.as_str(), p.database.as_str()]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ");
                        self.action(format!("reuse-db-{id}"), title, false, cx, move |a, cx| {
                            a.open_saved_remote_db(&id, cx)
                        })
                    })),
            );
        }
        let short = self.features.panes.short;
        if mysql {
            pane = pane.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .py(px(if short { 5. } else { 14. }))
                    .px(px(16.))
                    .rounded(px(12.))
                    .bg(inset_color())
                    .border_1()
                    .border_color(border())
                    .mb(px(if short { 6. } else { 14. }))
                    .child(engine_icon(&db.kind, if short { 20. } else { 32. }))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .when(short, |s| s.items_center().gap_2())
                            .when(!short, |s| s.flex_col())
                            .child(
                                div()
                                    .font_weight(WEIGHT_SEMIBOLD)
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(f.db_name.clone()),
                            )
                            .child(
                                div()
                                    .font_family(MONO)
                                    .text_size(px(12.))
                                    .text_color(fg_secondary())
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(format!("{}:{}", f.db_host, f.db_port)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .py(px(4.))
                            .px(px(10.))
                            .rounded(px(7.))
                            .bg(primary_soft())
                            .text_color(accent_color())
                            .child(match w.mode {
                                ConnectionMode::Direct => "直接连接",
                                ConnectionMode::Http => "HTTP CONNECT",
                                ConnectionMode::Tls => "SSL / TLS",
                                ConnectionMode::Ssh => "SSH 隧道",
                            }),
                    ),
            );
        }
        if !sqlite {
            let tabs = if mysql {
                &["常规", "SSL", "SSH", "HTTP"][..]
            } else {
                &["常规", "SSH"][..]
            };
            let current = tabs.iter().position(|t| *t == w.tab).unwrap_or(0);
            pane = pane.child(
                crate::app::tabs(
                    "db-connection-tabs",
                    current,
                    tabs.iter().copied(),
                    cx,
                    move |a, i, _| a.features.db.wizard.tab = tabs[i],
                )
                .mb(px(10.)),
            );
            if w.tab != "常规" {
                return pane.child(self.transport_options(cx)).into_any_element();
            }
        }
        let row = |label: &'static str, control: AnyElement| {
            div()
                .flex()
                .items_center()
                .w_full()
                .gap(px(10.))
                .child(
                    div()
                        .w(px(if sqlite { 82. } else { 78. }))
                        .flex_none()
                        .text_right()
                        .child(label),
                )
                .child(div().flex_1().min_w(px(0.)).child(control))
        };
        let mut form = div()
            .flex()
            .flex_col()
            .gap(px(if short {
                10.
            } else if sqlite {
                20.
            } else {
                14.
            }))
            .pt(px(6.))
            .pb(px(8.))
            .px(px(2.))
            .when(!sqlite && !short, |s| s.min_h(px(264.)))
            .child(row(
                "名称 *",
                self.input_box(InputId::DbName, "本地显示名称，保存时必填", cx),
            ));
        if sqlite {
            let radios = div().flex().flex_col().gap(px(8.)).children(
                ["现有的数据库文件", "新建 SQLite 3", "新建 SQLite 2"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, label)| {
                        Radio::new(format!("sqlite-mode-{i}"))
                            .checked(w.sqlite_mode == i)
                            .label(label)
                            .small()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.features.db.wizard.sqlite_mode = i;
                                cx.notify()
                            }))
                    }),
            );
            form = form
                .child(row("类型", radios.into_any_element()))
                .child(row(
                    "数据库文件",
                    div()
                        .flex()
                        .gap(px(8.))
                        .items_center()
                        .child(div().flex_1().min_w(px(0.)).child(self.input_box(
                            InputId::DbPath,
                            r"D:\data\app.db",
                            cx,
                        )))
                        .child(self.action("sqlite-file", "...", false, cx, Self::choose_db_file))
                        .into_any_element(),
                ));
        } else {
            form = form.child(row(
                "主机 *",
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().flex_1().min_w(px(0.)).child(self.input_box(
                        InputId::DbHost,
                        "数据库地址，例如 127.0.0.1",
                        cx,
                    )))
                    .child(div().text_color(fg_muted()).child(":"))
                    .child(
                        div()
                            .w(px(84.))
                            .child(self.input_box(InputId::DbPort, "端口", cx)),
                    )
                    .into_any_element(),
            ));
        }
        if !redis || w.mode == ConnectionMode::Ssh {
            form = form.child(row(
                "用户名",
                div()
                    .when(sqlite, |s| s.max_w(px(220.)))
                    .child(self.input_box(InputId::DbUser, "请输入", cx))
                    .into_any_element(),
            ));
        }
        form = form.child(row(
            "密码",
            div()
                .when(sqlite, |s| s.max_w(px(220.)))
                .child(self.input_box(InputId::DbPassword, "请输入", cx))
                .into_any_element(),
        ));
        if sqlite {
            form = form.child(row(
                "",
                Checkbox::new("db-save-password")
                    .checked(w.save_password)
                    .label("保存密码")
                    .on_click(cx.listener(|app, checked: &bool, _, cx| {
                        app.features.db.wizard.save_password = *checked;
                        cx.notify()
                    }))
                    .into_any_element(),
            ));
        } else {
            form = form.child(row(
                if redis {
                    "数据库"
                } else if oracle {
                    "服务名 / SID"
                } else {
                    "默认库"
                },
                self.input_box(
                    InputId::DbDatabase,
                    if oracle {
                        "ORCL 或 XEPDB1"
                    } else if redis {
                        "0"
                    } else {
                        "可选"
                    },
                    cx,
                ),
            ));
        }
        pane.child(form)
            .when(oracle, |s| {
                s.child(
                    div().text_size(px(12.)).text_color(fg_muted()).child(
                        "Oracle 需本机安装 64 位 Instant Client 及 ODBC 驱动。默认库填服务名。",
                    ),
                )
            })
            .when(db.kind == "mongodb", |s| {
                s.child(
                    div()
                        .text_size(px(12.))
                        .text_color(fg_muted())
                        .child(r#"查询可用 JSON，例如 {"find":"users","filter":{},"limit":100}。"#),
                )
            })
            .into_any_element()
    }

    fn select_path(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        let f = &mut self.features.forms;
        if f.db_name.trim().is_empty() || f.db_name == "SQLite" {
            f.db_name = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "SQLite".into());
        }
        f.db_path = path.display().to_string();
        cx.notify()
    }

    fn choose_db_file(&mut self, cx: &mut Context<Self>) {
        if self.features.db.wizard.sqlite_mode == 0 {
            self.open_file(cx, Self::select_path);
            return;
        }
        let folder = std::env::var_os("USERPROFILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let prompt = cx.prompt_for_new_path(&folder, Some("database.db"));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = prompt.await {
                let _ = this.update(cx, |app, cx| app.select_path(path, cx));
            }
        })
        .detach();
    }

    fn draft_profile(&self) -> Result<DbProfile, String> {
        let db = &self.features.db;
        let f = &self.features.forms;
        let mut p = DbProfile {
            transport: self.draft_transport(),
            id: db
                .editing_id
                .clone()
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            kind: db.kind.clone(),
            name: f.db_name.trim().into(),
            path: f.db_path.trim().into(),
            host: f.db_host.trim().into(),
            port: f.db_port.trim().into(),
            username: f.db_user.trim().into(),
            password: f.db_password.clone(),
            database: f.db_database.trim().into(),
        };
        if p.kind == "sqlite" {
            if p.path.is_empty() {
                return Err("请选择 SQLite 文件".into());
            }
            let path = std::path::Path::new(&p.path);
            match db.wizard.sqlite_mode {
                0 if !path.is_file() => {
                    return Err("未找到该文件，若要新建请选「新建 SQLite 3」".into());
                }
                1 if path.exists() => return Err("文件已存在，请选择现有的数据库文件".into()),
                2 => return Err("当前 SQLite 驱动只支持 SQLite 3 格式".into()),
                _ => (),
            }
            if !db.wizard.save_password {
                p.password.clear()
            }
        } else {
            if p.host.is_empty() {
                return Err("请填写主机".into());
            }
            if p.port.is_empty() {
                p.port = default_port(&p.kind).into()
            }
            if p.port.parse::<u16>().ok().filter(|&n| n > 0).is_none() {
                return Err("端口应为 1–65535".into());
            }
            if p.kind == "redis" && p.database.parse::<u8>().is_err() {
                return Err("请选择 0–255 的数据库编号".into());
            }
        }
        crate::app::db_transport::validate(&p)?;
        Ok(p)
    }

    fn checked_draft(&mut self, save: bool, cx: &mut Context<Self>) -> Option<DbProfile> {
        use crate::app::db_transport::{host, port};
        let db = &self.features.db;
        let f = &self.features.forms;
        let mut issues = vec![];
        let t = self.draft_transport();
        if save && f.db_name.trim().is_empty() {
            issues.push((InputId::DbName, "请输入一个便于识别的连接名称"))
        }
        if db.kind != "sqlite" {
            if f.db_host.trim().is_empty()
                || t.mode != ConnectionMode::Direct && host(f.db_host.trim()).is_err()
            {
                issues.push((InputId::DbHost, "请填写数据库主机名或 IP"))
            }
            if !f.db_port.trim().is_empty() && port(f.db_port.trim()).is_err() {
                issues.push((InputId::DbPort, "有效端口 1–65535"))
            }
            if db.kind == "redis" && f.db_database.trim().parse::<u8>().is_err() {
                issues.push((InputId::DbDatabase, "请输入 0–255"))
            }
        }
        let mut tab = "常规";
        if issues.is_empty() {
            let ssh = t.mode == ConnectionMode::Ssh;
            if ssh || t.mode == ConnectionMode::Http {
                tab = if ssh { "SSH" } else { "HTTP" };
                if host(&t.host).is_err() {
                    issues.push((
                        if ssh {
                            InputId::DbJump
                        } else {
                            InputId::DbProxy
                        },
                        "请填写跳板机或代理的主机名或 IP，不含端口",
                    ))
                }
                if port(&t.port).is_err() {
                    issues.push((
                        if ssh {
                            InputId::DbJumpPort
                        } else {
                            InputId::DbProxyPort
                        },
                        "有效端口 1–65535",
                    ))
                }
                if ssh && t.user.is_empty() {
                    issues.push((InputId::DbJumpUser, "请填写跳板机登录名"))
                }
                if ssh && !t.identity.is_empty() && !std::path::Path::new(&t.identity).is_file() {
                    issues.push((InputId::DbJumpKey, "请重新选择有效的私钥文件"))
                }
            } else if t.mode == ConnectionMode::Tls {
                tab = "SSL";
                for (id, path) in [
                    (InputId::DbCa, &t.ca),
                    (InputId::DbCert, &t.certificate),
                    (InputId::DbCertKey, &t.identity),
                ] {
                    if !path.is_empty() && !std::path::Path::new(path).is_file() {
                        issues.push((id, "文件不存在，请重新选择"))
                    }
                }
                if t.certificate.is_empty() != t.identity.is_empty() {
                    issues.push((
                        if t.certificate.is_empty() {
                            InputId::DbCert
                        } else {
                            InputId::DbCertKey
                        },
                        "证书和私钥需要成对选择",
                    ))
                }
            }
        }
        let result = self.draft_profile();
        if issues.is_empty()
            && let Err(e) = &result
        {
            issues.push(match tab {
                "SSH" => (InputId::DbJumpUser, "请核对跳板机用户名"),
                "HTTP" => (InputId::DbProxyUser, "请检查代理用户名和密码"),
                _ => (
                    InputId::DbPath,
                    if e.contains("已存在") {
                        "文件已存在，请使用已有文件模式"
                    } else if e.contains("格式") {
                        "请选择 SQLite 3"
                    } else {
                        "请选择有效文件，或切换至「新建 SQLite 3」"
                    },
                ),
            })
        }
        let w = &mut self.features.db.wizard;
        w.details = false;
        w.report = None;
        if !issues.is_empty() {
            w.tab = tab;
        }
        if !self.validate_fields(issues, cx) {
            return None;
        }
        result.ok()
    }
    fn db_save_draft(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.checked_draft(true, cx) else {
            return;
        };
        if profile.kind == "sqlite" && self.features.db.wizard.sqlite_mode == 1 {
            if let Err(e) = Connection::open(&profile.path)
                .and_then(|db| db.execute_batch("PRAGMA user_version = 0"))
            {
                self.features.db.wizard.report = Some(Err(e.to_string()));
                cx.notify();
                return;
            }
        }
        let id = profile.id.clone();
        if let Some(existing) = self.state.databases.iter_mut().find(|p| p.id == id) {
            *existing = profile
        } else {
            self.state.databases.push(profile)
        }
        self.db_cancel_draft(cx);
        self.persist();
        self.go(Route::Database, cx);
        self.db_select(&id, cx)
    }

    fn db_test_draft(&mut self, cx: &mut Context<Self>) {
        if self.features.db.wizard.testing {
            return;
        }
        let Some(p) = self.checked_draft(false, cx) else {
            return;
        };
        let wizard = &mut self.features.db.wizard;
        wizard.testing = true;
        wizard.request += 1;
        let token = wizard.request;
        let creating = wizard.sqlite_mode == 1;
        cx.notify();
        let task = cx.background_spawn(async move {
            if p.kind == "sqlite" {
                if creating {
                    let parent = std::path::Path::new(&p.path)
                        .parent()
                        .filter(|s| !s.as_os_str().is_empty())
                        .unwrap_or(std::path::Path::new("."));
                    tempfile::NamedTempFile::new_in(parent)
                        .map(|_| "可在该目录新建 SQLite 3 文件".to_string())
                        .map_err(|e| e.to_string())
                } else {
                    Connection::open_with_flags(&p.path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                        .and_then(|db| {
                            db.query_row(
                                "SELECT sqlite_version() FROM (SELECT count(*) FROM sqlite_schema)",
                                [],
                                |r| r.get::<_, String>(0),
                            )
                        })
                        .map(|v| format!("SQLite {v} 连接成功"))
                        .map_err(|e| e.to_string())
                }
            } else if p.kind == "redis" {
                crate::app::db_engines::redis_db_size(&p, p.database.parse().unwrap_or(0))
                    .map(|n| format!("Redis 连接成功 · {n} 个键"))
            } else {
                super::test_profile(&p)
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                if app.features.db.wizard.request == token {
                    app.features.db.wizard.testing = false;
                    app.features.db.wizard.report = Some(result);
                    cx.notify();
                }
            });
        })
        .detach()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ConnectionMode, DbProfile, DbTransport, SshProfile, matching_databases, parse_uri,
    };
    #[test]
    fn changed_connection_invalidates_pending_test() {
        let mut w = super::Wizard {
            request: 13,
            testing: true,
            report: Some(Ok("prior".to_owned())),
            ..Default::default()
        };
        w.invalidate();
        assert!(!w.testing && w.report.is_none() && w.request != 13)
    }
    #[test]
    fn remote_database_match_respects_ssh_path_and_accounts() {
        let server = SshProfile {
            host: "gateway".into(),
            username: "dev".into(),
            ..Default::default()
        };
        let db = DbProfile {
            id: "a".into(),
            host: "127.0.0.1".into(),
            port: "15432".into(),
            kind: "postgres".into(),
            transport: DbTransport {
                mode: ConnectionMode::Ssh,
                host: "gateway".into(),
                user: "dev".into(),
                port: "22".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut other = db.clone();
        other.id = "b".into();
        other.username = "report".into();
        let mut unrelated = db.clone();
        unrelated.transport.jump = "bastion".into();
        let mut direct = db.clone();
        direct.transport.mode = ConnectionMode::Direct;
        let mut wrong_port = db.clone();
        wrong_port.port = "5432".into();
        assert_eq!(
            matching_databases(
                &[db.clone(), other, unrelated, direct, wrong_port],
                &server,
                &db
            ),
            vec!["a", "b"]
        );
    }
    #[test]
    fn mariadb_uri_uses_mysql_defaults_without_promoting_a_missing_password() {
        let defaults = parse_uri("mariadb://db.example.org/sales").unwrap();
        assert_eq!(defaults.kind, "mariadb");
        assert_eq!(defaults.port, "3306");
        assert_eq!(defaults.username, "root");
        assert!(defaults.password.is_empty());
        let custom = parse_uri("mariadb://operator:test%3A123@db.example.org:3307/abc").unwrap();
        assert_eq!(custom.port, "3307");
        assert_eq!(custom.password, "test:123");
        assert_eq!(custom.database, "abc");
    }

    #[test]
    fn sqlite_uri_uses_file_path_and_rejects_a_missing_target() {
        for uri in [r"sqlite:D:\数据\销售.db", r"sqlite:///D:\数据\销售.db"] {
            let p = parse_uri(uri).unwrap();
            assert_eq!(p.name, "销售.db");
            assert_eq!(p.path, r"D:\数据\销售.db");
            assert!(p.host.is_empty());
            assert!(p.port.is_empty());
        }
        assert!(parse_uri("sqlite:///").is_err());
    }

    #[test]
    fn connection_uri_preserves_engine_and_decodes_components() {
        let p = parse_uri("postgresql://demo:p%40ss@localhost:5434/my%20db").unwrap();
        assert_eq!(
            (p.kind.as_str(), p.password.as_str(), p.database.as_str()),
            ("postgres", "p@ss", "my db")
        );
        assert_eq!(
            parse_uri("redis://:foo@example.org/5").unwrap().database,
            "5"
        );
        assert_eq!(
            parse_uri("sqlite:///D:/test.db").unwrap().path,
            "D:/test.db"
        );
        assert!(parse_uri("https://example.org/").is_err());
    }
}
