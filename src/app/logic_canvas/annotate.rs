use super::{
    LogicWindow, Scene,
    layout::{Camera, Pos, Rect},
    ui::{blue, panel, row},
};
use super::paper::ink_mini;
use crate::{theme::*, ui::kit_icon};
use gpui::{prelude::*, *};
use gpui_component::{
    input::{Input, InputEvent, InputState},
    tooltip::Tooltip,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Tool {
    Select,
    Pen,
    Highlighter,
    Line,
    Arrow,
    Rect,
    Ellipse,
    Text,
    Number,
    Question,
    Eraser,
}

const TOOLS: [Tool; 11] = [
    Tool::Select,
    Tool::Pen,
    Tool::Highlighter,
    Tool::Line,
    Tool::Arrow,
    Tool::Rect,
    Tool::Ellipse,
    Tool::Text,
    Tool::Number,
    Tool::Question,
    Tool::Eraser,
];

impl Tool {
    fn icon(self) -> &'static str {
        match self {
            Self::Select => "mouse-pointer",
            Self::Pen => "pencil",
            Self::Highlighter => "highlighter",
            Self::Line => "minus",
            Self::Arrow => "arrow-up-right",
            Self::Rect => "square",
            Self::Ellipse => "circle",
            Self::Text => "type",
            Self::Number => "hash",
            Self::Question => "circle-question-mark",
            Self::Eraser => "eraser",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Select => "选择和移动",
            Self::Pen => "画笔",
            Self::Highlighter => "荧光笔",
            Self::Line => "直线",
            Self::Arrow => "箭头",
            Self::Rect => "方框",
            Self::Ellipse => "圈选",
            Self::Text => "文字",
            Self::Number => "序号",
            Self::Question => "没听懂",
            Self::Eraser => "橡皮",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Select => "V",
            Self::Pen => "P",
            Self::Highlighter => "H",
            Self::Line => "L",
            Self::Arrow => "A",
            Self::Rect => "R",
            Self::Ellipse => "O",
            Self::Text => "T",
            Self::Number => "N",
            Self::Question => "Q",
            Self::Eraser => "E",
        }
    }

    pub(super) fn from_key(key: &str) -> Option<Self> {
        TOOLS.into_iter().find(|t| t.key().eq_ignore_ascii_case(key))
    }
}

const SWATCHES: [u32; 5] = [0xe5484d, 0xf08c2e, 0xf2c744, 0x46a758, 0x4b8bf5];
const WIDTHS: [f32; 3] = [1.7, 2.7, 4.2];

fn swatch(i: usize) -> Rgba {
    SWATCHES.get(i).map_or_else(fg_color, |&hex| rgb(hex))
}

#[derive(Clone)]
enum Shape {
    Free { points: Vec<Pos>, glow: bool },
    Line { a: Pos, b: Pos },
    Arrow { a: Pos, b: Pos },
    Rect { a: Pos, b: Pos },
    Ellipse { a: Pos, b: Pos },
    Text { at: Pos, text: String },
    Number { at: Pos, n: u32 },
    Question { at: Pos },
}

impl Shape {
    fn moved(&mut self, d: Pos) {
        match self {
            Self::Free { points, .. } => {
                for p in points.iter_mut() {
                    *p = p.plus(d);
                }
            }
            Self::Line { a, b } | Self::Arrow { a, b } | Self::Rect { a, b } | Self::Ellipse { a, b } => {
                *a = a.plus(d);
                *b = b.plus(d);
            }
            Self::Text { at, .. } | Self::Number { at, .. } | Self::Question { at } => *at = at.plus(d),
        }
    }

    fn bounds(&self) -> Rect {
        match self {
            Self::Free { points, .. } => {
                let mut lo = Pos::new(f32::MAX, f32::MAX);
                let mut hi = Pos::new(f32::MIN, f32::MIN);
                for p in points {
                    lo.x = lo.x.min(p.x);
                    lo.y = lo.y.min(p.y);
                    hi.x = hi.x.max(p.x);
                    hi.y = hi.y.max(p.y);
                }
                Rect { p: lo, w: hi.x - lo.x, h: hi.y - lo.y }
            }
            Self::Line { a, b } | Self::Arrow { a, b } | Self::Rect { a, b } | Self::Ellipse { a, b } => Rect {
                p: Pos::new(a.x.min(b.x), a.y.min(b.y)),
                w: (a.x - b.x).abs(),
                h: (a.y - b.y).abs(),
            },
            Self::Text { at, text } => Rect {
                p: *at,
                w: text.chars().count() as f32 * 15.,
                h: 22.,
            },
            Self::Number { at, .. } | Self::Question { at } => Rect {
                p: Pos::new(at.x - 12., at.y - 12.),
                w: 24.,
                h: 24.,
            },
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Free { glow: true, .. } => "荧光笔",
            Self::Free { .. } => "画笔",
            Self::Line { .. } => "直线",
            Self::Arrow { .. } => "箭头",
            Self::Rect { .. } => "方框",
            Self::Ellipse { .. } => "圈选",
            Self::Text { .. } => "文字",
            Self::Number { .. } => "序号",
            Self::Question { .. } => "问号",
        }
    }
}

#[derive(Clone)]
struct Mark {
    id: u64,
    shape: Shape,
    color: usize,
    width: usize,
}

#[derive(Clone)]
enum Drag {
    Draw,
    Move { id: u64, last: Pos, moved: bool },
    Erase { changed: bool },
}

#[derive(Clone, Default)]
pub(super) struct Layer {
    marks: Vec<Mark>,
    undo: Vec<Vec<Mark>>,
    redo: Vec<Vec<Mark>>,
    next_id: u64,
    counter: u32,
    color: usize,
    width: usize,
    selected: Option<u64>,
    draft: Option<Shape>,
    drag: Option<Drag>,
}

fn segment_distance(p: Pos, a: Pos, b: Pos) -> f32 {
    let v = b.minus(a);
    let w = p.minus(a);
    let f = ((v.x * w.x + v.y * w.y) / (v.x * v.x + v.y * v.y).max(0.001)).clamp(0., 1.);
    w.minus(v.scale(f)).x.hypot(w.minus(v.scale(f)).y)
}

fn hits(shape: &Shape, p: Pos) -> bool {
    const T: f32 = 9.;
    match shape {
        Shape::Free { points, glow } => points
            .windows(2)
            .any(|w| segment_distance(p, w[0], w[1]) <= if *glow { T + 9. } else { T }),
        Shape::Line { a, b } | Shape::Arrow { a, b } => segment_distance(p, *a, *b) <= T,
        Shape::Rect { a, b } => {
            p.x >= a.x.min(b.x) - T
                && p.x <= a.x.max(b.x) + T
                && p.y >= a.y.min(b.y) - T
                && p.y <= a.y.max(b.y) + T
        }
        Shape::Ellipse { a, b } => {
            let c = a.plus(*b).scale(0.5);
            let rx = (a.x - b.x).abs() * 0.5 + T;
            let ry = (a.y - b.y).abs() * 0.5 + T;
            ((p.x - c.x) / rx).powi(2) + ((p.y - c.y) / ry).powi(2) <= 1.
        }
        Shape::Text { .. } | Shape::Number { .. } | Shape::Question { .. } => {
            let r = shape.bounds();
            p.x >= r.p.x - T && p.x <= r.right() + T && p.y >= r.p.y - T && p.y <= r.bottom() + T
        }
    }
}

impl Layer {
    fn remember(&mut self) {
        self.undo.push(self.marks.clone());
        if self.undo.len() > 64 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub(super) fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub(super) fn undo(&mut self) {
        if let Some(previous) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.marks, previous));
            self.selected = None;
        }
    }

    pub(super) fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.marks, next));
            self.selected = None;
        }
    }

    pub(super) fn clear(&mut self) {
        if !self.marks.is_empty() {
            self.remember();
            self.marks.clear();
            self.selected = None;
        }
    }

    pub(super) fn delete_selected(&mut self) {
        if let Some(id) = self.selected.take()
            && self.marks.iter().any(|m| m.id == id)
        {
            self.remember();
            self.marks.retain(|m| m.id != id);
        }
    }

    fn hit(&self, at: Pos) -> Option<u64> {
        self.marks
            .iter()
            .rev()
            .find(|m| hits(&m.shape, at))
            .map(|m| m.id)
    }

    fn push(&mut self, shape: Shape) {
        self.remember();
        let id = self.next_id;
        self.next_id += 1;
        self.marks.push(Mark {
            id,
            shape,
            color: self.color,
            width: self.width,
        });
        self.selected = Some(id);
    }

    // 单击落下的标记：序号自动递增，其余每次点击各放一个。
    fn stamp(&mut self, shape: Shape) {
        if matches!(shape, Shape::Number { .. }) {
            self.counter += 1;
        }
        self.push(shape);
    }

    pub(super) fn next_number(&mut self) -> u32 {
        self.counter + 1
    }

    pub(super) fn start(&mut self, tool: Tool, at: Pos, color: usize, width: usize) {
        self.color = color;
        self.width = width;
        self.draft = None;
        match tool {
            Tool::Select => match self.hit(at) {
                Some(id) => {
                    self.selected = Some(id);
                    self.drag = Some(Drag::Move {
                        id,
                        last: at,
                        moved: false,
                    });
                }
                None => self.selected = None,
            },
            Tool::Eraser => {
                // 按下的位置先擦一次，拖动时沿路继续擦。
                let mut changed = false;
                self.erase_at(at, &mut changed);
                self.drag = Some(Drag::Erase { changed });
            }
            Tool::Pen | Tool::Highlighter => {
                self.drag = Some(Drag::Draw);
                self.draft = Some(Shape::Free {
                    points: vec![at],
                    glow: tool == Tool::Highlighter,
                });
            }
            Tool::Line | Tool::Arrow | Tool::Rect | Tool::Ellipse => {
                self.drag = Some(Drag::Draw);
                self.draft = Some(match tool {
                    Tool::Line => Shape::Line { a: at, b: at },
                    Tool::Arrow => Shape::Arrow { a: at, b: at },
                    Tool::Rect => Shape::Rect { a: at, b: at },
                    _ => Shape::Ellipse { a: at, b: at },
                });
            }
            Tool::Text | Tool::Number | Tool::Question => (),
        }
    }

    pub(super) fn drag(&mut self, at: Pos) {
        let Some(mut drag) = self.drag.take() else {
            return;
        };
        match &mut drag {
            Drag::Draw => match &mut self.draft {
                Some(Shape::Free { points, .. }) => {
                    if points.last().is_none_or(|l| l.minus(at).x.hypot(l.minus(at).y) >= 2.) {
                        points.push(at);
                    }
                }
                Some(Shape::Line { b, .. })
                | Some(Shape::Arrow { b, .. })
                | Some(Shape::Rect { b, .. })
                | Some(Shape::Ellipse { b, .. }) => *b = at,
                _ => (),
            },
            Drag::Move { id, last, moved } => {
                let delta = at.minus(*last);
                if delta.x == 0. && delta.y == 0. {
                    self.drag = Some(drag);
                    return;
                }
                if !*moved {
                    self.remember();
                    *moved = true;
                }
                if let Some(mark) = self.marks.iter_mut().find(|m| m.id == *id) {
                    mark.shape.moved(delta);
                }
                *last = at;
            }
            Drag::Erase { changed } => self.erase_at(at, changed),
        }
        self.drag = Some(drag);
    }

    // 擦掉指针碰到的笔迹。一次连续的擦除只记一步撤销。
    fn erase_at(&mut self, at: Pos, changed: &mut bool) {
        let found: Vec<u64> = self
            .marks
            .iter()
            .rev()
            .filter(|m| hits(&m.shape, at))
            .map(|m| m.id)
            .collect();
        if found.is_empty() {
            return;
        }
        if !*changed {
            self.remember();
            *changed = true;
        }
        self.marks.retain(|m| !found.contains(&m.id));
        if self.selected.is_some_and(|id| found.contains(&id)) {
            self.selected = None;
        }
    }

    pub(super) fn finish(&mut self) {
        let Some(Drag::Draw) = self.drag.take() else {
            return;
        };
        let Some(shape) = self.draft.take() else {
            return;
        };
        let enough = match &shape {
            Shape::Free { points, .. } => points.len() >= 2,
            Shape::Line { a, b } | Shape::Arrow { a, b } | Shape::Rect { a, b } | Shape::Ellipse { a, b } => {
                (b.x - a.x).abs() + (b.y - a.y).abs() > 3.
            }
            _ => false,
        };
        if enough {
            self.push(shape);
        }
    }

    pub(super) fn bounds(&self) -> Option<Rect> {
        let mut all: Option<Rect> = None;
        for mark in &self.marks {
            let r = mark.shape.bounds();
            all = Some(match all {
                None => r,
                Some(lo) => {
                    let p = Pos::new(lo.p.x.min(r.p.x), lo.p.y.min(r.p.y));
                    let right = lo.right().max(r.right());
                    let bottom = lo.bottom().max(r.bottom());
                    Rect { p, w: right - p.x, h: bottom - p.y }
                }
            });
        }
        all
    }

    // 给模型看的标记摘要：有哪些标记，各有几处。
    pub(super) fn describe(&self) -> String {
        let mut kinds: Vec<(&'static str, usize)> = Vec::new();
        for mark in &self.marks {
            let kind = mark.shape.kind();
            match kinds.iter_mut().find(|(k, _)| *k == kind) {
                Some((_, n)) => *n += 1,
                None => kinds.push((kind, 1)),
            }
        }
        if kinds.is_empty() {
            return "没有标记".into();
        }
        kinds
            .into_iter()
            .map(|(kind, n)| format!("{kind} {n} 处"))
            .collect::<Vec<_>>()
            .join("、")
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f32) / (u32::MAX as f32) - 0.5
    }

    fn wobble(&mut self, amp: f32) -> Point<Pixels> {
        point(px(self.next() * amp), px(self.next() * amp))
    }
}

fn stroke_segment(
    a: Point<Pixels>,
    b: Point<Pixels>,
    weight: f32,
    color: Rgba,
    rng: &mut Rng,
    window: &mut Window,
) {
    let dx = (b.x - a.x).as_f32();
    let dy = (b.y - a.y).as_f32();
    let len = dx.hypot(dy).max(0.01);
    for pass in 0..2 {
        let mut path = PathBuilder::stroke(px(if pass == 0 { weight } else { weight * 0.7 }));
        let from = a + rng.wobble(1.6);
        let to = b + rng.wobble(1.6);
        let bow = rng.next() * 3.2;
        let ctrl = a + (b - a) * 0.5 + point(px(-dy / len * bow), px(dx / len * bow));
        path.move_to(from);
        path.curve_to(to, ctrl);
        if let Ok(path) = path.build() {
            window.paint_path(path, if pass == 0 { color } else { color.opacity(0.6) });
        }
    }
}

fn stroke_loop(center: Point<Pixels>, rx: f32, ry: f32, weight: f32, color: Rgba, rng: &mut Rng, window: &mut Window) {
    for pass in 0..2 {
        let mut path = PathBuilder::stroke(px(if pass == 0 { weight } else { weight * 0.7 }));
        let steps = 30;
        let overshoot = if pass == 0 { 2.5 } else { 1.5 };
        for i in 0..=(steps as f32 + overshoot) as usize {
            let angle = -std::f32::consts::FRAC_PI_2 + i as f32 / steps as f32 * std::f32::consts::TAU;
            let wobble = rng.wobble(if pass == 0 { 1.2 } else { 2. });
            let at = center + point(px(rx * angle.cos()), px(ry * angle.sin())) + wobble;
            if i == 0 {
                path.move_to(at);
            } else {
                path.line_to(at);
            }
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, if pass == 0 { color } else { color.opacity(0.6) });
        }
    }
}

fn paint_text(
    text: &str,
    at: Point<Pixels>,
    size: f32,
    color: Rgba,
    center: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let mut run = window.text_style().to_run(text.len());
    run.color = color.into();
    run.font.weight = WEIGHT_SEMIBOLD;
    let line = window
        .text_system()
        .shape_line(text.to_owned().into(), px(size), &[run], None);
    let origin = if center {
        at - point(line.width * 0.5, px(size * 0.62))
    } else {
        at
    };
    let _ = line.paint(origin, px(size * 1.35), TextAlign::Left, None, window, cx);
}

fn paint_mark(
    mark: &Mark,
    place: &impl Fn(Pos) -> Point<Pixels>,
    scale: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let color = swatch(mark.color);
    let weight = WIDTHS[mark.width.min(2)] * scale;
    let mut rng = Rng(mark.id.wrapping_mul(2654435761) | 1);
    match &mark.shape {
        Shape::Free { points, glow } => {
            if points.len() < 2 {
                return;
            }
            let mut path = PathBuilder::stroke(px(if *glow { weight * 4.5 } else { weight }));
            path.move_to(place(points[0]) + rng.wobble(0.8));
            for p in &points[1..] {
                path.line_to(place(*p) + rng.wobble(0.8));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, if *glow { color.opacity(0.36) } else { color });
            }
        }
        Shape::Line { a, b } => stroke_segment(place(*a), place(*b), weight, color, &mut rng, window),
        Shape::Arrow { a, b } => {
            let (from, to) = (place(*a), place(*b));
            stroke_segment(from, to, weight, color, &mut rng, window);
            let dx = (to.x - from.x).as_f32();
            let dy = (to.y - from.y).as_f32();
            let head = 12. * scale;
            let mut path = PathBuilder::stroke(px(weight));
            for sign in [-0.45f32, 0.45] {
                let angle = dy.atan2(dx) + std::f32::consts::PI + sign;
                path.move_to(to + point(px(angle.cos() * head), px(angle.sin() * head)));
                path.line_to(to);
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
        Shape::Rect { a, b } => {
            let (p, q) = (place(*a), place(*b));
            let corners = [p, point(q.x, p.y), q, point(p.x, q.y), p];
            for pair in corners.windows(2) {
                stroke_segment(pair[0], pair[1], weight, color, &mut rng, window);
            }
        }
        Shape::Ellipse { a, b } => {
            let (p, q) = (place(*a), place(*b));
            let center = p + (q - p) * 0.5;
            stroke_loop(
                center,
                ((q.x - p.x).as_f32() * 0.5).abs(),
                ((q.y - p.y).as_f32() * 0.5).abs(),
                weight,
                color,
                &mut rng,
                window,
            );
        }
        Shape::Text { at, text } => paint_text(text, place(*at), 15. * scale, color, false, window, cx),
        Shape::Number { at, .. } | Shape::Question { at } => {
            let text = match &mark.shape {
                Shape::Number { n, .. } => n.to_string(),
                _ => "?".to_owned(),
            };
            let center = place(*at);
            let r = 12. * scale;
            window.paint_quad(
                fill(
                    Bounds::new(center - point(px(r), px(r)), size(px(r * 2.), px(r * 2.))),
                    color.opacity(0.16),
                )
                .corner_radii(px(r)),
            );
            stroke_loop(center, r, r, weight, color, &mut rng, window);
            paint_text(&text, center, 14. * scale, color, true, window, cx);
        }
    }
}

// 把一层标记画到窗口上。place 把标记坐标换算成窗口像素：讲解区直接平移，流程图跟随镜头。
// 笔尖位置：正在画时跟着笔迹末端，否则跟着指针。橡皮用小圆圈表示。
fn tip(layer: &Layer, hover: Option<Pos>) -> Option<Pos> {
    layer
        .draft
        .as_ref()
        .map(|shape| match shape {
            Shape::Free { points, .. } => points.last().copied(),
            Shape::Line { b, .. } | Shape::Arrow { b, .. } | Shape::Rect { b, .. } | Shape::Ellipse { b, .. } => Some(*b),
            Shape::Text { at, .. } | Shape::Number { at, .. } | Shape::Question { at } => Some(*at),
        })
        .unwrap_or(hover)
}

pub(super) fn paint(
    origin: Point<Pixels>,
    place: impl Fn(Pos) -> Point<Pixels>,
    scale: f32,
    layer: &Layer,
    cursor: Option<(Pos, bool)>,
    window: &mut Window,
    cx: &mut App,
) {
    for mark in &layer.marks {
        paint_mark(mark, &place, scale, window, cx);
    }
    if let Some(shape) = &layer.draft {
        paint_mark(
            &Mark {
                id: 0,
                shape: shape.clone(),
                color: layer.color,
                width: layer.width,
            },
            &place,
            scale,
            window,
            cx,
        );
    }
    if let Some(id) = layer.selected
        && let Some(mark) = layer.marks.iter().find(|m| m.id == id)
    {
        let r = mark.shape.bounds();
        let pad = 6.;
        let p = place(Pos::new(r.p.x - pad, r.p.y - pad));
        let q = place(Pos::new(r.right() + pad, r.bottom() + pad));
        let mut path = PathBuilder::stroke(px(1.2));
        let corners = [p, point(q.x, p.y), q, point(p.x, q.y), p];
        for pair in corners.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let steps = 14;
            for i in 0..steps {
                if i % 2 == 0 {
                    path.move_to(from + (to - from) * (i as f32 / steps as f32));
                    path.line_to(from + (to - from) * ((i + 1) as f32 / steps as f32));
                }
            }
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, blue().opacity(0.8));
        }
    }
    if let Some((at, ring)) = cursor {
        let at = place(at);
        if ring {
            super::paper::sketch_ring(at, 9., super::paper::ink_soft(), 1.7, 5, 1., window);
        } else {
            super::paper::pencil(at, window);
        }
    }
    let _ = origin;
}

// 工具条上的纯图标按钮。外层容器带调试选择器，窗口测试按名称点击。
fn bar_button(
    id: &'static str,
    icon: &'static str,
    tip: &'static str,
    disabled: bool,
    cx: &mut Context<LogicWindow>,
    action: impl Fn(&mut LogicWindow, &mut Window, &mut Context<LogicWindow>) + 'static,
) -> Stateful<Div> {
    // 外层容器和里面的按钮各用各的标识，重复的标识会让点击派发失效。
    div().id(format!("{id}-wrap"))
        .debug_selector(move || id.into())
        .child(
            ink_mini(format!("{id}-button"), icon, tip)
                .disabled(disabled)
                .on_click(cx.listener(move |this, _, w, cx| action(this, w, cx))),
        )
}

// 标注引用：标记盖住的那段讲解原文，加上标记本身的摘要。
#[derive(Clone)]
pub(super) struct Quote {
    pub label: String,
    pub text: String,
    pub marks: String,
}

// 讲解区里每一幕在窗口中的位置，用来判断标注盖住了哪一幕。
pub(super) struct Anchor {
    pub rect: Rect,
    pub part: usize,
    pub scene: Option<usize>,
}

pub(super) fn anchor_of(bounds: Bounds<Pixels>, part: usize, scene: Option<usize>) -> Anchor {
    Anchor {
        rect: Rect {
            p: Pos::new(bounds.origin.x.as_f32(), bounds.origin.y.as_f32()),
            w: bounds.size.width.as_f32(),
            h: bounds.size.height.as_f32(),
        },
        part,
        scene,
    }
}

fn overlap(a: Rect, b: Rect) -> f32 {
    let w = (a.right().min(b.right()) - a.p.x.max(b.p.x)).max(0.);
    let h = (a.bottom().min(b.bottom()) - a.p.y.max(b.p.y)).max(0.);
    w * h
}

fn clip(text: String, max: usize) -> String {
    if text.chars().count() > max {
        format!("{}…", text.chars().take(max).collect::<String>())
    } else {
        text
    }
}

pub(super) struct Annotate {
    pub tool: Option<Tool>,
    color: usize,
    width: usize,
    pub(super) board: Layer,
    pub(super) study: Layer,
    doc: String,
    page: (String, usize),
    pub origin: Rc<Cell<Point<Pixels>>>,
    // 指针在内容坐标里的位置，用来画跟随的铅笔。
    hover: Option<Pos>,
    pub anchors: Rc<RefCell<Vec<Anchor>>>,
    pub input: Option<(Entity<InputState>, Subscription, Pos)>,
    pub quotes: Vec<Quote>,
}

impl Default for Annotate {
    fn default() -> Self {
        Self {
            tool: None,
            color: 0,
            width: 1,
            board: Layer::default(),
            study: Layer::default(),
            doc: String::new(),
            page: (String::new(), 0),
            origin: Rc::new(Cell::new(Point::default())),
            hover: None,
            anchors: Rc::new(RefCell::new(Vec::new())),
            input: None,
            quotes: Vec::new(),
        }
    }
}

impl LogicWindow {
    // 标记只留在本次会话：换画布或换讲解版本时清空对应的一层。
    pub(super) fn sync_annotate(&mut self) {
        let doc = self.current().doc.id.clone();
        if self.annotate.doc != doc {
            self.annotate.doc = doc;
            self.annotate.board = Layer::default();
            self.annotate.study = Layer::default();
            self.annotate.quotes.clear();
            self.annotate.input = None;
            self.annotate.tool = None;
        }
        let page = self
            .current()
            .doc
            .topic()
            .and_then(|n| self.current().reading(n).map(|(i, _)| (n.id.clone(), i)))
            .unwrap_or_default();
        if self.annotate.page != page {
            self.annotate.page = page;
            self.annotate.study = Layer::default();
            self.annotate.input = None;
        }
    }

    // 文字标注的输入框打开时，键盘归输入框，不切换工具。
    pub(super) fn typing(&self) -> bool {
        self.annotate.input.is_some()
    }

    fn note_input(&self, at: Pos) -> Option<AnyElement> {
        let (state, _, _) = self.annotate.input.as_ref()?;
        Some(
            div()
                .absolute()
                .left(px(at.x))
                .top(px(at.y))
                .w(px(240.))
                .bg(panel())
                .rounded(px(13.))
                .border_1()
                .border_color(blue())
                .rounded(px(8.))
                .px(px(8.))
                .py(px(4.))
                .child(Input::new(state).aria_label("标注文字").w_full())
                .into_any_element(),
        )
    }

    // 输入框被移除时焦点还留在它上面，之后的按键会全部丢失。
    // 所以每次收起文字标注，都把焦点交回画布。
    pub(super) fn toggle_annotate(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let on = self.annotate.tool.is_some();
        self.annotate.tool = (!on).then_some(Tool::Pen);
        self.annotate.input = None;
        self.annotate.hover = None;
        w.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn set_tool(&mut self, tool: Tool, w: &mut Window, cx: &mut Context<Self>) {
        self.annotate.tool = Some(tool);
        self.annotate.input = None;
        self.annotate.hover = None;
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn layer(&self) -> &Layer {
        if self.current().doc.study.enabled {
            &self.annotate.study
        } else {
            &self.annotate.board
        }
    }

    fn layer_mut(&mut self) -> &mut Layer {
        if self.current().doc.study.enabled {
            &mut self.annotate.study
        } else {
            &mut self.annotate.board
        }
    }

    fn annotate_pointer(&self, position: Point<Pixels>) -> Pos {
        // 讲解区的笔迹记在内容坐标里。内容列的起点由它自己的画布给出，已经包含滚动后的位置。
        let origin = self.annotate.origin.get();
        let local = Pos::new(
            position.x.as_f32() - origin.x.as_f32(),
            position.y.as_f32() - origin.y.as_f32(),
        );
        if self.current().doc.study.enabled {
            return local;
        }
        let d = &self.current().doc;
        let camera = self.camera(&Scene::build(&d.graph, &d.view));
        Pos::new(
            (local.x - camera.offset.x) / camera.zoom,
            (local.y - camera.offset.y) / camera.zoom,
        )
    }

    pub(super) fn annotate_down(
        &mut self,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        w.focus(&self.focus, cx);
        // 点到别处时，先把正在写的文字标注落下来。
        if let Some((state, _, at)) = self.annotate.input.take() {
            let text = state.read(cx).value().to_string();
            self.stamp_note(text, at);
        }
        let Some(tool) = self.annotate.tool else {
            return;
        };
        let at = self.annotate_pointer(event.position);
        let (color, width) = (self.annotate.color, self.annotate.width);
        match tool {
            Tool::Text => {
                let state = cx.new(|cx| InputState::new(w, cx).placeholder("写一句标注，回车确认"));
                let events = cx.subscribe(&state, |_, _, _: &InputEvent, _| {});
                self.annotate.input = Some((state.clone(), events, at));
                w.focus(&state.focus_handle(cx), cx);
            }
            Tool::Number => {
                let n = self.layer_mut().next_number();
                self.layer_mut().stamp(Shape::Number { at, n });
            }
            Tool::Question => self.layer_mut().stamp(Shape::Question { at }),
            _ => self.layer_mut().start(tool, at, color, width),
        }
        cx.notify();
    }

    // 把一条文字标注落在指定位置。空内容直接丢弃。
    pub(super) fn stamp_note(&mut self, text: String, at: Pos) {
        let text = text.trim();
        if !text.is_empty() {
            let text = text.chars().take(60).collect();
            self.layer_mut().stamp(Shape::Text { at, text });
        }
    }

    pub(super) fn annotate_move(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.annotate_pointer(event.position);
        self.annotate.hover = Some(at);
        if event.pressed_button != Some(MouseButton::Left) {
            cx.notify();
            return;
        }
        self.layer_mut().drag(at);
        cx.notify();
    }

    pub(super) fn annotate_up(&mut self, cx: &mut Context<Self>) {
        self.layer_mut().finish();
        cx.notify();
    }

    // 标注打开时键盘优先给标注：字母换工具，Ctrl+Z 撤销，Delete 删除选中的标记。
    pub(super) fn annotate_key(
        &mut self,
        key: &str,
        ctrl: bool,
        shift: bool,
        alt: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match key {
            "escape" => {
                self.annotate.tool = None;
                self.annotate.input = None;
                w.focus(&self.focus, cx);
            }
            "z" if ctrl => {
                if shift {
                    self.layer_mut().redo();
                } else {
                    self.layer_mut().undo();
                }
            }
            "y" if ctrl => self.layer_mut().redo(),
            "delete" | "backspace" => self.layer_mut().delete_selected(),
            key if !ctrl && !alt => match Tool::from_key(key) {
                Some(tool) => self.set_tool(tool, w, cx),
                None => return false,
            },
            _ => return false,
        }
        cx.notify();
        true
    }

    fn study_quote(&self) -> Option<Quote> {
        let layer = &self.annotate.study;
        let bounds = layer.bounds()?;
        let origin = self.annotate.origin.get();
        let marked = Rect {
            p: Pos::new(
                bounds.p.x + origin.x.as_f32(),
                bounds.p.y + origin.y.as_f32(),
            ),
            w: bounds.w,
            h: bounds.h,
        };
        let anchors = self.annotate.anchors.borrow();
        let mut hits: Vec<(usize, Option<usize>)> = anchors
            .iter()
            .filter(|a| {
                // 圈住一幕的一部分，或一笔横跨两幕，都算引用到这一幕。
                let shared = overlap(a.rect, marked);
                shared > 0.3 * a.rect.w * a.rect.h || shared > 0.3 * marked.w * marked.h
            })
            .map(|a| (a.part, a.scene))
            .collect();
        hits.sort();
        hits.dedup();
        let topic = self.current().doc.topic()?;
        let (_, lesson) = self.current().reading(topic)?;
        if let Some(script) = lesson.script() {
            let mut text = Vec::new();
            let mut label = String::new();
            for (_, scene) in &hits {
                let Some(scene) = *scene else { continue };
                if scene >= script.scenes().len() {
                    continue;
                }
                text.push(script.scene_text(scene));
                if label.is_empty() {
                    label = format!(
                        "《{}》第 {} 幕 {}",
                        script.title(),
                        scene + 1,
                        script.scene_title(scene)
                    );
                }
            }
            if text.is_empty() {
                if hits.is_empty() {
                    return None;
                }
                text.push(script.outline());
                label = format!("《{}》", script.title());
            }
            return Some(Quote {
                label,
                text: clip(text.join("\n"), 900),
                marks: layer.describe(),
            });
        }
        let ui = lesson.ui()?.clone();
        if !ui.is_story() {
            return None;
        }
        let parts = ui.parts();
        let mut text = Vec::new();
        let mut label = String::new();
        let mut seen = Vec::new();
        for (p, s) in hits {
            let Some(part) = parts.get(p) else {
                continue;
            };
            if !seen.contains(&p) {
                seen.push(p);
                text.push(format!("{}：{}", part.term, part.answer));
            }
            if let Some(scene) = s.and_then(|s| part.scenes.get(s)) {
                text.push(scene.outline());
                if label.is_empty() {
                    label = format!("《{}》第 {} 幕 {}", part.term, s.unwrap_or(0) + 1, scene.title);
                }
            }
        }
        if text.is_empty() {
            return None;
        }
        if label.is_empty() {
            label = format!("《{}》", parts[0].term);
        }
        Some(Quote {
            label,
            text: clip(text.join("\n"), 900),
            marks: layer.describe(),
        })
    }

    fn board_quote(&self) -> Option<Quote> {
        let layer = &self.annotate.board;
        let bounds = layer.bounds()?;
        let d = &self.current().doc;
        let scene = Scene::build(&d.graph, &d.view);
        let camera = self.camera(&scene);
        let marked = camera.project(bounds);
        let mut text = Vec::new();
        let mut names = Vec::new();
        for id in &scene.order {
            let Some(rect) = scene.rects.get(id) else {
                continue;
            };
            if overlap(camera.project(*rect), marked) <= 0. {
                continue;
            }
            if let Some(n) = d.graph.node(id) {
                names.push(n.title.clone());
                let mut line = format!("「{}」", n.title);
                if !n.detail.is_empty() {
                    line.push_str(&format!("　{}", n.detail));
                }
                if !n.input.is_empty() {
                    line.push_str(&format!("　输入：{}", n.input));
                }
                if !n.output.is_empty() {
                    line.push_str(&format!("　输出：{}", n.output));
                }
                text.push(line);
            }
        }
        if text.is_empty() {
            return None;
        }
        let label = if names.len() == 1 {
            format!("节点「{}」", names[0])
        } else {
            format!("节点「{}」等 {} 个", names[0], names.len())
        };
        Some(Quote {
            label,
            text: clip(text.join("\n"), 900),
            marks: layer.describe(),
        })
    }

    pub(super) fn quote_marks(&self) -> Option<Quote> {
        if self.current().doc.study.enabled {
            self.study_quote()
        } else {
            self.board_quote()
        }
    }

    // 把当前画布上的标注引用到下一轮提问。
    pub(super) fn quote_to_chat(&mut self, cx: &mut Context<Self>) {
        match self.quote_marks() {
            Some(quote) => {
                let label = quote.label.clone();
                self.annotate.quotes.push(quote);
                self.current_mut().feedback = format!("已引用「{label}」的标注，继续提问即可");
            }
            None => {
                self.current_mut().error = "先在画布上圈出或标记你想问的地方".into();
            }
        }
        cx.notify();
    }

    pub(super) fn quote_chips(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.annotate.quotes.is_empty() {
            return None;
        }
        let mut bar = row().w_full().gap(px(6.)).flex_wrap();
        for (i, quote) in self.annotate.quotes.iter().enumerate() {
            bar = bar.child(
                row()
                    .id(("logic-quote", i))
                    .debug_selector(move || format!("logic-quote-{i}"))
                    .gap(px(5.))
                    .h(px(24.))
                    .px(px(8.))
                    .rounded(px(12.))
                    .bg(blue().opacity(0.12))
                    .text_color(blue())
                    .text_size(px(12.))
                    .child(kit_icon("quote", 12., blue()).flex_none())
                    .child(
                        div()
                            .max_w(px(280.))
                            .truncate()
                            .child(format!("{} · {}", quote.label, quote.marks)),
                    )
                    .child(
                        div()
                            .id(("logic-quote-x", i))
                            .debug_selector(move || format!("logic-quote-x-{i}"))
                            .cursor_pointer()
                            .child(kit_icon("x", 12., blue()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.annotate.quotes.remove(i);
                                cx.notify();
                            })),
                    ),
            );
        }
        Some(bar)
    }

    // 标注工具条。打开标注后浮在画布底部，工具、颜色、粗细和引用入口都在这里。
    pub(super) fn annotate_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let tool = self.annotate.tool.unwrap_or(Tool::Pen);
        let layer = self.layer();
        let mut tools = row().gap(px(1.)).flex_none();
        for (i, item) in TOOLS.into_iter().enumerate() {
            let active = item == tool;
            tools = tools.child(
                div()
                    .id(("annotate-tool", i))
                    .debug_selector(move || format!("annotate-tool-{i}"))
                    .tooltip(move |w, cx| {
                        Tooltip::new(format!("{} · {}", item.label(), item.key())).build(w, cx)
                    })
                    .child(
                        ink_mini(("annotate-tool-button", i), item.icon(), item.label())
                            .selected(active)
                            .on_click(cx.listener(move |this, _, w, cx| this.set_tool(item, w, cx))),
                    ),
            );
        }
        let mut colors = row().gap(px(4.)).px(px(6.)).flex_none();
        for i in 0..=SWATCHES.len() {
            let chosen = self.annotate.color == i;
            colors = colors.child(
                div()
                    .id(("annotate-color", i))
                    .size(px(18.))
                    .rounded_full()
                    .bg(swatch(i))
                    .cursor_pointer()
                    .border_2()
                    .border_color(if chosen { fg_color() } else { fg_color().opacity(0.) })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.annotate.color = i;
                        cx.notify();
                    })),
            );
        }
        let mut widths = row().gap(px(4.)).px(px(6.)).flex_none();
        for (i, w) in WIDTHS.into_iter().enumerate() {
            let chosen = self.annotate.width == i;
            widths = widths.child(
                div()
                    .id(("annotate-width", i))
                    .size(px(22.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .flex_none()
                    .justify_center()
                    .when(chosen, |d| d.bg(blue().opacity(0.18)))
                    .child(div().w(px(14.)).h(px(w)).rounded(px(w * 0.5)).bg(fg_color()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.annotate.width = i;
                        cx.notify();
                    })),
            );
        }
        let actions = row()
            .gap(px(1.))
            .flex_none()
            .child(bar_button(
                "annotate-undo",
                "undo-2",
                "撤销标注 · Ctrl+Z",
                !layer.can_undo(),
                cx,
                |this, _, cx| {
                    this.layer_mut().undo();
                    cx.notify();
                },
            ))
            .child(bar_button(
                "annotate-redo",
                "redo-2",
                "重做标注 · Ctrl+Y",
                !layer.can_redo(),
                cx,
                |this, _, cx| {
                    this.layer_mut().redo();
                    cx.notify();
                },
            ))
            .child(bar_button(
                "annotate-clear",
                "trash-2",
                "清空本页标注",
                false,
                cx,
                |this, _, cx| {
                    this.layer_mut().clear();
                    cx.notify();
                },
            ))
            .child(div().w(px(1.)).h(px(17.)).mx(px(5.)).bg(border()))
            .child(bar_button(
                "annotate-quote",
                "quote",
                "引用标注到对话",
                layer.is_empty(),
                cx,
                |this, _, cx| this.quote_to_chat(cx),
            ))
            .child(bar_button(
                "annotate-ask",
                "message-square-plus",
                "带着标注在侧边栏追问",
                layer.is_empty(),
                cx,
                |this, w, cx| this.ask_marks(w, cx),
            ))
            .child(bar_button(
                "annotate-close",
                "x",
                "关闭标注 · Esc",
                false,
                cx,
                |this, w, cx| this.toggle_annotate(w, cx),
            ));
        row()
            .id("logic-annotate-bar")
            .debug_selector(|| "logic-annotate-bar".into())
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(10.))
            .justify_center()
            .child(
                // 画布变窄时整条工具栏换行，不让任何一组控件被压到互相重叠。
                row()
                    .occlude()
                    .flex_wrap()
                    .justify_center()
                    .max_w_full()
                    .gap(px(2.))
                    .px(px(8.))
                    .py(px(6.))
                    .bg(panel())
                    .rounded(px(13.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .child(super::paper::outline(17, super::paper::ink().opacity(0.85), 2.2))
                    .child(tools)
                    .child(div().w(px(1.)).h(px(17.)).mx(px(5.)).bg(border()).flex_none())
                    .child(colors)
                    .child(widths)
                    .child(div().w(px(1.)).h(px(17.)).mx(px(5.)).bg(border()).flex_none())
                    .child(actions),
            )
            .into_any_element()
    }

    // 讲解区的标注层：盖住整个阅读区，笔迹记在内容坐标里，随内容一起滚动。
    pub(super) fn study_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let origin = self.annotate.origin.clone();
        let layer = self.annotate.study.clone();
        let empty = layer.is_empty();
        let tool = self.annotate.tool;
        let hover = self.annotate.hover;
        let surface = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let base = origin.get();
                let cursor = match tool {
                    Some(Tool::Pen | Tool::Highlighter | Tool::Line | Tool::Arrow | Tool::Rect | Tool::Ellipse) => {
                        tip(&layer, hover).map(|at| (at, false))
                    }
                    Some(Tool::Eraser) => tip(&layer, hover).map(|at| (at, true)),
                    _ => None,
                };
                paint(
                    bounds.origin,
                    |p| base + point(px(p.x), px(p.y)),
                    1.,
                    &layer,
                    cursor,
                    window,
                    cx,
                )
            },
        )
        .absolute()
        .inset_0();
        // 关闭标注后笔迹仍然可见，只是不再拦截鼠标。
        if self.annotate.tool.is_none() {
            return (!empty).then(|| surface.into_any_element());
        }
        let base = self.annotate.origin.get();
        let note = self
            .annotate
            .input
            .as_ref()
            .map(|(_, _, at)| Pos::new(at.x + base.x.as_f32(), at.y + base.y.as_f32()));
        Some(
            div()
                .absolute()
                .inset_0()
                .cursor(if matches!(self.annotate.tool, Some(Tool::Select)) {
                    CursorStyle::Arrow
                } else {
                    CursorStyle::Crosshair
                })
                .children(note.and_then(|at| self.note_input(at)))
                .child(surface)
                .on_mouse_down(MouseButton::Left, cx.listener(Self::annotate_down))
                .on_mouse_move(cx.listener(Self::annotate_move))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.annotate_up(cx)))
                .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.annotate_up(cx)))
                // 标注层在滚动容器之外，滚轮要亲手交给阅读区。
                .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                    let delta = event.delta.pixel_delta(px(28.));
                    let max = this.study_scroll.max_offset();
                    let now = this.study_scroll.offset();
                    this.study_scroll.set_offset(point(
                        (now.x - delta.x).clamp(-max.x, px(0.)),
                        (now.y - delta.y).clamp(-max.y, px(0.)),
                    ));
                    cx.stop_propagation();
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    // 流程图的标注层：坐标是画布坐标，随镜头平移和缩放。
    pub(super) fn board_overlay(&self, camera: Camera, cx: &mut Context<Self>) -> Option<AnyElement> {
        let layer = self.annotate.board.clone();
        let empty = layer.is_empty();
        let tool = self.annotate.tool;
        let hover = self.annotate.hover;
        let surface = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let cursor = match tool {
                    Some(Tool::Pen | Tool::Highlighter | Tool::Line | Tool::Arrow | Tool::Rect | Tool::Ellipse) => {
                        tip(&layer, hover).map(|at| (at, false))
                    }
                    Some(Tool::Eraser) => tip(&layer, hover).map(|at| (at, true)),
                    _ => None,
                };
                paint(
                    bounds.origin,
                    |p| {
                        bounds.origin
                            + point(
                                px(camera.offset.x + p.x * camera.zoom),
                                px(camera.offset.y + p.y * camera.zoom),
                            )
                    },
                    camera.zoom.clamp(0.6, 1.6),
                    &layer,
                    cursor,
                    window,
                    cx,
                )
            },
        )
        .absolute()
        .inset_0();
        // 关闭标注后笔迹仍然可见，只是不再拦截鼠标。
        if self.annotate.tool.is_none() {
            return (!empty).then(|| surface.into_any_element());
        }
        let note = self
            .annotate
            .input
            .as_ref()
            .map(|(_, _, at)| camera.screen(*at));
        Some(
            div()
                .absolute()
                .inset_0()
                .cursor(if matches!(self.annotate.tool, Some(Tool::Select)) {
                    CursorStyle::Arrow
                } else {
                    CursorStyle::Crosshair
                })
                .children(note.and_then(|at| self.note_input(at)))
                .child(surface)
                .on_mouse_down(MouseButton::Left, cx.listener(Self::annotate_down))
                .on_mouse_move(cx.listener(Self::annotate_move))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.annotate_up(cx)))
                .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.annotate_up(cx)))
                .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                    let delta = Pos::new(
                        event.delta.pixel_delta(px(28.)).x.as_f32(),
                        event.delta.pixel_delta(px(28.)).y.as_f32(),
                    );
                    let pivot = this.annotate_pointer(event.position);
                    if event.modifiers.shift || delta.x.abs() > delta.y.abs() {
                        let d = &this.current().doc;
                        let mut camera = this.camera(&Scene::build(&d.graph, &d.view));
                        let movement = if event.modifiers.shift {
                            Pos::new(delta.y + delta.x, 0.)
                        } else {
                            delta
                        };
                        camera.offset = camera.offset.plus(movement);
                        this.set_camera(camera);
                        this.changed(cx);
                    } else {
                        let pivot = this.camera(&Scene::build(&this.current().doc.graph, &this.current().doc.view)).screen(pivot);
                        this.zoom((delta.y * 0.0028).clamp(-0.25, 0.25).exp(), pivot, cx);
                    }
                    cx.stop_propagation();
                }))
                .into_any_element(),
        )
    }
}

#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
mod tests {
    // 不整体引入父模块，避免 gpui 的 test 属性宏遮住内置的 #[test]。
    use super::{Layer, Pos, Shape, Tool};

    #[test]
    fn strokes_are_committed_moved_erased_and_undone() {
        let mut layer = Layer::default();
        layer.start(Tool::Ellipse, Pos::new(10., 10.), 0, 1);
        layer.drag(Pos::new(60., 40.));
        layer.finish();
        assert_eq!(layer.describe(), "圈选 1 处");
        let bounds = layer.bounds().unwrap();
        assert_eq!((bounds.p.x, bounds.p.y, bounds.w, bounds.h), (10., 10., 50., 30.));

        // 太短的一笔不落纸。
        layer.start(Tool::Line, Pos::new(200., 200.), 0, 1);
        layer.drag(Pos::new(201., 200.));
        layer.finish();
        assert_eq!(layer.describe(), "圈选 1 处");

        layer.start(Tool::Pen, Pos::new(100., 100.), 0, 1);
        layer.drag(Pos::new(104., 100.));
        layer.finish();
        assert_eq!(layer.describe(), "圈选 1 处、画笔 1 处");
        layer.undo();
        assert_eq!(layer.describe(), "圈选 1 处");
        assert!(layer.can_undo() && layer.can_redo());
        layer.redo();
        assert_eq!(layer.describe(), "圈选 1 处、画笔 1 处");

        // 选中后整体移动，笔迹跟着走。
        layer.start(Tool::Select, Pos::new(30., 20.), 0, 1);
        assert!(layer.selected.is_some());
        layer.drag(Pos::new(40., 25.));
        layer.finish();
        let bounds = layer.bounds().unwrap();
        assert_eq!((bounds.p.x, bounds.p.y), (20., 15.));

        // 橡皮沿路擦掉碰到的笔迹，一次擦除只占一步撤销。
        layer.start(Tool::Eraser, Pos::new(30., 20.), 0, 1);
        layer.drag(Pos::new(102., 100.));
        layer.finish();
        assert!(layer.is_empty());
        layer.undo();
        assert_eq!(layer.describe(), "圈选 1 处、画笔 1 处");

        let n = layer.next_number();
        layer.stamp(Shape::Number { at: Pos::new(5., 5.), n });
        layer.stamp(Shape::Question { at: Pos::new(40., 40.) });
        assert_eq!(layer.describe(), "圈选 1 处、画笔 1 处、序号 1 处、问号 1 处");
        assert_eq!(layer.next_number(), 2);
        layer.clear();
        assert!(layer.is_empty() && layer.can_undo());
        layer.undo();
        assert_eq!(layer.describe(), "圈选 1 处、画笔 1 处、序号 1 处、问号 1 处");
    }

    #[test]
    fn a_free_stroke_keeps_its_points_and_a_tiny_one_is_dropped() {
        let mut layer = Layer::default();
        layer.start(Tool::Highlighter, Pos::new(0., 0.), 2, 0);
        for i in 1..=20 {
            layer.drag(Pos::new(i as f32 * 6., i as f32 * 3.));
        }
        layer.finish();
        let Some(Shape::Free { points, glow }) = layer.marks.first().map(|m| &m.shape) else {
            panic!("应当留下一条荧光笔笔迹");
        };
        assert!(*glow && points.len() > 10);
        layer.start(Tool::Pen, Pos::new(300., 300.), 2, 0);
        layer.finish();
        assert_eq!(layer.marks.len(), 1);
    }
}
