use super::{animation::Focus, dot, number, pen::ARROW_WIDTH};
use crate::{app::logic_canvas::ui::paper, theme::*};
use gpui::{prelude::*, *};
use std::{cell::Cell, rc::Rc};

type Position = Point<Pixels>;

// 直接取本帧排版后的格子中心，缩放、换行或滚动时无需估算原点。
#[derive(Default, Clone)]
pub(super) struct Anchors([Rc<Cell<Option<Position>>>; 3]);

impl Anchors {
    pub fn mark(&self, slot: usize) -> impl IntoElement + use<> {
        let position = self.0[slot].clone();
        canvas(
            move |bounds, _, _| position.set(Some(bounds.center())),
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
    }
}

fn travel(from: Position, to: Position, t: f32) -> Position {
    let u = ease_in_out(t.clamp(0., 1.));
    from + (to - from) * u
}

fn chip(center: Position, text: &str, color: Rgba, width: f32, window: &mut Window, cx: &mut App) {
    let mut run = window.text_style().to_run(text.len());
    run.color = color.into();
    run.font.weight = WEIGHT_SEMIBOLD;
    let font = (width / (text.len() as f32 * 0.63)).clamp(10., 15.);
    let line = window
        .text_system()
        .shape_line(text.to_owned().into(), px(font), &[run], None);
    let w = (line.width + px(10.)).max(px(28.));
    let origin = center - point(w * 0.5, px(12.));
    window.paint_quad(quad(
        Bounds::new(origin, size(w, px(24.))),
        px(6.),
        paper().blend(color.opacity(0.12)),
        px(1.),
        color.opacity(0.62),
        BorderStyle::Solid,
    ));
    let _ = line.paint(origin, px(24.), TextAlign::Center, Some(w), window, cx);
}

pub(super) fn calculation(
    row: &[f64],
    vector: &[f64],
    focus: Focus,
    anchors: Anchors,
    t: f32,
) -> Div {
    let (parts, answer, symbol) = match focus {
        Focus::Pair(_, c) => (
            vec![number(row[c]), number(vector[c])],
            number(row[c] * vector[c]),
            "×",
        ),
        _ => (
            row.iter().zip(vector).map(|(x, y)| number(x * y)).collect(),
            number(dot(row, vector)),
            "+",
        ),
    };
    div().relative().w_full().h(px(34.)).flex_none().child(
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let count = parts.len();
                let stride = (bounds.size.width.as_f32() / (count + 1) as f32).min(76.);
                let offset =
                    |i: f32| bounds.center() + point(px(stride * (i - count as f32 * 0.5)), px(0.));
                let end = offset(count as f32);
                let pair = matches!(focus, Focus::Pair(..));
                for (i, text) in parts.iter().enumerate() {
                    let at = offset(i as f32);
                    let anchor = if pair {
                        anchors.0[i].get().unwrap_or(at)
                    } else {
                        at
                    };
                    let center = travel(anchor, at, (t - i as f32 * 0.09) / 0.45);
                    let ink = if pair && i == 1 { tone(3) } else { tone(1) };
                    chip(center, text, ink, stride - 23., window, cx);
                    if t > 0.35 {
                        let operator = if i + 1 == count { "=" } else { symbol };
                        let mut run = window.text_style().to_run(operator.len());
                        run.color = fg_secondary().into();
                        let line =
                            window
                                .text_system()
                                .shape_line(operator.into(), px(14.), &[run], None);
                        let _ = line.paint(
                            offset(i as f32 + 0.5) - point(line.width * 0.5, px(10.)),
                            px(20.),
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                }
                if !pair && t < 0.5 {
                    for (i, text) in parts.iter().enumerate() {
                        let pos = travel(offset(i as f32), end, t * 2.);
                        chip(pos, text, tone(1), stride - 23., window, cx);
                    }
                }
                if t >= 0.5 {
                    chip(end, &answer, tone(0), stride - 23., window, cx);
                    if let Some(to) = anchors.0[2].get().filter(|_| !pair && t < 1.) {
                        chip(
                            travel(end, to, (t - 0.5) * 2.),
                            &answer,
                            tone(0),
                            stride - 23.,
                            window,
                            cx,
                        );
                    }
                }
            },
        )
        .absolute()
        .inset_0(),
    )
}

fn dot_at(pos: Position, radius: f32, ink: Rgba, window: &mut Window) {
    let r = px(radius);
    window.paint_quad(
        fill(Bounds::new(pos - point(r, r), size(r * 2., r * 2.)), ink).corner_radii(r),
    );
}

pub(super) fn path(count: usize, index: usize, compare: bool, t: f32) -> Div {
    div().relative().w_full().h(px(20.)).child(
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let gap = if compare { 15. } else { ARROW_WIDTH };
                let width = (bounds.size.width.as_f32() + gap) / count as f32;
                let position = |i: usize| {
                    bounds.origin + point(px(width * (i as f32 + 0.5) - gap * 0.5), px(10.))
                };
                let returning = index == count;
                let from = position(if returning {
                    count - 1
                } else {
                    index.saturating_sub(1)
                });
                let to = position(if returning { 0 } else { index });
                let color = if returning {
                    tone(2)
                } else if compare {
                    tone(index)
                } else {
                    tone([0, 1, 3][index])
                };
                let segment = |a: Position, b: Position, ink: Rgba, window: &mut Window| {
                    let left = a.x.min(b.x);
                    window.paint_quad(fill(
                        Bounds::new(point(left, a.y - px(1.)), size((b.x - a.x).abs(), px(2.))),
                        ink,
                    ));
                };
                segment(
                    position(0),
                    position(count - 1),
                    fg_secondary().opacity(0.35),
                    window,
                );
                for i in 0..count {
                    dot_at(position(i), 3., fg_secondary(), window);
                }
                let current = travel(from, to, t);
                if index > 0 {
                    segment(from, current, color, window);
                }
                dot_at(current, 6. + 2. * (1. - t), color.opacity(0.25), window);
                dot_at(current, 4., color, window);
            },
        )
        .absolute()
        .inset_0(),
    )
}
