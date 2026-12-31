use super::*;
use chrono::{Datelike, Local, Timelike};
use gpui_component::tooltip::Tooltip;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DesktopApp {
    Home,
    Canvas,
    Servers,
    Voice,
    Cast,
    Bookmarks,
    Notes,
    Settings,
    Projects,
    Entertainment,
    Images,
    Library,
    Activity,
}

use DesktopApp::*;

const LAUNCHERS: [&[DesktopApp]; 2] = [
    &[Notes, Canvas, Voice, Cast, Entertainment, Activity],
    &[Bookmarks, Images, Projects, Servers, Settings],
];

impl DesktopApp {
    // 顺序与命令面板、助手和 Ctrl+数字 共用；桌面图标可以独立排序。
    pub(crate) const ALL: [Self; 13] = [
        Home,
        Canvas,
        Servers,
        Voice,
        Cast,
        Bookmarks,
        Notes,
        Settings,
        Projects,
        Entertainment,
        Images,
        Library,
        Activity,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Home => "桌面",
            Canvas => "逻辑画布",
            Servers => "服务器",
            Voice => "语音工作室",
            Cast => "青野设备",
            Bookmarks => "浏览器书签",
            Notes => "笔记",
            Settings => "设置",
            Projects => "本机项目",
            Entertainment => "娱乐",
            Images => "图床",
            Library => "最近使用与收藏",
            Activity => "行为记录",
        }
    }

    fn artwork(self) -> String {
        let (light, dark, mark) = match self {
            Activity => return include_str!("../../assets/studio/glyph-activity.svg").to_owned(),
            Home => (
                "65eed3",
                "047074",
                r##"<path d="M60 13 16 52l27 2-9 29 46-43-28-2z" fill="white"/><path d="m43 54-9 29 22-33-40 2z" fill="#bff4ed"/>"##,
            ),
            Notes => (
                "fffdf6",
                "f2eee1",
                r##"<path d="M0 0h96v28H0z" fill="#ffbc24"/><path d="M0 27h96" stroke="#df9021" stroke-width="2"/><path d="M0 43h96M0 57h96M0 71h96" stroke="#c3ccd2" stroke-width="2"/><path d="M21 0v96" stroke="#fb796e" opacity=".6"/><g transform="rotate(39 63 54)"><path d="M56 24q0-5 7-5t7 5v47l-7 13-7-13z" fill="#403848"/><path d="M56 26h14v43H56z" fill="#f5842d"/><path d="M56 26h6v43h-6z" fill="#ffbc46"/><path d="M56 69h14l-7 10z" fill="#edce99"/></g>"##,
            ),
            Canvas => (
                "be98ff",
                "6342de",
                r##"<path d="M48 33v13H25v17m23-17h23v17" fill="none" stroke="white" stroke-width="5"/><rect x="31" y="15" width="34" height="23" rx="7" fill="white"/><rect x="12" y="57" width="27" height="22" rx="6" fill="#ffd27f"/><rect x="57" y="57" width="27" height="22" rx="6" fill="#9cfce6"/>"##,
            ),
            Voice => (
                "505077",
                "181932",
                r##"<g fill="none" stroke-width="7" stroke-linecap="round"><path d="M16 44v9" stroke="#ff7355"/><path d="M27 33v29" stroke="#ff9965"/><path d="M38 21v53" stroke="#ff547c"/><path d="M49 36v24" stroke="white"/><path d="M60 27v42" stroke="#cab3ff"/><path d="M71 34v28" stroke="#7cbfff"/><path d="M82 44v9" stroke="#84ecf0"/></g>"##,
            ),
            Cast => (
                "68dfff",
                "1160dc",
                r##"<g fill="none" stroke="white" stroke-width="5" stroke-linejoin="round" stroke-linecap="round"><rect x="13" y="20" width="64" height="44" rx="6"/><path d="M39 65v9m-12 0h24"/><rect x="56" y="38" width="27" height="42" rx="6" fill="#236fd7"/><path d="M67 73h5" stroke="#b5f5ff" stroke-width="3"/></g>"##,
            ),
            Entertainment => (
                "ff9475",
                "e02368",
                r##"<circle cx="48" cy="48" r="33" fill="#670d6d" opacity=".25"/><circle cx="48" cy="48" r="30" fill="none" stroke="#ffc681" stroke-width="4" stroke-dasharray="100 11"/><path d="M39 32Q39 29 43 31L66 45Q71 48 66 51L43 65Q39 67 39 63Z" fill="white"/>"##,
            ),
            Bookmarks => (
                "ffb65a",
                "f35a35",
                r##"<g transform="rotate(12 49 48)"><rect x="29" y="19" width="45" height="61" rx="6" fill="#ad3836" opacity=".4"/><rect x="26" y="16" width="45" height="61" rx="6" fill="#ffe7bd"/></g><g transform="rotate(-9 43 47)"><rect x="19" y="17" width="45" height="61" rx="6" fill="white"/><path d="M32 17h17v35l-8-6-9 6Z" fill="#e94b4b"/><path d="M30 63h23" stroke="#e0cbb5" stroke-width="4" stroke-linecap="round"/></g>"##,
            ),
            Projects => (
                "63dab7",
                "008c7a",
                r##"<path d="M13 24Q13 18 20 18h19l9 9h28q7 0 7 7v36q0 7-7 7H20q-7 0-7-7Z" fill="#acf8e1"/><rect x="13" y="32" width="70" height="45" rx="7" fill="#f3fff9"/><path d="m39 46-10 9 10 8m18-17 10 9-10 8m-6-21-6 25" stroke="#008c7a" stroke-width="4" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"##,
            ),
            Servers => (
                "8099bc",
                "273448",
                r##"<g fill="#142236"><rect x="16" y="19" width="64" height="26" rx="7"/><rect x="16" y="51" width="64" height="26" rx="7"/></g><path d="M28 32h20M28 64h20" stroke="#d5eaff" stroke-width="4" stroke-linecap="round"/><circle cx="67" cy="32" r="4" fill="#69ffc5"/><circle cx="67" cy="64" r="4" fill="#69ffc5"/>"##,
            ),
            Settings => (
                "e2e6ed",
                "778394",
                r##"<circle cx="48" cy="48" r="38" fill="#455063"/><g stroke="#dce2e9" fill="none"><circle cx="48" cy="48" r="29" stroke-dasharray="4 3" stroke-width="10"/><circle cx="48" cy="48" r="21" stroke-width="9"/><circle cx="48" cy="48" r="11" stroke-width="3"/></g><circle cx="48" cy="48" r="8" fill="#1d2738"/>"##,
            ),
            Images => (
                "77dbfe",
                "3f7de7",
                r##"<rect x="13" y="17" width="70" height="62" rx="10" fill="#f0fbff"/><circle cx="62" cy="36" r="10" fill="#ffb53a"/><path d="m17 64 20-28 28 38H22q-5 0-5-5Z" fill="#2ccaa3"/><path d="m30 74 39-25 10 14v5q0 6-6 6Z" fill="#368589"/>"##,
            ),
            Library => (
                "7fc5fb",
                "267af0",
                r##"<path d="M12 29q0-8 8-8h18l8 9h30q8 0 8 8v30q0 7-7 7H20q-8 0-8-7z" fill="#bcf0ff"/><rect x="12" y="36" width="72" height="40" rx="7" fill="white"/><path d="m48 41 5 10 12 2-9 8 2 11-10-6-10 6 2-11-9-8 12-2z" fill="#ffa932"/>"##,
            ),
        };
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="192" height="192" viewBox="0 0 96 96">
        <defs><linearGradient id="base" x2="0" y2="1"><stop stop-color="#{light}"/><stop offset="1" stop-color="#{dark}"/></linearGradient>
        <clipPath id="clip"><rect x="1" y="1" width="94" height="94" rx="23"/></clipPath></defs>
        <g clip-path="url(#clip)"><rect width="96" height="96" fill="url(#base)"/>{mark}
        <path d="M0 40 Q25 45 95 14V0H0Z" fill="white" opacity=".09"/>
        <rect x="2" y="2" width="92" height="92" rx="22" stroke="white" stroke-opacity=".32" stroke-width="2" fill="none"/></g></svg>"##
        )
    }
}

pub(crate) fn app_icon(app: DesktopApp, width: f32) -> Img {
    static ICONS: [OnceLock<Arc<Image>>; DesktopApp::ALL.len()] =
        [const { OnceLock::new() }; DesktopApp::ALL.len()];
    let icon = ICONS[app as usize].get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            app.artwork().into_bytes(),
        ))
    });
    img(icon.clone()).size(px(width)).flex_none()
}

pub(crate) fn wallpaper() -> Img {
    static WALLS: [OnceLock<Arc<Image>>; 2] = [const { OnceLock::new() }; 2];
    let dark = is_dark();
    let wall = WALLS[dark as usize].get_or_init(|| {
        let svg = include_str!("../../assets/studio/ridges.svg");
        let source = if dark {
            svg.to_owned()
        } else {
            svg.replace("#101d32", "#aad9ed")
                .replace("#29495b", "#ebf6f6")
                .replace("#66888a", "#ffddc2")
                .replace("#fbd39a", "#ff9e58")
                .replace("#44696d", "#b4d6d0")
                .replace("#28545e", "#a1c9cc")
                .replace("#193d4e", "#7ab5b3")
                .replace("#142e40", "#84bcb2")
                .replace("#0c2534", "#629e9c")
                .replace("#071c2a", "#397984")
        };
        Arc::new(Image::from_bytes(ImageFormat::Svg, source.into_bytes()))
    });
    img(wall.clone())
        .absolute()
        .inset_0()
        .size_full()
        .object_fit(ObjectFit::Cover)
}

pub(crate) fn launchpad(
    extent: gpui::Size<Pixels>,
    user: &str,
    mut bind: impl FnMut(DesktopApp, Stateful<Div>) -> Stateful<Div>,
    search: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> AnyElement {
    let w = extent.width.as_f32();
    let h = extent.height.as_f32();
    let small = h < 594. || w < 820.;
    let cell = ((w - 56.) / LAUNCHERS[0].len() as f32).min(if small { 125. } else { 154. });
    let icon = (cell * 0.51).min(h * 0.118).clamp(46., 82.);
    let now = Local::now();
    let weekday =
        ["一", "二", "三", "四", "五", "六", "日"][now.weekday().num_days_from_monday() as usize];
    let greet = match now.hour() {
        5..=10 => "早上好",
        11..=13 => "中午好",
        14..=17 => "下午好",
        _ => "晚上好",
    };
    let ink = if is_dark() {
        rgb(0xf4fbff)
    } else {
        rgb(0x142f3a)
    };
    let clock = if small { 58. } else { (h * 0.122).min(98.) };
    let mut panel = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .h_full()
        .items_center()
        .justify_center()
        .text_color(ink)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .text_size(px(if small { 14. } else { 16. }))
                .font_weight(WEIGHT_MEDIUM)
                .child(format!("{}月{}日  星期{}", now.month(), now.day(), weekday))
                .child(div().size(px(3.)).rounded_full().bg(ink.opacity(0.65)))
                .child(
                    div()
                        .max_w(px(190.))
                        .truncate()
                        .child(format!("{greet}，{user}")),
                ),
        )
        .child(
            div()
                .font_family("Segoe UI")
                .font_weight(WEIGHT_REGULAR)
                .text_size(px(clock))
                .line_height(px(clock * 1.14))
                .child(now.format("%H:%M").to_string()),
        )
        .child(search(
            div()
                .id("desktop-search")
                .focusable()
                .tab_stop(true)
                .focus_visible(|s| s.border_color(accent_ink()).bg(surface_color()))
                .aria_label("搜索应用和资源")
                .cursor_pointer()
                .mt(px(if small { 12. } else { 24. }))
                .mb(px(if small { 18. } else { 36. }))
                .flex()
                .items_center()
                .gap(px(9.))
                .w(px((w * 0.53).min(440.)))
                .h(px(if small { 39. } else { 45. }))
                .rounded_full()
                .pl(px(17.))
                .pr(px(13.))
                .shadow_md()
                .border_1()
                .border_color(rgba(0xffffff50))
                .bg(surface_color().opacity(if is_dark() { 0.55 } else { 0.76 }))
                .hover(|s| s.bg(surface_color().opacity(0.92)))
                .active(|s| s.opacity(0.85))
                .child(kit_icon("search", 17., ink))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(14.))
                        .child("搜索应用、命令或笔记"),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(ink)
                        .rounded(px(6.))
                        .px(px(7.))
                        .py(px(2.))
                        .bg(ink.opacity(0.10))
                        .child("Ctrl+K"),
                ),
        ));
    for apps in LAUNCHERS {
        let mut row = div().flex().items_center();
        for &app in apps {
            let label = app.name();
            let i = app as usize;
            let tile = div()
                .id(format!("launch-{i}"))
                .debug_selector(move || format!("launch-{i}"))
                .aria_label(label)
                .focusable()
                .tab_stop(true)
                .focus_visible(|s| s.bg(ink.opacity(0.14)).border_1().border_color(ink))
                .cursor_pointer()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .w(px(cell))
                .h(px(icon + if small { 44. } else { 58. }))
                .gap(px(if small { 6. } else { 10. }))
                .rounded(px(19.))
                .hover(|s| s.bg(ink.opacity(0.10)))
                .active(|s| s.bg(ink.opacity(0.16)))
                .tooltip(move |w, cx| Tooltip::new(format!("打开{label}")).build(w, cx))
                .child(
                    div()
                        .size(px(icon))
                        .rounded(px(icon * 0.25))
                        .shadow_lg()
                        .child(app_icon(app, icon)),
                )
                .child(
                    div()
                        .font_weight(WEIGHT_SEMIBOLD)
                        .text_size(px(if small { 13. } else { 14. }))
                        .child(label),
                );
            row = row.child(bind(app, tile));
        }
        panel = panel.child(row);
    }
    panel
        .pb(px(if small { 10. } else { 36. }))
        .into_any_element()
}
