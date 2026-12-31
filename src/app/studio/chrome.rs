//! 原生窗口与导航共用一套尺寸。只在这里分配 Dock 空间，工具页面只消费可用宽高。
use super::*;
use crate::app::desktop::Rect;
use crate::app::menus;
use crate::ui::desktop::{app_icon, launchpad};
use gpui_component::{Disableable, menu::DropdownMenu};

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
    pub rail: f32,
    pub foot: f32,
    pub title: f32,
    pub bottom_inset: f32,
    pub height: f32,
    pub content_width: f32,
    pub stage_width: f32,
    pub stage_height: f32,
    pub rect: Rect,
}

impl Frame {
    pub fn top(&self) -> bool {
        !self.bottom && !self.side
    }
    fn new(layout: &str, collapsed: bool, width: f32, height: f32, desktop: &Desktop) -> Self {
        let small = width < 980. || height < 710.;
        let side = layout == "side";
        let bottom = !side && layout != "top";
        let rail = if !side {
            0.
        } else if small || collapsed {
            60.
        } else {
            172.
        };
        let header = if small { 40. } else { 46. };
        let foot = if side {
            0.
        } else if small {
            56.
        } else {
            78.
        };
        let stage_width = (width - rail).max(1.);
        let stage_height = (height - header - foot).max(1.);
        let page = desktop.layout_page();
        let rect = desktop.bounds(stage_width, stage_height);
        let title = if page == DesktopApp::Home {
            0.
        } else if small {
            34.
        } else {
            39.
        };
        let bottom_inset = if title == 0. || desktop.maximized(page) {
            0.
        } else {
            12.
        };
        let edge = if title > 0. { 2. } else { 0. };
        Self {
            side,
            bottom,
            width,
            rail,
            header,
            foot,
            title,
            bottom_inset,
            height: (rect.height - title - edge - bottom_inset).max(1.),
            content_width: (rect.width - edge).max(1.),
            stage_width,
            stage_height,
            rect,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DockState {
    Closed,
    Foreground,
    Visible,
    Minimized,
}

impl DockState {
    fn for_app(desktop: &Desktop, app: DesktopApp) -> Self {
        if app == desktop.page() {
            Self::Foreground
        } else if !desktop.open(app) {
            Self::Closed
        } else if desktop.visible(app) {
            Self::Visible
        } else {
            Self::Minimized
        }
    }

    fn label(self, app: DesktopApp) -> String {
        let name = app.name();
        match (app, self) {
            (DesktopApp::Home, Self::Foreground) => "当前为桌面".into(),
            (DesktopApp::Home, _) => "显示桌面 · 收起所有窗口".into(),
            (_, Self::Foreground) => format!("{name} · 当前窗口"),
            (_, Self::Visible) => format!("{name} · 切换到前台"),
            (_, Self::Minimized) => format!("{name} · 已最小化，点击恢复"),
            (_, Self::Closed) => format!("打开{name}"),
        }
    }

    fn indicator(self, f: Frame) -> Option<Div> {
        let mark = div().rounded_full();
        let mark = match self {
            Self::Closed => return None,
            Self::Foreground => mark
                .bg(accent_ink())
                .w(px(if f.side { 3. } else { 14. }))
                .h(px(if f.side { 14. } else { 3. })),
            Self::Visible => mark.size(px(5.)).bg(fg_secondary()),
            Self::Minimized => mark.size(px(6.)).border_1().border_color(fg_secondary()),
        };
        Some(
            row()
                .absolute()
                .justify_center()
                .when(f.side, |s| {
                    s.w(px(6.))
                        .h(px(14.))
                        .right(px(if f.rail > 90. { 7. } else { -3. }))
                })
                .when(!f.side, |s| {
                    s.w(px(14.))
                        .h(px(6.))
                        .bottom(px(if f.foot > 60. { 0. } else { -2. }))
                })
                .child(mark),
        )
    }
}

impl GxboardApp {
    pub(in crate::app) fn frame(&self, w: &Window) -> Frame {
        let size = w.viewport_size();
        let prefs = &self.state.settings;
        Frame::new(
            &prefs.layout,
            prefs.collapsed,
            size.width.as_f32(),
            size.height.as_f32(),
            &self.desktop,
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
        // 这里绝不能调用 go 或重新构造页面，否则会重置正在输入的字段和编辑器焦点。
        if self.set_navigation(key) {
            self.persist();
            cx.notify();
        }
    }

    pub(in crate::app) fn launchpad(
        &self,
        size: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        launchpad(
            size,
            self.display_name(),
            |app, button| {
                let id = app as usize;
                button.on_click(cx.listener(move |a, _, _, cx| a.visit_page(id, cx)))
            },
            |search| search.on_click(cx.listener(|a, _, _, cx| a.open_palette(cx))),
        )
    }

    fn dock_apps(&self) -> Vec<DesktopApp> {
        use DesktopApp::*;
        let mut apps = vec![Home, Library, Notes, Canvas, Voice, Cast, Entertainment];
        apps.extend(
            [Bookmarks, Images, Projects, Servers]
                .into_iter()
                .filter(|&app| self.desktop.open(app)),
        );
        apps.push(Settings);
        apps
    }

    fn dock_item(
        &self,
        app: DesktopApp,
        f: Frame,
        step: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let i = app as usize;
        let state = DockState::for_app(&self.desktop, app);
        let active = state == DockState::Foreground;
        let expanded = f.rail > 90.;
        let compact = !f.side && f.foot <= 60.;
        let lift = self.features.studio.nav_lift[i].value;
        let travel = if cx.reduce_motion() { 0. } else { lift };
        let size = if expanded {
            29.
        } else if f.side {
            33.
        } else if f.foot > 60. {
            43.
        } else {
            32.
        };
        let label = state.label(app);
        row()
            .id(format!("workspace-{i}"))
            .debug_selector(move || format!("workspace-{i}"))
            .aria_label(label.clone())
            .focusable()
            .tab_stop(true)
            .focus_visible(|s| s.bg(picked_color()).border_1().border_color(accent_ink()))
            .relative()
            .flex_none()
            .cursor_pointer()
            .w(px(if f.side { f.rail - 22. } else { step }))
            .h(px(if f.side {
                step
            } else if compact {
                36.
            } else {
                54.
            }))
            .when(!expanded, |s| s.justify_center())
            .when(expanded, |s| s.pl(px(8.)).gap(px(10.)).text_size(px(13.)))
            .rounded(px(11.))
            .when(active && expanded, |s| s.bg(picked_color()))
            .when(!active && expanded, |s| s.bg(hover_fill().opacity(lift)))
            .active(|s| s.opacity(0.72))
            .tooltip(move |w, cx| {
                let shortcut = match app {
                    DesktopApp::Library | DesktopApp::Images => String::new(),
                    _ => format!("    Ctrl+{}", (i + 1) % 10),
                };
                Tooltip::new(format!("{label}{shortcut}")).build(w, cx)
            })
            .on_hover(cx.listener(move |a, hovered: &bool, _, cx| {
                let item = &mut a.features.studio.hovered_nav;
                if *hovered {
                    *item = Some(i);
                } else if *item == Some(i) {
                    *item = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |a, _, _, cx| {
                a.dismiss_assistant();
                a.visit_page(i, cx);
            }))
            .child(
                app_icon(app, size + if f.side { 0. } else { 5. * travel })
                    .when(!f.side, |s| {
                        s.mb(px(if compact { 6. } else { 4. } + travel * 5.))
                    })
                    .when(f.side && !expanded, |s| s.mr(px(3.))),
            )
            .when(expanded, |s| s.child(app.name()))
            .children(state.indicator(f))
    }

    fn dock(&self, f: Frame, cx: &mut Context<Self>) -> Div {
        let apps = self.dock_apps();
        let n = apps.len() as f32;
        let step = if f.side {
            ((f.stage_height - 44.) / n).min(if f.rail > 90. { 48. } else { 46. })
        } else {
            ((f.width - 80.) / n).min(if f.foot > 60. { 60. } else { 49. })
        };
        let mut track = row()
            .flex_none()
            .justify_center()
            .p(px(5.))
            .border_1()
            .when(f.side, |s| s.flex_col())
            .rounded(px(if f.foot > 60. { 22. } else { 16. }))
            .border_color(if is_dark() {
                rgba(0xffffff40)
            } else {
                rgba(0xffffffc0)
            })
            .bg(relief(
                surface_color().opacity(0.86),
                rail_color().opacity(0.80),
            ))
            .shadow_lg();
        for app in apps {
            if matches!(app, DesktopApp::Notes | DesktopApp::Settings) {
                track = track.child(
                    div()
                        .bg(fg_muted().opacity(0.45))
                        .flex_none()
                        .when(f.side, |s| s.w(px(24.)).h(px(1.)).my(px(4.)))
                        .when(!f.side, |s| s.h(px(26.)).w(px(1.)).mx(px(6.))),
                );
            }
            track = track.child(self.dock_item(app, f, step, cx));
        }
        track
    }

    pub(in crate::app) fn horizontal_nav(&self, f: Frame, cx: &mut Context<Self>) -> AnyElement {
        row()
            .w_full()
            .flex_none()
            .h(px(f.foot))
            .justify_center()
            .child(self.dock(f, cx))
            .into_any_element()
    }

    pub(in crate::app) fn side_nav(&self, f: Frame, cx: &mut Context<Self>) -> AnyElement {
        row()
            .w(px(f.rail))
            .h_full()
            .flex_none()
            .justify_center()
            .child(self.dock(f, cx))
            .into_any_element()
    }

    pub(super) fn quick_menu(
        &self,
        id: &'static str,
        icon: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let owner = cx.weak_entity();
        let pinned = chosen_tools(&self.state.quick_tools);
        mini(id, icon, "快捷访问")
            .dropdown_menu(move |mut m, _, _| {
                for &i in &pinned {
                    let item = &LINKS[i];
                    if item.key == "douyin" {
                        let owner = owner.clone();
                        m = m.item(
                            gpui_component::menu::PopupMenuItem::element(move |_, _| {
                                row()
                                    .gap(px(8.))
                                    .child(entertainment::logo(17.))
                                    .child(item.label)
                            })
                            .accessibility_label(item.label)
                            .on_click(move |_, _, cx| {
                                let _ =
                                    owner.update(cx, |a, cx| a.run_entry(item.dest.clone(), cx));
                            }),
                        );
                        continue;
                    }
                    m = m.item(menus::command(
                        &owner,
                        item.icon,
                        item.label,
                        move |a, cx| a.run_entry(item.dest.clone(), cx),
                    ));
                }
                m.separator().item(menus::command(
                    &owner,
                    "list",
                    "自定义快捷访问",
                    Self::edit_links,
                ))
            })
            .into_any_element()
    }

    pub(in crate::app) fn studio_bar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let f = self.frame(window);
        let top = f.top();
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
            None if self.features.assistant.unread => "查看回答",
            None => "青野 AI · Ctrl+J",
        };
        let name = self
            .display_name()
            .chars()
            .take(1)
            .collect::<String>()
            .to_uppercase();
        let active = self.features.assistant.visible
            || self.features.assistant.unread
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
            .bg(surface_color().opacity(0.80))
            .border_b_1()
            .border_color(border_soft())
            .pl(px(14.))
            .child(
                row()
                    .flex_none()
                    .gap(px(7.))
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .child(app_icon(DesktopApp::Home, 24.))
                    .when(f.width >= 805. || !crate::DEVELOPMENT, |s| {
                        s.child(
                            div()
                                .text_size(px(15.))
                                .font_weight(WEIGHT_SEMIBOLD)
                                .child(APP_NAME),
                        )
                    }),
            )
            .when(f.side && f.width >= 980., |s| {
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
            .child(
                mini("history-back", "arrow-left", "后退    Alt+←")
                    .ml(px(12.))
                    .disabled(!self.can_travel(false))
                    .on_click(cx.listener(|a, _, _, cx| a.travel(false, cx))),
            )
            .child(
                mini("history-forward", "arrow-right", "前进    Alt+→")
                    .disabled(!self.can_travel(true))
                    .on_click(cx.listener(|a, _, _, cx| a.travel(true, cx))),
            )
            .child(drag())
            .child(
                row()
                    .flex_none()
                    .gap(px(2.))
                    .child(
                        mini("search-everywhere", "search", "搜索命令或资源    Ctrl+K")
                            .when(self.desktop.active().is_some() && f.width >= 960., |b| {
                                b.w_auto()
                                    .px_2()
                                    .gap_2()
                                    .child("搜索")
                                    .child(shortcut("Ctrl+K"))
                            })
                            .when(self.features.settings.guide == Some(2), |b| {
                                b.border_1().border_color(accent_color())
                            })
                            .on_click(cx.listener(|a, _, _, cx| a.open_palette(cx))),
                    )
                    .child(self.quick_menu("quick-access", "star", cx))
                    .child(mini("move-navigation", symbol, "导航位置").dropdown_menu(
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
                            m
                        },
                    ))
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
                            .child(crate::app::assistant::orb(22.))
                            .when(
                                !top && !narrow
                                    && (self.features.assistant.task.is_some()
                                        || self.features.assistant.unread),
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
            .when(self.desktop.active().is_some() && f.width >= 925., |s| {
                s.child(
                    div()
                        .mx(px(10.))
                        .text_size(px(13.))
                        .font_weight(WEIGHT_MEDIUM)
                        .child(chrono::Local::now().format("%H:%M").to_string()),
                )
            })
            .child(div().w(px(1.)).h(px(20.)).mx(px(6.)).bg(border()))
            .child(self.window_buttons())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Desktop, DesktopApp, DockState, Frame, LAYOUTS};

    #[test]
    fn dock_distinguishes_hidden_windows_from_visible_background_windows() {
        use DesktopApp::{Home, Notes, Settings};
        use DockState::{Closed, Foreground, Minimized, Visible};
        let mut desktop = Desktop::default();
        assert_eq!(DockState::for_app(&desktop, Notes), Closed);
        desktop.activate(Notes);
        desktop.activate(Settings);
        assert_eq!(DockState::for_app(&desktop, Notes), Visible);
        assert_eq!(DockState::for_app(&desktop, Settings), Foreground);
        desktop.activate(Home);
        assert_eq!(DockState::for_app(&desktop, Home), Foreground);
        assert_eq!(DockState::for_app(&desktop, Settings), Minimized);
        assert_eq!(DockState::for_app(&desktop, Notes), Minimized);
        desktop.activate(Notes);
        assert_eq!(DockState::for_app(&desktop, Notes), Foreground);
        assert_eq!(DockState::for_app(&desktop, Settings), Visible);
    }

    #[test]
    fn window_stays_inside_the_stage_after_resizing_and_switching_docks() {
        let mut desktop = Desktop::default();
        desktop.activate(DesktopApp::Notes);
        for (w, h) in [(780., 590.), (820., 640.), (1320., 850.), (1920., 1080.)] {
            for (layout, _, _) in LAYOUTS {
                let f = Frame::new(layout, false, w, h, &desktop);
                assert!(f.rail + f.rect.x + f.rect.width <= w + 0.01);
                assert!(f.header + f.rect.y + f.rect.height + f.foot <= h + 0.01);
                assert!(f.height >= 435.);
            }
        }
    }
}
