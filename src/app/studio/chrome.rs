//! 原生窗口与导航共用一套尺寸。只在这里分配 Dock 空间，工具页面只消费可用宽高。
use super::*;
use crate::app::menus;
use gpui_component::menu::DropdownMenu;

pub(crate) const LAYOUTS: [(&str, &str, &str); 3] = [
    ("top", "顶部导航", "panel-top"),
    ("bottom", "底部 Dock", "panel-bottom"),
    ("side", "侧边导航", "panel-left"),
];

pub(crate) fn is_layout(key: &str) -> bool {
    LAYOUTS.iter().any(|item| item.0 == key)
}

#[derive(Clone, Copy)]
pub(crate) struct Frame {
    pub side: bool,
    pub bottom: bool,
    pub width: f32,
    pub header: f32,
    pub edge: f32,
    pub foot: f32,
    pub height: f32,
}

impl Frame {
    // 顶部最窄时先隐藏字标和选中页文字，显式为窗口三键与拖拽空隙预留宽度。
    // 导航宽度由九个等距槽和唯一的展开标签组成，不能把这个标签重复分摊给每项。
    fn slots(&self) -> (f32, f32) {
        let available = if self.bottom {
            self.width - 44.
        } else if self.width < 1070. {
            self.width - 400.
        } else {
            self.width - 594.
        };
        let label = if available >= 433. { 66. } else { 0. };
        let limit = if self.bottom { 74. } else { 67. };
        (((available - label) / 9.).clamp(34., limit), label)
    }

    pub fn new(layout: &str, width: f32, height: f32) -> Self {
        // 缩小时先收紧装饰边距和导航，高度已扣除面板上下的两条细线。
        let small = width < 980. || height < 710.;
        let edge = if small { 8. } else { 16. };
        let header = if small { 52. } else { 64. };
        let bottom = layout == "bottom";
        let foot = if bottom {
            if small { 56. } else { 78. }
        } else {
            edge
        };
        Self {
            side: layout == "side",
            bottom,
            width,
            header,
            edge,
            foot,
            height: height - header - foot - 2.,
        }
    }
}

impl GxboardApp {
    pub(in crate::app) fn frame(&self, w: &Window) -> Frame {
        let size = w.viewport_size();
        Frame::new(
            &self.state.settings.layout,
            size.width.as_f32(),
            size.height.as_f32(),
        )
    }

    pub(in crate::app) fn set_navigation(&mut self, key: &str) -> bool {
        if !is_layout(key) || self.state.settings.layout == key {
            return false;
        }
        self.state.settings.layout = key.into();
        self.features.studio.hovered_nav = None;
        true
    }

    pub(in crate::app) fn move_navigation(&mut self, key: &str, cx: &mut Context<Self>) {
        // 这里绝不能调用 go 或重新构造页面，否则会重置正在输入的字段和终端焦点。
        if self.set_navigation(key) {
            self.persist();
            cx.notify();
        }
    }

    fn nav_control(
        &self,
        i: usize,
        expanded: bool,
        stacked: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (icon, title) = PAGES[i];
        let active = i == self.page_index();
        // 悬停进度驱动底色和图标，指针快速扫过时背景可连续反向，点击区域保持静止。
        let lift = self.features.studio.nav_lift[i].value;
        let travel = if self.state.settings.reduced_motion || cx.reduce_motion() {
            0.
        } else {
            lift
        };
        let color = if active {
            accent_ink()
        } else {
            fg_secondary().blend(fg_color().opacity(lift))
        };
        let label = expanded || (stacked && active);
        row()
            .id(format!("workspace-{i}"))
            .aria_label(title)
            .flex_none()
            .justify_center()
            .when(stacked, |s| s.flex_col())
            .gap(px(if stacked { 3. } else { 8. }))
            .rounded(px(13.))
            .text_color(color)
            .text_size(px(if stacked { 11. } else { 14. }))
            .font_weight(if active {
                WEIGHT_SEMIBOLD
            } else {
                WEIGHT_MEDIUM
            })
            .cursor_pointer()
            .when(!active, |s| s.bg(hover_fill().opacity(lift)))
            .active(|s| s.bg(primary_soft()).opacity(0.78))
            .tooltip(move |w, cx| {
                Tooltip::new(format!(
                    "{title}    Ctrl+{}",
                    if i == 8 {
                        ",".to_string()
                    } else {
                        (i + 1).to_string()
                    }
                ))
                .build(w, cx)
            })
            .on_hover(cx.listener(move |a, hover: &bool, _, cx| {
                let v = &mut a.features.studio.hovered_nav;
                if *hover {
                    *v = Some(i);
                } else if *v == Some(i) {
                    *v = None;
                }
                cx.notify()
            }))
            .on_click(cx.listener(move |a, _, _, cx| a.visit_page(i, cx)))
            .child(
                kit_icon(icon, if stacked { 20. } else { 18. }, color).with_transformation(
                    Transformation::translate(point(px(0.), px(-2. * travel))),
                ),
            )
            .when(label, |s| s.child(div().whitespace_nowrap().child(title)))
    }

    pub(in crate::app) fn horizontal_nav(
        &self,
        frame: Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.page_index();
        let tall = frame.bottom && frame.foot > 60.;
        let (step, extra) = frame.slots();
        let h = if tall { 44. } else { 36. };
        let mut track = row()
            .flex_none()
            .relative()
            .child(crate::ui::selection_plate(
                Axis::Horizontal,
                self.features.studio.nav.value * step + 2.,
                step + extra - 4.,
                13.,
            ));
        for i in 0..PAGES.len() {
            let open = active == i && extra > 0.;
            let width = if open { step + extra } else { step };
            track = track.child(
                self.nav_control(i, open, false, cx)
                    .w(px(width))
                    .h(px(h))
                    .relative()
                    .when(i == 1 || i == 8, |s| {
                        s.child(div().absolute().left_0().w(px(1.)).h(px(18.)).bg(border()))
                    }),
            );
        }
        row()
            .flex_none()
            .justify_center()
            .rounded_full()
            .p(px(if tall { 6. } else { 4. }))
            .bg(surface_color())
            .border_1()
            .border_color(border())
            .shadow_md()
            .child(track)
            .into_any_element()
    }

    pub(in crate::app) fn side_nav(&self, frame: Frame, cx: &mut Context<Self>) -> AnyElement {
        let width = self.features.studio.rail.value;
        let compact = width < 150.;
        let step = if compact {
            ((frame.height - 94.) / 9.).clamp(40., 63.)
        } else {
            ((frame.height - 148.) / 9.).clamp(35., 46.)
        };
        let mut items = stack()
            .relative()
            .flex_none()
            .child(crate::ui::selection_plate(
                Axis::Vertical,
                step * self.features.studio.nav.value + 1.,
                step - 2.,
                13.,
            ));
        for i in 0..PAGES.len() {
            items = items.child(
                self.nav_control(i, !compact, compact && step >= 51., cx)
                    .h(px(step))
                    .w_full()
                    .when(!compact, |s| s.justify_start().pl(px(15.)).gap(px(14.))),
            );
        }
        let mut links = stack()
            .flex_1()
            .min_h(px(0.))
            .id("quick-links")
            .overflow_y_scroll()
            .gap(px(2.));
        if !compact {
            links = links.child(
                row()
                    .flex_none()
                    .h(px(34.))
                    .pl(px(13.))
                    .pr(px(4.))
                    .text_size(px(12.))
                    .text_color(fg_muted())
                    .child("快捷访问")
                    .child(div().flex_1())
                    .child(
                        mini("edit-links", "plus", "自定义快捷访问")
                            .on_click(cx.listener(|a, _, _, cx| a.edit_links(cx))),
                    ),
            );
        }
        let pinned = chosen_tools(&self.state.quick_tools);
        for i in pinned {
            let item = &LINKS[i];
            links = links.child(
                rail_item(
                    format!("shortcut-{i}"),
                    item.icon,
                    item.label,
                    false,
                    compact,
                )
                .h(px(37.))
                .text_size(px(13.))
                .on_click(cx.listener(move |a, _, _, cx| a.run_entry(item.dest.clone(), cx))),
            );
        }

        stack()
            .w(px(width))
            .h_full()
            .pr(px(10.))
            .flex_none()
            .child(
                stack()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(if compact { 28. } else { 20. }))
                    .bg(rail_color())
                    .border_1()
                    .border_color(border())
                    .py(px(10.))
                    .px(px(6.))
                    .shadow_md()
                    .overflow_hidden()
                    .child(items)
                    .child(
                        div()
                            .h(px(1.))
                            .mx(px(10.))
                            .my(px(8.))
                            .flex_none()
                            .bg(border()),
                    )
                    .child(links),
            )
            .into_any_element()
    }

    pub(in crate::app) fn studio_bar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let f = self.frame(window);
        let top = !f.side && !f.bottom;
        let narrow = f.width < 1070.;
        let owner = cx.weak_entity();
        let layout = self.state.settings.layout.clone();
        let symbol = LAYOUTS
            .iter()
            .find(|l| l.0 == layout)
            .unwrap_or(&LAYOUTS[0])
            .2;
        let task = match &self.features.assistant.task {
            Some(t) if t.review || t.waiting => "等待确认",
            Some(_) => "执行中",
            None => "AI 助手",
        };
        let name = self
            .display_name()
            .chars()
            .take(1)
            .collect::<String>()
            .to_uppercase();
        let active = self.features.home.panel
            || self.features.assistant.task.is_some()
            || self.features.settings.guide == Some(3);
        let drag = || {
            div()
                .flex_1()
                .min_w(px(4.))
                .h_full()
                .window_control_area(WindowControlArea::Drag)
        };
        row()
            .flex_none()
            .w_full()
            .h(px(f.header))
            .pl(px(f.edge + 4.))
            .child(
                row()
                    .flex_none()
                    .gap(px(7.))
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .child(glyph(32.))
                    .when(!top || !narrow, |s| {
                        s.child(
                            div()
                                .text_size(px(20.))
                                .font_family("Segoe UI")
                                .font_weight(WEIGHT_SEMIBOLD)
                                .child(APP_NAME),
                        )
                    }),
            )
            .when(f.side && f.width >= 1000., |s| {
                s.child(
                    mini(
                        "collapse-left",
                        if self.state.settings.collapsed {
                            "panel-left-open"
                        } else {
                            "panel-left-close"
                        },
                        "折叠或展开侧栏",
                    )
                    .ml(px(12.))
                    .on_click(cx.listener(|a, _, _, cx| {
                        a.state.settings.collapsed = !a.state.settings.collapsed;
                        a.persist();
                        cx.notify();
                    })),
                )
            })
            .when(!top && self.page_index() != 0, |s| {
                s.child(div().mx(px(16.)).h(px(20.)).w(px(1.)).bg(border()))
                    .child(
                        super::super::command_button("back-home", false)
                            .ghost()
                            .child(kit_icon("arrow-left", 16., fg_secondary()))
                            .child("返回工作台")
                            .on_click(cx.listener(|a, _, _, cx| a.visit_page(0, cx))),
                    )
            })
            .child(drag())
            .when(top, |s| s.child(self.horizontal_nav(f, cx)).child(drag()))
            .child(
                row()
                    .flex_none()
                    .gap(px(2.))
                    .child(
                        mini("search-everywhere", "search", "搜索命令或资源    Ctrl+K")
                            .when(self.features.settings.guide == Some(2), |b| {
                                b.border_1().border_color(accent_color())
                            })
                            .on_click(cx.listener(|a, _, _, cx| a.open_palette(cx))),
                    )
                    .child(
                        mini("move-navigation", symbol, "切换导航位置").dropdown_menu(
                            move |mut m, _, _| {
                                m = m.check_side(gpui_component::Side::Right);
                                for (key, label, icon) in LAYOUTS {
                                    m = m.item(
                                        menus::command(&owner, icon, label, move |a, cx| {
                                            a.move_navigation(key, cx)
                                        })
                                        .checked(layout == key),
                                    );
                                }
                                m.separator().item(menus::command(
                                    &owner,
                                    "list",
                                    "自定义快捷访问",
                                    Self::edit_links,
                                ))
                            },
                        ),
                    )
                    .child(
                        mini(
                            "daylight",
                            if is_dark() { "sun" } else { "moon" },
                            "切换外观",
                        )
                        .on_click(cx.listener(|a, _, _, cx| a.theme_toggle(cx))),
                    )
                    .child(
                        super::super::command_button("open-assistant", false)
                            .ghost()
                            .tooltip(task)
                            .accessibility_label(task)
                            .h(px(32.))
                            .px(px(7.))
                            .when(active, |s| s.bg(primary_soft()))
                            .child(kit_icon(
                                "sparkles",
                                18.,
                                if active { accent_ink() } else { fg_secondary() },
                            ))
                            .when(
                                !top && !narrow && self.features.assistant.task.is_some(),
                                |s| s.child(task),
                            )
                            .on_click(cx.listener(|a, _, _, cx| {
                                if !a.nav_locked() {
                                    a.toggle_assistant(cx);
                                    cx.notify()
                                }
                            })),
                    )
                    .child(
                        row()
                            .id("account")
                            .aria_label("个人空间")
                            .size(px(29.))
                            .mx(px(5.))
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(border())
                            .text_size(px(13.))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .bg(relief(picked_color(), surface_color()))
                            .cursor_pointer()
                            .hover(|s| s.border_color(accent_color()))
                            .tooltip(|w, cx| Tooltip::new("个人空间").build(w, cx))
                            .child(name)
                            .on_click(cx.listener(|a, _, _, cx| a.profile(cx))),
                    ),
            )
            .child(div().w(px(1.)).h(px(20.)).mx(px(6.)).bg(border()))
            .child(self.window_buttons())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Frame, is_layout};

    #[test]
    fn header_reserves_window_controls_and_drag_area() {
        // 实测开发字标比正式版更宽。覆盖每个断点的前后，防止关闭键再次被挤出。
        for width in 780..=1800 {
            let frame = Frame::new("top", width as f32, 850.);
            let (slot, extra) = frame.slots();
            let brand = if width < 1070 { 52. } else { 218. };
            assert!(
                brand + 326. + 10. + slot * 9. + extra + 8. <= frame.width,
                "{width}"
            );
            assert!(slot >= 34.);
        }
    }

    #[test]
    fn dock_keeps_the_content_inside_the_window() {
        for key in ["top", "bottom", "side", "unknown"] {
            let f = Frame::new(key, 780., 590.);
            assert_eq!(f.header + f.height + 2. + f.foot, 590.);
            assert!(f.height >= 480.);
            assert_eq!(f.bottom, key == "bottom");
            assert_eq!(f.side, key == "side");
            assert_eq!(is_layout(key), key != "unknown");
        }
    }
}
