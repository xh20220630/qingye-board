//! 表单预览只保存输入状态。示例开关、菜单和按钮不会建立连接或写入配置。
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
    protocol: usize,
    partial: Option<bool>,
    auth: usize,
    remember: bool,
    forward: bool,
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
            name: input(window, cx, "青野工作室", "连接名称"),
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
            fixed: input(window, cx, "桌面 / 服务器", "所在位置"),
            disabled: input(window, cx, "跟随系统设置", "代理设置"),
            protocol: 0,
            partial: None,
            auth: 0,
            remember: true,
            forward: false,
            _port_change: port_change,
        }
    }
}

/// 菜单打开时捕获当前选项，点击后只更新预览宿主并恢复 Kit 原有的键盘焦点。
fn chooser(
    id: &'static str,
    names: &'static [&'static str],
    selected: usize,
    change: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    form::select(id, names[selected])
        .w_full()
        .dropdown_menu(move |mut m, _, _| {
            m = m.min_w(px(194.)).check_side(gpui_component::Side::Right);
            for (i, &label) in names.iter().enumerate() {
                let change = change.clone();
                m = m.item(
                    PopupMenuItem::new(label)
                        .checked(i == selected)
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
                    .label("全选服务器")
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
            .child(section("资源搜索", search))
    }
}

/// 每次打开都创建独立草稿。关闭弹窗时一并释放本次订阅。
pub(super) fn show_dialog(window: &mut Window, cx: &mut App) {
    let name = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value("青野工作室")
            .placeholder("连接名称")
    });
    let protocol = Rc::new(Cell::new(0));
    let name_change = window.subscribe(&name, cx, |_, event: &InputEvent, w, _| {
        if matches!(event, InputEvent::Change) {
            w.refresh();
        }
    });
    // 键盘触发时立即就位，避免动画期间焦点错位。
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
            .child(Field::new(&name, "连接名称").invalid(empty))
            .when(empty, |s| s.child(form::error("请填写连接名称")));
        let target = protocol.clone();
        let selector = chooser(
            "sample-protocol",
            &["SSH", "SFTP", "RDP"],
            target.get(),
            move |index, w, _| {
                target.set(index);
                w.refresh();
            },
        );
        let panel = stack()
            .gap(px(form::ROW_GAP))
            .child(form::row("连接名称 *", 86., field))
            .child(form::row("协议", 86., selector));
        dialog_surface(dialog, entrance)
            .w(px(480.))
            .title_with_icon(
                "新建服务器连接",
                kit_icon("server", 21., fg_color()).flex_none(),
            )
            .description("仅预览表单，不会连接服务器或保存配置。")
            .overlay_closable(false)
            .child(panel)
            .footer(
                DialogFooter::new()
                    .child(
                        ui::action_button("sample-cancel", "x", "取消", false)
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        ui::action_button("sample-done", "check", "完成", true)
                            .disabled(empty)
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    ),
            )
    });
}
