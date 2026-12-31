// 纸面与墨线：整个逻辑画布共用的手绘外观。参考手绘讲解动画的纸面、网格和两遍描线。
use super::{
    drawing::{Lcg, seed_of},
    ui::{row, subtle},
};
use crate::theme::is_dark;
use gpui::*;
use gpui_component::tooltip::Tooltip;

pub(super) const HAND: &str = "KaiTi";

pub(super) fn paper() -> Rgba {
    rgb(if is_dark() { 0x1c1b18 } else { 0xfbf8f0 })
}

pub(super) fn ink() -> Rgba {
    rgb(if is_dark() { 0xefe9dc } else { 0x1f1e1c })
}

pub(super) fn ink_soft() -> Rgba {
    ink().opacity(0.68)
}

pub(super) fn ink_faint() -> Rgba {
    ink().opacity(0.13)
}

pub(super) fn red() -> Rgba {
    rgb(if is_dark() { 0xf0705a } else { 0xd2412b })
}

pub(super) fn blue() -> Rgba {
    rgb(if is_dark() { 0x7fb0f5 } else { 0x2b6fd6 })
}

pub(super) fn green() -> Rgba {
    rgb(if is_dark() { 0x6fc48a } else { 0x3f8f5a })
}

pub(super) fn orange() -> Rgba {
    rgb(if is_dark() { 0xf0b24a } else { 0xcf8410 })
}

pub(super) fn tone(i: usize) -> Rgba {
    [blue(), green(), orange(), red()][i % 4]
}

fn kit_icon(icon: &'static str, size: f32, color: Rgba) -> gpui::Svg {
    gpui::svg()
        .path(format!("icons/{icon}.svg"))
        .size(px(size))
        .text_color(color)
}

fn wobble(rng: &mut Lcg, amp: f32) -> Point<Pixels> {
    point(px(rng.next() * amp), px(rng.next() * amp))
}

// 把点列按固定间距加密，直线段上也有足够的点可以抖。
fn resample(points: &[Point<Pixels>], step: f32) -> Vec<Point<Pixels>> {
    let mut out = vec![points[0]];
    for pair in points.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let dx = (to.x - from.x).as_f32();
        let dy = (to.y - from.y).as_f32();
        let n = ((dx.hypot(dy) / step).ceil() as usize).max(1);
        for i in 1..=n {
            out.push(from + (to - from) * (i as f32 / n as f32));
        }
    }
    out
}

// 沿点列画两遍手绘线：每个点都抖一点，再用平滑曲线连起来，第二遍略细略淡。
// t 是已经画出的比例，返回笔尖位置。
pub(super) fn stroke(
    points: &[Point<Pixels>],
    ink: Rgba,
    weight: f32,
    seed: u64,
    t: f32,
    window: &mut Window,
) -> Option<(Point<Pixels>, Point<Pixels>)> {
    if points.len() < 2 || t <= 0. {
        return None;
    }
    let dense = resample(points, 13.);
    if dense.len() < 2 {
        return None;
    }
    let upto = (((dense.len() - 1) as f32) * t.clamp(0., 1.)).ceil() as usize;
    let upto = upto.clamp(1, dense.len() - 1);
    let mut tip = dense[upto];
    let mut before = dense[upto - 1];
    for pass in 0..2u64 {
        let mut rng = Lcg(seed ^ pass.wrapping_mul(0x9e3779b97f4a7c15));
        let amp = if pass == 0 { 1.5 } else { 2.4 };
        let shaken: Vec<Point<Pixels>> = dense[..=upto]
            .iter()
            .map(|p| *p + wobble(&mut rng, amp))
            .collect();
        let mut path = PathBuilder::stroke(px(if pass == 0 { weight } else { weight * 0.72 }));
        path.move_to(shaken[0]);
        for i in 1..shaken.len() - 1 {
            path.curve_to((shaken[i] + shaken[i + 1]) * 0.5, shaken[i]);
        }
        path.line_to(shaken[shaken.len() - 1]);
        if let Ok(path) = path.build() {
            window.paint_path(path, if pass == 0 { ink } else { ink.opacity(0.6) });
        }
        if pass == 0 {
            before = shaken[shaken.len() - 2];
            tip = shaken[shaken.len() - 1];
        }
    }
    // 还没画完时，笔尖跟着线走。
    if t < 1. {
        pencil(tip, window);
    }
    Some((before, tip))
}

// 画到一半时跟着笔尖走的铅笔。
pub(super) fn pencil(tip: Point<Pixels>, window: &mut Window) {
    let mut body = PathBuilder::stroke(px(7.));
    body.move_to(tip + point(px(7.), px(-7.)));
    body.line_to(tip + point(px(28.), px(-28.)));
    if let Ok(path) = body.build() {
        window.paint_path(path, rgb(0xf2c14e));
    }
    let mut lead = PathBuilder::stroke(px(3.5));
    lead.move_to(tip);
    lead.line_to(tip + point(px(7.), px(-7.)));
    if let Ok(path) = lead.build() {
        window.paint_path(path, ink());
    }
}

// 箭头：先画线，再在笔尖补两笔箭头。
pub(super) fn arrow(
    points: &[Point<Pixels>],
    ink: Rgba,
    weight: f32,
    seed: u64,
    t: f32,
    window: &mut Window,
) {
    let Some((before, tip)) = stroke(points, ink, weight, seed, t, window) else {
        return;
    };
    if t < 0.85 {
        return;
    }
    let dx = (tip.x - before.x).as_f32();
    let dy = (tip.y - before.y).as_f32();
    let mut path = PathBuilder::stroke(px(weight));
    for sign in [-0.5f32, 0.5] {
        let angle = dy.atan2(dx) + std::f32::consts::PI + sign;
        path.move_to(tip + point(px(angle.cos() * 11.), px(angle.sin() * 11.)));
        path.line_to(tip);
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

// 方框的四个圆角。每个角的半径都不一样，框才不像用尺子画的。
fn corners(bounds: Bounds<Pixels>, radius: f32, seed: u64) -> Vec<Point<Pixels>> {
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();
    let base = radius.min(w * 0.3).min(h * 0.42).max(2.);
    let quarter = std::f32::consts::FRAC_PI_2;
    let centers = [
        (base, base),
        (w - base, base),
        (w - base, h - base),
        (base, h - base),
    ];
    let starts = [
        std::f32::consts::PI,
        std::f32::consts::PI + quarter,
        0.,
        quarter,
    ];
    let mut rng = Lcg(seed ^ 0x51ed270b);
    let mut points = Vec::new();
    for k in 0..4 {
        let r = base * (0.7 + 0.6 * rng.next());
        let (cx, cy) = centers[k];
        for i in 0..=5 {
            let angle = starts[k] + quarter * i as f32 / 5.;
            points.push(bounds.origin + point(px(cx + r * angle.cos()), px(cy + r * angle.sin())));
        }
    }
    points.push(points[0]);
    points
}

// 手绘圆角方框，转角处稍有出头。
pub(super) fn sketch_box(
    bounds: Bounds<Pixels>,
    radius: f32,
    ink: Rgba,
    weight: f32,
    seed: u64,
    t: f32,
    window: &mut Window,
) {
    if bounds.size.width.as_f32() < 8. || bounds.size.height.as_f32() < 8. {
        return;
    }
    // 描线向内收两像素，整条线都落在容器里，不会被边缘裁掉一半。
    let area = Bounds::new(
        bounds.origin + point(px(2.), px(2.)),
        size(bounds.size.width - px(4.), bounds.size.height - px(4.)),
    );
    let mut points = corners(area, radius, seed);
    let overlap: Vec<_> = points[1..4].to_vec();
    points.extend(overlap);
    stroke(&points, ink, weight, seed, t, window);
}

// 手绘圆圈，首尾不完全闭合。
pub(super) fn sketch_ring(
    center: Point<Pixels>,
    radius: f32,
    ink: Rgba,
    weight: f32,
    seed: u64,
    t: f32,
    window: &mut Window,
) {
    let mut points = Vec::new();
    let steps = 26;
    for i in 0..=steps + 3 {
        let angle = -std::f32::consts::FRAC_PI_2 + i as f32 / steps as f32 * std::f32::consts::TAU;
        points.push(center + point(px(radius * angle.cos()), px(radius * 1.08 * angle.sin())));
    }
    stroke(&points, ink, weight, seed, t, window);
}

// 排线填充，用来标出重点。
pub(super) fn hatch(bounds: Bounds<Pixels>, ink: Rgba, window: &mut Window) {
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();
    let mut path = PathBuilder::stroke(px(1.1));
    let mut x = -h;
    while x < w {
        let from = x.max(0.);
        let to = (x + h).min(w);
        path.move_to(bounds.origin + point(px(from), px(h - (from - x))));
        path.line_to(bounds.origin + point(px(to), px(h - (to - x))));
        x += 9.;
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, ink.opacity(0.22));
    }
}

// 纸面网格。
pub(super) fn grid(bounds: Bounds<Pixels>, window: &mut Window) {
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();
    let mut path = PathBuilder::stroke(px(1.));
    let mut x = 20.;
    while x < w {
        path.move_to(bounds.origin + point(px(x), px(0.)));
        path.line_to(bounds.origin + point(px(x), px(h)));
        x += 40.;
    }
    let mut y = 20.;
    while y < h {
        path.move_to(bounds.origin + point(px(0.), px(y)));
        path.line_to(bounds.origin + point(px(w), px(y)));
        y += 40.;
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, ink().opacity(if is_dark() { 0.05 } else { 0.075 }));
    }
}

pub(super) fn text(
    content: &str,
    at: Point<Pixels>,
    size: f32,
    color: Rgba,
    center: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let mut run = window.text_style().to_run(content.len());
    run.color = color.into();
    let line = window
        .text_system()
        .shape_line(content.to_owned().into(), px(size), &[run], None);
    let origin = if center {
        at - point(line.width * 0.5, px(size * 0.62))
    } else {
        at
    };
    let _ = line.paint(origin, px(size * 1.35), TextAlign::Left, None, window, cx);
}

// 在面板外沿画一圈手绘描线，作为第一个子元素垫在内容下面。
pub(super) fn outline(seed: u64, color: Rgba, weight: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| sketch_box(bounds, 9., color, weight + 0.6, seed, 1., window),
    )
    .absolute()
    .inset_0()
}

// 一条横贯容器的分隔线。
pub(super) fn rule(seed: u64, color: Rgba) -> impl IntoElement {
    div().absolute().left_0().right_0().bottom_0().h(px(6.)).child(canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let y = bounds.origin.y + px(3.);
            let a = point(bounds.left(), y);
            let b = point(bounds.right(), y);
            stroke(&[a, b], color, 1.5, seed, 1., window);
        },
    ))
}

// 手绘描线的按钮。接口与组件库的图标按钮一致：disabled、on_click。
pub(super) struct InkButton {
    el: Stateful<Div>,
    off: bool,
}

impl InkButton {
    pub(super) fn disabled(mut self, yes: bool) -> Self {
        self.off |= yes;
        self
    }

    pub(super) fn selected(self, yes: bool) -> Self {
        Self {
            el: if yes {
                self.el.bg(blue().opacity(0.18))
            } else {
                self.el
            },
            ..self
        }
    }

    pub(super) fn on_click(
        self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            el: if self.off {
                self.el
            } else {
                self.el.on_click(listener)
            },
            ..self
        }
    }
}

impl IntoElement for InkButton {
    type Element = AnyElement;

    fn into_element(self) -> AnyElement {
        if self.off {
            self.el.opacity(0.35).cursor_default().into_any_element()
        } else {
            self.el.into_any_element()
        }
    }
}

// 纯图标按钮：手绘描线、悬停提示和无障碍名称。
pub(super) fn ink_mini(
    id: impl Into<ElementId>,
    icon: &'static str,
    tip: &'static str,
) -> InkButton {
    InkButton {
        el: row()
            .id(id)
            .aria_label(tip)
            .flex_none()
            .size(px(32.))
            .justify_center()
            .rounded(px(13.))
            .cursor_pointer()
            .hover(|s| s.bg(subtle()))
            .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
            .child(outline(seed_of(tip), ink().opacity(0.6), 1.5))
            .child(kit_icon(icon, 17., ink_soft()).flex_none()),
        off: false,
    }
}

// 图标加文字的按钮。
pub(super) fn ink_action(
    id: impl Into<ElementId>,
    icon: &'static str,
    label: &'static str,
) -> InkButton {
    InkButton {
        el: row()
            .id(id)
            .aria_label(label)
            .flex_none()
            .h(px(38.))
            .gap(px(7.))
            .px(px(12.))
            .text_size(px(16.))
            .font_family(HAND)
            .text_color(ink())
            .rounded(px(13.))
            .cursor_pointer()
            .hover(|s| s.bg(subtle()))
            .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
            .child(outline(seed_of(label), ink().opacity(0.85), 1.9))
            .child(kit_icon(icon, 16., ink_soft()).flex_none())
            .child(label),
        off: false,
    }
}

pub(super) fn seeded(name: &str, index: usize) -> u64 {
    seed_of(&format!("{name}-{index}"))
}
