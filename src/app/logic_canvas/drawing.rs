use super::{
    graph::{Edge, Kind},
    layout::{Camera, Pos, Rect},
    ui::{blue, paper},
};
use crate::theme::is_dark;
use gpui::*;

pub(super) fn ink(kind: Kind) -> Rgba {
    let (dark, light) = match kind {
        Kind::Input => (0x91baff, 0x2364bc),
        Kind::Process => (0x73d6ca, 0x087a6e),
        Kind::Decision => (0xf1c370, 0x995d04),
        Kind::Output => (0xb9a6ff, 0x7252b1),
        Kind::Service => (0x81cbf0, 0x186993),
        Kind::Data => (0xf79ab7, 0xad3b63),
    };
    rgb(if is_dark() { dark } else { light })
}

// 手绘笔触的随机偏移由标识决定，同一个对象每次重绘都保持不动。
pub(super) struct Lcg(pub(super) u64);

impl Lcg {
    pub(super) fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f32) / (u32::MAX as f32)
    }

    fn offset(&mut self, amp: f32) -> Pos {
        Pos::new((self.next() - 0.5) * amp, (self.next() - 0.5) * amp)
    }
}

pub(super) fn seed_of(id: &str) -> u64 {
    id.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}

// 手绘圆角方框：两遍略微错位的描线，转角处稍有出头。
pub(super) fn sketch_box(
    bounds: Bounds<Pixels>,
    radius: f32,
    ink: Rgba,
    weight: f32,
    seed: u64,
    window: &mut Window,
) {
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();
    if w < 4. || h < 4. {
        return;
    }
    let r = radius.min(w / 2.).min(h / 2.);
    let quarter = std::f32::consts::FRAC_PI_2;
    let corners = [
        (r, r, std::f32::consts::PI, std::f32::consts::PI + quarter),
        (w - r, r, std::f32::consts::PI + quarter, std::f32::consts::TAU),
        (w - r, h - r, 0., quarter),
        (r, h - r, quarter, std::f32::consts::PI),
    ];
    let mut points = Vec::new();
    for (cx, cy, from, to) in corners {
        for i in 0..=6 {
            let angle = from + (to - from) * i as f32 / 6.;
            points.push((cx + r * angle.cos(), cy + r * angle.sin()));
        }
    }
    for pass in 0..2u64 {
        let mut rng = Lcg(seed ^ pass.wrapping_mul(0x9e3779b97f4a7c15));
        let mut path = PathBuilder::stroke(px(if pass == 0 { weight } else { weight * 0.7 }));
        for i in 0..points.len() + 3 {
            let (x, y) = points[i % points.len()];
            let jitter = rng.offset(2.2);
            let at = bounds.origin + point(px(x + jitter.x), px(y + jitter.y));
            if i == 0 {
                path.move_to(at);
            } else {
                path.line_to(at);
            }
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, if pass == 0 { ink } else { ink.opacity(0.55) });
        }
    }
}

#[derive(Clone)]
pub(super) struct Wire {
    pub id: String,
    pub label: String,
    pub color: Rgba,
    pub active: bool,
    points: [Pos; 4],
}

impl Wire {
    pub fn new(
        edge: &Edge,
        from: Rect,
        to: Rect,
        zoom: f32,
        active: bool,
        changed: bool,
        lane: f32,
    ) -> Self {
        let a = from.center();
        let b = to.center();
        let forward = b.x >= a.x;
        let dx = if forward {
            to.p.x - from.right()
        } else {
            from.p.x - to.right()
        };
        let offset = lane * zoom;
        let points = if dx > 12. * zoom && (dx < 210. * zoom || (a.y - b.y).abs() > from.h) {
            let p = Pos::new(
                if forward { from.right() } else { from.p.x },
                a.y + (offset * 0.5).clamp(-from.h * 0.4, from.h * 0.4),
            );
            let q = Pos::new(
                if forward { to.p.x } else { to.right() },
                b.y + (offset * 0.5).clamp(-to.h * 0.4, to.h * 0.4),
            );
            let bend = dx * if forward { 0.56 } else { -0.56 };
            [
                p,
                p.plus(Pos::new(bend, offset)),
                q.plus(Pos::new(-bend, offset)),
                q,
            ]
        } else if (b.x - a.x).abs() < from.w * 0.68 && (b.y - a.y).abs() > from.h * 0.68 {
            let down = b.y > a.y;
            let p = Pos::new(a.x, if down { from.bottom() } else { from.p.y });
            let q = Pos::new(b.x, if down { to.p.y } else { to.bottom() });
            let bend = (q.y - p.y) * 0.6;
            [
                p,
                p.plus(Pos::new(offset, bend)),
                q.plus(Pos::new(offset, -bend)),
                q,
            ]
        } else if from.p == to.p {
            let p = Pos::new(from.right() - 24. * zoom, from.p.y);
            let q = Pos::new(from.right(), a.y);
            [
                p,
                p.plus(Pos::new(12., -74.).scale(zoom)),
                q.plus(Pos::new(86., -18.).scale(zoom)),
                q,
            ]
        } else {
            let p = Pos::new(a.x + offset, from.p.y);
            let q = Pos::new(b.x + offset, to.p.y);
            let y = p.y.min(q.y) - (68. + lane.abs()) * zoom;
            [p, Pos::new(p.x, y), Pos::new(q.x, y), q]
        };
        let color = if active {
            blue()
        } else if changed {
            ink(Kind::Process)
        } else {
            rgb(if is_dark() { 0x636775 } else { 0x929cac })
        };
        Self {
            id: edge.id.clone(),
            label: edge.label.clone(),
            color,
            active: active || changed,
            points,
        }
    }

    pub fn horizontal(&self) -> bool {
        self.points
            .iter()
            .all(|p| (p.y - self.points[0].y).abs() < 1.)
    }

    pub fn middle(&self) -> Pos {
        let [a, b, c, d] = self.points;
        a.plus(b.scale(3.)).plus(c.scale(3.)).plus(d).scale(0.125)
    }

    pub fn hit_distance(&self, cursor: Pos) -> Option<f32> {
        const TOLERANCE: f32 = 6.;
        let [a, b, c, d] = self.points;
        if self.points.iter().all(|p| p.x < cursor.x - TOLERANCE)
            || self.points.iter().all(|p| p.x > cursor.x + TOLERANCE)
            || self.points.iter().all(|p| p.y < cursor.y - TOLERANCE)
            || self.points.iter().all(|p| p.y > cursor.y + TOLERANCE)
        {
            return None;
        }
        let mut nearest = f32::MAX;
        let mut last = a;
        for i in 1..=24 {
            let t = i as f32 / 24.;
            let u = 1. - t;
            let p = a
                .scale(u * u * u)
                .plus(b.scale(3. * u * u * t))
                .plus(c.scale(3. * u * t * t))
                .plus(d.scale(t * t * t));
            let v = p.minus(last);
            let w = cursor.minus(last);
            let f = ((v.x * w.x + v.y * w.y) / (v.x * v.x + v.y * v.y).max(0.001)).clamp(0., 1.);
            let diff = w.minus(v.scale(f));
            nearest = nearest.min(diff.x.hypot(diff.y));
            last = p;
        }
        (nearest <= TOLERANCE).then_some(nearest)
    }

    fn draw(&self, origin: Point<Pixels>, zoom: f32, window: &mut Window) {
        let [start, c1, c2, end] = self.points;
        let position = |p: Pos| origin + point(px(p.x), px(p.y));
        let weight = ((if self.active { 2.4 } else { 1.65 }) * zoom).clamp(1., 3.);
        let seed = seed_of(&self.id);
        let tangent = end.minus(c2);
        let arrow =
            tangent.scale((7. * zoom).clamp(4., 11.) / tangent.x.hypot(tangent.y).max(0.01));
        let tip = end.minus(arrow.scale(0.28));
        let side = Pos::new(-arrow.y, arrow.x).scale(0.6);
        // 连线画两遍，第二遍略细略淡，控制点各有小幅偏移，像用笔描过两次。
        for pass in 0..2u64 {
            let mut rng = Lcg(seed ^ pass.wrapping_mul(0x9e3779b97f4a7c15));
            let amp = 2.4 * zoom;
            let mut path = PathBuilder::stroke(px(if pass == 0 { weight } else { weight * 0.7 }));
            path.move_to(position(start.plus(rng.offset(amp))));
            path.cubic_bezier_to(
                position(end.plus(rng.offset(amp))),
                position(c1.plus(rng.offset(amp))),
                position(c2.plus(rng.offset(amp))),
            );
            if pass == 0 {
                path.move_to(position(tip.minus(arrow).plus(side)));
                path.line_to(position(tip));
                path.line_to(position(tip.minus(arrow).minus(side)));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, if pass == 0 { self.color } else { self.color.opacity(0.55) });
            }
        }
    }
}

pub(super) fn paint(
    bounds: Bounds<Pixels>,
    camera: Camera,
    groups: &[(Rect, Kind, bool)],
    wires: &[Wire],
    window: &mut Window,
) {
    super::paper::grid(bounds, window);
    for &(r, kind, chosen) in groups {
        let color = ink(kind);
        let bg = paper().blend(color.opacity(if is_dark() { 0.065 } else { 0.045 }));
        let border = if chosen { blue() } else { color.opacity(0.42) };
        let area = Bounds::new(
            bounds.origin + point(px(r.p.x), px(r.p.y)),
            size(px(r.w), px(r.h)),
        );
        window.paint_quad(quad(
            area,
            px(15. * camera.zoom),
            bg,
            px(if chosen { 2. } else { 1. }),
            border,
            BorderStyle::Solid,
        ));
    }
    for wire in wires {
        wire.draw(bounds.origin, camera.zoom, window);
    }
}
