use gpui::{prelude::*, *};

#[derive(Clone, Copy)]
pub(super) enum Mark {
    Grid,
    Ring,
    Underline(f32),
    Brackets,
    Box,
    Arrow(f32),
    Down(f32),
    Return(usize, f32),
    Hatch(f32),
}

pub(super) fn strokes(mark: Mark, ink: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let w = bounds.size.width.as_f32();
            let h = bounds.size.height.as_f32();
            if w < 1. || h < 1. {
                return;
            }
            let p = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let width = match mark {
                Mark::Grid => 0.8,
                Mark::Hatch(_) => 1.2,
                Mark::Underline(_) => 2.2,
                _ => 1.65,
            };
            let mut line = PathBuilder::stroke(px(width));
            // 控制点随边长变化，同一幅图在重绘或滚动时笔迹保持不动。
            match mark {
                Mark::Grid => {
                    let mut x = 11.;
                    while x < w {
                        line.move_to(p(x, 0.));
                        line.line_to(p(x, h));
                        x += 18.;
                    }
                    let mut y = 11.;
                    while y < h {
                        line.move_to(p(0., y));
                        line.line_to(p(w, y));
                        y += 18.;
                    }
                }
                Mark::Ring => {
                    line.move_to(p(w * 0.67, 2.5));
                    line.cubic_bezier_to(p(2., h * 0.57), p(w * 0.34, -0.8), p(1., 5.));
                    line.cubic_bezier_to(p(w - 1.7, h * 0.45), p(3., h + 3.), p(w - 1., h));
                    line.cubic_bezier_to(p(w * 0.34, 3.), p(w - 2., 1.), p(w * 0.55, 0.));
                }
                Mark::Underline(t) => {
                    let w = w * t;
                    if w < 2. {
                        return;
                    }
                    line.move_to(p(0., h - 2.));
                    line.curve_to(p(w - 1., h - 3.), p(w * 0.40, h - 5.));
                    line.move_to(p(w * 0.12, h - 1.));
                    line.line_to(p(w * 0.58, h - 2.));
                }
                Mark::Brackets => {
                    for side in [1., -1.] {
                        let x = if side > 0. { 3. } else { w - 3. };
                        line.move_to(p(x + side * 6., 2.2));
                        line.line_to(p(x, 1.8));
                        line.curve_to(p(x - 0.6, h - 2.3), p(x + 0.9, h * 0.6));
                        line.line_to(p(x + side * 6., h - 2.7));
                    }
                }
                Mark::Box => {
                    line.move_to(p(6., 3.));
                    line.curve_to(p(w - 6., 2.5), p(w * 0.49, 1.));
                    line.curve_to(p(w - 2., 7.), p(w - 1., 2.));
                    line.curve_to(p(w - 3., h - 7.), p(w - 1., h * 0.64));
                    line.curve_to(p(w - 8., h - 2.), p(w - 2., h - 1.));
                    line.curve_to(p(6., h - 3.), p(w * 0.4, h - 1.));
                    line.curve_to(p(2., h - 8.), p(1., h - 2.));
                    line.line_to(p(2.8, 7.));
                    line.curve_to(p(12., 2.4), p(2., 1.));
                }
                Mark::Arrow(t) => {
                    let y = h / 2.;
                    let w = w * t;
                    if w < 9. {
                        return;
                    }
                    line.move_to(p(1., y + 1.));
                    line.curve_to(p(w - 2., y), p(w * 0.5, y - 1.8));
                    line.move_to(p(w - 8., y - 5.));
                    line.line_to(p(w - 2., y));
                    line.line_to(p(w - 9., y + 4.));
                }
                Mark::Down(t) => {
                    let h = h * t;
                    if h < 9. {
                        return;
                    }
                    let x = w / 2.;
                    line.move_to(p(x - 1., 1.));
                    line.curve_to(p(x + 1.5, h - 2.), p(x - 1.5, h * 0.5));
                    line.move_to(p(x - 5., h - 8.));
                    line.line_to(p(x, h - 2.));
                    line.line_to(p(x + 5., h - 9.));
                }
                Mark::Return(count, t) => {
                    let x = (w - (count - 1) as f32 * ARROW_WIDTH) / count as f32 * 0.5;
                    line.move_to(p(w - x, 0.));
                    line.curve_to(p(w - x - 14., h - 3.), p(w - x + 1., h - 2.));
                    let span = (w - 2. * x - 27.) * t;
                    line.curve_to(
                        p(w - x - 14. - span, h - 3.),
                        p(w - x - 14. - span * 0.4, h),
                    );
                    if t >= 1. {
                        line.curve_to(p(x, 1.5), p(x - 2., h - 4.));
                        line.move_to(p(x - 5., 8.));
                        line.line_to(p(x, 1.5));
                        line.line_to(p(x + 4., 9.));
                    }
                }
                Mark::Hatch(t) => {
                    let w = w * t;
                    if w < 1. {
                        return;
                    }
                    window.paint_quad(
                        fill(
                            Bounds::new(bounds.origin, size(px(w), px(h))),
                            ink.opacity(0.2),
                        )
                        .corner_radii(px(3.)),
                    );
                    let mut x = -h;
                    while x < w {
                        let from = x.max(0.);
                        let to = (x + h).min(w);
                        line.move_to(p(from, h - (from - x)));
                        line.line_to(p(to, h - (to - x)));
                        x += 5.2;
                    }
                    line.move_to(p(0., h - 1.));
                    line.curve_to(p(w, h - 1.5), p(w * 0.4, h - 0.4));
                    line.move_to(p(w, 1.));
                    line.line_to(p(w, h - 1.));
                }
            }
            if let Ok(path) = line.build() {
                window.paint_path(path, ink);
            }
        },
    )
    .absolute()
    .inset_0()
}

pub(super) const ARROW_WIDTH: f32 = 24.;
