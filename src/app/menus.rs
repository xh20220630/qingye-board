use super::GxboardApp;
use gpui::{prelude::*, *};
use gpui_component::{Icon, Sizable, Size, menu::PopupMenuItem};

pub(super) fn icon(name: &'static str) -> Icon {
    Icon::default()
        .path(format!("icons/{name}.svg"))
        .with_size(Size::Size(px(17.)))
}

/// 菜单只引用窗口的弱句柄，关闭过渡结束时不能重新激活已经销毁的工作区。
pub(super) fn command(
    owner: &WeakEntity<GxboardApp>,
    glyph: &'static str,
    label: &'static str,
    action: impl Fn(&mut GxboardApp, &mut Context<GxboardApp>) + 'static,
) -> PopupMenuItem {
    let owner = owner.clone();
    PopupMenuItem::new(label)
        .icon(icon(glyph))
        .on_click(move |_, _, cx| {
            let _ = owner.update(cx, |app, cx| {
                action(app, cx);
                cx.notify();
            });
        })
}

pub(super) fn described(
    owner: &WeakEntity<GxboardApp>,
    glyph: &'static str,
    title: &'static str,
    detail: &'static str,
    action: impl Fn(&mut GxboardApp, &mut Context<GxboardApp>) + 'static,
) -> PopupMenuItem {
    let owner = owner.clone();
    PopupMenuItem::element(move |_, _| {
        div()
            .flex()
            .flex_col()
            .py(px(4.))
            .min_w(px(0.))
            .child(title)
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(crate::theme::fg_secondary())
                    .child(detail),
            )
    })
    .accessibility_label(format!("{title}，{detail}"))
    .icon(icon(glyph))
    .on_click(move |_, _, cx| {
        let _ = owner.update(cx, |app, cx| {
            action(app, cx);
            cx.notify();
        });
    })
}

pub(super) fn choices(
    mut menu: gpui_component::menu::PopupMenu,
    owner: &WeakEntity<GxboardApp>,
    choices: &'static [&'static str],
    selected: usize,
    glyph: impl Fn(&str) -> &'static str,
    select: fn(&mut GxboardApp, usize),
) -> gpui_component::menu::PopupMenu {
    menu = menu.check_side(gpui_component::Side::Right);
    for (i, &label) in choices.iter().enumerate() {
        menu = menu.item(
            command(owner, glyph(label), label, move |app, _| select(app, i))
                .checked(i == selected),
        );
    }
    menu
}
