use super::{Concept, Diagram, dot, equation, number, short};
use crate::app::{assistant::redact, logic_canvas::study::skill};
use serde::Deserialize;
use serde_json::{Value, json};

const GUIDE: &str = include_str!("../../../../../skills/qingye-study/references/animation.md");

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Focus {
    Pair(usize, usize),
    Sum(usize),
    Scores,
    Weights,
    Probabilities,
    Item(usize),
}

pub(super) struct Step {
    pub focus: Focus,
    pub text: String,
    pub tag: String,
    pub seconds: u64,
    evidence: Option<String>,
}

impl Step {
    pub(super) fn new(focus: Focus, text: impl Into<String>) -> Self {
        Self {
            focus,
            text: text.into(),
            tag: String::new(),
            seconds: 4,
            evidence: None,
        }
    }
}

fn difference(current: f64, previous: f64) -> String {
    let delta = current - previous;
    if delta.abs() < 1e-10 {
        "持平".into()
    } else {
        format!(
            "{} {}",
            if delta > 0. { "高" } else { "低" },
            number(delta.abs())
        )
    }
}

impl Diagram {
    pub(super) fn steps(&self) -> Vec<Step> {
        let mut frames = Vec::new();
        match self {
            Self::Matrix {
                rows,
                vector,
                labels,
            } => {
                for (r, row) in rows.iter().enumerate() {
                    for c in 0..vector.len() {
                        let product = number(row[c] * vector[c]);
                        let text = if let Some(l) = labels {
                            format!(
                                "{}的{}只和同一项的{}配对，这一项贡献 {product}。",
                                l.row_names[r], l.col_names[c], l.headings[1]
                            )
                        } else {
                            format!(
                                "第 {} 行第 {} 项与同一位置的输入配对，这一项贡献 {product}。",
                                r + 1,
                                c + 1
                            )
                        };
                        frames.push(Step::new(Focus::Pair(r, c), text));
                    }
                    let text = if r > 0 {
                        let total = dot(row, vector);
                        let prev = dot(&rows[r - 1], vector);
                        let name = |i: usize| {
                            labels
                                .as_ref()
                                .map(|l| l.row_names[i].clone())
                                .unwrap_or_else(|| format!("第 {} 行", i + 1))
                        };
                        let result = labels.as_ref().map_or("结果", |l| l.headings[2].as_str());
                        format!(
                            "{}的{}是 {}，与{}的 {} 相比{}。",
                            name(r),
                            result,
                            number(total),
                            name(r - 1),
                            number(prev),
                            difference(total, prev)
                        )
                    } else if let Some(l) = labels {
                        format!(
                            "同一行的各项都属于{}，合起来就是这一行的{}。",
                            l.row_names[r], l.headings[2]
                        )
                    } else {
                        format!("同一行的乘积合起来，得到第 {} 个结果。", r + 1)
                    };
                    frames.push(Step::new(Focus::Sum(r), text));
                }
            }
            Self::Softmax { .. } => {
                frames.push(Step::new(
                    Focus::Scores,
                    "分数能比较高低，也可以是负数。它们还不能直接当概率。",
                ));
                frames.push(Step::new(
                    Focus::Weights,
                    "最高分的权重定为 1。每低 1 分，权重就缩小到原来的约 37%。",
                ));
                frames.push(Step::new(
                    Focus::Probabilities,
                    "每个权重除以权重总和，得到它的份额。所有概率合起来是 100%。",
                ));
            }
            Self::Flow { steps, feedback } => {
                for (i, step) in steps.iter().enumerate() {
                    let text = if i == 0 {
                        format!("起点是「{step}」，箭头表示接下来的方向。")
                    } else {
                        format!("从「{}」到「{step}」，前一步影响后一步。", steps[i - 1])
                    };
                    frames.push(Step::new(Focus::Item(i), text));
                }
                if !feedback.is_empty() {
                    frames.push(Step::new(
                        Focus::Item(steps.len()),
                        format!(
                            "从「{}」沿下方箭头回到「{}」，{feedback}。",
                            steps.last().unwrap(),
                            steps[0]
                        ),
                    ));
                }
            }
            Self::Route { nodes, links } => {
                for (i, link) in links.iter().enumerate() {
                    frames.push(Step::new(Focus::Item(i), link.describe(nodes)));
                }
            }
            Self::Compare { left, right } => {
                for (i, side) in [left, right].iter().enumerate() {
                    frames.push(Step::new(
                        Focus::Item(i),
                        format!("{}，{}", side.label, side.text),
                    ));
                }
            }
            Self::Bars {
                labels,
                values,
                unit,
            } => {
                let max = values.iter().copied().fold(0., f64::max);
                for (i, (label, &value)) in labels.iter().zip(values).enumerate() {
                    frames.push(Step::new(
                        Focus::Item(i),
                        format!(
                            "{label}是 {}{unit}，条长约为最长一条的 {}%。",
                            number(value),
                            number(100. * value / max)
                        ),
                    ));
                }
            }
            Self::Chain { nodes } => {
                for (i, node) in nodes.iter().enumerate() {
                    frames.push(Step::new(Focus::Item(i), node.describe()));
                }
            }
        }
        if matches!(
            self,
            Self::Matrix { .. } | Self::Bars { .. } | Self::Softmax { .. }
        ) {
            for step in &mut frames {
                step.evidence = Some(self.cue(step));
            }
        }
        frames
    }

    pub(super) fn cue(&self, step: &Step) -> String {
        if let (Self::Flow { steps, feedback }, Focus::Item(i)) = (self, step.focus) {
            return match i {
                0 => steps[0].clone(),
                i if i == steps.len() => format!("{} → {feedback} → {}", steps[i - 1], steps[0]),
                i => format!("{} → {}", steps[i - 1], steps[i]),
            };
        }
        if let (Self::Bars { labels, values, .. }, Focus::Item(i)) = (self, step.focus)
            && i > 0
        {
            return format!(
                "{}与{}相比{}。",
                step.text,
                labels[i - 1],
                difference(values[i], values[i - 1])
            );
        }
        if matches!(self, Self::Softmax { .. }) {
            return format!("{} 概率在 0 到 1 之间。{}", step.text, self.describe());
        }
        if let Self::Matrix { rows, vector, .. } = self {
            match step.focus {
                Focus::Pair(r, c) => {
                    return format!(
                        "第 {} 行第 {} 对，{}",
                        r + 1,
                        c + 1,
                        equation(&rows[r][c..=c], &vector[c..=c])
                    );
                }
                Focus::Sum(r) => {
                    return format!(
                        "第 {} 行求和，{}。{}",
                        r + 1,
                        equation(&rows[r], vector),
                        step.text
                    );
                }
                _ => (),
            }
        }
        step.text.clone()
    }
}

impl Focus {
    pub(super) fn intent(self, diagram: &Diagram) -> &'static str {
        match self {
            Self::Pair(r, 0) if r > 0 => "简短指出换了哪一组，哪个条件保持不变，不重复算法",
            Self::Pair(r, _) if r > 0 => "简短比较这一项对本组结果的影响，避免重复之前的解释",
            Self::Pair(_, 0) => "说清这一组要解决谁的问题，为什么这两项配对，乘积具体代表什么",
            Self::Pair(..) => "说明另一项为什么单独计算，对这一组结果有何贡献",
            Self::Sum(r) if r > 0 => {
                "只与前一组比较，采用已给出的差值，解释差异的原因，不重复汇总过程"
            }
            Self::Sum(_) => "解释为什么能合并这些量，汇总的实际意义，勿再念算式",
            Self::Scores => "具体场景里原始分数能说明什么，还缺少什么",
            Self::Weights => "为什么要转为正权重，差距怎样影响份额",
            Self::Probabilities => "为什么除以总和，份额能说明什么",
            Self::Item(_) if matches!(diagram, Diagram::Route { .. }) => {
                "按此箭头解释谁主动发起、传给了谁，以及这一步为什么必要"
            }
            Self::Item(_) if matches!(diagram, Diagram::Chain { .. }) => {
                "说清输入到这一步发生了什么变化、这一步为什么必要，不复述标签"
            }
            Self::Item(0) => "给出具体起点或比较基准，说清它为什么重要",
            Self::Item(i) if matches!(diagram, Diagram::Flow { steps, .. } if i == steps.len()) => {
                "解释什么回到了起点，为什么能再次发生，并回答开头的问题"
            }
            Self::Item(_) if matches!(diagram, Diagram::Flow { .. }) => {
                "说明从前一状态到当前状态需要什么条件，以及它如何造成这个变化"
            }
            Self::Item(_) => "解释这次变化的原因、与前一步的关系或与基准的关键差异",
        }
    }
}

impl Concept {
    pub(super) fn animation_request(&self, steps: &[Step]) -> Value {
        let cues = steps
            .iter()
            .enumerate()
            .map(|(i, step)| {
                json!({
                    "id": i + 1, "focus": redact(&self.visual.cue(step)),
                    "intent":step.focus.intent(&self.visual)
                })
            })
            .collect::<Vec<_>>();
        skill::messages(
            GUIDE,
            &json!({
                "term": redact(&self.term), "meaning": redact(&self.meaning),
                "caption": redact(&self.caption), "figure": redact(&self.visual.describe()), "cues": cues,
            }),
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    steps: Vec<Line>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Line {
    id: usize,
    tag: String,
    text: String,
    seconds: u64,
}

impl Line {
    fn valid_after(&self, previous: &[Self]) -> bool {
        self.id == previous.len() + 1
            && short(&self.tag, 8)
            && short(&self.text, 40)
            && (2..=8).contains(&self.seconds)
            && !previous
                .iter()
                .any(|line| line.text.trim() == self.text.trim())
    }

    pub(super) fn apply(self, step: &mut Step) {
        if let Some(evidence) = &step.evidence {
            // 对图中未提供的数值不作推断，只让当前一步沿用本地计算的说明。
            static NUM: std::sync::LazyLock<regex::Regex> =
                std::sync::LazyLock::new(|| regex::Regex::new(r"-?[0-9]+(?:\.[0-9]+)?").unwrap());
            let known = NUM
                .find_iter(evidence)
                .map(|v| v.as_str())
                .collect::<Vec<_>>();
            if NUM
                .find_iter(&self.text)
                .chain(NUM.find_iter(&self.tag))
                .any(|v| !known.contains(&v.as_str()))
            {
                return;
            }
        }
        step.tag = self.tag;
        step.text = self.text;
        step.seconds = self.seconds;
    }
}

#[derive(Default)]
pub(super) struct LineStream {
    pending: String,
    accepted: Vec<Line>,
    closed: bool,
}

impl LineStream {
    fn next(&self) -> Option<(Line, usize)> {
        let rest = self.pending.trim_start();
        let rest = if self.accepted.is_empty() {
            let rest = rest.trim_start_matches('\u{feff}').trim_start();
            rest.strip_prefix("```json")
                .or_else(|| rest.strip_prefix("```"))
                .unwrap_or(rest)
                .trim_start()
                .strip_prefix('{')?
                .trim_start()
                .strip_prefix("\"steps\"")?
                .trim_start()
                .strip_prefix(':')?
                .trim_start()
                .strip_prefix('[')?
        } else {
            rest.strip_prefix(',')?
        };
        // 由 JSON 解码器确定条目边界，字符串内的引号、括号和跨片段转义不参与切分。
        let mut entries = serde_json::Deserializer::from_str(rest).into_iter::<Line>();
        let line = entries.next()?.ok()?;
        Some((
            line,
            self.pending.len() - rest.len() + entries.byte_offset(),
        ))
    }

    pub(super) fn push(&mut self, delta: &str, total: usize, mut emit: impl FnMut(Line)) {
        if self.closed || self.accepted.len() >= total {
            return;
        }
        if self.pending.len() + delta.len() > 16_384 {
            self.closed = true;
            return;
        }
        self.pending.push_str(delta);
        if !delta.contains('}') {
            return;
        }
        while self.accepted.len() < total {
            let Some((line, end)) = self.next() else {
                break;
            };
            if !line.valid_after(&self.accepted) {
                self.closed = true;
                break;
            }
            self.pending.drain(..end);
            self.accepted.push(line.clone());
            emit(line);
        }
    }
}

// 只替换需要讲稿的步骤。整份讲稿先全部校验，任何一步不合格都不改动原有说明。
pub(super) fn narrate(steps: &mut [Step], cues: &[usize], raw: &str) -> bool {
    let Some(script) = skill::parse(raw)
        .ok()
        .and_then(|v| serde_json::from_value::<Script>(v).ok())
    else {
        return false;
    };
    if cues.len() != script.steps.len()
        || script
            .steps
            .iter()
            .enumerate()
            .any(|(i, line)| !line.valid_after(&script.steps[..i]))
    {
        return false;
    }
    for (index, line) in cues.iter().zip(script.steps) {
        let Some(step) = steps.get_mut(*index) else {
            return false;
        };
        line.apply(step);
    }
    true
}

#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
mod tests {
    use super::super::LessonUi;
    use super::*;

    #[test]
    fn streams_only_complete_lines_across_arbitrary_splits_including_escaped_quotes() {
        let one = json!({"id":1,"tag":"起点","text":"看清 \"}\" 和 \\ 的含义。","seconds":3});
        let two = json!({"id":2,"tag":"变化","text":"第二次观察。","seconds":2});
        let three = json!({"id":3,"tag":"结果","text":"对照前后。","seconds":4});
        let start = format!("\u{feff} ```json\n {{ \"steps\" : [ {one}");
        let mut decoder = LineStream::default();
        let mut got = Vec::new();
        for (i, c) in start.char_indices() {
            decoder.push(&c.to_string(), 3, |l| got.push(l));
            assert_eq!(got.len(), usize::from(i + 1 == start.len()));
        }
        assert_eq!(got[0].text, one["text"]);
        decoder.push(&format!(" , {two}, {three}]}}\n```"), 3, |l| got.push(l));
        assert_eq!(got.iter().map(|l| l.id).collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn malformed_streams_never_skip_over_a_bad_step_or_publish_another_field() {
        let one = json!({"id":1,"tag":"起点","text":"这里是起点。","seconds":3});
        let two = json!({"id":2,"tag":"变化","text":"第二次观察。","seconds":2});
        for (key, bad) in [
            ("id", json!(3)),
            ("tag", json!("")),
            ("text", json!("https://example.com")),
            ("text", one["text"].clone()),
            ("seconds", json!(1)),
            ("code", json!("test")),
        ] {
            let mut wrong = two.clone();
            wrong[key] = bad;
            let mut stream = LineStream::default();
            let mut got = Vec::new();
            stream.push(&format!("{{\"steps\":[{one},{wrong}"), 3, |l| {
                got.push(l.id)
            });
            stream.push(&format!(",{two}]}}"), 3, |l| got.push(l.id));
            assert_eq!(got, [1]);
        }
        let mut stream = LineStream::default();
        stream.push(&format!("{{\"other\":[{one}]}}"), 1, |_| {
            panic!("unrelated field")
        });
    }

    #[test]
    fn focus_tracks_the_actual_table_and_each_branch_of_the_figure() {
        let concepts = &LessonUi::legacy().concepts;
        let focuses = |diagram: &Diagram| {
            diagram
                .steps()
                .into_iter()
                .map(|s| s.focus)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            focuses(&concepts[0].visual),
            [
                Focus::Pair(0, 0),
                Focus::Pair(0, 1),
                Focus::Sum(0),
                Focus::Pair(1, 0),
                Focus::Pair(1, 1),
                Focus::Sum(1),
            ]
        );
        assert_eq!(
            focuses(&concepts[1].visual),
            [Focus::Scores, Focus::Weights, Focus::Probabilities]
        );
        assert_eq!(
            focuses(&concepts[2].visual),
            [
                Focus::Item(0),
                Focus::Item(1),
                Focus::Item(2),
                Focus::Item(3)
            ]
        );
        let matrix = Diagram::Matrix {
            rows: vec![vec![-1., 0.5, 2.]],
            vector: vec![3., 4., 1.],
            labels: None,
        };
        let steps = matrix.steps();
        assert_eq!(steps.len(), 4);
        assert!(matrix.cue(&steps[1]).contains("0.5 × 4 = 2"));
        assert!(
            matrix
                .cue(&steps[3])
                .contains("(-1) × 3 + 0.5 × 4 + 2 × 1 = 1")
        );
        for value in [
            json!({"type":"bars","labels":["甲","乙"],"values":[0,7]}),
            json!({"type":"compare","left":{"label":"前","text":"慢"},"right":{"label":"后","text":"快"}}),
            json!({"type":"flow","steps":["请求","响应"]}),
        ] {
            let diagram = serde_json::from_value(value).unwrap();
            assert_eq!(focuses(&diagram), [Focus::Item(0), Focus::Item(1)]);
        }
    }

    #[test]
    fn route_follows_event_order_and_preserves_reverse_links() {
        let route: Diagram = serde_json::from_value(json!({
            "type": "route",
            "nodes": [
                {"icon": "phone", "label": "外网手机"},
                {"icon": "server", "label": "公网中转"},
                {"icon": "computer", "label": "内网电脑"}
            ],
            "links": [
                {"from": 3, "to": 2, "label": "建立通道"},
                {"from": 1, "to": 2, "label": "请求访问"},
                {"from": 2, "to": 3, "label": "沿通道转发"}
            ]
        }))
        .unwrap();
        assert!(route.valid());
        let steps = route.steps();
        assert_eq!(steps.len(), 3);
        for (i, text) in [
            "内网电脑 → 公网中转　建立通道",
            "外网手机 → 公网中转　请求访问",
            "公网中转 → 内网电脑　沿通道转发",
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(steps[i].focus, Focus::Item(i));
            assert_eq!(route.cue(&steps[i]), text);
        }
    }

    #[test]
    fn repeated_actions_and_feedback_have_different_explanations() {
        let concepts = &LessonUi::legacy().concepts;
        let matrix = &concepts[0].visual;
        assert_ne!(
            Focus::Pair(0, 0).intent(matrix),
            Focus::Pair(1, 0).intent(matrix)
        );
        assert_ne!(Focus::Sum(0).intent(matrix), Focus::Sum(1).intent(matrix));
        let flow = Diagram::Flow {
            steps: vec!["水面蒸发".into(), "凝结降雨".into()],
            feedback: "径流入海".into(),
        };
        let steps = flow.steps();
        assert_eq!(flow.cue(&steps[1]), "水面蒸发 → 凝结降雨");
        assert_eq!(flow.cue(&steps[2]), "凝结降雨 → 径流入海 → 水面蒸发");
        assert_ne!(steps[1].focus.intent(&flow), steps[2].focus.intent(&flow));
    }

    #[test]
    fn ungrounded_amounts_keep_the_computed_explanation_for_only_that_step() {
        let matrix = Diagram::Matrix {
            rows: vec![vec![2., 3.], vec![4., 1.]],
            vector: vec![5., 2.],
            labels: None,
        };
        let mut steps = matrix.steps();
        assert!(matrix.cue(&steps[5]).contains("高 6"));
        let line = |text: &str| Line {
            id: 6,
            tag: "合计".into(),
            text: text.into(),
            seconds: 3,
        };
        line("后一组多了26元。").apply(&mut steps[5]);
        assert!(steps[5].tag.is_empty() && steps[5].text.contains("高 6"));
        line("后一组多了6元。").apply(&mut steps[5]);
        assert_eq!(steps[5].text, "后一组多了6元。");
        let bars: Diagram =
            serde_json::from_value(json!({"type":"bars","labels":["前","后"],"values":[11,9]}))
                .unwrap();
        let mut bars = bars.steps();
        line("气温低了20度。").apply(&mut bars[1]);
        assert!(bars[1].tag.is_empty());
        line("气温低了2度。").apply(&mut bars[1]);
        assert_eq!(bars[1].text, "气温低了2度。");
    }

    #[test]
    fn scripts_are_validated_before_replacing_any_local_line() {
        let mut steps = LessonUi::legacy().concepts[1].visual.steps();
        let cues: Vec<usize> = (0..steps.len()).collect();
        let original = steps[0].text.clone();
        let script = json!({"steps":[
            {"id":1,"tag":"原始分数","text":"这两个分数可以比较大小。","seconds":2},
            {"id":2,"tag":"比例变化","text":"分数差决定了权重的比例。","seconds":4},
            {"id":3,"tag":"概率份额","text":"全部份额加起来刚好是一整份。","seconds":8}
        ]});
        for (key, value) in [
            ("id", json!(1)),
            ("id", json!(4)),
            ("text", json!("https://example.org")),
            ("text", json!("<script>")),
            ("text", json!("")),
            ("tag", json!("过长的动画标签不允许")),
            ("text", json!("这两个分数可以比较大小。")),
            ("seconds", json!(1)),
            ("seconds", json!(9)),
            ("html", json!("code")),
        ] {
            let mut bad = script.clone();
            bad["steps"][2][key] = value;
            assert!(!narrate(&mut steps, &cues, &bad.to_string()));
            assert_eq!(steps[0].text, original);
        }
        assert!(!narrate(&mut steps, &cues, r#"{"steps":[]}"#));
        assert!(!narrate(&mut steps, &cues, r#"{"steps":[],"nodes":[]}"#));
        assert!(narrate(&mut steps, &cues, &script.to_string()));
        assert_eq!(steps[0].seconds, 2);
        assert_eq!(steps[1].text, "分数差决定了权重的比例。");
        assert_eq!(steps[2].focus, Focus::Probabilities);
    }
}
