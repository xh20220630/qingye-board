#[path = "route.rs"]
mod route;

use super::{
    ChainNode, Diagram, LessonUi, MatrixLabels, Part, Scene, Side, Source,
    animation::Focus,
    dot, equation,
    movement::{self, Anchors},
    number,
    pen::{ARROW_WIDTH, Mark, strokes},
    percent, playback::Playback, probabilities, weights,
};
use crate::{
    app::logic_canvas::{
        LogicWindow,
        annotate::{Anchor, anchor_of},
        ui::{blue, col, paper, row, subtle},
    },
    theme::*,
    ui::kit_icon,
};
use gpui::{prelude::*, *};
use gpui_component::tooltip::Tooltip;
use std::{cell::RefCell, rc::Rc, time::Duration};

fn label(text: impl Into<SharedString>, color: Rgba) -> Div {
    div()
        .min_w_0()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(color)
        .child(text.into())
}

#[derive(Clone, Copy)]
enum Highlight {
    Row(usize),
    Cell(usize, usize),
    All,
    None,
}

#[derive(Clone, Copy)]
enum Block {
    Matrix,
    Input(usize),
    Result,
}

impl Block {
    fn cell(
        self,
        cell: Div,
        i: usize,
        j: usize,
        owner: Option<&WeakEntity<LogicWindow>>,
    ) -> AnyElement {
        let Some(owner) = owner.cloned() else {
            return cell.into_any_element();
        };
        let (id, target, hint) = match self {
            Self::Matrix => (
                "left",
                Focus::Pair(i, j),
                format!("查看第 {} 行第 {} 对乘数", i + 1, j + 1),
            ),
            Self::Input(row) => (
                "input",
                Focus::Pair(row, i),
                format!("查看输入与第 {} 行第 {} 个数的乘积", row + 1, i + 1),
            ),
            Self::Result => (
                "result",
                Focus::Sum(i),
                format!("查看第 {} 行的完整算式", i + 1),
            ),
        };
        let key = format!("study-{id}-{i}-{j}");
        seek_target(cell, key, hint, target, owner)
    }
}

fn seek_target(
    cell: Div,
    key: String,
    hint: String,
    target: Focus,
    owner: WeakEntity<LogicWindow>,
) -> AnyElement {
    cell.id(key.clone())
        .debug_selector(move || key)
        .aria_label(hint.clone())
        .cursor_pointer()
        .hover(|cell| cell.bg(subtle()).text_color(blue()))
        .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
        .on_click(move |_, _, cx| {
            let _ = owner.update(cx, |view, cx| view.seek_illustration(target, cx));
        })
        .into_any_element()
}

fn seek_item(
    cell: Div,
    i: usize,
    hint: &str,
    owner: Option<&WeakEntity<LogicWindow>>,
) -> AnyElement {
    if let Some(owner) = owner {
        seek_target(
            cell,
            format!("study-item-{i}"),
            format!("查看「{hint}」的讲解"),
            Focus::Item(i),
            owner.clone(),
        )
    } else {
        cell.into_any_element()
    }
}

fn matrix_block(
    rows: &[Vec<f64>],
    tint: Rgba,
    focus: Highlight,
    role: Block,
    anchors: &Anchors,
    t: f32,
    owner: Option<&WeakEntity<LogicWindow>>,
) -> Div {
    let result = matches!(role, Block::Result);
    let mut block = col()
        .relative()
        .flex_none()
        .px(px(8.))
        .py(px(5.))
        .child(strokes(Mark::Brackets, tint));
    for (i, values) in rows.iter().enumerate() {
        let mut line = row().h(px(26.)).flex_none();
        for (j, value) in values.iter().enumerate() {
            let active = match focus {
                Highlight::Row(r) => i == r,
                Highlight::Cell(r, c) => i == r && j == c,
                Highlight::All => true,
                Highlight::None => false,
            };
            let text = number(*value);
            let cell = if result { 57. } else { 31. };
            let font_size = (cell / text.len() as f32 * 1.55_f32).clamp(10., 17.);
            let value = div()
                .relative()
                .flex_none()
                .w(px(cell))
                .h_full()
                .line_height(px(26.))
                .rounded(px(4.))
                .when(active, |cell| {
                    let strength = if matches!(focus, Highlight::Cell(..)) {
                        0.29
                    } else {
                        0.15
                    };
                    cell.bg(tint.opacity(t * strength)).text_color(tint)
                })
                .when(
                    !active && (result || matches!(focus, Highlight::Cell(..))),
                    |cell| cell.text_color(fg_secondary()),
                )
                .text_center()
                .text_size(px(font_size))
                .font_weight(if active {
                    WEIGHT_SEMIBOLD
                } else {
                    WEIGHT_MEDIUM
                })
                .child(text)
                .when(
                    owner.is_some() && active && (result || matches!(focus, Highlight::Cell(..))),
                    |cell| {
                        let slot = match role {
                            Block::Matrix => 0,
                            Block::Input(_) => 1,
                            Block::Result => 2,
                        };
                        cell.child(strokes(Mark::Underline(t), tint.opacity(0.78)))
                            .child(anchors.mark(slot))
                    },
                );
            line = line.child(role.cell(value, i, j, owner));
        }
        block = block.child(line);
    }
    block
}

fn matrix(
    rows: &[Vec<f64>],
    vector: &[f64],
    labels: Option<&MatrixLabels>,
    focus: Option<Focus>,
    t: f32,
    owner: Option<&WeakEntity<LogicWindow>>,
) -> Div {
    use Highlight::*;
    let input: Vec<_> = vector.iter().map(|&value| vec![value]).collect();
    let output: Vec<_> = rows.iter().map(|r| vec![dot(r, vector)]).collect();
    let (left, right, result, formula) = match focus {
        Some(Focus::Pair(r, c)) => (
            Cell(r, c),
            Cell(c, 0),
            None,
            equation(&rows[r][c..=c], &vector[c..=c]),
        ),
        Some(Focus::Sum(r)) => (Row(r), All, Row(r), equation(&rows[r], vector)),
        _ => (Row(0), All, Row(0), equation(&rows[0], vector)),
    };
    let active_row = match focus {
        Some(Focus::Pair(r, _) | Focus::Sum(r)) => r,
        _ => 0,
    };
    let left_t = (2. * t).min(1.);
    let right_t = (2. * t - 0.65).clamp(0., 1.);
    let result_t = (2. * t - 1.).max(0.);
    let anchors = Anchors::default();
    let group = |index: usize, fallback: &'static str, color, block| {
        let text = labels
            .map(|l| l.headings[index].clone())
            .unwrap_or_else(|| fallback.to_owned());
        let size = if index == 1 && vector.len() == 3 {
            (54. / text.chars().count() as f32).min(12.)
        } else {
            12.
        };
        col()
            .items_center()
            .flex_none()
            .gap(px(3.))
            .child(label(text, color).text_size(px(size)))
            .child(block)
    };
    let mut chart = col()
        .gap(px(7.))
        .items_center()
        .when_some(labels, |s, l| {
            s.child(
                label(
                    format!(
                        "行 · {}    列 · {}",
                        l.row_names.join("、"),
                        l.col_names.join("、")
                    ),
                    fg_secondary(),
                )
                .text_size(px(12.))
                .text_center(),
            )
        })
        .child(
            row()
                .w_full()
                .justify_center()
                .gap(px(4.))
                .text_size(px(16.))
                .child(group(
                    0,
                    "矩阵",
                    tone(1),
                    matrix_block(rows, tone(1), left, Block::Matrix, &anchors, left_t, owner),
                ))
                .child(div().mt(px(23.)).child("×"))
                .child(group(
                    1,
                    "输入",
                    tone(3),
                    matrix_block(
                        &input,
                        tone(3),
                        right,
                        Block::Input(active_row),
                        &anchors,
                        right_t,
                        owner,
                    ),
                ))
                .child(div().mt(px(23.)).child("="))
                .child(group(
                    2,
                    "结果",
                    tone(0),
                    matrix_block(
                        &output,
                        tone(0),
                        result,
                        Block::Result,
                        &anchors,
                        result_t,
                        owner,
                    ),
                )),
        );
    if let Some(frame) = focus {
        chart = chart.child(movement::calculation(
            &rows[active_row],
            vector,
            frame,
            anchors,
            t,
        ));
    }
    if !matches!(focus, Some(Focus::Pair(..))) {
        chart = chart.child(
            label(formula, fg_color())
                .w_full()
                .text_center()
                .opacity(0.5 + 0.5 * result_t)
                .font_weight(WEIGHT_MEDIUM),
        );
    } else if let (Some(l), Some(Focus::Pair(r, c))) = (labels, focus) {
        chart = chart.child(
            label(
                format!("{} · {}", l.row_names[r], l.col_names[c]),
                fg_color(),
            )
            .text_center(),
        );
    } else {
        chart = chart.child(div().h(px(20.)));
    }
    chart.when(owner.is_some(), |chart| {
        chart.child(label("点数字看配对，点结果看整行算式", fg_secondary()).text_size(px(12.)))
    })
}

fn bars(
    labels: &[String],
    values: &[f64],
    unit: &str,
    softmax: bool,
    owner: Option<&WeakEntity<LogicWindow>>,
    focus: Option<Focus>,
    t: f32,
) -> Div {
    let relative_weights = if softmax { weights(values) } else { Vec::new() };
    let amounts = if focus == Some(Focus::Weights) {
        relative_weights.clone()
    } else if softmax {
        probabilities(values)
    } else {
        let max = values.iter().copied().fold(0., f64::max);
        values.iter().map(|v| v / max).collect()
    };
    let mut chart = col().w_full().gap(px(7.));
    if softmax {
        let right = match focus {
            Some(Focus::Scores) => "原始分数",
            Some(Focus::Weights) => "相对权重",
            _ => "概率",
        };
        chart = chart.child(
            row()
                .justify_between()
                .child(
                    label(
                        if focus == Some(Focus::Scores) {
                            "类别"
                        } else {
                            "类别 · 分数"
                        },
                        fg_secondary(),
                    )
                    .text_size(px(12.)),
                )
                .child(label(right, fg_secondary()).text_size(px(12.))),
        );
    }
    for (i, ((name, &value), portion)) in labels.iter().zip(values).zip(amounts).enumerate() {
        let color = tone([1, 3, 0, 4][i]);
        let category = name;
        let (name, amount) = if focus == Some(Focus::Scores) {
            (name.clone(), number(value))
        } else if softmax {
            let amount = if focus == Some(Focus::Weights) {
                if portion < 0.0001 {
                    "<0.0001".into()
                } else {
                    number(portion)
                }
            } else {
                percent(portion)
            };
            (format!("{name} · {}", number(value)), amount)
        } else {
            (name.clone(), format!("{}{unit}", number(value)))
        };
        let fill = match focus {
            Some(Focus::Scores) => 0.,
            Some(Focus::Probabilities) => {
                relative_weights[i] + (portion - relative_weights[i]) * ease_in_out(t) as f64
            }
            Some(Focus::Item(n)) if n != i => portion,
            _ => portion * ease_in_out(t) as f64,
        };
        let line = row()
            .gap(px(9.))
            .flex_none()
            .when(matches!(focus, Some(Focus::Item(n)) if i != n), |line| {
                line.opacity(0.68)
            })
            .child(label(name, fg_color()).w(px(85.)).flex_none())
            .child(
                div()
                    .h(px(16.))
                    .flex_1()
                    .min_w_0()
                    .rounded(px(4.))
                    .bg(subtle())
                    .relative()
                    .when(fill > 0., |track| {
                        track.child(strokes(Mark::Hatch(fill as f32), color.opacity(0.9)))
                    }),
            )
            .child(
                label(amount, color)
                    .text_right()
                    .font_weight(WEIGHT_SEMIBOLD)
                    .min_w(px(54.))
                    .max_w(px(86.)),
            );
        chart = chart.child(seek_item(line, i, category, owner.filter(|_| !softmax)));
    }
    chart
}

fn emphasis(focus: Option<Focus>, index: usize, t: f32) -> f32 {
    match focus {
        Some(Focus::Item(n)) if n == index => 0.65 + t * 0.35,
        Some(Focus::Item(_)) => 0.68,
        _ => 1.,
    }
}

fn flow(
    steps: &[String],
    feedback: &str,
    focus: Option<Focus>,
    t: f32,
    owner: Option<&WeakEntity<LogicWindow>>,
) -> Div {
    let mut chain = row().items_stretch().w_full();
    for (i, step) in steps.iter().enumerate() {
        let color = tone([0, 1, 3][i]);
        if i > 0 {
            chain = chain.child(
                div()
                    .relative()
                    .w(px(ARROW_WIDTH))
                    .flex_none()
                    .opacity(emphasis(focus, i, t))
                    .child(strokes(
                        Mark::Arrow(if focus == Some(Focus::Item(i)) { t } else { 1. }),
                        fg_secondary(),
                    )),
            );
        }
        chain = chain.child(seek_item(
            row()
                .relative()
                .flex_1()
                .min_h(px(76.))
                .px(px(6.))
                .py(px(8.))
                .justify_center()
                .rounded(px(9.))
                .opacity(emphasis(focus, i, t))
                .bg(color.opacity(if focus == Some(Focus::Item(i)) {
                    0.07 + t * 0.13
                } else {
                    0.07
                }))
                .child(strokes(Mark::Box, color.opacity(0.92)))
                .child(
                    label(step.clone(), color)
                        .text_size(px(16.))
                        .line_height(px(24.))
                        .font_weight(WEIGHT_MEDIUM)
                        .text_center(),
                ),
            i,
            step,
            owner,
        ));
    }
    col()
        .w_full()
        .child(chain)
        .when_some(focus, |s, f| {
            if let Focus::Item(i) = f {
                s.child(movement::path(steps.len(), i, false, t))
            } else {
                s
            }
        })
        .when(!feedback.is_empty(), |diagram| {
            diagram
                .child(
                    div()
                        .relative()
                        .h(px(23.))
                        .w_full()
                        .opacity(emphasis(focus, steps.len(), t))
                        .child(strokes(
                            Mark::Return(
                                steps.len(),
                                if focus == Some(Focus::Item(steps.len())) {
                                    t
                                } else {
                                    1.
                                },
                            ),
                            tone(2),
                        )),
                )
                .child(seek_item(
                    label(feedback.to_string(), tone(2))
                        .opacity(emphasis(focus, steps.len(), t))
                        .mt(px(3.))
                        .text_center(),
                    steps.len(),
                    feedback,
                    owner,
                ))
        })
}

fn compare(
    left: &Side,
    right: &Side,
    focus: Option<Focus>,
    t: f32,
    owner: Option<&WeakEntity<LogicWindow>>,
) -> Div {
    let side = |data: &Side, color: Rgba, i| {
        seek_item(
            col()
                .opacity(emphasis(focus, i, t))
                .rounded(px(6.))
                .when(focus == Some(Focus::Item(i)), |s| {
                    s.bg(color.opacity(0.1 * t))
                })
                .flex_1()
                .gap(px(6.))
                .items_center()
                .child(
                    label(data.label.clone(), color)
                        .relative()
                        .text_center()
                        .font_weight(WEIGHT_SEMIBOLD)
                        .pb(px(4.))
                        .child(strokes(Mark::Underline(1.), color.opacity(0.7))),
                )
                .child(
                    label(data.text.clone(), fg_color())
                        .text_size(px(15.))
                        .line_height(px(23.))
                        .w_full()
                        .text_center(),
                ),
            i,
            &data.label,
            owner,
        )
    };
    col()
        .child(
            row()
                .w_full()
                .gap(px(14.))
                .items_stretch()
                .child(side(left, tone(0), 0))
                .child(div().w(px(1.)).bg(border()))
                .child(side(right, tone(1), 1)),
        )
        .when_some(focus, |s, f| {
            if let Focus::Item(i) = f {
                s.child(movement::path(2, i, true, t))
            } else {
                s
            }
        })
}

impl Diagram {
    fn figure(&self, focus: Option<Focus>, t: f32, owner: Option<&WeakEntity<LogicWindow>>) -> Div {
        match self {
            Self::Matrix {
                rows,
                vector,
                labels,
            } => matrix(rows, vector, labels.as_ref(), focus, t, owner),
            Self::Flow { steps, feedback } => flow(steps, feedback, focus, t, owner),
            Self::Route { nodes, links } => route::figure(nodes, links, focus, t, owner),
            Self::Compare { left, right } => compare(left, right, focus, t, owner),
            Self::Softmax { labels, scores } => bars(labels, scores, "", true, owner, focus, t),
            Self::Bars {
                labels,
                values,
                unit,
            } => bars(labels, values, unit, false, owner, focus, t),
            Self::Chain { nodes } => chain(nodes, focus, t, owner),
        }
    }
}

// 自上而下的逐步链路：每一步写清输入到这里发生了什么。
fn chain(
    nodes: &[ChainNode],
    focus: Option<Focus>,
    t: f32,
    owner: Option<&WeakEntity<LogicWindow>>,
) -> Div {
    let mut list = col().w_full().items_center().gap(px(2.));
    for (i, node) in nodes.iter().enumerate() {
        let color = tone([1, 3, 0, 4, 2][i % 5]);
        if i > 0 {
            list = list.child(
                div()
                    .relative()
                    .w(px(28.))
                    .h(px(30.))
                    .flex_none()
                    .opacity(emphasis(focus, i, t))
                    .child(strokes(
                        Mark::Down(if focus == Some(Focus::Item(i)) { t } else { 1. }),
                        fg_secondary(),
                    )),
            );
        }
        let step = col()
            .relative()
            .w_full()
            .max_w(px(460.))
            .px(px(16.))
            .py(px(10.))
            .gap(px(3.))
            .rounded(px(10.))
            .opacity(emphasis(focus, i, t))
            .bg(color.opacity(if focus == Some(Focus::Item(i)) {
                0.07 + t * 0.11
            } else {
                0.06
            }))
            .child(strokes(Mark::Box, color.opacity(0.92)))
            .child(
                label(node.label.clone(), color)
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .font_weight(WEIGHT_SEMIBOLD),
            )
            .when(!node.note.is_empty(), |step| {
                step.child(
                    label(node.note.clone(), fg_secondary())
                        .text_size(px(13.5))
                        .line_height(px(20.)),
                )
            });
        list = list.child(seek_item(step, i, &node.label, owner));
    }
    list
}

fn figure_card(
    id: impl Into<ElementId>,
    selector: String,
    color: Rgba,
    aria: String,
    chart: Div,
) -> Stateful<Div> {
    col()
        .relative()
        .w_full()
        .flex_none()
        .rounded(px(16.))
        .border_1()
        .border_color(color.opacity(0.18))
        .bg(paper().blend(color.opacity(if is_dark() { 0.045 } else { 0.035 })))
        .child(strokes(
            Mark::Grid,
            fg_color().opacity(if is_dark() { 0.047 } else { 0.052 }),
        ))
        .child(chart)
        .id(id)
        .debug_selector(move || selector.clone().into())
        .aria_label(aria)
}

fn source_link(
    id: impl Into<ElementId>,
    selector: String,
    term: &str,
    source: &Source,
) -> Stateful<Div> {
    let link = source.url.clone();
    let hint = format!("{}\n{}", source.title, link);
    row()
        .min_w_0()
        .flex_1()
        .id(id)
        .debug_selector(move || selector.clone().into())
        .aria_label(format!("打开{}的资料，{}", term, source.title))
        .gap(px(7.))
        .h(px(26.))
        .text_color(blue())
        .text_size(px(12.))
        .cursor_pointer()
        .rounded(px(5.))
        .hover(|r| r.bg(subtle()))
        .child(kit_icon("external-link", 14., blue()).flex_none())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(source.title.clone()),
        )
        .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
        .on_click(move |_, _, cx| cx.open_url(&link))
}

fn scene_section(
    part: usize,
    index: usize,
    scene: &Scene,
    player: Option<&Playback>,
    anchors: Option<&Rc<RefCell<Vec<Anchor>>>>,
    cx: &mut Context<LogicWindow>,
) -> Div {
    let color = tone([1, 3, 0, 4, 2][index % 5]);
    let beat = player.and_then(|p| p.beat(part, index));
    let frame = beat.as_ref().map(|(frame, _, _)| frame.clone());
    let step_focus = beat.as_ref().and_then(|(_, _, focus)| *focus);
    let reading = beat.as_ref().is_some_and(|(_, _, focus)| focus.is_none());
    let collapsed = player.is_some() && beat.is_none();
    let header = row()
        .id(format!("study-scene-{part}-{index}"))
        .debug_selector(move || format!("study-scene-{part}-{index}"))
        .aria_label(format!("第 {} 幕　{}", index + 1, scene.title))
        .gap(px(9.))
        .flex_none()
        .h(px(32.))
        .px(px(4.))
        .rounded(px(7.))
        .when(collapsed, |r| r.opacity(0.62))
        .when(player.is_some(), |r| {
            r.cursor_pointer()
                .hover(|r| r.bg(subtle()))
                .on_click(cx.listener(move |this, _, _, cx| this.seek_scene(part, index, cx)))
        })
        .child(
            div()
                .relative()
                .flex_none()
                .size(px(24.))
                .justify_center()
                .child(strokes(Mark::Ring, color))
                .child(label((index + 1).to_string(), color).font_weight(WEIGHT_SEMIBOLD)),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .text_size(px(17.))
                .line_height(px(26.))
                .font_weight(WEIGHT_SEMIBOLD)
                .child(scene.title.clone()),
        );
    let mut block = col()
        .relative()
        .w_full()
        .flex_none()
        .gap(px(10.))
        .child(header);
    if let Some(anchors) = anchors {
        let anchors = anchors.clone();
        block = block.child(
            canvas(
                move |bounds, _, _| anchors
                    .borrow_mut()
                    .push(anchor_of(bounds, part, Some(index))),
                |_, _, _, _| (),
            )
            .absolute()
            .inset_0(),
        );
    }
    if collapsed {
        return block;
    }
    let mut body = col().w_full().gap(px(10.));
    for (k, paragraph) in scene.text.iter().enumerate() {
        body = body.child(
            label(paragraph.clone(), fg_color())
                .id(format!("study-text-{part}-{index}-{k}"))
                .debug_selector(move || format!("study-text-{part}-{index}-{k}"))
                .text_size(px(15.))
                .line_height(px(24.)),
        );
    }
    if let Some(figure) = &scene.figure {
        let mut chart = col().px(px(22.)).py(px(20.));
        match (frame.clone(), step_focus) {
            (Some(frame), Some(focus)) => {
                let diagram = figure.clone();
                let owner = cx.weak_entity();
                if cx.reduce_motion() {
                    chart = chart.child(diagram.figure(Some(focus), 1., Some(&owner)));
                } else {
                    chart = chart.child(col().w_full().with_animation(
                        frame,
                        Animation::new(Duration::from_millis(
                            if matches!(focus, Focus::Pair(..) | Focus::Sum(_)) {
                                1200
                            } else {
                                850
                            },
                        ))
                        .with_max_fps(50.),
                        move |s, t| s.child(diagram.figure(Some(focus), t, Some(&owner))),
                    ));
                }
            }
            _ => {
                let owner = player.map(|_| cx.weak_entity());
                chart = chart.child(figure.figure(None, 1., owner.as_ref()));
            }
        }
        body = body.child(figure_card(
            format!("study-figure-{part}-{index}"),
            format!("study-figure-{part}-{index}"),
            color,
            format!("{}　{}", scene.title, figure.describe()),
            chart,
        ));
    }
    if !scene.items.is_empty() {
        let mut list = col().gap(px(6.));
        for item in &scene.items {
            list = list.child(
                row()
                    .items_start()
                    .gap(px(8.))
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .w(px(15.))
                            .h(px(20.))
                            .mt(px(2.))
                            .child(strokes(Mark::Arrow(1.), color)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_weight(WEIGHT_SEMIBOLD)
                            .text_color(color)
                            .text_size(px(14.))
                            .line_height(px(22.))
                            .child(item.name.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_size(px(14.))
                            .line_height(px(22.))
                            .text_color(fg_secondary())
                            .child(item.text.clone()),
                    ),
            );
        }
        body = body.child(list);
    }
    // 这一幕刚展开时让文字淡入；演示图的那几步沿用图自身的动画。
    block = block.child(match frame {
        Some(frame) if reading && !cx.reduce_motion() => body
            .with_animation(
                frame,
                Animation::new(Duration::from_millis(450)).with_max_fps(50.),
                |s, t| s.opacity(t),
            )
            .into_any_element(),
        _ => body.into_any_element(),
    });
    if beat.is_some()
        && let Some(player) = player
    {
        block = block.child(player.panel(cx));
    }
    block
}

fn part_section(
    i: usize,
    part: &Part,
    source: Option<&Source>,
    player: Option<&Playback>,
    button: Option<Stateful<Div>>,
    anchors: Option<&Rc<RefCell<Vec<Anchor>>>>,
    cx: &mut Context<LogicWindow>,
) -> Div {
    let color = tone([1, 3, 0][i]);
    let mut title = row()
        .relative()
        .gap(px(10.))
        .flex_none()
        .child(
            div()
                .relative()
                .min_w_0()
                .pb(px(5.))
                .font_weight(WEIGHT_SEMIBOLD)
                .text_size(px(24.))
                .line_height(px(32.))
                .child(strokes(Mark::Underline(1.), color.opacity(0.65)))
                .child(part.term.clone()),
        )
        .child(div().flex_1())
        .children(button);
    if let Some(anchors) = anchors {
        let anchors = anchors.clone();
        title = title.child(
            canvas(
                move |bounds, _, _| anchors.borrow_mut().push(anchor_of(bounds, i, None)),
                |_, _, _, _| (),
            )
            .absolute()
            .inset_0(),
        );
    }
    let mut section = col()
        .w_full()
        .flex_none()
        .gap(px(16.))
        .child(title)
        .when(!part.answer.is_empty(), |section| {
            section.child(
                label(part.answer.clone(), fg_color())
                    .id(("study-answer", i))
                    .debug_selector(move || format!("study-answer-{i}"))
                    .text_size(px(16.))
                    .line_height(px(25.)),
            )
        });
    for (index, scene) in part.scenes.iter().enumerate() {
        section = section.child(scene_section(i, index, scene, player, anchors, cx));
    }
    let mut links = row().gap(px(6.)).flex_none();
    links = match source {
        Some(source) => links.child(source_link(
            ("study-source", i),
            format!("study-source-{i}"),
            &part.term,
            source,
        )),
        None => links.child(div().flex_1()),
    };
    section.child(links)
}

fn introduction(i: usize, term: &str, meaning: &str, button: Option<Stateful<Div>>) -> Div {
    let color = tone([1, 3, 0][i]);
    let title = row()
        .gap(px(10.))
        .flex_none()
        .child(
            div()
                .relative()
                .min_w_0()
                .pb(px(5.))
                .font_weight(WEIGHT_SEMIBOLD)
                .text_size(px(24.))
                .line_height(px(32.))
                .child(strokes(Mark::Underline(1.), color.opacity(0.65)))
                .child(term.to_owned()),
        )
        .child(div().flex_1())
        .children(button);
    col()
        .w_full()
        .flex_none()
        .gap(px(12.))
        .child(title)
        .when(!meaning.is_empty(), |section| {
            section.child(
                label(meaning.to_owned(), fg_color())
                    .id(("study-meaning", i))
                    .debug_selector(move || format!("study-meaning-{i}"))
                    .text_size(px(16.))
                    .line_height(px(25.)),
            )
        })
}

#[allow(dead_code)]
impl super::Preview {
    pub(in crate::app::logic_canvas::study) fn render(
        &self,
        sources: &[Source],
        cx: &mut Context<LogicWindow>,
    ) -> Div {
        let mut sheet = col().w_full().flex_none().gap(px(36.));
        if self.parts.is_empty() {
            return sheet.child(label(self.summary.clone(), fg_color()).line_height(px(22.)));
        }
        for (i, part) in self.parts.iter().enumerate() {
            let section = match part {
                super::PreviewPart::Waiting(term, status) => introduction(i, term, "", None)
                    .child(label(status.clone(), fg_secondary()).text_size(px(12.))),
                super::PreviewPart::Text(term, meaning) => introduction(i, term, meaning, None),
                super::PreviewPart::Illustrated(c) => {
                    let source = c
                        .source
                        .and_then(|id| id.checked_sub(1))
                        .and_then(|index| sources.get(index))
                        .filter(|s| super::safe_url(&s.url));
                    concept_section(i, c, source, None, cx)
                }
                super::PreviewPart::Story(p) => {
                    let source = p
                        .source
                        .and_then(|id| id.checked_sub(1))
                        .and_then(|index| sources.get(index))
                        .filter(|s| super::safe_url(&s.url));
                    part_section(i, p, source, None, None, None, cx)
                }
            };
            sheet = sheet.child(section);
        }
        sheet
    }
}

impl LessonUi {
    pub(in crate::app::logic_canvas::study) fn render(
        &self,
        sources: &[Source],
        window: &LogicWindow,
        cx: &mut Context<LogicWindow>,
    ) -> Div {
        if self.version == 2 {
            let player = window.playback.as_ref();
            let anchors = window.annotate.anchors.clone();
            let mut sheet = col().w_full().flex_none().gap(px(40.));
            for (i, part) in self.parts.iter().enumerate() {
                let button = Some(self.story_button(i, player, cx));
                sheet = sheet.child(part_section(
                    i,
                    part,
                    self.source_for(i, sources),
                    player,
                    button,
                    Some(&anchors),
                    cx,
                ));
            }
            return sheet;
        }
        let mut sheet = col().w_full().flex_none().gap(px(36.));
        for (i, c) in self.concepts.iter().enumerate() {
            let source = self.source_for(i, sources);
            sheet = sheet.child(concept_section(i, c, source, Some(window), cx));
        }
        sheet
    }
}

fn concept_section(
    i: usize,
    c: &super::Concept,
    source: Option<&Source>,
    window: Option<&LogicWindow>,
    cx: &mut Context<LogicWindow>,
) -> Div {
    let color = tone([1, 3, 0][i]);
    let player = window
        .and_then(|w| w.playback.as_ref())
        .filter(|p| p.index == i);
    let mut chart = col().px(px(22.)).py(px(20.));
    if let Some(p) = player
        && let (frame, Some(focus), _, _) = p.frame()
    {
        let diagram = c.visual.clone();
        let owner = cx.weak_entity();
        if cx.reduce_motion() {
            chart = chart.child(diagram.figure(Some(focus), 1., Some(&owner)));
        } else {
            chart = chart.child(
                col().w_full().with_animation(
                    frame,
                    Animation::new(Duration::from_millis(
                        if matches!(focus, Focus::Pair(..) | Focus::Sum(_)) {
                            1200
                        } else {
                            850
                        },
                    ))
                    .with_max_fps(50.),
                    move |s, t| s.child(diagram.figure(Some(focus), t, Some(&owner))),
                ),
            );
        }
        chart = chart.child(p.panel(cx));
    } else {
        chart = chart.child(c.visual.figure(None, 1., None));
    }
    let figure = col()
        .relative()
        .w_full()
        .flex_none()
        .rounded(px(16.))
        .border_1()
        .border_color(color.opacity(0.18))
        .bg(paper().blend(color.opacity(if is_dark() { 0.045 } else { 0.035 })))
        .child(strokes(
            Mark::Grid,
            fg_color().opacity(if is_dark() { 0.047 } else { 0.052 }),
        ))
        .child(chart)
        .id(("study-figure", i))
        .debug_selector(move || format!("study-figure-{i}"))
        .aria_label(format!("{}　{}", c.term, c.visual.describe()));
    let section = introduction(
        i,
        &c.term,
        &c.meaning,
        window.map(|_| c.button(i, player, cx)),
    )
    .child(figure)
    .when(player.is_none() && !c.caption.is_empty(), |section| {
        section.child(
            row()
                .items_start()
                .gap(px(7.))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .w(px(17.))
                        .h(px(20.))
                        .child(strokes(Mark::Arrow(1.), color)),
                )
                .child(
                    label(c.caption.clone(), fg_secondary())
                        .flex_1()
                        .text_size(px(14.))
                        .line_height(px(22.)),
                ),
        )
    });
    let mut links = row().gap(px(6.)).flex_none();
    if let Some(source) = source {
        let link = source.url.clone();
        let hint = format!("{}\n{}", source.title, link);
        links = links.child(
            row()
                .min_w_0()
                .flex_1()
                .id(("study-source", i))
                .debug_selector(move || format!("study-source-{i}"))
                .aria_label(format!("打开{}的资料，{}", c.term, source.title))
                .gap(px(7.))
                .h(px(26.))
                .text_color(blue())
                .text_size(px(12.))
                .cursor_pointer()
                .rounded(px(5.))
                .hover(|r| r.bg(subtle()))
                .child(kit_icon("external-link", 14., blue()).flex_none())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(source.title.clone()),
                )
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .on_click(move |_, _, cx| cx.open_url(&link)),
        );
    } else {
        links = links.child(div().flex_1());
    }
    if let Some(window) = window {
        let session = window.current();
        let doc = &session.doc;
        let topic = doc.topic();
        let page = topic.and_then(|n| session.reading(n)).map_or(0, |(p, _)| p);
        let key = (
            doc.id.clone(),
            topic.map(|n| n.id.clone()).unwrap_or_default(),
            page,
            i,
        );
        let open = window.study_json.as_ref() == Some(&key);
        links = links.child(
            row()
                .id(("study-data", i))
                .debug_selector(move || format!("study-data-{i}"))
                .aria_label(if open {
                    "收起图表 JSON"
                } else {
                    "查看图表 JSON"
                })
                .h(px(25.))
                .px(px(7.))
                .rounded(px(5.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(if open { blue() } else { fg_secondary() })
                .hover(|el| el.bg(subtle()))
                .tooltip(|w, cx| Tooltip::new("查看或收起图表 JSON").build(w, cx))
                .child(kit_icon(
                    "braces",
                    16.,
                    if open { blue() } else { fg_secondary() },
                ))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.study_json = (!open).then(|| key.clone());
                    cx.notify();
                })),
        );
        if open && let Ok(raw) = serde_json::to_string(&c.visual) {
            let shown = raw
                .chars()
                .collect::<Vec<_>>()
                .chunks(48)
                .map(|part| part.iter().collect::<String>())
                .collect::<Vec<_>>()
                .join("\n");
            let copy = row()
                .id(("study-copy", i))
                .debug_selector(move || format!("study-copy-{i}"))
                .aria_label("复制图表 JSON")
                .px(px(7.))
                .h(px(25.))
                .cursor_pointer()
                .text_color(blue())
                .text_size(px(12.))
                .rounded(px(4.))
                .hover(|el| el.bg(subtle()))
                .gap(px(4.))
                .child(kit_icon("copy", 15., blue()))
                .child("复制")
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(raw.clone()))
                });
            return section.child(links.child(copy)).child(
                col()
                    .id(("study-json", i))
                    .debug_selector(move || format!("study-json-{i}"))
                    .w_full()
                    .rounded(px(9.))
                    .p(px(11.))
                    .bg(paper())
                    .child(
                        label(shown, fg_secondary())
                            .font_family("Consolas")
                            .text_size(px(12.))
                            .line_height(px(17.)),
                    ),
            );
        }
    }
    section.child(links)
}
