use super::*;
use crate::app::{kit_icon, studio::mini};
use gpui_component::{Disableable, ElementExt, button::ButtonVariants, tooltip::Tooltip};
use uuid::Uuid;

mod data;
mod relations;
use crate::app::database_ui::{DB_KINDS, endpoint};
pub(super) const NETWORK_SETTINGS: &str =
    "inspect --type container --format '{{json .NetworkSettings}}'";
const ACTION_WIDTH: f32 = 258.;
use Resource::Containers;
use data::{Action, Resource, Row, TABS, brand_key, parse_rows};

pub(in crate::app) fn inventory_cmd(kind: &str) -> Result<&'static str, String> {
    let i = [
        "containers",
        "images",
        "compose",
        "volumes",
        "networks",
        "stats",
        "disk",
        "version",
    ]
    .iter()
    .position(|v| *v == kind)
    .ok_or("Docker 类别无效")?;
    Ok(TABS[i].0.command())
}
pub(in crate::app) fn inventory_table(
    kind: &str,
    raw: &str,
) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
    let cmd = inventory_cmd(kind)?;
    let r = TABS
        .iter()
        .find(|item| item.0.command() == cmd)
        .ok_or("无效资源")?
        .0;
    let names = r.columns().into_iter().map(String::from).collect();
    let rows = parse_rows(r, raw)
        .ok_or("Docker 返回格式不正确")?
        .into_iter()
        .map(|row| vec![row.name, row.middle, row.detail])
        .collect();
    Ok((names, rows))
}
impl GxboardApp {
    pub(in crate::app) fn visible_containers(&self) -> Vec<String> {
        let d = &self.features.ops.detail.docker;
        if d.resource != Containers || d.pending.is_some() {
            return vec![];
        }
        d.rows.iter().map(|row| row.name.clone()).collect()
    }
}

#[derive(Default)]
pub(super) struct Docker {
    sampled: String,
    order: Option<(bool, bool)>,
    relation: Option<(Uuid, String, String)>,
    resource: Resource,
    pending: Option<Uuid>,
    database_request: Option<Uuid>,
    changing: bool,
    rows: Vec<Row>,
    raw: Option<String>,
    error: Option<String>,
    confirm: Option<(String, Action)>,
    panel: Option<Panel>,
    filter: Filter,
    width: f32,
    scroll: UniformListScrollHandle,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Filter {
    #[default]
    All,
    Running,
    Stopped,
}
impl Filter {
    fn includes(self, item: &Row) -> bool {
        match self {
            Self::All => true,
            Self::Running => item.state == "running",
            Self::Stopped => item.state == "exited",
        }
    }
}

struct Panel {
    id: String,
    logs: bool,
    expanded: bool,
    pending: Option<Uuid>,
    output: String,
    failed: bool,
    overview: Option<Vec<(&'static str, String)>>,
    raw: bool,
}

impl Docker {
    fn find(&self, id: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.id == id)
    }

    fn accept(&mut self, result: crate::net::CommandResult) {
        self.pending = None;
        self.changing = false;
        if result.error.is_some() || result.code != Some(0) {
            self.error = Some(output(result));
            return;
        }
        self.error = None;
        self.raw = None;
        match parse_rows(self.resource, &result.stdout) {
            Some(rows) => {
                self.sampled = chrono::Local::now().format("%H:%M:%S").to_string();
                self.rows = rows;
                if let Some(panel) = &self.panel
                    && self.find(&panel.id).is_none()
                {
                    self.panel = None
                }
            }
            None => {
                self.rows.clear();
                self.panel = None;
                self.raw = Some(output(result));
            }
        }
    }
}

fn output(result: crate::net::CommandResult) -> String {
    [
        result.error.unwrap_or_default(),
        result.stdout,
        result.stderr,
    ]
    .into_iter()
    .filter(|s| !s.trim().is_empty())
    .collect::<Vec<_>>()
    .join("\n")
}

impl GxboardApp {
    pub(in crate::app) fn docker_search_changed(&mut self) {
        let ui = &mut self.features.ops.detail.docker;
        ui.confirm = None;
        ui.panel = None;
        ui.scroll = Default::default();
    }

    pub(in crate::app) fn docker_refresh(&mut self, cx: &mut Context<Self>) {
        self.docker_load(self.features.ops.detail.docker.resource, None, cx)
    }

    fn docker_load(
        &mut self,
        resource: Resource,
        change: Option<(String, Action)>,
        cx: &mut Context<Self>,
    ) {
        let ops = &mut self.features.ops;
        let Some(profile) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| {
                Some(&p.id) == ops.selected_ssh.as_ref() && ops.detail.sessions.contains(&p.id)
            })
            .cloned()
        else {
            return;
        };
        let ui = &mut ops.detail.docker;
        if ui.changing || (ui.pending.is_some() && resource == ui.resource) {
            return;
        }
        let operation = if let Some((id, action)) = change {
            let Some(target) = ui.find(&id) else { return };
            if !target.allows(action)
                || resource != Containers
                || ui.confirm.as_ref() != Some(&(id.clone(), action))
            {
                return;
            }
            let Ok(cmd) = docker_command(action.operation(), &id) else {
                self.set_toast("容器 ID 无效，请刷新列表", cx);
                return;
            };
            Some((cmd, format!("已{} {}", action.title(), target.name)))
        } else {
            None
        };
        if resource != ui.resource {
            *ui = Docker {
                resource,
                width: ui.width,
                ..Default::default()
            };
            self.features.forms.docker_search.clear();
        }
        let token = Uuid::new_v4();
        ui.database_request = None;
        ui.relation = None;
        ui.pending = Some(token);
        ui.changing = operation.is_some();
        ui.confirm = None;
        ui.error = None;
        let job = cx.background_spawn(async move {
            let mut message = None;
            if let Some((cmd, success)) = operation {
                let result = crate::remote::exec(&profile, &cmd, 120);
                if result.code != Some(0) || result.error.is_some() {
                    return (result, None);
                }
                message = Some(success);
            }
            (
                crate::remote::exec(&profile, resource.command(), 60),
                message,
            )
        });
        cx.spawn(async move |this, cx| {
            let (result, message) = job.await;
            let _ = this.update(cx, |a, cx| {
                let ui = &mut a.features.ops.detail.docker;
                if ui.pending != Some(token) {
                    return;
                }
                ui.accept(result);
                if let Some(message) = message {
                    ui.panel = None;
                    let message = if ui.error.is_some() {
                        format!("{message}，列表刷新失败")
                    } else {
                        message
                    };
                    a.set_toast(message, cx);
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }

    fn docker_panel(&mut self, id: &str, logs: bool, cx: &mut Context<Self>) {
        let ops = &mut self.features.ops;
        let ui = &mut ops.detail.docker;
        if ui.changing || ui.resource != Containers || ui.find(id).is_none() {
            return;
        }
        let Some(profile) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| {
                Some(&p.id) == ops.selected_ssh.as_ref() && ops.detail.sessions.contains(&p.id)
            })
            .cloned()
        else {
            return;
        };
        let Ok(command) = docker_command(if logs { "logs --tail 100" } else { "inspect" }, id)
        else {
            self.set_toast("容器 ID 无效，请刷新列表", cx);
            return;
        };
        let token = Uuid::new_v4();
        let expanded = logs || ui.panel.as_ref().is_some_and(|p| p.expanded);
        ui.confirm = None;
        ui.panel = Some(Panel {
            id: id.into(),
            logs,
            expanded,
            pending: Some(token),
            output: String::new(),
            failed: false,
            overview: None,
            raw: ui
                .panel
                .as_ref()
                .is_some_and(|p| p.id == id && p.raw && !logs),
        });
        let job = cx.background_spawn(async move { crate::remote::exec(&profile, &command, 45) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |a, cx| {
                let Some(p) = &mut a.features.ops.detail.docker.panel else {
                    return;
                };
                if p.pending != Some(token) {
                    return;
                }
                p.pending = None;
                p.failed = result.code != Some(0) || result.error.is_some();
                if !p.failed && !p.logs {
                    p.overview = data::overview(&result.stdout);
                }
                p.output = output(result);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }

    fn connect_container_database(&mut self, id: &str, kind: &'static str, cx: &mut Context<Self>) {
        if self.hold_pending(cx) {
            return;
        }
        let ops = &mut self.features.ops;
        let ui = &mut ops.detail.docker;
        if ui.pending.is_some() || ui.resource != Containers {
            return;
        }
        let Some(row) = ui.find(id).filter(|r| r.state == "running") else {
            return;
        };
        let name = row.name.clone();
        let Some(profile) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| {
                Some(&p.id) == ops.selected_ssh.as_ref()
                    && ops.detail.sessions.contains(&p.id)
                    && matches!(p.kind.as_str(), "" | "ssh")
            })
            .cloned()
        else {
            return;
        };
        let Ok(cmd) = docker_command(NETWORK_SETTINGS, id) else {
            self.set_toast("容器 ID 无效，请刷新列表", cx);
            return;
        };
        let server = profile.id.clone();
        let token = Uuid::new_v4();
        ui.database_request = Some(token);
        ui.confirm = None;
        cx.notify();
        let job = cx.background_spawn(async move { crate::remote::exec(&profile, &cmd, 20) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |a, cx| {
                let ops = &mut a.features.ops;
                if ops.detail.docker.database_request != Some(token) {
                    return;
                }
                ops.detail.docker.database_request = None;
                cx.notify();
                if a.route != crate::app::Route::Ops
                    || ops.tab != 1
                    || ops.selected_ssh.as_ref() != Some(&server)
                    || !ops.detail.sessions.contains(&server)
                    || a.nav_locked()
                {
                    return;
                }
                let Ok(network) = serde_json::from_str::<serde_json::Value>(&result.stdout) else {
                    a.set_toast(
                        "无法读取容器网络，请刷新容器或通过服务器的数据库菜单手动连接",
                        cx,
                    );
                    return;
                };
                if result.code != Some(0) || result.error.is_some() {
                    a.set_toast("读取容器网络失败，请检查容器状态", cx);
                    return;
                }
                a.remote_db_draft(
                    &server,
                    kind,
                    Some((&name, endpoint::container(kind, &network))),
                    cx,
                );
            });
        })
        .detach();
    }

    fn docker_actions(&self, item: &Row, cx: &mut Context<Self>) -> Div {
        let ui = &self.features.ops.detail.docker;
        let mut actions = line().w(px(ACTION_WIDTH)).justify_end().gap(px(6.));
        if let Some(kind) = endpoint::engine(&item.middle, &item.note)
            && !self.state.ssh_profiles.iter().any(|p| {
                Some(&p.id) == self.features.ops.selected_ssh.as_ref() && p.is_local_config()
            })
        {
            let id = item.id.clone();
            let running = item.state == "running";
            actions = actions.child(
                mini(
                    format!("docker-db-{id}"),
                    "database",
                    if running {
                        "连接数据库"
                    } else {
                        "请先启动数据库容器"
                    },
                )
                .size(px(28.))
                .disabled(
                    !running
                        || ui.pending.is_some()
                        || ui.database_request.is_some()
                        || ui.error.is_some(),
                )
                .on_click(cx.listener(move |a, _, _, cx| {
                    cx.stop_propagation();
                    a.connect_container_database(&id, kind, cx)
                })),
            );
        }
        for (symbol, label, action) in [
            ("scroll-text", "日志", None),
            ("info", "详情", None),
            ("play", "启动", Some(Action::Start)),
            ("rotate-cw", "重启", Some(Action::Restart)),
            ("square", "停止", Some(Action::Stop)),
        ] {
            if action.is_some_and(|op| !item.allows(op)) {
                continue;
            }
            let id = item.id.clone();
            if matches!(action, Some(Action::Start | Action::Restart)) {
                actions = actions.child(div().h(px(20.)).mx_1().w(px(1.)).bg(border()));
            }
            actions = actions.child(
                crate::app::command_button(format!("docker-{symbol}-{id}"), false)
                    .h(px(32.))
                    .px(px(7.))
                    .rounded_md()
                    .label(label)
                    .tooltip(format!("{} · {label}", item.name))
                    .when(action.is_some(), |b| {
                        b.text_color(if matches!(action, Some(Action::Stop)) {
                            danger_text()
                        } else {
                            warning_text()
                        })
                    })
                    .disabled(
                        ui.changing
                            || (action.is_some() && (ui.pending.is_some() || ui.error.is_some())),
                    )
                    .on_click(cx.listener(move |a, _, _, cx| {
                        cx.stop_propagation();
                        if let Some(action) = action {
                            a.features.ops.detail.docker.confirm = Some((id.clone(), action));
                            cx.notify();
                        } else {
                            a.docker_panel(&id, symbol == "scroll-text", cx)
                        }
                    })),
            );
        }
        actions
    }

    fn docker_row(&self, index: usize, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let ui = &self.features.ops.detail.docker;
        let Some(item) = ui.rows.get(index) else {
            return div().into_any_element();
        };
        let containers = ui.resource == Containers;
        let selected = ui.panel.as_ref().is_some_and(|p| p.id == item.id)
            || ui.confirm.as_ref().is_some_and(|(id, _)| id == &item.id);
        let id = item.id.clone();
        let hint = format!(
            "{}\n{}\n{}\n{}",
            item.name, item.middle, item.detail, item.note
        )
        .trim()
        .to_string();
        let sub = if !wide {
            &item.middle
        } else if !item.id.is_empty() {
            &item.id
        } else {
            &item.note
        };
        let status_color = match item.state.as_str() {
            "running" if item.detail.contains("(unhealthy)") => tone(2),
            "running" => success_text_color(),
            "paused" | "restarting" => tone(3),
            "dead" => tone(2),
            _ => fg_secondary(),
        };
        table_line()
            .id(("docker-row", index))
            .when(
                matches!(
                    ui.resource,
                    Resource::Compose
                        | Resource::Disk
                        | Resource::Volumes
                        | Resource::Images
                        | Resource::Networks
                ),
                |d| {
                    d.cursor_pointer()
                        .on_click(cx.listener(move |a, _, _, cx| a.docker_links(index, cx)))
                },
            )
            .h(px(56.))
            .border_b_1()
            .border_color(border_soft())
            // 保留固定行高和虚拟列表的定位，常驻选择采用强调底色，悬停仅提亮。
            .when(selected, |d| d.bg(primary_soft()))
            .when(!selected, |d| d.hover(|d| d.bg(hover_fill())))
            .when(containers, |d| {
                d.cursor_pointer().on_click(cx.listener(move |a, _, _, cx| {
                    let ui = &mut a.features.ops.detail.docker;
                    if ui.panel.as_ref().is_some_and(|p| p.id == id) {
                        ui.panel = None;
                        cx.notify()
                    } else {
                        a.docker_panel(&id, false, cx)
                    }
                }))
            })
            .child(
                cell()
                    .id(("docker-name", index))
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(resource_icon(ui.resource, item))
                    .child(
                        cell()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(WEIGHT_MEDIUM)
                                    .text_color(fg_color())
                                    .child(crate::app::feedback::highlight(
                                        &item.name,
                                        &self.features.forms.docker_search,
                                    )),
                            )
                            .when(!sub.is_empty(), |d| {
                                d.child(
                                    div()
                                        .truncate()
                                        .font_family(MONO)
                                        .text_size(px(11.))
                                        .text_color(fg_muted())
                                        .child(crate::app::feedback::highlight(
                                            sub,
                                            &self.features.forms.docker_search,
                                        )),
                                )
                            }),
                    ),
            )
            .when(wide, |d| {
                d.child(cell().truncate().child(crate::app::feedback::highlight(
                    &item.middle,
                    &self.features.forms.docker_search,
                )))
            })
            .child(
                status_cell(containers, wide)
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .when(containers, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .rounded_full()
                                .size(px(7.))
                                .bg(status_color),
                        )
                    })
                    .child(div().min_w_0().truncate().text_color(status_color).child(
                        if containers {
                            item.status().to_string()
                        } else {
                            item.detail.clone()
                        },
                    )),
            )
            .when(containers, |d| d.child(self.docker_actions(item, cx)))
            .into_any_element()
    }

    fn docker_confirmation(&self, cx: &mut Context<Self>) -> Option<Div> {
        let ui = &self.features.ops.detail.docker;
        let (id, action) = ui.confirm.clone()?;
        let target = ui.find(&id)?;
        let title = action.title();
        Some(
            line()
                .w_full()
                .px_3()
                .h(px(46.))
                .gap_2()
                .bg(inset_color())
                .border_b_1()
                .border_color(border())
                .child(kit_icon("circle-alert", 16., warning_text()))
                .child(
                    cell()
                        .truncate()
                        .child(format!("确定{title}容器 {} 吗？", target.name)),
                )
                .child(
                    self.action("docker-cancel", "取消", false, cx, |a, cx| {
                        a.features.ops.detail.docker.confirm = None;
                        cx.notify()
                    })
                    .ghost(),
                )
                .child(self.action(
                    "docker-confirm",
                    format!("确认{title}"),
                    true,
                    cx,
                    move |a, cx| a.docker_load(Containers, Some((id.clone(), action)), cx),
                )),
        )
    }

    fn docker_detail(&self, panel: &Panel, cx: &mut Context<Self>) -> AnyElement {
        let ui = &self.features.ops.detail.docker;
        let name = ui
            .find(&panel.id)
            .map(|r| r.name.clone())
            .unwrap_or_default();
        let mut bar = line()
            .h(px(41.))
            .w_full()
            .px_2()
            .gap_1()
            .bg(inset_color())
            .border_b_1()
            .border_color(border());
        for (logs, symbol, title) in [(false, "info", "详情"), (true, "scroll-text", "日志")] {
            let selected = panel.logs == logs;
            let id = panel.id.clone();
            bar = bar.child(
                crate::app::command_button(("docker-page", usize::from(logs)), false)
                    .ghost()
                    .gap(px(5.))
                    .rounded(px(5.))
                    .aria_selected(selected)
                    .accessibility_label(title)
                    .when(selected, |b| b.bg(picked_color()))
                    .child(kit_icon(symbol, 15., fg_secondary()))
                    .child(title)
                    .on_click(cx.listener(move |a, _, _, cx| a.docker_panel(&id, logs, cx))),
            );
        }
        let id = panel.id.clone();
        let logs = panel.logs;
        let owner = cx.weak_entity();
        let manual_id = id.clone();
        let expanded = panel.expanded;
        bar = bar
            .child(div().mx_1().w(px(1.)).h(px(14.)).bg(border()))
            .child(cell().truncate().text_color(fg_color()).child(name))
            .when(logs && ui.width >= 550., |d| {
                d.child(div().text_color(fg_muted()).child("最近 100 行"))
            })
            .when(
                !logs && ui.find(&panel.id).is_some_and(|r| r.state == "running"),
                |d| {
                    d.child(
                        mini("docker-db-engine", "database", "选择数据库类型连接")
                            .size(px(28.))
                            .disabled(ui.pending.is_some() || ui.database_request.is_some())
                            .dropdown_menu(move |mut m, _, _| {
                                m = m.label("连接容器内的数据库");
                                for &(kind, title) in
                                    DB_KINDS.iter().filter(|(k, _)| *k != "sqlite")
                                {
                                    let id = manual_id.clone();
                                    m = m.item(crate::app::menus::command(
                                        &owner,
                                        "database",
                                        title,
                                        move |a, cx| a.connect_container_database(&id, kind, cx),
                                    ));
                                }
                                m
                            }),
                    )
                },
            )
            .when(panel.overview.is_some(), |d| {
                d.child(
                    self.action(
                        "docker-raw-toggle",
                        if panel.raw { "概览" } else { "JSON" },
                        false,
                        cx,
                        |a, cx| {
                            if let Some(p) = &mut a.features.ops.detail.docker.panel {
                                p.raw = !p.raw;
                                cx.notify()
                            }
                        },
                    )
                    .ghost(),
                )
            })
            .child(
                mini("docker-reload-panel", "refresh-cw", "刷新当前内容")
                    .size(px(28.))
                    .disabled(panel.pending.is_some())
                    .on_click(cx.listener(move |a, _, _, cx| a.docker_panel(&id, logs, cx))),
            )
            .child(
                mini("docker-copy", "copy", "复制当前内容")
                    .size(px(28.))
                    .disabled(panel.output.is_empty())
                    .on_click(cx.listener(|a, _, _, cx| {
                        if let Some(p) = &a.features.ops.detail.docker.panel {
                            let text = match &p.overview {
                                Some(rows) if !p.raw => rows
                                    .iter()
                                    .map(|(k, v)| format!("{k}    {v}"))
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                                _ => p.output.clone(),
                            };
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                            a.set_toast("已复制到剪贴板", cx);
                        }
                    })),
            )
            .child(
                mini(
                    "docker-expand",
                    if expanded { "minimize" } else { "maximize" },
                    if expanded {
                        "还原面板"
                    } else {
                        "展开面板"
                    },
                )
                .size(px(28.))
                .on_click(cx.listener(|a, _, _, cx| {
                    if let Some(p) = &mut a.features.ops.detail.docker.panel {
                        p.expanded = !p.expanded;
                        cx.notify()
                    }
                })),
            )
            .child(
                mini("docker-close", "x", "关闭面板")
                    .size(px(28.))
                    .on_click(cx.listener(|a, _, _, cx| {
                        a.features.ops.detail.docker.panel = None;
                        cx.notify()
                    })),
            );
        div()
            .flex()
            .flex_col()
            .w_full()
            .min_h_0()
            .when(expanded, |d| d.flex_1())
            .when(!expanded, |d| {
                d.h(relative(0.58)).border_t_1().border_color(border())
            })
            .child(bar)
            .child(
                if let Some(fields) = &panel.overview
                    && !panel.raw
                {
                    div()
                        .id(format!("overview-{}", panel.id))
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px_3()
                        .children(fields.iter().map(|(key, value)| {
                            div()
                                .flex()
                                .w_full()
                                .py_2()
                                .gap_3()
                                .border_b_1()
                                .border_color(border_soft())
                                .child(
                                    div()
                                        .flex_none()
                                        .w(px(88.))
                                        .text_color(fg_muted())
                                        .child(*key),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_color(fg_color())
                                        .child(value.clone()),
                                )
                        }))
                        .into_any_element()
                } else {
                    console(
                        format!("docker-output-{}-{logs}", panel.id),
                        &panel.output,
                        panel.pending.is_some(),
                        panel.failed,
                    )
                },
            )
            .into_any_element()
    }

    fn docker_table(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let ui = &self.features.ops.detail.docker;
        let resource = ui.resource;
        let containers = resource == Containers;
        let wide = width >= if containers { 780. } else { 455. };
        let search = self.features.forms.docker_search.trim().to_lowercase();
        let mut indices = ui
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| ui.filter.includes(r) && r.matches(&search))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if resource == Resource::Stats
            && let Some((memory, descending)) = ui.order
        {
            indices.sort_by(|&a, &b| {
                let cmp = ui.rows[a]
                    .usage(memory)
                    .total_cmp(&ui.rows[b].usage(memory));
                if descending { cmp.reverse() } else { cmp }
            })
        }
        let loading = ui.pending.is_some() && ui.rows.is_empty();
        let count = indices.len();
        let counts = |filter: Filter| ui.rows.iter().filter(|r| filter.includes(r)).count();
        let mut toolbar = line()
            .w_full()
            .h(px(49.))
            .px_3()
            .gap_2()
            .border_b_1()
            .border_color(border());
        if containers {
            for (i, (filter, label)) in [
                (Filter::All, "全部"),
                (Filter::Running, "运行中"),
                (Filter::Stopped, "已停止"),
            ]
            .into_iter()
            .enumerate()
            {
                let title = if loading {
                    format!("{label}  …")
                } else if width >= 490. {
                    format!("{label}  {}", counts(filter))
                } else {
                    label.into()
                };
                toolbar = toolbar.child(
                    self.action(("docker-filter", i), title, false, cx, move |a, cx| {
                        let ui = &mut a.features.ops.detail.docker;
                        ui.filter = filter;
                        ui.confirm = None;
                        ui.panel = None;
                        ui.scroll = Default::default();
                        cx.notify()
                    })
                    .ghost()
                    .aria_selected(ui.filter == filter)
                    .rounded(px(5.))
                    .when(ui.filter == filter, |b| b.bg(picked_color())),
                );
            }
        } else {
            toolbar = toolbar.child(format!(
                "{}  ·  {}",
                TABS[resource.index()].1,
                if loading {
                    "加载中…".to_owned()
                } else {
                    format!("匹配 {count} / 共 {}", ui.rows.len())
                }
            ));
        }
        toolbar = toolbar.child(div().flex_1()).child(
            div()
                .w(px((width * 0.32).clamp(132., 280.)))
                .min_w_0()
                .child(self.input_box(
                    InputId::DockerSearch,
                    if containers {
                        "搜索容器、镜像、端口"
                    } else {
                        "筛选当前列表"
                    },
                    cx,
                )),
        );
        let columns = resource.columns();
        let mut list =
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .w_full()
                .overflow_hidden()
                .child(toolbar)
                .when(resource == Resource::Stats, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .px_3()
                            .py_1()
                            .items_center()
                            .gap_2()
                            .child(if ui.sampled.is_empty() {
                                "等待采样".to_owned()
                            } else {
                                format!("本地采样时间 {} · 手动刷新", ui.sampled)
                            })
                            .children([false, true].map(|mem| {
                                let active = ui.order.is_some_and(|v| v.0 == mem);
                                let label = format!(
                                    "{} {}",
                                    if mem { "内存" } else { "CPU" },
                                    if !active {
                                        "↕"
                                    } else if ui.order.unwrap().1 {
                                        "↓ 降序"
                                    } else {
                                        "↑ 升序"
                                    }
                                );
                                self.action(
                                    format!("docker-order-{mem}"),
                                    label,
                                    active,
                                    cx,
                                    move |a, cx| {
                                        let ui = &mut a.features.ops.detail.docker;
                                        ui.order = Some((mem, ui.order != Some((mem, true))));
                                        ui.scroll = Default::default();
                                        cx.notify()
                                    },
                                )
                            })),
                    )
                })
                .when(resource == Resource::Disk, |d| {
                    d.child(div().px_3().py_2().text_color(fg_secondary()).child(
                        "可回收是 Docker 估算的闲置空间。回收可能移除仍需保留的数据，本页仅查看。",
                    ))
                })
                .when(
                    matches!(
                        resource,
                        Resource::Compose
                            | Resource::Disk
                            | Resource::Volumes
                            | Resource::Images
                            | Resource::Networks
                    ),
                    |d| {
                        d.child(
                            div()
                                .px_3()
                                .py_1()
                                .text_color(fg_secondary())
                                .child("点击资源行查看关联容器、镜像、项目和存储卷（只读）"),
                        )
                    },
                )
                .when_some(ui.relation.as_ref(), |d, (_, title, text)| {
                    d.child(
                        div()
                            .p_2()
                            .bg(inset_color())
                            .child(line().justify_between().child(title.clone()).child(
                                self.action("close-relations", "关闭", false, cx, |a, cx| {
                                    a.features.ops.detail.docker.relation = None;
                                    cx.notify()
                                }),
                            ))
                            .child(
                                div()
                                    .id("docker-links")
                                    .max_h(px(140.))
                                    .overflow_y_scroll()
                                    .text_size(px(13.))
                                    .line_height(px(22.))
                                    .child(text.clone()),
                            ),
                    )
                })
                .child(
                    table_line()
                        .h(px(32.))
                        .bg(inset_color())
                        .border_b_1()
                        .border_color(border())
                        .text_color(fg_muted())
                        .child(cell().child(columns[0]))
                        .when(wide, |d| d.child(cell().child(columns[1])))
                        .child(status_cell(containers, wide).child(columns[2]))
                        .when(containers, |d| {
                            d.child(
                                div()
                                    .w(px(ACTION_WIDTH))
                                    .flex_none()
                                    .text_right()
                                    .pr_2()
                                    .child("操作"),
                            )
                        }),
                );
        if count == 0 {
            let message = if ui.pending.is_some() {
                "正在读取资源…".to_string()
            } else if ui.error.is_some() {
                "加载失败，请刷新重试".into()
            } else if !search.is_empty() {
                "没有匹配的结果".into()
            } else if ui.filter != Filter::All {
                "没有符合当前状态的容器".into()
            } else {
                format!("暂无{}", TABS[resource.index()].1)
            };
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .gap_2()
                    .child(kit_icon(TABS[resource.index()].2, 26., fg_muted()))
                    .child(message)
                    .when(!search.is_empty() || ui.filter != Filter::All, |d| {
                        d.child(
                            self.action(
                                "reset-docker-filter",
                                "清除筛选",
                                false,
                                cx,
                                |a, cx| {
                                    a.features.forms.docker_search.clear();
                                    a.features.ops.detail.docker.filter = Filter::All;
                                    cx.notify()
                                },
                            )
                            .ghost(),
                        )
                    }),
            );
        } else {
            list = list.child(
                uniform_list(
                    "docker-list",
                    count,
                    cx.processor(move |a, range: std::ops::Range<usize>, _, cx| {
                        range.map(|i| a.docker_row(indices[i], wide, cx)).collect()
                    }),
                )
                .w_full()
                .flex_1()
                .min_h_0()
                .track_scroll(&ui.scroll),
            );
        }
        list.into_any_element()
    }

    pub(super) fn render_ops_docker(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let ops = &self.features.ops;
        let ui = &ops.detail.docker;
        let previous = ui.width;
        let owner = cx.weak_entity();
        let width = if previous > 0. {
            previous
        } else {
            window.viewport_size().width.as_f32()
                - self.rail_width(window)
                - self.dock_width(window)
                // 首帧尚未测量内容，预留工作区两侧间距即可。
                - 2. * crate::ui::workspace::GUTTER
        };
        let profile = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| Some(&p.id) == ops.selected_ssh.as_ref())
            .map(|p| format!("{}@{}", p.username, p.host))
            .unwrap_or_default();
        let header = line()
            .h(px(54.))
            .px_3()
            .gap_2()
            .w_full()
            .child(tile("container", 0))
            .child(
                div()
                    .text_size(px(16.))
                    .text_color(fg_color())
                    .font_weight(WEIGHT_SEMIBOLD)
                    .child("Docker"),
            )
            .child(cell().truncate().text_color(fg_muted()).child(profile))
            .when(ui.database_request.is_some(), |d| {
                d.child("正在读取容器网络…")
            })
            .when(ui.pending.is_some(), |d| {
                d.child(if ui.changing {
                    "正在更新容器…"
                } else {
                    "正在刷新…"
                })
            })
            .child(
                mini("refresh-docker", "refresh-cw", "刷新当前列表")
                    .size(px(30.))
                    .disabled(ui.pending.is_some())
                    .on_click(cx.listener(|a, _, _, cx| a.docker_refresh(cx))),
            );
        // 资源类型数量多，使用带溢出菜单的页签，不参与短选项的等宽分配。
        let tabs = crate::app::tabs(
            "docker-presets",
            ui.resource.index(),
            TABS.iter().map(|&(resource, title, icon)| {
                gpui_component::tab::Tab::new()
                    .label(title)
                    .prefix(kit_icon(
                        icon,
                        15.,
                        if resource == ui.resource {
                            accent_ink()
                        } else {
                            fg_secondary()
                        },
                    ))
                    .disabled(ui.changing)
            }),
            cx,
            |a, i, cx| {
                let resource = TABS[i].0;
                if a.features.ops.detail.docker.resource != resource {
                    a.docker_load(resource, None, cx)
                }
            },
        )
        .menu(true);
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(surface_color())
            .text_color(fg_secondary())
            .text_size(px(12.))
            .on_prepaint(move |bounds, _, cx| {
                let actual = bounds.size.width.as_f32().round();
                if actual > 0. && actual != previous {
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |a, cx| {
                            a.features.ops.detail.docker.width = actual;
                            cx.notify();
                        });
                    });
                }
            })
            .child(header)
            .child(
                line()
                    .w_full()
                    .px_3()
                    .pb_2()
                    .border_b_1()
                    .border_color(border())
                    .child(tabs),
            )
            .when_some(self.docker_confirmation(cx), |d, c| d.child(c))
            .when_some(ui.error.as_ref(), |d, e| {
                d.child(
                    div()
                        .id("docker-error")
                        .flex_none()
                        .max_h(px(84.))
                        .w_full()
                        .overflow_y_scroll()
                        .px_3()
                        .py_2()
                        .text_color(danger_text())
                        .bg(danger_text().opacity(0.08))
                        .child(if e.is_empty() {
                            "操作失败，请刷新重试".to_string()
                        } else {
                            e.clone()
                        }),
                )
            });
        if !ui.panel.as_ref().is_some_and(|p| p.expanded) {
            body = if let Some(raw) = &ui.raw {
                body.child(console(
                    "docker-raw".into(),
                    raw,
                    ui.pending.is_some(),
                    false,
                ))
            } else {
                body.child(self.docker_table(width, cx))
            };
        }
        if let Some(panel) = &ui.panel {
            body = body.child(self.docker_detail(panel, cx))
        }
        body.into_any_element()
    }
}

fn line() -> Div {
    div().flex().items_center().min_w_0().flex_none()
}
fn cell() -> Div {
    div().flex_1().min_w_0().overflow_hidden()
}
fn table_line() -> Div {
    line().w_full().px_3().gap(px(14.)).text_size(px(12.))
}
fn status_cell(containers: bool, wide: bool) -> Div {
    div()
        .flex_none()
        .w(px(if containers {
            if wide { 102. } else { 78. }
        } else if wide {
            156.
        } else {
            106.
        }))
        .overflow_hidden()
}

fn tile(icon: &'static str, color: usize) -> Div {
    let tint = tone(color);
    line()
        .size(px(30.))
        .justify_center()
        .rounded(px(7.))
        .bg(Rgba { a: 0.12, ..tint })
        .child(kit_icon(icon, 18., tint))
}

fn resource_icon(resource: Resource, row: &Row) -> AnyElement {
    let image = match resource {
        Containers => &row.middle,
        Resource::Images => &row.name,
        _ => "",
    };
    if let Some(asset) = crate::brand_assets::brand(brand_key(image)) {
        // 镜像和软件库共用原始品牌色，缺图时再按资源类别着色。
        return crate::ui::workspace::brand_tile(30., asset.bg)
            .child(
                svg()
                    .size(px(19.))
                    .data(asset.svg.as_bytes())
                    .text_color(rgb(asset.fg)),
            )
            .into_any_element();
    }
    tile(TABS[resource.index()].2, resource.index() % 6).into_any_element()
}

fn console(id: String, text: &str, pending: bool, failed: bool) -> AnyElement {
    let content = if pending {
        "正在读取…"
    } else if text.is_empty() {
        if failed {
            "读取失败"
        } else {
            "暂无输出"
        }
    } else {
        text
    };
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_scroll()
        .p_3()
        .font_family(MONO)
        .text_size(px(14.))
        .line_height(px(23.))
        .text_color(if failed { tone(2) } else { fg_color() })
        .child(content.to_owned())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::Docker;
    use crate::net::CommandResult;

    #[test]
    fn failed_refresh_keeps_previous_rows_and_reports_the_error() {
        let mut ui = Docker::default();
        ui.accept(CommandResult {
            code: Some(0),
            stdout: r#"{"ID":"123","Names":"app","Status":"Up 5 seconds","Image":"gx:v1"}"#.into(),
            ..Default::default()
        });
        ui.accept(CommandResult {
            code: Some(1),
            stderr: "unavailable".into(),
            ..Default::default()
        });
        assert_eq!(ui.error.as_deref(), Some("unavailable"));
        assert_eq!(ui.find("123").unwrap().name, "app");
        assert!(ui.pending.is_none());
    }
}
