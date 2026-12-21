//! 表单预览只保存输入状态。示例开关、菜单和按钮不会调用服务器、数据库或用例保存逻辑。
use super::{catalog::group, *};
use crate::ui::form::{Field, Kind};
use gpui_component::{Disableable, dialog::DialogEntrance, input::TextareaState};
use std::{cell::Cell, rc::Rc};

pub(super) struct Examples {
    name: Entity<InputState>,
    host: Entity<InputState>,
    password: Entity<InputState>,
    port: Entity<InputState>,
    notes: Entity<TextareaState>,
    fixed: Entity<InputState>,
    disabled: Entity<InputState>,
    address: Entity<InputState>,
    key: Entity<InputState>,
    value: Entity<InputState>,
    protocol: usize,
    method: usize,
    partial: Option<bool>,
    auth: usize,
    remember: bool,
    forward: bool,
    enabled: bool,
    _port_change: Subscription,
}

impl Examples {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Self {
        let input = |w: &mut Window, cx: &mut App, text: &'static str, hint: &'static str| {
            cx.new(|cx| InputState::new(w, cx).placeholder(hint).default_value(text))
        };
        let port = input(window, cx, "70000", "端口");
        // 校验说明只在示例端口改变后刷新。切换主题时编辑实体及其光标保持不变。
        let port_change = window.subscribe(&port, cx, |_, event: &InputEvent, w, _| {
            if matches!(event, InputEvent::Change) {
                w.refresh();
            }
        });
        Self {
            name: input(window, cx, "青也工作室", "连接名称"),
            host: input(window, cx, "studio.local", "IP 或主机名"),
            password: cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(true)
                    .default_value("preview-only")
            }),
            port,
            notes: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .rows(3)
                    .placeholder("记录连接用途或环境信息")
            }),
            fixed: input(window, cx, "工作台 / 服务器", "所在位置"),
            disabled: input(window, cx, "跟随系统设置", "代理设置"),
            address: input(window, cx, "https://api.example.com/users", "请求 URL"),
            key: input(window, cx, "id", "参数名"),
            value: input(window, cx, "42", "参数值"),
            protocol: 0,
            method: 0,
            partial: None,
            auth: 0,
            remember: true,
            forward: false,
            enabled: true,
            _port_change: port_change,
        }
    }
}

/// 菜单打开时捕获当前选项，点击后只更新预览宿主并恢复 Kit 原有的键盘焦点。
fn chooser(
    id: &'static str,
    names: &'static [&'static str],
    selected: usize,
    tint: Option<fn(&str) -> Rgba>,
    change: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    // 只有 HTTP 方法有固定语义色，协议和保存位置继续使用普通字段颜色。
    form::select(id, names[selected])
        .when_some(tint, |s, color| {
            s.text_color(color(names[selected]))
                .font_weight(WEIGHT_BOLD)
        })
        .w_full()
        .dropdown_menu(move |mut m, _, _| {
            m = m.min_w(px(194.)).check_side(gpui_component::Side::Right);
            for (i, &label) in names.iter().enumerate() {
                let change = change.clone();
                let item = if let Some(color) = tint {
                    PopupMenuItem::element(move |_, _| div().text_color(color(label)).child(label))
                        .accessibility_label(label)
                } else {
                    PopupMenuItem::new(label)
                };
                m = m.item(
                    item.checked(i == selected)
                        .on_click(move |_, w, cx| change(i, w, cx)),
                );
            }
            m
        })
}

impl Playground {
    pub(super) fn form_examples(
        &self,
        pane_width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let d = &self.fields;
        let owner = cx.weak_entity();
        let protocol = chooser(
            "form-protocol",
            &["SSH", "SFTP", "RDP"],
            d.protocol,
            None,
            move |i, _, cx| {
                let _ = owner.update(cx, |this, cx| {
                    this.fields.protocol = i;
                    cx.notify();
                });
            },
        );
        let identity = line().gap(px(20.)).flex_wrap().children(
            ["密码", "私钥", "SSH Agent"]
                .into_iter()
                .enumerate()
                .map(|(i, name)| {
                    form::radio(("form-auth", i))
                        .label(name)
                        .checked(d.auth == i)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fields.auth = i;
                            cx.notify();
                        }))
                }),
        );
        // 右栏有足够空间时名称与协议并排，窄窗退回完整行。复用输入实体，不丢失光标或草稿。
        let name = form::row("连接名称 *", 86., Field::new(&d.name, "连接名称"));
        let wide = pane_width >= 664.;
        let protocol = form::row("协议", if wide { 36. } else { 86. }, protocol);
        let heading = if wide {
            line()
                .gap(px(20.))
                .child(div().flex_1().min_w_0().child(name))
                .child(div().w(px(190.)).flex_none().child(protocol))
        } else {
            stack().gap(px(form::ROW_GAP)).child(name).child(protocol)
        };
        let connection = stack()
            .gap(px(form::ROW_GAP))
            .child(heading)
            .child(form::row("主机", 86., Field::new(&d.host, "主机")))
            .child(form::row("认证方式", 86., identity.min_h(px(form::HEIGHT))))
            .child(form::row(
                "密码",
                86.,
                Field::new(&d.password, "密码")
                    .kind(Kind::Secret)
                    .disabled(d.auth != 0),
            ))
            .child(form::row(
                "备注",
                86.,
                form::textarea(&d.notes, "备注", px(79.).into(), false, false, window, cx),
            ));
        let selected = line()
            .gap(px(22.))
            .flex_wrap()
            .child(
                form::checkbox("form-remember")
                    .label("记住密码")
                    .checked(d.remember)
                    .on_click(cx.listener(|this, value: &bool, _, cx| {
                        this.fields.remember = *value;
                        cx.notify();
                    })),
            )
            .child(
                form::checkbox("form-mixed")
                    .label("全选参数")
                    .checked(d.partial == Some(true))
                    .indeterminate(d.partial.is_none())
                    .on_click(cx.listener(|this, value: &bool, _, cx| {
                        this.fields.partial = Some(*value);
                        cx.notify();
                    })),
            )
            .child(
                form::checkbox("form-disabled")
                    .label("不可用")
                    .disabled(true),
            )
            .child(
                form::switch("form-forward")
                    .label("端口转发")
                    .checked(d.forward)
                    .on_click(cx.listener(|this, value: &bool, _, cx| {
                        this.fields.forward = *value;
                        cx.notify();
                    })),
            );
        let invalid = d
            .port
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .map_or(true, |p| p == 0);
        let states = stack()
            .gap(px(form::ROW_GAP))
            .child(form::row(
                "只读",
                86.,
                Field::new(&d.fixed, "只读位置").readonly(),
            ))
            .child(form::row(
                "禁用",
                86.,
                Field::new(&d.disabled, "代理设置").disabled(true),
            ))
            .child(form::row(
                "端口",
                86.,
                stack()
                    .gap(px(5.))
                    .child(
                        Field::new(&d.port, "端口")
                            .kind(Kind::Number)
                            .invalid(invalid),
                    )
                    .when(invalid, |s| {
                        s.child(form::error("请输入 1 到 65535 之间的端口号"))
                    }),
            ));
        // 地址框和键值表只在内存中编辑，预览页没有请求执行入口。
        let owner = cx.weak_entity();
        let request = line()
            .gap(px(8.))
            .child(div().w(px(100.)).flex_none().child(chooser(
                "form-http-method",
                &["GET", "POST", "PATCH", "DELETE"],
                d.method,
                Some(ui::request::method_color),
                move |i, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.fields.method = i;
                        cx.notify();
                    });
                },
            )))
            .child(
                div().min_w_0().flex_1().child(
                    Field::new(&d.address, "请求 URL")
                        .kind(Kind::Address)
                        .clearable(false),
                ),
            );
        let grid = line()
            .w_full()
            .border_1()
            .border_color(border())
            .bg(rail_color())
            .rounded(px(spacing().radius))
            .overflow_hidden()
            .child(
                div().flex_none().px(px(12.)).child(
                    form::checkbox("form-grid")
                        .accessibility_label("启用参数")
                        .checked(d.enabled)
                        .on_click(cx.listener(|this, v: &bool, _, cx| {
                            this.fields.enabled = *v;
                            cx.notify();
                        })),
                ),
            )
            .children(
                [(&d.key, "参数名"), (&d.value, "参数值")].map(|(input, label)| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .border_l_1()
                        .border_color(border_soft())
                        .child(Field::new(input, label).kind(Kind::Cell))
                }),
            );
        let search = line()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Field::new(&self.search, "查找资源").kind(Kind::Search)),
            )
            .child(self.filter_menu(cx));
        // 分组只负责区分相关设置，不给单个字段再套一层边框。统一左右边线，让标签列纵向对齐。
        let section = |label: &'static str, content: Div| {
            group(label, content)
                .w_full()
                .p(px(16.))
                .rounded(px(12.))
                .border_1()
                .border_color(border_soft())
                .bg(surface_color().blend(fg_color().opacity(if is_dark() {
                    0.018
                } else {
                    0.012
                })))
        };
        stack()
            .w_full()
            .max_w(px(880.))
            .gap(px(14.))
            .pb(px(10.))
            .child(section("连接信息", connection))
            .child(section("复选框与开关", selected))
            .child(section("字段状态与校验", states))
            .child(section(
                "搜索与表格编辑",
                stack()
                    .gap(px(12.))
                    .child(search)
                    .child(request)
                    .child(grid),
            ))
    }
}

/// 每次打开都创建独立草稿。关闭窗口释放订阅，重开后恢复脱敏的示例地址。
pub(super) fn show_dialog(window: &mut Window, cx: &mut App) {
    let name = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value("用户详情")
            .placeholder("用例名称")
    });
    let destination = Rc::new(Cell::new(0));
    let reveal = Rc::new(Cell::new(false));
    let expanded = Rc::new(Cell::new(false));
    let name_change = window.subscribe(&name, cx, |_, event: &InputEvent, w, _| {
        if matches!(event, InputEvent::Change) {
            w.refresh();
        }
    });
    // 与工作台一致，普通弹窗只做短距离淡入，键盘触发立即就位。
    let entrance = if window.last_input_was_keyboard() {
        DialogEntrance::None
    } else {
        DialogEntrance::FadeSlide
    };
    window.open_dialog(cx, move |dialog, _, cx| {
        // 订阅只和本次弹窗同寿，名称清空时展示正式表单使用的错误反馈。
        let _keep_alive = &name_change;
        let empty = name.read(cx).value().trim().is_empty();
        let field = stack()
            .gap(px(5.))
            .child(Field::new(&name, "用例名称").invalid(empty))
            .when(empty, |s| s.child(form::error("请填写用例名称")));
        let target = destination.clone();
        let selector = chooser(
            "sample-destination",
            &["工作台", "用户服务", "订单服务"],
            target.get(),
            None,
            move |index, w, _| {
                target.set(index);
                w.refresh();
            },
        );
        let address = if reveal.get() {
            "https://api.example.com/users?id=42"
        } else {
            "https://api.example.com/users?id=***"
        };
        let button = {
            let show = reveal.clone();
            form::reveal_button(show.get()).on_click(move |_, w, _| {
                show.set(!show.get());
                w.refresh();
            })
        };
        let expand = {
            let show = expanded.clone();
            form::details_button(show.get()).on_click(move |_, w, _| {
                show.set(!show.get());
                w.refresh();
            })
        };
        let panel = stack()
            .gap(px(16.))
            .child(form::case_fields(field, selector))
            .child(form::request_line("GET", address, button, expand))
            .when(expanded.get(), |s| {
                s.child(form::request_details(
                    "示例数据，仅在此窗口显示",
                    format!("GET  {address}\n\n请求头\nAccept: application/json"),
                ))
            });
        form::case_dialog(dialog_surface(dialog, entrance), "保存新用例")
            .overlay_closable(false)
            .child(panel)
            .footer(
                DialogFooter::new()
                    .child(
                        form::action("sample-cancel", false)
                            .label("取消")
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        form::action("sample-done", true)
                            .label("保存新用例")
                            .disabled(empty)
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    ),
            )
    });
}
