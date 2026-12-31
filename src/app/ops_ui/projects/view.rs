use super::*;
use gpui_component::{Disableable, button::ButtonVariants, menu::PopupMenuItem};
use std::collections::BTreeSet;

fn line() -> Div {
    div().min_w_0().flex().items_center().gap(px(8.))
}

fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .text_size(px(12.))
        .text_color(fg_muted())
        .child(text.into())
}

fn cell(text: impl Into<SharedString>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(px(13.))
        .child(text.into())
}

fn title(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .font_weight(WEIGHT_SEMIBOLD)
        .text_size(px(16.))
        .child(text.into())
}

fn stack() -> Div {
    div().flex().flex_col().min_w_0().gap(px(10.))
}

fn heading(row: Row, projects: &[PortSettings], data: &Snapshot) -> String {
    if let Some(p) = row.config(projects).filter(|p| !p.name.is_empty()) {
        return p.name.clone();
    }
    if let Some(folder) = row
        .config(projects)
        .and_then(|p| {
            p.directory
                .trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next()
        })
        .filter(|s| !s.is_empty() && !s.ends_with(':'))
    {
        return folder.to_owned();
    }
    if let Some(name) = data.unique_project_name(row.port) {
        return name.to_owned();
    }
    let names = data
        .at(row.ports(projects))
        .into_iter()
        .map(|l| l.name.as_str())
        .collect::<BTreeSet<_>>();
    if names.is_empty() {
        format!("TCP {}", row.port)
    } else {
        names.into_iter().collect::<Vec<_>>().join(" / ")
    }
}

impl GxboardApp {
    pub(in crate::app) fn local_projects(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        stack()
            .gap_0()
            .flex_1()
            .min_h_0()
            .child(
                line()
                    .h(px(72.))
                    .px(px(16.))
                    .flex_none()
                    .child(app_icon("network", tone(2), 36.))
                    .child(
                        stack()
                            .gap(px(2.))
                            .child(title("本机 TCP 项目"))
                            .child(caption(
                                std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows".into()),
                            )),
                    ),
            )
            .child(ws::split(true).child(self.projects_view(window, cx)))
            .into_any_element()
    }

    fn project_host_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let hosts: Vec<_> = self
            .state
            .ssh_profiles
            .iter()
            .filter(|p| p.is_local_config() || matches!(p.kind.as_str(), "" | "ssh"))
            .map(|p| {
                (
                    p.id.clone(),
                    format!("{} · {}", p.name, p.address()),
                    Some(&p.id) == self.features.ops.selected_ssh.as_ref(),
                )
            })
            .collect();
        crate::ui::command_button("project-host", false)
            .icon(crate::app::menus::icon("server"))
            .label("切换主机")
            .tooltip("切换 SSH 服务器")
            .dropdown_menu(move |m, _, _| {
                let mut m = m.min_w(px(210.)).accessibility_label("SSH 主机");
                for (id, label, active) in &hosts {
                    let id = id.clone();
                    let app = owner.clone();
                    m = m.item(
                        PopupMenuItem::new(label.clone())
                            .icon(crate::app::menus::icon("server"))
                            .checked(*active)
                            .on_click(move |_, _, cx| {
                                let _ = app.update(cx, |a, cx| {
                                    if !matches!(a.project_target(), Some(Target::Ssh { .. })) {
                                        return;
                                    }
                                    if !a.state.ssh_profiles.iter().any(|p| {
                                        p.id == id
                                            && (p.is_local_config()
                                                || matches!(p.kind.as_str(), "" | "ssh"))
                                    }) {
                                        return;
                                    }
                                    a.ssh_select(&id, cx);
                                    a.features.ops.tab = PROJECTS;
                                    a.features.ops.detail.files = false;
                                    if a.features.ops.detail.needs_connection(&id)
                                        && !a.features.ops.ssh_running
                                    {
                                        a.connect_selected(cx);
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                m
            })
    }

    fn project_filters(&self, compact: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let selected = self.features.ops.detail.projects.filter;
        let in_menu = compact || Filter::MORE.contains(&selected);
        let (icon, label) = if in_menu {
            selected.title()
        } else {
            ("list-filter", "更多")
        };
        crate::ui::command_button("tcp-filters", false)
            .ghost()
            .icon(crate::app::menus::icon(icon))
            .label(label)
            .tooltip("切换项目分类或查看其他端口")
            .child(kit_icon("chevron-down", 14., fg_muted()))
            .when(in_menu, |b| b.bg(primary_soft()).text_color(accent_ink()))
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.min_w(px(172.)).accessibility_label("项目和端口筛选");
                for filter in Filter::PRIMARY
                    .into_iter()
                    .filter(|_| compact)
                    .chain(Filter::MORE)
                {
                    if filter == Filter::Hidden {
                        menu = menu.separator();
                    }
                    let (icon, label) = filter.title();
                    menu = menu.item(
                        crate::app::menus::command(&owner, icon, label, move |a, cx| {
                            a.filter_projects(filter, cx)
                        })
                        .checked(selected == filter),
                    );
                }
                menu
            })
    }

    pub(in crate::app::ops_ui) fn projects_view(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui = &self.features.ops.detail.projects;
        let Some(expected) = self.project_target_for(self.desktop.layout_page()) else {
            return empty(PROJECTS, "TCP 项目", "请先连接 SSH 服务器").into_any_element();
        };
        let Some(target) = ui.target.as_ref().filter(|t| **t == expected) else {
            let message = match ui.draft.as_ref().map(|d| &d.target) {
                Some(Target::Local) => "请先回到「本机项目」保存或取消端口设置",
                Some(Target::Ssh { .. }) => "请先回到「服务器」的 TCP 项目保存或取消端口设置",
                None => "切换到此窗口后查看监听端口",
            };
            return empty(PROJECTS, "TCP 项目", message).into_any_element();
        };
        let width = self.frame(window).content_width - 16.;
        let mut rows = ui.matches(
            &self.state.tcp_settings,
            &self.features.forms.project_search,
        );
        let totals =
            Filter::PRIMARY.map(|filter| rows.iter().filter(|r| filter.accepts(r)).count());
        let hidden = rows.len() - totals[0];
        rows.retain(|r| ui.filter.accepts(r));
        let unreadable = ui
            .data
            .listeners
            .iter()
            .filter(|l| {
                l.birth == 0
                    && rows
                        .iter()
                        .any(|r| r.ports(&self.state.tcp_settings).contains(&l.port))
            })
            .map(|l| l.port)
            .collect::<BTreeSet<_>>()
            .len();
        let selected = ui.selected_row(&self.state.tcp_settings);
        let busy = ui.running.is_some();
        let locked = ui.draft.is_some() || ui.confirm.is_some();
        let show_detail = selected.is_some() || ui.draft.is_some();
        let split = width >= 960. && show_detail;
        let table_width = if split { width - 380. } else { width };
        let count = rows.len();
        let mut bar = ws::sessions().h(px(48.));
        let mut search_row = None;
        if locked {
            bar = bar
                .child(kit_icon("network", 17., fg_secondary()))
                .child(cell(target.label()).font_weight(WEIGHT_SEMIBOLD));
        } else {
            let remote = *target != Target::Local;
            let compact = width < if remote { 590. } else { 470. };
            if remote {
                bar = bar.child(self.project_host_menu(cx));
            }
            if !compact {
                for (i, filter) in Filter::PRIMARY.into_iter().enumerate() {
                    let (icon, text) = filter.title();
                    let label = if width >= 960. && !ui.time.is_empty() {
                        format!("{text}  {}", totals[i])
                    } else {
                        text.to_owned()
                    };
                    bar = bar.child(
                        self.icon_action(("tcp-tab", i), icon, label, false, cx, move |a, cx| {
                            a.filter_projects(filter, cx);
                        })
                        .ghost()
                        .when(filter == ui.filter, |s| {
                            s.bg(primary_soft()).text_color(accent_ink())
                        }),
                    );
                }
            }
            bar = bar.child(self.project_filters(compact, cx));
            let search = div().min_w_0().flex_1().child(self.input_box(
                InputId::ProjectSearch,
                "项目、端口、PID、地址或目录",
                cx,
            ));
            bar = bar.child(div().flex_1());
            if width >= if remote { 840. } else { 760. } {
                bar = bar.child(search.min_w(px(204.)).max_w(px(300.)));
            } else if !show_detail {
                search_row = Some(ws::sessions().h(px(40.)).child(search));
            }
            if busy {
                bar = bar.child(
                    mini(
                        "tcp-cancel-load",
                        "circle-stop",
                        "停止等待，不撤销已提交操作",
                    )
                    .on_click(cx.listener(|a, _, _, _| {
                        if let Some(token) = &a.features.ops.detail.projects.running {
                            token.store(true, Ordering::Relaxed);
                        }
                    })),
                );
            } else {
                bar = bar.child(
                    mini("tcp-refresh", "refresh-cw", "刷新监听端口 (F5)")
                        .on_click(cx.listener(|a, _, _, cx| a.load_projects(None, cx))),
                );
            }
        }
        let mut body = div().flex().flex_1().min_h_0().min_w_0();
        if !show_detail || split {
            let mut list = stack().gap_0().flex_1().min_h_0().child(
                line()
                    .flex_none()
                    .h(px(34.))
                    .px(px(10.))
                    .gap(px(9.))
                    .bg(inset_color())
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(caption("项目 / 进程").pl(px(24.))),
                    )
                    .child(caption("TCP 端口").w(px(106.)).flex_none())
                    .child(caption("状态").w(px(82.)).flex_none())
                    .when(table_width >= 570., |s| {
                        s.child(caption("访问地址").flex_1())
                    })
                    .when(table_width >= 900., |s| {
                        s.child(caption("源码目录").flex_1())
                    }),
            );
            if count > 0 {
                list = list.child(
                    uniform_list(
                        "tcp-list",
                        count,
                        cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                            range
                                .filter_map(|i| rows.get(i))
                                .map(|row| app.project_row(*row, table_width, cx))
                                .collect()
                        }),
                    )
                    .track_scroll(&ui.scroll)
                    .w_full()
                    .flex_1()
                    .min_h_0(),
                );
            } else {
                let text = if busy {
                    "正在读取监听端口…"
                } else if ui.stale {
                    "没有可用快照，请检查权限或连接后刷新"
                } else if !self.features.forms.project_search.trim().is_empty() {
                    "没有匹配的项目或端口"
                } else {
                    match ui.filter {
                        Filter::Business if hidden > 0 => {
                            "暂未识别到业务项目，可在其他端口中为已有服务设置分类"
                        }
                        Filter::Business | Filter::All => "暂未发现 TCP 监听，启动已有服务后请刷新",
                        Filter::Frontend => "暂未识别到前端项目",
                        Filter::Backend => "暂未识别到后端项目",
                        Filter::Other => "暂无其他项目",
                        Filter::Configured => {
                            "选择监听端口，在「端口设置」中关联源码目录和启动命令"
                        }
                        Filter::Unbound => "没有尚未关联的监听端口",
                        Filter::Hidden => "没有其他端口",
                    }
                };
                list = list.child(
                    stack()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .p_3()
                        .child(kit_icon("network", 30., fg_muted()))
                        .child(caption(text))
                        .when(!busy && !ui.stale && hidden > 0, |s| {
                            s.child(self.icon_action(
                                "tcp-see-others",
                                "radio",
                                format!("查看其他端口 · {hidden}"),
                                false,
                                cx,
                                |a, cx| a.filter_projects(Filter::Hidden, cx),
                            ))
                        }),
                );
            }
            body = body.child(list);
        }
        if show_detail {
            let details = if let Some(confirm) = &ui.confirm {
                self.project_review(confirm, selected, target, cx)
            } else if let Some(draft) = &ui.draft {
                self.project_editor(draft, cx)
            } else if let Some(row) = selected {
                self.project_details(row, target, cx)
            } else {
                div().into_any_element()
            };
            body = body.child(
                stack()
                    .min_h_0()
                    .gap_0()
                    .when(split, |s| {
                        s.flex_none()
                            .w(px(380.))
                            .border_l_1()
                            .border_color(border_soft())
                    })
                    .when(!split, |s| s.flex_1())
                    .child(details),
            );
        }
        let time = if ui.time.is_empty() {
            "未采集".into()
        } else if ui.stale {
            format!("已过期 · {}", ui.time)
        } else {
            ui.time.clone()
        };
        ws::document()
            .child(bar)
            .children(search_row)
            .when(!ui.status.is_empty(), |s| {
                s.child(
                    div()
                        .px_3()
                        .py_1()
                        .text_size(px(13.))
                        .text_color(if ui.stale {
                            danger_text()
                        } else {
                            fg_secondary()
                        })
                        .child(ui.status.clone()),
                )
            })
            .child(body)
            .child(
                ws::sessions()
                    .h(px(30.))
                    .child(caption(format!("{count} 项")).flex_none())
                    .when(
                        width >= 520. && hidden > 0 && ui.filter == Filter::Business,
                        |s| s.child(caption(format!("已收起 {hidden} 项其他端口")).flex_none()),
                    )
                    .when(unreadable > 0, |s| {
                        s.child(
                            caption(format!("{unreadable} 个端口进程不可读"))
                                .text_color(warning_text()),
                        )
                    })
                    .child(div().flex_1())
                    .child(caption(target.label()).truncate())
                    .child(caption(time).flex_none()),
            )
            .into_any_element()
    }

    fn project_row(&self, row: Row, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let ui = &self.features.ops.detail.projects;
        let configs = &self.state.tcp_settings;
        let project = row.config(configs);
        let ports = row.ports(configs);
        let listeners = ui.data.at(ports);
        let (status, color) = if ui.stale || ui.time.is_empty() {
            ("待刷新", fg_muted())
        } else if listeners.is_empty() {
            ("未监听", fg_muted())
        } else if ports.iter().all(|p| listeners.iter().any(|l| l.port == *p)) {
            ("监听中", success_text_color())
        } else {
            ("部分监听", warning_text())
        };
        let name = heading(row, configs, &ui.data);
        let process = listeners
            .first()
            .map(|l| {
                if l.pid == 0 {
                    "PID 不可读".into()
                } else if let Some(tool) = l.framework() {
                    format!("{tool} · PID {}", l.pid)
                } else if name == l.name {
                    format!("PID {}", l.pid)
                } else {
                    format!("{} · PID {}", l.name, l.pid)
                }
            })
            .unwrap_or_else(|| "已配置".into());
        let address = project
            .filter(|p| !p.url.is_empty())
            .map(|p| p.url.clone())
            .unwrap_or_else(|| {
                ui.target
                    .as_ref()
                    .map(|target| ui.data.endpoint(target, row.port).address)
                    .unwrap_or_default()
            });
        let directory = row.directory(configs, &ui.data).unwrap_or("—").to_owned();
        ws::item(
            ("tcp-row", row.port as usize),
            ui.selected == Some(row.port),
        )
        .h(px(52.))
        .w_full()
        .child(
            line()
                .flex_1()
                .child(kit_icon(
                    row.category.icon(),
                    16.,
                    match row.category {
                        Category::Frontend => tone(0),
                        Category::Backend => tone(1),
                        _ => fg_muted(),
                    },
                ))
                .child(
                    stack()
                        .gap(px(2.))
                        .flex_1()
                        .child(
                            div()
                                .text_size(px(13.))
                                .truncate()
                                .font_weight(WEIGHT_SEMIBOLD)
                                .child(name),
                        )
                        .child(caption(format!("{} · {process}", row.category.label())).truncate()),
                ),
        )
        .child(
            div()
                .w(px(106.))
                .flex_none()
                .font_family(MONO)
                .text_size(px(13.))
                .truncate()
                .child(tcp::ports_text(ports)),
        )
        .child(
            line()
                .w(px(82.))
                .flex_none()
                .gap(px(5.))
                .child(div().size(px(7.)).rounded_full().bg(color))
                .child(caption(status).text_color(color)),
        )
        .when(width >= 570., |s| s.child(cell(address).font_family(MONO)))
        .when(width >= 900., |s| {
            s.child(cell(directory).text_color(fg_muted()))
        })
        .on_click(cx.listener(move |a, _, _, cx| {
            if !a.project_input_locked() {
                a.features.ops.detail.projects.selected = Some(row.port);
                a.features.studio.refocus = true;
                cx.notify();
            }
        }))
        .into_any_element()
    }
}

impl GxboardApp {
    fn project_details(&self, row: Row, target: &Target, cx: &mut Context<Self>) -> AnyElement {
        let ui = &self.features.ops.detail.projects;
        let projects = &self.state.tcp_settings;
        let config = row.config(projects);
        let ports = row.ports(projects);
        let listeners = ui.data.at(ports);
        let busy = ui.running.is_some();
        let local = *target == Target::Local;
        let change = Change::new(&ui.data, ports, config);
        let mut info = stack()
            .p(px(14.))
            .child(title(heading(row, projects, &ui.data)))
            .child(caption(format!(
                "TCP {} · {} · {}",
                tcp::ports_text(ports),
                row.category.label(),
                if config.is_some_and(|p| p.automatic) {
                    "已自动记录"
                } else if config.is_some() {
                    "已配置"
                } else {
                    "自动识别"
                }
            )));
        if row.category == Category::Hidden {
            info = info.child(caption(
                "这是系统、应用或未识别的端口。若属于开发项目，可在「端口设置」中调整分类。",
            ));
        }
        if let Some(p) = config.filter(|p| !p.url.is_empty()) {
            info = info.child(caption("项目 URL")).child(self.project_address(
                0,
                p.url.clone(),
                false,
                cx,
            ));
        }
        info = info.child(caption("按端口推测的地址 · 协议和可达性未验证"));
        for &port in ports {
            let endpoint = ui.data.endpoint(target, port);
            info =
                info.child(self.project_address(port, endpoint.address, endpoint.remote_only, cx));
        }
        if let Some(directory) = row.directory(projects, &ui.data) {
            let dir = directory.to_owned();
            let copy = dir.clone();
            info = info
                .child(caption("源码目录"))
                .child(ws::code_block().child(dir.clone()))
                .child(
                    line()
                        .child(self.icon_action(
                            "tcp-open-dir",
                            "folder-open",
                            if local {
                                "打开目录"
                            } else {
                                "远程文件"
                            },
                            false,
                            cx,
                            move |app, cx| {
                                if local {
                                    if !std::path::Path::new(&dir).is_dir() {
                                        app.set_toast("目录不存在或无权访问", cx);
                                    } else if let Err(e) =
                                        std::process::Command::new("explorer.exe").arg(&dir).spawn()
                                    {
                                        app.set_toast(format!("打开失败 · {e}"), cx);
                                    }
                                } else {
                                    app.open_project_files(&dir, cx);
                                }
                            },
                        ))
                        .child(
                            mini("tcp-copy-dir", "copy", "复制源码目录").on_click(cx.listener(
                                move |a, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                    a.set_toast("已复制目录", cx);
                                },
                            )),
                        ),
                );
        } else {
            info = info.child(caption("可在「端口设置」中绑定源码目录"));
        }
        if let Some(p) = config.filter(|p| p.automatic) {
            info = info
                .child(caption("自动识别的启动命令"))
                .child(ws::code_block().child(p.start.clone()))
                .child(caption(
                    "已记在本机。停止后可直接启动，也可在端口设置中修改。",
                ));
        }
        if row.category != Category::Hidden
            && !listeners.is_empty()
            && config.is_none_or(|p| p.start.is_empty())
        {
            info = info.child(caption(
                "未能确认启动命令，若需从面板重启，可在「端口设置」中补充。",
            ));
        }
        info = info.child(caption("实际监听 · 按端口匹配"));
        if listeners.is_empty() {
            info = info.child(caption(if ui.time.is_empty() || ui.stale {
                "暂无有效快照"
            } else {
                "未检测到监听"
            }));
        }
        for l in &listeners {
            let addr = std::net::SocketAddr::new(l.ip, l.port);
            info = info.child(
                stack()
                    .gap(px(4.))
                    .rounded_md()
                    .bg(inset_color())
                    .p_2()
                    .child(div().text_size(px(13.)).child(if l.pid == 0 {
                        "进程不可读，请检查权限".into()
                    } else {
                        match l.framework() {
                            Some(tool) => format!("{tool} · {} · PID {}", l.name, l.pid),
                            None => format!("{} · PID {}", l.name, l.pid),
                        }
                    }))
                    .child(caption(addr.to_string()).font_family(MONO))
                    .when(
                        !l.cwd.is_empty()
                            && row.directory(projects, &ui.data) != Some(l.cwd.as_str()),
                        |s| s.child(caption(format!("工作目录 · {}", l.cwd))),
                    ),
            );
        }
        if change.is_none() {
            info = info.child(
                caption(if listeners.is_empty() {
                    "请在「端口设置」中填写启动命令"
                } else {
                    "无法安全停止单个进程，可配置项目的停止命令"
                })
                .text_color(warning_text()),
            );
        }
        let mut actions = line()
            .flex_none()
            .p(px(12.))
            .border_t_1()
            .border_color(border_soft())
            .child(
                self.icon_action(
                    "tcp-edit",
                    "pencil",
                    "端口设置",
                    false,
                    cx,
                    Self::edit_project,
                )
                .disabled(busy),
            );
        if let Some(change) = change {
            let start = change.starting();
            actions = actions.child(div().flex_1()).child(
                self.icon_action(
                    "tcp-change",
                    if start { "play" } else { "square" },
                    if start { "启动" } else { "停止" },
                    start,
                    cx,
                    |a, cx| {
                        if a.project_input_locked() {
                            return;
                        }
                        let ui = &mut a.features.ops.detail.projects;
                        if ui.running.is_some() || ui.stale {
                            return;
                        }
                        let projects = &a.state.tcp_settings;
                        if let Some(row) = ui.selected_row(projects) {
                            ui.confirm =
                                Change::new(&ui.data, row.ports(projects), row.config(projects))
                                    .map(Confirm::Change);
                            cx.notify();
                        }
                    },
                )
                .disabled(busy || ui.stale || ui.time.is_empty())
                .when(!start, |b| b.text_color(danger_text())),
            );
        }
        stack()
            .flex_1()
            .min_h_0()
            .gap_0()
            .child(
                line()
                    .px_3()
                    .h(px(42.))
                    .flex_none()
                    .border_b_1()
                    .border_color(border_soft())
                    .child(cell("项目详情").font_weight(WEIGHT_SEMIBOLD))
                    .child(
                        mini("tcp-close", "x", "关闭项目详情 (Esc)")
                            .on_click(cx.listener(|a, _, _, cx| a.close_project_detail(cx))),
                    ),
            )
            .child(
                div()
                    .id(("tcp-detail", row.port as usize))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(info),
            )
            .child(actions)
            .into_any_element()
    }

    fn project_address(
        &self,
        port: u16,
        value: String,
        remote_only: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let web = !remote_only && tcp::web_link(&value);
        let copy = value.clone();
        stack()
            .gap_0()
            .child(
                line()
                    .gap(px(3.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .font_family(MONO)
                            .child(value.clone()),
                    )
                    .child(
                        mini(("tcp-url-copy", port as usize), "copy", "复制访问地址").on_click(
                            cx.listener(move |a, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                a.set_toast("已复制访问地址", cx);
                            }),
                        ),
                    )
                    .when(web, |s| {
                        s.child(
                            mini(
                                ("tcp-url-open", port as usize),
                                "external-link",
                                "在浏览器打开",
                            )
                            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&value))),
                        )
                    }),
            )
            .when(remote_only, |s| {
                s.child(caption("仅远端回环地址，可通过 SSH 隧道访问").text_color(warning_text()))
            })
    }

    fn open_project_files(&mut self, directory: &str, cx: &mut Context<Self>) {
        let Some(Target::Ssh { id, .. }) = self.project_target() else {
            return;
        };
        if self
            .state
            .ssh_profiles
            .iter()
            .any(|p| p.id == id && p.options.get("sftp").is_some_and(|v| v == "0"))
        {
            self.set_toast("该主机已关闭 SFTP，可复制目录", cx);
            return;
        }
        let ops = &mut self.features.ops;
        if ops.sftp_running || ops.editing_file.is_some() {
            self.set_toast("请先完成当前远程文件操作", cx);
            return;
        }
        ops.tab = 0;
        ops.detail.files = true;
        self.features.forms.sftp_remote = directory.to_owned();
        self.visit_path(cx);
    }

    fn project_category_menu(
        &self,
        selected: Option<Category>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        crate::ui::form::select_base("tcp-category")
            .w_full()
            .accessibility_label("项目分类")
            .child(kit_icon(
                selected.map_or("list-filter", Category::icon),
                16.,
                fg_secondary(),
            ))
            .child(cell(selected.map_or("自动识别", Category::label)))
            .child(kit_icon("chevron-down", 15., fg_muted()))
            .dropdown_menu(move |mut m, _, _| {
                m = m.min_w(px(180.)).accessibility_label("项目分类");
                for category in [
                    None,
                    Some(Category::Frontend),
                    Some(Category::Backend),
                    Some(Category::Other),
                    Some(Category::Hidden),
                ] {
                    let icon = category.map_or("list-filter", Category::icon);
                    let label = category.map_or("自动识别", Category::label);
                    m = m.item(
                        crate::app::menus::command(&owner, icon, label, move |a, _| {
                            if let Some(draft) = &mut a.features.ops.detail.projects.draft {
                                draft.category = category;
                            }
                        })
                        .checked(selected == category),
                    );
                }
                m
            })
    }

    fn project_editor(&self, draft: &PortSettings, cx: &mut Context<Self>) -> AnyElement {
        let local = draft.target == Target::Local;
        let ui = &self.features.ops.detail.projects;
        let primary = draft.ports[0];
        let mut peers = ui.data.peer_ports(primary);
        if let Some(row) = ui.selected_row(&self.state.tcp_settings) {
            peers.extend_from_slice(&row.ports(&self.state.tcp_settings)[1..]);
        }
        peers.sort_unstable();
        peers.dedup();
        peers.retain(|port| {
            !self.state.tcp_settings.iter().any(|other| {
                other.target == draft.target
                    && !other.automatic
                    && other.ports.first() != Some(&primary)
                    && other.ports.contains(port)
            })
        });
        let mut related = line().flex_wrap();
        for port in &peers {
            let port = *port;
            let selected = draft.ports.contains(&port);
            related = related.child(
                self.icon_action(
                    ("tcp-peer", port as usize),
                    if selected { "check" } else { "link" },
                    format!("TCP {port}"),
                    false,
                    cx,
                    move |a, cx| {
                        if let Some(draft) = &mut a.features.ops.detail.projects.draft {
                            if draft.ports.contains(&port) {
                                draft.ports.retain(|p| *p != port);
                            } else {
                                draft.ports.push(port);
                            }
                            cx.notify();
                        }
                    },
                )
                .when(selected, |s| s.bg(primary_soft()).text_color(accent_ink())),
            );
        }
        let mut folder = line().child(div().min_w_0().flex_1().child(self.input_box(
            InputId::ProjectDirectory,
            if local {
                r"D:\projects\api"
            } else {
                "/srv/api"
            },
            cx,
        )));
        if local {
            folder = folder.child(
                mini("tcp-pick-dir", "folder-open", "选择源码目录")
                    .on_click(cx.listener(|a, _, _, cx| a.pick_project_directory(cx))),
            );
        }
        let fields = stack().gap(px(12.)).p(px(14.))
            .child(title(format!("端口设置 · TCP {primary}")))
            .child(caption("设置只保存在本机。请核对自动识别的目录和启动命令，手动设置优先。"))
            .when(!peers.is_empty(), |s| s.child(caption("同时关联的端口 · 高亮表示共用设置")).child(related))
            .child(crate::ui::form::stacked("项目分类", self.project_category_menu(draft.category, cx)))
            .child(caption("选择「其他端口」可从默认列表收起。未识别的端口保存设置后归入「其他项目」。"))
            .child(self.ops_field("显示名称 · 可选", InputId::ProjectName, "留空使用目录名或进程名", cx))
            .child(crate::ui::form::stacked("源码目录 · 作为命令工作目录", folder))
            .child(caption("自动识别使用进程工作目录，部分服务的部署目录可能与源码目录不同。"))
            .child(self.ops_field("项目 URL · 可选", InputId::ProjectUrl, "https://example.com/api", cx))
            .child(self.ops_field("启动命令 · 可选", InputId::ProjectStart, "例如 npm run dev", cx))
            .child(self.ops_field("停止命令 · 可选", InputId::ProjectStop,
                if local { "例如 npm run stop" } else { "例如 systemctl --user stop api" }, cx))
            .child(caption(if local {
                "使用 cmd.exe 执行。停止命令留空时，可确认结束单个可操作的进程。"
            } else {
                "使用当前 SSH 账户和 /bin/sh 执行。停止命令留空时，可向单个可操作的进程发送 SIGTERM。"
            }))
            .child(caption("请勿在命令或地址中填写密钥。"));
        stack()
            .flex_1()
            .min_h_0()
            .gap_0()
            .child(
                div()
                    .id("tcp-form")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(fields),
            )
            .child(
                line()
                    .flex_none()
                    .p_3()
                    .justify_end()
                    .border_t_1()
                    .border_color(border_soft())
                    .child(self.icon_action(
                        "tcp-edit-cancel",
                        "x",
                        "取消",
                        false,
                        cx,
                        Self::close_project_detail,
                    ))
                    .child(self.icon_action(
                        "tcp-save",
                        "save",
                        "保存设置",
                        true,
                        cx,
                        Self::save_project,
                    )),
            )
            .into_any_element()
    }

    fn pick_project_directory(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &self.features.ops.detail.projects.draft else {
            return;
        };
        let port = draft.ports[0];
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |owner, cx| {
            if let Ok(Ok(Some(paths))) = dialog.await
                && let Some(path) = paths.first()
            {
                let _ = owner.update(cx, |a, cx| {
                    if a.features
                        .ops
                        .detail
                        .projects
                        .draft
                        .as_ref()
                        .is_some_and(|d| {
                            d.ports.first() == Some(&port) && d.target == Target::Local
                        })
                    {
                        a.features.forms.project_directory = path.display().to_string();
                        a.features
                            .issues
                            .retain(|(id, _)| *id != InputId::ProjectDirectory);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn project_review(
        &self,
        confirm: &Confirm,
        row: Option<Row>,
        target: &Target,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let data = &self.features.ops.detail.projects.data;
        let projects = &self.state.tcp_settings;
        let (label, icon, text, danger) = match confirm {
            Confirm::Discard => (
                "放弃更改",
                "trash",
                "端口设置尚未保存，放弃后无法恢复本次编辑。",
                true,
            ),
            Confirm::Change(c) if c.starting() => {
                ("确认启动", "play", "将在目标主机执行以下启动命令。", false)
            }
            Confirm::Change(c) if c.pid.is_none() => (
                "确认停止",
                "square",
                "将执行停止命令，请确认监听进程与项目相符。",
                true,
            ),
            Confirm::Change(_) if *target == Target::Local => (
                "确认停止",
                "square",
                "将强制结束整个进程，可能丢失未保存数据，所有关联端口都会受影响。",
                true,
            ),
            Confirm::Change(_) => (
                "确认停止",
                "square",
                "将向该进程发送 SIGTERM，所有关联端口都会受影响。",
                true,
            ),
        };
        let mut review = stack()
            .p(px(16.))
            .child(title(label))
            .child(caption(target.label()))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(warning_text())
                    .child(text),
            );
        if !matches!(confirm, Confirm::Discard)
            && let Some(row) = row
        {
            review = review
                .child(title(heading(row, projects, data)))
                .child(caption(format!(
                    "项目端口 · {}",
                    tcp::ports_text(row.ports(projects))
                )));
        }
        if let Confirm::Change(action) = confirm {
            if !action.starting()
                && row
                    .and_then(|r| r.config(projects))
                    .is_none_or(|p| p.start.is_empty())
            {
                review = review.child(caption(
                    "停止后将保留端口记录。重新启动前，请先在端口设置中填写启动命令。",
                ));
            }
            if !action.starting()
                && let Some(p) = row.and_then(|r| r.config(projects)).filter(|p| p.automatic)
            {
                review = review
                    .child(caption("已记住启动方式，停止后可直接启动"))
                    .child(caption(p.directory.clone()))
                    .child(ws::code_block().child(p.start.clone()));
            }
            for l in data.at(&action.ports) {
                review = review.child(caption(format!(
                    "TCP {} · {} · PID {}",
                    l.port, l.name, l.pid
                )));
            }
            if action.pid.is_none() {
                review = review
                    .child(caption(if action.directory.is_empty() {
                        "工作目录 · 当前账户的主目录".into()
                    } else {
                        format!("工作目录 · {}", action.directory)
                    }))
                    .child(ws::code_block().child(action.command.clone()));
            }
        }
        stack()
            .flex_1()
            .min_h_0()
            .gap_0()
            .child(
                div()
                    .id("tcp-review")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(review),
            )
            .child(
                line()
                    .p_3()
                    .flex_none()
                    .justify_end()
                    .border_t_1()
                    .border_color(border_soft())
                    .child(self.icon_action(
                        "tcp-reject",
                        "arrow-left",
                        if matches!(confirm, Confirm::Discard) {
                            "继续编辑"
                        } else {
                            "取消"
                        },
                        false,
                        cx,
                        Self::close_project_detail,
                    ))
                    .child(
                        self.icon_action(
                            "tcp-confirm",
                            icon,
                            label,
                            !danger,
                            cx,
                            Self::confirm_project,
                        )
                        .when(danger, |s| s.danger()),
                    ),
            )
            .into_any_element()
    }
}
