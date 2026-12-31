use super::graph::Graph;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub(super) const W: f32 = 178.;
pub(super) const H: f32 = 82.;
const DX: f32 = W + 68.;
const DY: f32 = H + 48.;
const PAD: f32 = 22.;
pub(super) const HEAD: f32 = 58.;
const EMPTY_BODY: f32 = 80.;

#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) struct Pos {
    pub x: f32,
    pub y: f32,
}

impl Pos {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn plus(self, delta: Self) -> Self {
        Self::new(self.x + delta.x, self.y + delta.y)
    }
    pub fn minus(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
    pub fn scale(self, factor: f32) -> Self {
        Self::new(self.x * factor, self.y * factor)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Rect {
    pub p: Pos,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn compact(p: Pos) -> Self {
        Self { p, w: W, h: H }
    }
    pub fn center(self) -> Pos {
        self.p.plus(Pos::new(self.w / 2., self.h / 2.))
    }
    pub fn right(self) -> f32 {
        self.p.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.p.y + self.h
    }
    fn overlaps(self, other: Self) -> bool {
        self.p.x < other.right() + 32.
            && self.right() + 32. > other.p.x
            && self.p.y < other.bottom() + 22.
            && self.bottom() + 22. > other.p.y
    }
    pub fn in_view(self, width: f32, height: f32) -> bool {
        self.right() >= -12.
            && self.p.x < width + 12.
            && self.bottom() >= -12.
            && self.p.y < height + 12.
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) struct Camera {
    pub zoom: f32,
    pub offset: Pos,
}

impl Camera {
    pub fn fit(bounds: Rect, area: Pos) -> Self {
        let max_zoom = if bounds.w >= 3. * DX { 1.25 } else { 1. };
        let zoom = ((area.x - 64.) / bounds.w.max(W))
            .min((area.y - 108.) / bounds.h.max(H))
            .clamp(0.15, max_zoom);
        Self {
            zoom,
            offset: area.scale(0.5).minus(bounds.center().scale(zoom)),
        }
    }
    pub fn zoom_at(&mut self, pivot: Pos, factor: f32) {
        let new = (self.zoom * factor).clamp(0.15, 2.);
        self.offset = pivot.minus(pivot.minus(self.offset).scale(new / self.zoom));
        self.zoom = new;
    }
    pub fn screen(self, p: Pos) -> Pos {
        self.offset.plus(p.scale(self.zoom))
    }
    pub fn project(self, rect: Rect) -> Rect {
        Rect {
            p: self.screen(rect.p),
            w: rect.w * self.zoom,
            h: rect.h * self.zoom,
        }
    }
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Locations {
    pub coords: HashMap<String, Pos>,
    pub pinned: HashSet<String>,
    #[serde(default)]
    vertical: HashSet<String>,
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct View {
    pub loc: Locations,
    pub expanded: HashSet<String>,
    pub selected: String,
    pub focus: String,
    pub cameras: HashMap<String, Camera>,
}

impl View {
    pub fn adapt_width(&mut self, graph: &Graph, width: f32) {
        if width <= 1.
            || !self.focus.is_empty()
            || self.cameras.contains_key("")
            || !self.expanded.is_empty()
        {
            return;
        }
        let ids: Vec<_> = graph
            .nodes
            .iter()
            .filter(|n| n.parent.is_empty())
            .map(|n| n.id.as_str())
            .collect();
        if ids.len() <= 5 || ids.iter().any(|id| self.loc.pinned.contains(*id)) {
            return;
        }
        // 仅切换初次排版的两种形态，保留手动位置和插入步骤后产生的局部位移。
        let straight = ranked(graph, &ids, false, false);
        let span = straight.iter().map(|(_, p)| p.x).fold(0., f32::max) + W;
        if span <= 4. * DX + W {
            return;
        }
        let fits = span * 0.9 + 64. <= width;
        let matches = |order: &[(&str, Pos)]| {
            order
                .iter()
                .all(|(id, p)| self.loc.coords.get(*id) == Some(p))
        };
        if fits == matches(&straight) {
            return;
        }
        let folded = ranked(graph, &ids, false, true);
        if fits && !matches(&folded) {
            return;
        }
        for (id, p) in if fits { straight } else { folded } {
            self.loc.coords.insert(id.to_owned(), p);
        }
    }

    pub fn tidy(&mut self, graph: &Graph) {
        self.loc = Locations::default();
        self.cameras.clear();
        self.reconcile(graph);
    }

    pub fn reconcile(&mut self, graph: &Graph) {
        self.loc.coords.retain(|id, p| {
            graph.node(id).is_some() && p.x.abs() <= 1_000_000. && p.y.abs() <= 1_000_000.
        });
        self.loc
            .pinned
            .retain(|id| self.loc.coords.contains_key(id));
        self.loc.vertical.retain(|id| graph.has_children(id));
        self.expanded.retain(|id| graph.node(id).is_some());
        self.cameras.retain(|id, c| {
            (id.is_empty() || graph.has_children(id)) && (0.15..=2.).contains(&c.zoom)
        });
        if graph.node(&self.focus).is_none() {
            self.focus.clear();
        }
        if !graph.exists(&self.selected)
            || (!self.focus.is_empty() && !graph.ancestors(&self.selected).contains(&self.focus))
        {
            self.selected.clear();
        }
        let mut scopes = HashSet::new();
        for node in &graph.nodes {
            if !self.loc.coords.contains_key(&node.id) {
                scopes.insert(node.parent.as_str());
            }
        }
        for parent in scopes {
            self.loc.place_missing(graph, parent);
        }
    }

    pub fn reveal(&mut self, graph: &Graph, id: &str) {
        let path = graph.ancestors(id);
        if !self.focus.is_empty() && !path.contains(&self.focus) {
            self.focus.clear();
        }
        self.expanded.extend(path);
        self.selected = id.to_owned();
    }

    pub fn enter(&mut self, graph: &Graph, id: &str) {
        if id == self.focus || (!id.is_empty() && graph.node(id).is_none()) {
            return;
        }
        let previous = std::mem::replace(&mut self.focus, id.to_owned());
        let belongs = |key: &str| {
            graph.exists(key) && (id.is_empty() || graph.ancestors(key).iter().any(|p| p == id))
        };
        if !belongs(&self.selected) {
            self.selected = if belongs(&previous) {
                previous
            } else {
                graph
                    .nodes
                    .iter()
                    .find(|n| n.parent == id)
                    .map(|n| n.id.clone())
                    .unwrap_or_default()
            };
        }
        self.expanded.extend(graph.ancestors(&self.selected));
    }

    pub fn back(&mut self, graph: &Graph) {
        if let Some(parent) = graph.scope(&self.focus) {
            self.enter(graph, parent);
        }
    }

    pub fn toggle(&mut self, graph: &Graph, id: &str) {
        if graph.node(id).is_none() {
            return;
        }
        if !self.expanded.remove(id) {
            self.expanded.insert(id.into());
        } else if graph.ancestors(&self.selected).iter().any(|p| p == id) {
            self.selected = id.into();
        }
    }
}

impl Locations {
    fn place_missing(&mut self, graph: &Graph, parent: &str) {
        let ids: Vec<_> = graph
            .nodes
            .iter()
            .filter(|n| n.parent == parent)
            .map(|n| n.id.as_str())
            .collect();
        let initial = ids.iter().all(|id| !self.coords.contains_key(*id));
        if initial && !parent.is_empty() && ids.len() <= 4 {
            self.vertical.insert(parent.into());
        }
        let vertical = self.vertical.contains(parent);
        let order = ranked(graph, &ids, vertical, true);
        if initial {
            for (id, pos) in order {
                self.coords.insert(id.into(), pos);
            }
            return;
        }
        let mut added = HashSet::new();
        for (id, ideal) in order {
            if self.coords.contains_key(id) {
                continue;
            }
            let incoming = graph
                .edges
                .iter()
                .find(|e| e.to == id && self.coords.contains_key(&e.from));
            let outgoing = graph
                .edges
                .iter()
                .find(|e| e.from == id && self.coords.contains_key(&e.to));
            let from = incoming.map(|e| self.coords[&e.from]);
            let to = outgoing.map(|e| self.coords[&e.to]);
            let distance = |a: Pos, b: Pos| if vertical { b.y - a.y } else { b.x - a.x };
            let min_gap = if vertical { H + 22. } else { W + 32. };
            let step = if vertical {
                Pos::new(0., DY)
            } else {
                Pos::new(DX, 0.)
            };
            let mut p = match (from, to) {
                (Some(a), Some(b)) if distance(a, b) >= min_gap * 2. => {
                    Pos::new((a.x + b.x) / 2., (a.y + b.y) / 2.)
                }
                (Some(a), Some(b)) if distance(a, b) >= min_gap => b,
                (Some(a), _) => a.plus(step),
                (None, Some(b)) => b.minus(step),
                _ => ideal,
            };
            let in_place = from.zip(to).is_some_and(|(a, b)| distance(a, b) >= min_gap);
            let fixed: Vec<_> = ids
                .iter()
                .filter(|i| !in_place || self.pinned.contains(**i) || added.contains(**i))
                .filter_map(|i| self.coords.get(*i).copied().map(Rect::compact))
                .collect();
            p = free_place(Rect::compact(p), &fixed, !vertical);
            self.coords.insert(id.into(), p);
            added.insert(id);
        }
        let mut cards: Vec<_> = ids
            .iter()
            .map(|id| {
                let priority = if self.pinned.contains(*id) {
                    0
                } else if added.contains(*id) {
                    1
                } else {
                    2
                };
                (*id, Rect::compact(self.coords[*id]), priority)
            })
            .collect();
        if !added.is_empty() {
            spread(&mut cards, vertical);
            for (id, r, _) in cards {
                self.coords.insert(id.to_owned(), r.p);
            }
        }
    }
}

// 按最长前置路径分层。环路无入口时，按原文档顺序选取一个断点，只改变布局，不改连线。
pub(super) fn ranked<'a>(
    graph: &Graph,
    ids: &[&'a str],
    vertical: bool,
    wrap: bool,
) -> Vec<(&'a str, Pos)> {
    let indices: HashMap<_, _> = ids.iter().enumerate().map(|(i, &s)| (s, i)).collect();
    let count = ids.len();
    let mut parents = vec![Vec::new(); count];
    let mut children = vec![Vec::new(); count];
    let mut indegree = vec![0usize; count];
    for link in &graph.edges {
        if let (Some(&i), Some(&j)) = (
            indices.get(link.from.as_str()),
            indices.get(link.to.as_str()),
        ) {
            if i == j {
                continue;
            }
            parents[j].push(i);
            children[i].push(j);
            indegree[j] += 1;
        }
    }
    let mut visited = vec![false; count];
    let mut rank = vec![0usize; count];
    for _ in 0..count {
        let Some(i) = (0..count)
            .filter(|&i| !visited[i])
            .min_by_key(|&i| indegree[i])
        else {
            break;
        };
        visited[i] = true;
        for &j in &children[i] {
            if !visited[j] {
                rank[j] = rank[j].max(rank[i] + 1);
                indegree[j] -= 1;
            }
        }
    }
    let mut order = Vec::new();
    let mut ys = vec![0.; count];
    let levels = rank.iter().copied().max().unwrap_or(0) + 1;
    let mut per_column = vec![0; levels];
    for &col in &rank {
        per_column[col] += 1;
    }
    let columns = if !wrap || vertical || levels <= 5 {
        levels
    } else {
        // 在分叉或汇合处向下折返会让多条线重叠，优先在单节点之间换行。
        let ideal = (levels as f32 * 1.65).sqrt().ceil() as usize;
        (3..=levels)
            .filter(|&width| {
                (width..levels)
                    .step_by(width)
                    .all(|k| per_column[k - 1] == 1 && per_column[k] == 1)
            })
            .min_by_key(|&width| (width.abs_diff(ideal), std::cmp::Reverse(width)))
            .unwrap_or(levels)
    };
    let heights = per_column
        .chunks(columns)
        .map(|band| band.iter().copied().max().unwrap_or(0))
        .collect::<Vec<_>>();
    let mut band_y = 0.;
    for col in 0..levels {
        let mut members: Vec<_> = (0..count).filter(|&i| rank[i] == col).collect();
        let center = |i: usize| {
            let sum: f32 = parents[i].iter().map(|&p| ys[p]).sum();
            sum / parents[i].len().max(1) as f32
        };
        members.sort_by(|&a, &b| center(a).total_cmp(&center(b)));
        // 长链在行尾向下折返，接续点在同一列，短子流程纵向排布以保留上游和下游。
        let band = col / columns;
        if col > 0 && col.is_multiple_of(columns) {
            band_y += (heights[band - 1] + heights[band]) as f32 * DY * 0.5 + 40.;
        }
        let x = if band.is_multiple_of(2) {
            col % columns
        } else {
            columns - 1 - col % columns
        };
        let start = (members.len() as f32 - 1.) * -0.5;
        for (row, i) in members.into_iter().enumerate() {
            ys[i] = start + row as f32;
            let pos = if vertical {
                Pos::new(ys[i] * DX, col as f32 * DY)
            } else {
                Pos::new(x as f32 * DX, band_y + ys[i] * DY)
            };
            order.push((ids[i], pos));
        }
    }
    order
}

fn free_place(mut rect: Rect, fixed: &[Rect], vertical: bool) -> Pos {
    while let Some(hit) = fixed.iter().find(|&&r| r.overlaps(rect)) {
        if vertical {
            rect.p.y = hit.bottom() + DY - H;
        } else {
            rect.p.x = hit.right() + DX - W;
        }
    }
    rect.p
}

fn spread(cards: &mut [(&str, Rect, u8)], vertical: bool) {
    let axis = |r: Rect| if vertical { r.p.y } else { r.p.x };
    cards.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| axis(a.1).total_cmp(&axis(b.1))));
    let mut occupied = Vec::new();
    for (_, rect, priority) in cards {
        if *priority > 0 {
            rect.p = free_place(*rect, &occupied, (*priority == 1) != vertical);
        }
        occupied.push(*rect);
    }
}

#[derive(Default, Clone)]
pub(super) struct Scene {
    pub bounds: Rect,
    pub rects: HashMap<String, Rect>,
    pub order: Vec<String>,
}

impl Scene {
    pub fn build(graph: &Graph, view: &View) -> Self {
        Self::level(graph, view, &view.focus)
    }

    fn level(graph: &Graph, view: &View, parent: &str) -> Self {
        let mut scene = Scene::default();
        let mut groups = HashMap::new();
        let mut cards = Vec::new();
        for node in graph.nodes.iter().filter(|n| n.parent == parent) {
            let id = node.id.as_str();
            let mut r = Rect::compact(view.loc.coords.get(id).copied().unwrap_or_default());
            if view.expanded.contains(id) {
                let child = Self::level(graph, view, id);
                r.w = child.bounds.w.max(W) + 2. * PAD;
                r.h = child.bounds.h.max(EMPTY_BODY) + HEAD + PAD;
                if !view.loc.vertical.contains(parent) {
                    r.p.y -= (r.h - H) * 0.5;
                }
                groups.insert(id, child);
            }
            let priority = if view.loc.pinned.contains(id) && !groups.contains_key(id) {
                0
            } else if groups.contains_key(id) {
                1
            } else {
                2
            };
            cards.push((id, r, priority));
        }
        // 展开产生的位移仅存在于绘制场景。收起时直接用原坐标重新计算，期间的手动拖动仍有效。
        spread(&mut cards, view.loc.vertical.contains(parent));
        for (id, r, _) in cards {
            scene.order.push(id.to_owned());
            scene.rects.insert(id.to_owned(), r);
            if let Some(child) = groups.remove(id) {
                let offset = r.p.plus(Pos::new(PAD, HEAD)).minus(child.bounds.p);
                for (key, mut rect) in child.rects {
                    rect.p = rect.p.plus(offset);
                    scene.rects.insert(key, rect);
                }
                scene.order.extend(child.order);
            }
        }
        if !scene.rects.is_empty() {
            let mut lo = Pos::new(f32::MAX, f32::MAX);
            let mut hi = Pos::new(f32::MIN, f32::MIN);
            for r in scene.rects.values() {
                lo.x = lo.x.min(r.p.x);
                lo.y = lo.y.min(r.p.y);
                hi.x = hi.x.max(r.right());
                hi.y = hi.y.max(r.bottom());
            }
            scene.bounds = Rect {
                p: lo,
                w: hi.x - lo.x,
                h: hi.y - lo.y,
            };
        }
        scene
    }
}
