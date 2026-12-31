use super::{
    LogicWindow, Menu, Scene,
    drawing::ink,
    graph::{Graph, Kind},
    ui::{action, blue, col, panel, row, subtle},
};
use crate::{
    theme::*,
    ui::{kit_icon, motion},
};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, spinner::Spinner};
use std::{
    collections::{HashSet, VecDeque},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Stream {
    chars: usize,
    raw: String,
    closing: Vec<char>,
    quoted: bool,
    value_string: bool,
    key_start: usize,
    visual_key: bool,
    visual_depth: Option<usize>,
    escaped: bool,
    last: char,
    closed: bool,
    pub snapshot: Option<std::sync::Arc<serde_json::Value>>,
    pub graph: Option<std::sync::Arc<Graph>>,
    nodes: usize,
    edges: usize,
    pub recent: VecDeque<(Kind, String)>,
}

impl Stream {
    pub fn push(&mut self, part: &str) -> bool {
        self.append(part, false)
    }

    pub fn lesson(&mut self, part: &str) -> bool {
        self.append(part, true)
    }

    fn lesson_field(&self) -> bool {
        // 兼容原先带 lesson、ui 两层包装的回复。图形内部字段结束时不能提前闭合图形。
        self.visual_depth.is_none()
            && matches!(
                self.closing.as_slice(),
                ['}']
                    | ['}', '}']
                    | ['}', ']']
                    | ['}', ']', '}']
                    | ['}', ']', ']', '}']
                    | ['}', '}', '}', ']']
                    | ['}', '}', '}', ']', '}']
            )
    }

    fn append(&mut self, part: &str, lesson: bool) -> bool {
        if self.closed || self.raw.len() + part.len() > 256_000 {
            self.closed = true;
            return false;
        }
        let mut ready = None;
        for ch in part.chars() {
            self.chars += 1;
            if self.raw.is_empty() && ch != '{' {
                continue;
            }
            self.raw.push(ch);
            if self.quoted {
                if self.escaped {
                    self.escaped = false;
                } else if ch == '\\' {
                    self.escaped = true;
                } else if ch == '"' {
                    self.quoted = false;
                    if lesson && !self.value_string {
                        self.visual_key = self.lesson_field()
                            && &self.raw[self.key_start..self.raw.len() - 1] == "visual";
                    }
                    if lesson && self.value_string && self.lesson_field() {
                        ready = Some((self.raw.len(), self.closing.clone()));
                    }
                }
                continue;
            }
            if ch.is_whitespace() {
                continue;
            }
            match ch {
                '"' => {
                    self.quoted = true;
                    self.value_string = self.last == ':';
                    self.key_start = self.raw.len();
                }
                '{' => {
                    if lesson && self.last == ':' && self.visual_key {
                        self.visual_depth = Some(self.closing.len());
                    }
                    self.visual_key = false;
                    self.closing.push('}');
                }
                '[' => self.closing.push(']'),
                '}' | ']' => {
                    if self.closing.pop() != Some(ch) {
                        self.closed = true;
                        break;
                    }
                    if self.visual_depth == Some(self.closing.len()) {
                        self.visual_depth = None;
                    }
                    let entry = self.closing.as_slice() == ['}', ']'];
                    if ch == '}'
                        && (if lesson {
                            self.closing.is_empty() || self.lesson_field()
                        } else {
                            entry
                        })
                    {
                        ready = Some((self.raw.len(), self.closing.clone()));
                    }
                    if self.closing.is_empty() {
                        self.closed = true;
                        break;
                    }
                }
                _ => (),
            }
            if self.closing.len() > 32 {
                self.closed = true;
                break;
            }
            self.last = ch;
        }
        // 文字可以截在字符串中间。未完成的转义或代理对沿用上一帧，图形对象始终等真实闭合。
        let decode = |end: usize, remaining: &[char], quote: bool| {
            let mut prefix = self.raw[..end].to_owned();
            if quote {
                prefix.push('"');
            }
            prefix.extend(remaining.iter().rev());
            serde_json::from_str::<serde_json::Value>(&prefix).ok()
        };
        let partial =
            lesson && self.quoted && self.value_string && self.lesson_field() && !self.escaped;
        let data = partial
            .then(|| decode(self.raw.len(), &self.closing, true))
            .flatten()
            .or_else(|| ready.and_then(|(end, remaining)| decode(end, &remaining, false)));
        let Some(data) = data else {
            return false;
        };
        if !lesson {
            let nodes = data["nodes"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            self.nodes = nodes.len();
            self.edges = data["edges"].as_array().map_or(0, Vec::len)
                + nodes
                    .iter()
                    .map(|n| n["incoming"].as_array().map_or(0, Vec::len))
                    .sum::<usize>();
            self.recent = nodes
                .iter()
                .rev()
                .take(3)
                .rev()
                .filter_map(|item| {
                    let title = item["title"]
                        .as_str()?
                        .trim()
                        .chars()
                        .take(28)
                        .collect::<String>()
                        .replace(['\r', '\n'], " ");
                    Some((
                        serde_json::from_value(item["kind"].clone()).unwrap_or_default(),
                        title,
                    ))
                })
                .collect();
        }
        self.snapshot = Some(std::sync::Arc::new(data));
        true
    }

    pub fn summary(&self) -> String {
        match (self.nodes, self.edges) {
            (0, 0) if self.chars == 0 => "等待模型响应".into(),
            (0, 0) => format!("已接收 {} 个字符", self.chars),
            (n, 0) => self.recent.back().map_or_else(
                || format!("收到 {n} 个节点"),
                |(_, title)| format!("收到 {n} 个节点 · {title}"),
            ),
            (n, m) => format!("收到 {n} 个节点 · {m} 条连线"),
        }
    }
}

pub(super) struct Drawing {
    nodes: Vec<String>,
    edges: Vec<String>,
    hidden: HashSet<String>,
}

impl Drawing {
    pub fn added_node(&self, id: &str) -> bool {
        self.nodes.iter().any(|n| n == id)
    }

    pub fn plan(before: &Graph, after: &Graph) -> Option<Self> {
        let nodes = after
            .nodes
            .iter()
            .filter(|n| before.node(&n.id).is_none())
            .map(|n| n.id.clone())
            .collect::<Vec<_>>();
        let edges = after
            .edges
            .iter()
            .filter(|e| before.edge(&e.id) != Some(*e))
            .map(|e| e.id.clone())
            .collect::<Vec<_>>();
        if nodes.is_empty() && edges.is_empty() {
            return None;
        }
        let hidden = nodes.iter().chain(&edges).cloned().collect();
        Some(Self {
            nodes,
            edges,
            hidden,
        })
    }

    pub fn visible(&self, id: &str) -> bool {
        !self.hidden.contains(id)
    }

    fn shown(&self) -> usize {
        self.nodes.len() + self.edges.len() - self.hidden.len()
    }

    fn advance(&mut self) -> bool {
        if self.hidden.is_empty() {
            return false;
        }
        let step = (self.nodes.len() + self.edges.len()).div_ceil(16);
        for id in self
            .nodes
            .iter()
            .chain(&self.edges)
            .skip(self.shown())
            .take(step)
        {
            self.hidden.remove(id);
        }
        true
    }

    fn status(&self, graph: &Graph) -> (String, String) {
        let n = self.shown();
        if n <= self.nodes.len() {
            let label = graph
                .node(&self.nodes[n - 1])
                .map_or("", |n| n.title.as_str());
            (
                format!("绘制节点  {n} / {}", self.nodes.len()),
                label.into(),
            )
        } else {
            let i = n - self.nodes.len();
            let label = graph
                .edge(&self.edges[i - 1])
                .and_then(|e| {
                    let from = graph.node(&e.from)?;
                    let to = graph.node(&e.to)?;
                    Some(format!("{} → {}", from.title, to.title))
                })
                .unwrap_or_default();
            (format!("绘制连线  {i} / {}", self.edges.len()), label)
        }
    }
}

impl LogicWindow {
    pub(super) fn start_drawing(&mut self, mut drawing: Drawing, cx: &mut Context<Self>) {
        let s = self.current();
        let scene = Scene::build(&s.doc.graph, &s.doc.view);
        if !drawing.nodes.iter().any(|id| scene.rects.contains_key(id))
            && !drawing.edges.iter().any(|id| {
                s.doc
                    .graph
                    .edge(id)
                    .is_some_and(|e| scene.rects.contains_key(&e.from))
            })
        {
            return;
        }
        // 先提交完整的图再分批显示，排版、自动保存和撤销始终使用同一份结果。
        let revision = s.revision;
        let id = s.doc.id.clone();
        drawing.advance();
        self.drawing = Some(drawing);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(motion::REVEAL))
                    .await;
                let more = this.update(cx, |view, cx| {
                    let s = view.current();
                    if s.doc.id != id || s.revision != revision || view.drawing.is_none() {
                        return false;
                    }
                    if cx.reduce_motion() || !view.drawing.as_mut().unwrap().advance() {
                        view.drawing = None;
                    }
                    cx.notify();
                    view.drawing.is_some()
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn board_status(&self, empty: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.current();
        let running = self.running.get(&s.doc.id);
        let mut bar = row()
            .id("logic-board-status")
            .occlude()
            .max_w(px((self.size().x - 24.).clamp(200., 660.)))
            .gap(px(9.))
            .px(px(12.))
            .py(px(6.))
            .bg(panel())
            .rounded(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(super::paper::outline(19, super::paper::ink().opacity(0.85), 2.))
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        let mut centered = false;
        if self.link_from.is_some() {
            bar = bar
                .child(kit_icon("link", 16., blue()))
                .child(if s.error.is_empty() {
                    "选择同一层的目标节点".to_owned()
                } else {
                    s.error.clone()
                })
                .child(
                    action("logic-stop-connect", "x", "取消连接").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.link_from = None;
                            cx.notify();
                        },
                    )),
                );
        } else if let Some((stage, detail)) = running
            .map(|t| t.status())
            .or_else(|| self.drawing.as_ref().map(|p| p.status(&s.doc.graph)))
        {
            centered = empty && running.is_some();
            let skip = running.is_none();
            let description = format!("{stage}，{detail}");
            let mut status = if centered {
                col().gap(px(6.)).w(px(272.))
            } else {
                row().gap(px(10.))
            };
            status = status
                .child(
                    div()
                        .flex_none()
                        .text_color(blue())
                        .font_weight(WEIGHT_SEMIBOLD)
                        .child(stage),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(fg_secondary())
                        .child(detail),
                );
            if centered && let Some(task) = running {
                for (kind, title) in task.recent_nodes() {
                    status = status.child(
                        row()
                            .h(px(32.))
                            .px(px(9.))
                            .gap(px(7.))
                            .rounded(px(7.))
                            .bg(subtle())
                            .child(kit_icon(kind.icon(), 15., ink(kind)).flex_none())
                            .child(div().min_w_0().truncate().child(title)),
                    );
                }
            }
            bar = bar
                .debug_selector(|| "logic-progress".into())
                .aria_label(description)
                .when(centered, |s| s.p(px(18.)).gap(px(16.)))
                .child(Spinner::new().small().color(blue().into()))
                .child(status)
                .child(
                    action(
                        "logic-stop-progress",
                        if skip { "chevron-right" } else { "square" },
                        if skip { "跳过" } else { "停止" },
                    )
                    .debug_selector(|| "logic-stop-progress".into())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if skip {
                            this.drawing = None;
                            cx.notify();
                        } else {
                            this.stop(cx);
                        }
                    })),
                );
        } else {
            let (message, color) = if !s.error.is_empty() {
                (&s.error, danger_text())
            } else if !self.load_error.is_empty() {
                (&self.load_error, warning_text())
            } else if !s.feedback.is_empty() {
                (&s.feedback, fg_secondary())
            } else {
                return None;
            };
            bar = bar
                .debug_selector(|| "logic-explanation".into())
                .aria_label("查看画布讲解")
                .cursor_pointer()
                .hover(|s| s.bg(panel().blend(subtle())))
                .child(kit_icon("info", 15., color))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(color)
                        .child(message.replace(['\r', '\n'], " ")),
                )
                .child(kit_icon("chevron-right", 14., fg_muted()))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Detail, cx)));
        }
        Some(
            row()
                .absolute()
                .left_0()
                .right_0()
                .justify_center()
                .when_else(centered, |s| s.top_0().bottom_0(), |s| s.top(px(6.)))
                .child(bar)
                .into_any_element(),
        )
    }
}
