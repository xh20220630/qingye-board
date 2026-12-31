// 板书渲染：把教学脚本一行一行画成纸上的讲解。每一行到达时单独出现，边写边画。
// 有图的幕画成一张卡片：图在上，说明逐条跟在图的步骤下面，文字只用来讲解图。
use super::script::Line;
use crate::{
    app::logic_canvas::{
        LogicWindow,
        annotate::{Anchor, anchor_of},
        paper::{self, HAND},
        ui::{col, row},
    },
    theme::*,
    ui::kit_icon,
};
use gpui::{prelude::*, *};
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

const WIDTH: f32 = 860.;
const GAP: f32 = 58.;
const BODY: f32 = 19.;

// 估算一行文字的宽度：汉字按字号算，其余按半字多一点算。
fn text_width(text: &str, size: f32) -> f32 {
    text.chars()
        .map(|c| if c as u32 >= 0x2e80 { size } else { size * 0.56 })
        .sum()
}

fn label(text: &str, size: f32, color: Rgba, weight: FontWeight) -> Div {
    div()
        .font_family(HAND)
        .text_size(px(size))
        .line_height(px(size * 1.6))
        .text_color(color)
        .font_weight(weight)
        .child(text.to_owned())
}

// 新出现的一行先淡入。减少动效时直接显示最终状态。
fn grow<E: IntoElement + 'static>(
    id: String,
    ms: u64,
    calm: bool,
    make: impl Fn(f32) -> E + 'static,
) -> AnyElement {
    if calm {
        return make(1.).into_any_element();
    }
    div()
        .w_full()
        .flex_none()
        .with_animation(
            id,
            Animation::new(Duration::from_millis(ms)).with_max_fps(60.),
            move |el, t| el.child(make(t)),
        )
        .into_any_element()
}

// 一块随时间画出来的墨线。每帧都新建画布，t 是当前画到的比例。
fn inked(
    ms: u64,
    calm: bool,
    paint: impl Fn(Bounds<Pixels>, f32, &mut Window, &mut App) + 'static,
) -> AnyElement {
    // 两个分支各用一次绘制函数，放进共享指针里分别取用。
    let paint = Rc::new(paint);
    // 画布自己绝对定位铺满父容器。放进普通 div 里当子元素时高度会算成零，方框和竖线就画不出来。
    if calm {
        let paint = paint.clone();
        return canvas(|_, _, _| (), move |bounds, _, window, cx| {
            paint(bounds, 1., window, cx)
        })
        .absolute()
        .inset_0()
        .into_any_element();
    }
    div()
        .absolute()
        .inset_0()
        .with_animation(
            "ink",
            Animation::new(Duration::from_millis(ms)).with_max_fps(60.),
            move |el, t| {
                let paint = paint.clone();
                el.child(
                    canvas(|_, _, _| (), move |bounds, _, window, cx| {
                        paint(bounds, t, window, cx)
                    })
                    .absolute()
                    .inset_0(),
                )
            },
        )
        .into_any_element()
}

fn anchor(anchors: Option<&Rc<RefCell<Vec<Anchor>>>>, scene: Option<usize>) -> Option<AnyElement> {
    let anchors = anchors?.clone();
    Some(
        canvas(
            move |bounds, _, _| anchors.borrow_mut().push(anchor_of(bounds, 0, scene)),
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
        .into_any_element(),
    )
}

struct Boxed {
    text: String,
    note: String,
    line: usize,
}

struct Linked {
    from: usize,
    to: usize,
    label: String,
    line: usize,
}

// 箭头上的步骤编号和动作，最后统一画在所有线条之上。
struct Step {
    badge: Point<Pixels>,
    text_at: Point<Pixels>,
    text: String,
    seed: u64,
    order: usize,
}

// 连续的对象和箭头行组成一幅图。箭头只连本图里已经画出的对象。
fn figure(lines: &[Line], start: usize) -> (Vec<Boxed>, Vec<Linked>, usize) {
    let mut ids: Vec<String> = Vec::new();
    let mut boxes: Vec<Boxed> = Vec::new();
    let mut pending: Vec<(String, String, String, usize)> = Vec::new();
    let mut i = start;
    while i < lines.len() {
        match &lines[i] {
            Line::Box { id, text, note } => {
                if !ids.contains(id) && boxes.len() < 5 {
                    ids.push(id.clone());
                    boxes.push(Boxed {
                        text: text.clone(),
                        note: note.clone(),
                        line: i,
                    });
                }
            }
            Line::Arrow { from, to, label } => {
                pending.push((from.clone(), to.clone(), label.clone(), i));
            }
            _ => break,
        }
        i += 1;
    }
    let mut arrows = Vec::new();
    for (from, to, label, line) in pending {
        let (Some(from), Some(to)) = (
            ids.iter().position(|id| id == &from),
            ids.iter().position(|id| id == &to),
        ) else {
            continue;
        };
        if from != to {
            arrows.push(Linked { from, to, label, line });
        }
    }
    (boxes, arrows, i)
}

// 按文字长度估算框高，说明不会被截断。
fn wrapped(chars: usize, size: f32, width: f32) -> f32 {
    ((chars as f32 * size) / width.max(1.)).ceil().max(1.)
}

fn figure_block(boxes: &[Boxed], arrows: &[Linked], replay: u64, calm: bool) -> Stateful<Div> {
    let n = boxes.len().max(1) as f32;
    let box_w = ((WIDTH - (n - 1.) * GAP) / n).clamp(120., 240.);
    let inner = box_w - 22.;
    let lines = boxes
        .iter()
        .map(|b| {
            wrapped(b.text.chars().count(), 19., inner) * 28.
                + if b.note.is_empty() {
                    0.
                } else {
                    wrapped(b.note.chars().count(), 15., inner) * 23.
                }
        })
        .fold(1., f32::max);
    let box_h = lines + 22.;
    // 编号圈和动作整组放在方框上方的空当里，空当按同一段里最多的箭头条数留够。
    let mut top: f32 = 22.;
    let mut bottom: f32 = 16.;
    for arrow in arrows {
        let (a, b) = (arrow.from.min(arrow.to), arrow.from.max(arrow.to));
        let count = arrows
            .iter()
            .filter(|x| x.from.min(x.to) == a && x.from.max(x.to) == b)
            .count() as f32;
        if b - a > 1 {
            top = top.max(46. + (count - 1.) * 14.);
            bottom = bottom.max(64. + (count - 1.) * 14.);
        } else {
            top = top.max(32. + (count - 1.) * 24.);
        }
    }
    let height = top + box_h + bottom;
    let mut lanes: HashMap<(usize, usize), usize> = HashMap::new();
    let mut root = div()
        .id(format!("study-figure-{}", boxes.first().map_or(0, |b| b.line)))
        .debug_selector(move || format!("study-figure-{}", boxes.first().map_or(0, |b| b.line)))
        .relative()
        .w(px(WIDTH))
        .h(px(height))
        .flex_none();
    for (i, item) in boxes.iter().enumerate() {
        let x = i as f32 * (box_w + GAP);
        let color = paper::tone(i);
        let seed = paper::seeded("box", item.line);
        let text = item.text.clone();
        let note = item.note.clone();
        let id = format!("ln-{replay}-{}", item.line);
        root = root.child(
            div()
                .absolute()
                .left(px(x))
                .top(px(top))
                .w(px(box_w))
                .h(px(box_h))
                .child(grow(id, 460, calm, move |t| {
                    div()
                        .relative()
                        .size_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(2.))
                        .px(px(8.))
                        .child(inked(460, calm, move |bounds, t, window, _| {
                            // 先铺一层淡彩和排线，再描外框。
                            let area = Bounds::new(
                                bounds.origin + point(px(2.), px(2.)),
                                size(bounds.size.width - px(4.), bounds.size.height - px(4.)),
                            );
                            window.paint_quad(
                                fill(area, color.opacity(0.1 * t)).corner_radii(px(8.)),
                            );
                            paper::hatch(area, color, window);
                            paper::sketch_box(bounds, 12., color, 2.6, seed, t, window);
                        }))
                        .child(
                            label(&text, 19., color, WEIGHT_SEMIBOLD)
                                .text_center()
                                .opacity(t),
                        )
                        .when(!note.is_empty(), |el| {
                            el.child(
                                label(&note, 15., paper::ink(), WEIGHT_MEDIUM)
                                    .text_center()
                                    .opacity(t),
                            )
                        })
                })),
        );
    }
    let mut steps: Vec<Step> = Vec::new();
    for (order, arrow) in arrows.iter().enumerate() {
        let key = (arrow.from.min(arrow.to), arrow.from.max(arrow.to));
        let slot = *lanes.get(&key).unwrap_or(&0);
        lanes.insert(key, slot + 1);
        let (from, to) = (arrow.from as f32, arrow.to as f32);
        let (fx, tx) = (
            from * (box_w + GAP) + box_w / 2.,
            to * (box_w + GAP) + box_w / 2.,
        );
        let mid_y = top + box_h / 2.;
        let mut points = Vec::new();
        let label_at;
        let badge_at;
        if arrow.from.abs_diff(arrow.to) == 1 {
            let y = mid_y + slot as f32 * 24.;
            let (start, end) = if arrow.from < arrow.to {
                (from * (box_w + GAP) + box_w + 4., to * (box_w + GAP) - 4.)
            } else {
                (from * (box_w + GAP) - 4., to * (box_w + GAP) + box_w + 4.)
            };
            points.push(point(px(start), px(y)));
            points.push(point(px((start + end) / 2.), px(y)));
            points.push(point(px(end), px(y)));
            // 编号圈在左、动作在右，整组以箭头中点居中，放在方框上方，不压方框。
            let width = text_width(&arrow.label, 15.);
            let left = (start + end) / 2. - (26. + width) / 2.;
            let line = top - 16. - slot as f32 * 24.;
            badge_at = point(px(left + 10.), px(line));
            label_at = point(px(left + 26. + width / 2.), px(line));
        } else {
            // 跨格的关系从上方或下方绕过去。
            let above = arrow.from < arrow.to;
            let (y0, bend) = if above {
                (top, top - 34. - slot as f32 * 14.)
            } else {
                (top + box_h, top + box_h + 34. + slot as f32 * 14.)
            };
            let control = point(px((fx + tx) / 2.), px(bend));
            for i in 0..=14 {
                let u = i as f32 / 14.;
                let a = point(px(fx), px(y0)) + (control - point(px(fx), px(y0))) * u;
                let b = control + (point(px(tx), px(y0)) - control) * u;
                points.push(a + (b - a) * u);
            }
            let width = text_width(&arrow.label, 15.);
            let left = (fx + tx) / 2. - (26. + width) / 2.;
            let line = if above { bend - 2. } else { bend + 18. };
            badge_at = point(px(left + 10.), px(line));
            label_at = point(px(left + 26. + width / 2.), px(line));
        }
        let color = paper::ink();
        let seed = paper::seeded("arrow", arrow.line);
        let id = format!("ln-{replay}-{}", arrow.line);
        steps.push(Step {
            badge: badge_at,
            text_at: label_at,
            text: arrow.label.clone(),
            seed,
            order,
        });
        root = root.child(
            div()
                .absolute()
                .inset_0()
                .child(grow(id, 560, calm, move |_| {
                    div().relative().size_full().child(inked(560, calm, {
                        let points = points.clone();
                        move |bounds, t, window, _| {
                            let placed: Vec<_> =
                                points.iter().map(|p| bounds.origin + *p).collect();
                            paper::arrow(&placed, color, 2.5, seed, t, window);
                        }
                    }))
                })),
        );
    }
    // 步骤编号和动作最后画，底下垫一块纸色，绕行的线不会从字上穿过去。
    if !steps.is_empty() {
        root = root.child(
            div().absolute().inset_0().child(inked(560, calm, move |bounds, t, window, cx| {
                for step in &steps {
                    let mark = bounds.origin + step.badge;
                    let width = text_width(&step.text, 15.);
                    let plate = Bounds::new(
                        point(mark.x - px(15.), mark.y - px(14.)),
                        size(px(30. + width + 12.), px(28.)),
                    );
                    window.paint_quad(fill(plate, paper::paper()).corner_radii(px(14.)));
                    paper::sketch_ring(mark, 10., paper::ink(), 1.7, step.seed + 1, t, window);
                    paper::text(
                        &(step.order + 1).to_string(),
                        mark,
                        13.,
                        paper::ink().opacity(t),
                        true,
                        window,
                        cx,
                    );
                    paper::text(
                        &step.text,
                        bounds.origin + step.text_at,
                        15.,
                        paper::ink().opacity(t),
                        true,
                        window,
                        cx,
                    );
                }
            })),
        );
    }
    root
}

fn badge(number: usize, color: Rgba, line: usize, replay: u64, calm: bool) -> AnyElement {
    let seed = paper::seeded("badge", line);
    div()
        .relative()
        .flex_none()
        .size(px(30.))
        .child(grow(format!("ln-{replay}-{line}"), 360, calm, move |_| {
            div().relative().size_full().child(inked(360, calm, move |bounds, t, window, _| {
                paper::sketch_ring(bounds.center(), 12.5, color, 2.2, seed, t, window)
            }))
        }))
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .font_family(HAND)
                .text_size(px(15.))
                .font_weight(WEIGHT_SEMIBOLD)
                .text_color(color)
                .child((number + 1).to_string()),
        )
        .into_any_element()
}

// 一幕一张卡片：标题在左上，图和说明都在框里。
fn panel(
    scene: usize,
    title: &str,
    line: usize,
    replay: u64,
    calm: bool,
    anchors: Option<&Rc<RefCell<Vec<Anchor>>>>,
    body: Vec<AnyElement>,
) -> AnyElement {
    let color = paper::tone(scene);
    let seed = paper::seeded("panel", scene);
    col()
        .id(format!("study-scene-{scene}"))
        .debug_selector(move || format!("study-scene-{scene}"))
        .relative()
        .w_full()
        .flex_none()
        .p(px(22.))
        .gap(px(12.))
        .children(anchor(anchors, Some(scene)))
        .child(inked(520, calm, move |bounds, t, window, _| {
            paper::sketch_box(bounds, 16., paper::ink().opacity(0.8), 2.4, seed, t, window)
        }))
        .child(
            row()
                .gap(px(10.))
                .flex_none()
                .child(badge(scene, color, line, replay, calm))
                .child(label(title, 24., paper::ink(), WEIGHT_SEMIBOLD)),
        )
        .children(body)
        .into_any_element()
}

// 把整份脚本画成一张纸上的讲解。replay 变化时所有行重新画一遍。
pub(super) fn render(
    lines: &[Line],
    replay: u64,
    live: bool,
    anchors: Option<&Rc<RefCell<Vec<Anchor>>>>,
    cx: &mut Context<LogicWindow>,
) -> Div {
    let calm = cx.reduce_motion();
    let mut top: Vec<AnyElement> = Vec::new();
    let mut scene = 0usize;
    let mut i = 0usize;
    while i < lines.len() {
        let id = format!("ln-{replay}-{i}");
        match &lines[i] {
            Line::Title { text } => {
                let title = text.clone();
                top.push(
                    grow(id, 360, calm, move |t| {
                        div()
                            .id("study-title")
                            .debug_selector(|| "study-title".into())
                            .relative()
                            .w_full()
                            .flex_none()
                            .child(label(&title, 40., paper::ink(), WEIGHT_SEMIBOLD).opacity(t))
                            .child(
                                div().absolute().left_0().bottom(px(-6.)).w(px(250.)).h(px(12.)).child(
                                    inked(360, calm, move |bounds, t, window, _| {
                                        let a = bounds.origin + point(px(2.), px(6.));
                                        let b = bounds.origin + point(px(248.), px(6.));
                                        paper::stroke(&[a, b], paper::green(), 3.6, 7, t, window);
                                    }),
                                ),
                            )
                    }),
                );
            }
            Line::Say { text } => {
                let say = text.clone();
                top.push(
                    grow(id, 300, calm, move |t| {
                        div()
                            .id("study-say")
                            .debug_selector(|| "study-say".into())
                            .w_full()
                            .flex_none()
                            .opacity(t)
                            .child(label(&say, 23., paper::ink(), WEIGHT_MEDIUM))
                    }),
                );
            }
            Line::Scene { text } => {
                let mut body: Vec<AnyElement> = Vec::new();
                let title = text.clone();
                let mut caption = 0usize;
                let mut j = i + 1;
                // 先看这一幕有没有图：有图的幕，文字按顺序讲解图里的每一步。
                let mut steps = 0usize;
                let mut scan = j;
                while scan < lines.len() && !matches!(lines[scan], Line::Scene { .. } | Line::Key { .. }) {
                    if matches!(lines[scan], Line::Arrow { .. }) {
                        steps += 1;
                    }
                    scan += 1;
                }
                while j < lines.len() {
                    let id = format!("ln-{replay}-{j}");
                    match &lines[j] {
                        Line::Scene { .. } | Line::Key { .. } => break,
                        Line::P { text } => {
                            let para = text.clone();
                            let number = caption;
                            caption += 1;
                            body.push(
                                grow(id, 260, calm, move |t| {
                                    row()
                                        .id(format!("study-p-{j}"))
                                        .debug_selector(move || format!("study-p-{j}"))
                                        .w_full()
                                        .flex_none()
                                        .items_start()
                                        .gap(px(10.))
                                        .opacity(t)
                                        // 有图时每句说明带上对应箭头的编号。
                                        .children((number < steps).then(|| {
                                            div()
                                                .relative()
                                                .flex_none()
                                                .w(px(30.))
                                                .h(px(30.))
                                                .mt(px(2.))
                                                .child(inked(260, calm, move |bounds, t, window, _| {
                                                    paper::sketch_ring(
                                                        bounds.center(),
                                                        11.,
                                                        paper::ink_soft(),
                                                        1.8,
                                                        31,
                                                        t,
                                                        window,
                                                    )
                                                }))
                                                .child(
                                                    div()
                                                        .absolute()
                                                        .inset_0()
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .font_family(HAND)
                                                        .text_size(px(14.))
                                                        .font_weight(WEIGHT_SEMIBOLD)
                                                        .text_color(paper::ink_soft())
                                                        .child((number + 1).to_string()),
                                                )
                                        }))
                                        .child(label(&para, BODY, paper::ink(), WEIGHT_MEDIUM).flex_1())
                                }),
                            );
                        }
                        Line::Term { word, text } => {
                            let (word, text) = (word.clone(), text.clone());
                            body.push(
                                grow(id, 260, calm, move |t| {
                                    row()
                                        .id(format!("study-term-{j}"))
                                        .debug_selector(move || format!("study-term-{j}"))
                                        .w_full()
                                        .flex_none()
                                        .items_start()
                                        .gap(px(10.))
                                        .opacity(t)
                                        .child(
                                            div()
                                                .relative()
                                                .flex_none()
                                                .child(label(&word, 18., paper::green(), WEIGHT_SEMIBOLD))
                                                .child(div().absolute().left_0().bottom(px(-3.)).w_full().h(px(7.)).child(
                                                    inked(260, calm, move |bounds, t, window, _| {
                                                        let a = bounds.origin + point(px(1.), px(3.));
                                                        let b = bounds.origin
                                                            + point(px(bounds.size.width.as_f32() - 1.), px(3.));
                                                        paper::stroke(&[a, b], paper::green(), 1.9, 11, t, window);
                                                    }),
                                                )),
                                        )
                                        .child(
                                            label(&format!("＝{text}"), 17., paper::ink(), WEIGHT_MEDIUM)
                                                .flex_1(),
                                        )
                                }),
                            );
                        }
                        Line::Rows { labels, rows } => {
                            // 一张手绘的表：左边写这一行是什么，右边逐格写具体的东西。
                            let cols = rows.first().map_or(1, |r| r.len().max(1)) as f32;
                            let count = rows.len().max(1) as f32;
                            let cell_w = ((WIDTH - 150.) / cols).clamp(48., 112.);
                            let row_h = 46.;
                            let (width, height) = (150. + cell_w * cols, row_h * count + 8.);
                            let labels = labels.clone();
                            let rows = rows.clone();
                            body.push(grow(id, 620, calm, move |_| {
                                // 每帧重画时各取一份副本。
                                let labels = labels.clone();
                                let rows = rows.clone();
                                div()
                                    .id(format!("study-rows-{j}"))
                                    .debug_selector(move || format!("study-rows-{j}"))
                                    .relative()
                                    .w(px(width))
                                    .h(px(height))
                                    .flex_none()
                                    .child(inked(620, calm, move |bounds, t, window, cx| {
                                        let shown = (count * t).ceil() as usize;
                                        paper::sketch_box(bounds, 10., paper::ink(), 2.4, 41, t, window);
                                        for r in 1..rows.len() {
                                            let y = bounds.origin.y + px(4. + row_h * r as f32);
                                            if r <= shown {
                                                paper::stroke(
                                                    &[
                                                        point(bounds.left() + px(6.), y),
                                                        point(bounds.right() - px(6.), y),
                                                    ],
                                                    paper::ink().opacity(0.55),
                                                    1.5,
                                                    43 + r as u64,
                                                    1.,
                                                    window,
                                                );
                                            }
                                        }
                                        let x = bounds.left() + px(138.);
                                        paper::stroke(
                                            &[
                                                point(x, bounds.origin.y + px(6.)),
                                                point(x, bounds.bottom() - px(6.)),
                                            ],
                                            paper::ink().opacity(0.55),
                                            1.5,
                                            47,
                                            1.,
                                            window,
                                        );
                                        for (r, row) in rows.iter().enumerate() {
                                            if r >= shown {
                                                break;
                                            }
                                            let cy = bounds.origin.y
                                                + px(4. + row_h * r as f32 + row_h * 0.5);
                                            // 格子的文字以中点定位，行名要自己抬高同样的量，两边才落在同一条线上。
                                            let mid = cy - px(10.);
                                            if let Some(name) = labels.get(r) {
                                                paper::text(
                                                    name,
                                                    point(
                                                        bounds.left() + px(14.),
                                                        mid - px(17. * 0.62),
                                                    ),
                                                    17.,
                                                    paper::blue(),
                                                    false,
                                                    window,
                                                    cx,
                                                );
                                            }
                                            for (c, cell) in row.iter().enumerate() {
                                                paper::text(
                                                    cell,
                                                    point(
                                                        bounds.left()
                                                            + px(138. + cell_w * c as f32 + cell_w * 0.5),
                                                        mid,
                                                    ),
                                                    20.,
                                                    paper::ink(),
                                                    true,
                                                    window,
                                                    cx,
                                                );
                                            }
                                        }
                                    }))
                            }));
                        }
                        Line::Box { .. } | Line::Arrow { .. } => {
                            let (boxes, arrows, next) = figure(lines, j);
                            if !boxes.is_empty() {
                                body.push(figure_block(&boxes, &arrows, replay, calm).into_any_element());
                            }
                            j = next;
                            continue;
                        }
                        Line::Vs { left, right, text } => {
                            let (left, right, text) = (left.clone(), right.clone(), text.clone());
                            body.push(
                                grow(id, 260, calm, move |t| {
                                    row()
                                        .id(format!("study-vs-{j}"))
                                        .debug_selector(move || format!("study-vs-{j}"))
                                        .w_full()
                                        .flex_none()
                                        .items_start()
                                        .gap(px(14.))
                                        .opacity(t)
                                        .child(label(&left, 18., paper::blue(), WEIGHT_SEMIBOLD).w(px(150.)).flex_none())
                                        .child(div().w(px(2.)).h(px(28.)).bg(paper::ink_faint()).flex_none())
                                        .child(label(&right, 18., paper::orange(), WEIGHT_SEMIBOLD).w(px(150.)).flex_none())
                                        .child(label(&text, 18., paper::ink(), WEIGHT_MEDIUM).flex_1())
                                }),
                            );
                        }
                        Line::Item { name, text } => {
                            let (name, text) = (name.clone(), text.clone());
                            body.push(
                                grow(id, 260, calm, move |t| {
                                    row()
                                        .id(format!("study-item-{j}"))
                                        .debug_selector(move || format!("study-item-{j}"))
                                        .w_full()
                                        .flex_none()
                                        .items_start()
                                        .gap(px(10.))
                                        .opacity(t)
                                        .child(
                                            div().relative().flex_none().w(px(24.)).h(px(30.)).child(inked(
                                                260,
                                                calm,
                                                move |bounds, t, window, _| {
                                                    let a = bounds.origin + point(px(2.), px(15.));
                                                    let b = bounds.origin + point(px(21.), px(14.));
                                                    paper::arrow(&[a, b], paper::ink_soft(), 2., 3, t, window);
                                                },
                                            )),
                                        )
                                        .child(label(&name, 18., paper::tone(1), WEIGHT_SEMIBOLD).flex_none())
                                        .child(label(&text, 18., paper::ink(), WEIGHT_MEDIUM).flex_1())
                                }),
                            );
                        }
                        Line::Title { .. } | Line::Say { .. } => break,
                    }
                    j += 1;
                }
                top.push(panel(scene, &title, i, replay, calm, anchors, body));
                scene += 1;
                i = j;
                continue;
            }
            Line::Key { text } => {
                let key = text.clone();
                top.push(
                    grow(id, 560, calm, move |t| {
                        div()
                            .id("study-key")
                            .debug_selector(|| "study-key".into())
                            .relative()
                            .w_full()
                            .flex_none()
                            .mt(px(12.))
                            .p(px(20.))
                            .child(inked(560, calm, move |bounds, t, window, _| {
                                paper::hatch(bounds, paper::red(), window);
                                paper::sketch_box(bounds, 14., paper::red(), 3., 21, t, window);
                                let inner = Bounds::new(
                                    bounds.origin + point(px(6.), px(6.)),
                                    size(bounds.size.width - px(12.), bounds.size.height - px(12.)),
                                );
                                paper::sketch_box(inner, 10., paper::red(), 1.6, 22, t, window);
                            }))
                            .child(
                                label(&key, 21., paper::red(), WEIGHT_SEMIBOLD)
                                    .opacity(t)
                                    .relative(),
                            )
                    }),
                );
            }
            // 标题和直答之外的内容都归在最近的一幕里，这里不会遇到。
            Line::P { .. }
            | Line::Term { .. }
            | Line::Box { .. }
            | Line::Arrow { .. }
            | Line::Vs { .. }
            | Line::Item { .. }
            | Line::Rows { .. } => {}
        }
        i += 1;
    }
    if live {
        // 还在写：笔尖停在最新一行下面。
        top.push(
            row()
                .gap(px(6.))
                .flex_none()
                .mt(px(2.))
                .child(kit_icon("pencil", 18., paper::ink_soft()).flex_none())
                .child(div().w(px(2.)).h(px(22.)).bg(paper::ink_soft()).flex_none())
                .into_any_element(),
        );
    }
    col()
        .w_full()
        .max_w(px(WIDTH + 44.))
        .flex_none()
        .gap(px(16.))
        .font_family(HAND)
        .children(top)
}
