mod animation;
mod movement;
mod pen;
pub(super) mod playback;
mod sketch;

use super::{
    Lesson, Source,
    search::{Material, safe_url},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::OnceLock;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::app::logic_canvas) struct LessonUi {
    version: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    concepts: Vec<Concept>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parts: Vec<Part>,
}

#[allow(dead_code)]
pub(super) struct Preview {
    summary: String,
    parts: Vec<PreviewPart>,
}

#[allow(dead_code)]
enum PreviewPart {
    Waiting(String, String),
    Text(String, String),
    Illustrated(Box<Concept>),
    Story(Box<Part>),
}

fn direct_answer(text: &str, max: usize) -> bool {
    short(text, max) && !text.contains(['?', '？'])
}

pub(super) fn concise_answer(text: &str) -> bool {
    direct_answer(text, 52)
}

fn useful_caption(text: &str, meaning: &str) -> bool {
    short(text, 44) && text.trim() != meaning.trim()
}

#[allow(dead_code)]
fn read_scenes(value: &Value) -> Vec<Scene> {
    let mut scenes = Vec::new();
    for item in value.as_array().into_iter().flatten().take(6) {
        let title = item["title"]
            .as_str()
            .filter(|s| short(s, 24))
            .unwrap_or_default()
            .to_owned();
        if title.is_empty() {
            continue;
        }
        let text = item["text"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_str().filter(|s| short(s, 160)).map(str::to_owned))
            .take(4)
            .collect();
        let figure = Diagram::deserialize(&item["figure"])
            .ok()
            .filter(Diagram::valid);
        let items = item["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| {
                let name = i["name"].as_str().filter(|s| short(s, 12))?;
                let text = i["text"].as_str().filter(|s| short(s, 60))?;
                Some(Item {
                    name: name.to_owned(),
                    text: text.to_owned(),
                })
            })
            .take(4)
            .collect();
        scenes.push(Scene {
            title,
            text,
            figure,
            items,
        });
    }
    scenes
}

#[allow(dead_code)]
impl Preview {
    pub(super) fn read(data: &Value) -> Option<Self> {
        let lesson = data.get("lesson").unwrap_or(data);
        let ui = lesson.get("ui").unwrap_or(lesson);
        let text = |v: &Value, n| {
            v.as_str()
                .filter(|s| short(s, n))
                .unwrap_or_default()
                .to_owned()
        };
        let summary = text(&lesson["explanation"], 96);
        let mut parts = Vec::new();
        let story: &[Value] = if ui["version"] == 2 {
            ui["parts"].as_array().map(Vec::as_slice).unwrap_or_default()
        } else if ui["version"].is_null()
            && (ui.get("scenes").is_some() || ui.get("answer").is_some())
        {
            std::slice::from_ref(ui)
        } else {
            &[]
        };
        if !story.is_empty() {
            let mut seen = Vec::<String>::new();
            for item in story.iter().take(3) {
                let term = text(&item["term"], 32);
                if term.is_empty()
                    || seen
                        .iter()
                        .any(|t| t.trim().eq_ignore_ascii_case(term.trim()))
                {
                    continue;
                }
                seen.push(term.clone());
                if let Some(status) = item["_pending"].as_str().filter(|s| short(s, 24)) {
                    parts.push(PreviewPart::Waiting(term, status.to_owned()));
                    continue;
                }
                let answer = text(&item["answer"], 60);
                let scenes = read_scenes(&item["scenes"]);
                if scenes.is_empty() && answer.is_empty() {
                    parts.push(PreviewPart::Waiting(term, "正在讲解…".into()));
                    continue;
                }
                parts.push(PreviewPart::Story(Box::new(Part {
                    term,
                    answer,
                    scenes,
                    source: item["source"]
                        .as_u64()
                        .and_then(|id| usize::try_from(id).ok()),
                })));
            }
            return (!parts.is_empty() || !summary.is_empty()).then_some(Self { summary, parts });
        }
        let mut seen = Vec::<String>::new();
        if ui["version"] == 1
            && let Some(items) = ui["concepts"].as_array()
        {
            for item in items.iter().take(3) {
                let term = text(&item["term"], 32);
                let answer = item["meaning"].as_str().unwrap_or_default();
                if term.is_empty()
                    || (!answer.is_empty() && !concise_answer(answer))
                    || seen
                        .iter()
                        .any(|t| t.trim().eq_ignore_ascii_case(term.trim()))
                {
                    continue;
                }
                let meaning = answer.to_owned();
                seen.push(term.clone());
                if let Some(status) = item["_pending"].as_str().filter(|s| short(s, 24)) {
                    parts.push(PreviewPart::Waiting(term, status.to_owned()));
                    continue;
                }
                let visual = Diagram::deserialize(&item["visual"]).ok().filter(|v| {
                    v.valid()
                        && !matches!(v, Diagram::Matrix { labels: None, .. })
                        && !parts.iter().any(
                            |p| matches!(p, PreviewPart::Illustrated(c) if c.visual.repeats(v)),
                        )
                });
                if let Some(visual) = visual {
                    let caption = item["caption"]
                        .as_str()
                        .filter(|text| useful_caption(text, answer))
                        .unwrap_or_default();
                    parts.push(PreviewPart::Illustrated(Box::new(Concept {
                        term,
                        origin: String::new(),
                        meaning,
                        scene: String::new(),
                        caption: visual.caption(caption.to_owned()),
                        visual,
                        source: item["source"]
                            .as_u64()
                            .and_then(|id| usize::try_from(id).ok()),
                    })));
                } else {
                    parts.push(PreviewPart::Text(term, meaning));
                }
            }
        }
        (!parts.is_empty() || !summary.is_empty()).then_some(Self { summary, parts })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Concept {
    term: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    origin: String,
    meaning: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    scene: String,
    visual: Diagram,
    caption: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<usize>,
}

// 一个主题的完整讲解：一句直答加三到六幕。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::app::logic_canvas) struct Part {
    pub(in crate::app::logic_canvas) term: String,
    pub(in crate::app::logic_canvas) answer: String,
    pub(in crate::app::logic_canvas) scenes: Vec<Scene>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::app::logic_canvas) source: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::app::logic_canvas) struct Scene {
    pub(in crate::app::logic_canvas) title: String,
    #[serde(default)]
    pub(in crate::app::logic_canvas) text: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    figure: Option<Diagram>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::app::logic_canvas) items: Vec<Item>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::app::logic_canvas) struct Item {
    pub(in crate::app::logic_canvas) name: String,
    pub(in crate::app::logic_canvas) text: String,
}

impl Scene {
    // 一幕的完整原文：标题、段落、图里的关系和具体做法。
    pub(in crate::app::logic_canvas) fn outline(&self) -> String {
        let mut block = format!("【{}】{}", self.title, self.text.join(" "));
        if let Some(figure) = &self.figure {
            block.push('\n');
            block.push_str(&figure.describe());
        }
        for item in &self.items {
            block.push_str(&format!("\n· {}　{}", item.name, item.text));
        }
        block
    }
}

impl Part {
    pub(in crate::app::logic_canvas) fn outline(&self) -> String {
        let mut out = Vec::new();
        if !self.answer.is_empty() {
            out.push(self.answer.clone());
        }
        out.extend(self.scenes.iter().map(Scene::outline));
        out.join("\n\n")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Side {
    label: String,
    text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteNode {
    label: String,
    icon: String,
}

impl RouteNode {
    fn icon_name(&self) -> Option<&'static str> {
        Some(match self.icon.as_str() {
            "phone" => "smartphone",
            "computer" => "monitor",
            "server" => "server",
            "cloud" => "cloud",
            "database" => "database",
            "user" => "user",
            "file" => "file-text",
            "globe" => "globe",
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteLink {
    from: usize,
    to: usize,
    label: String,
}

impl RouteLink {
    fn describe(&self, nodes: &[RouteNode]) -> String {
        format!(
            "{} → {}　{}",
            nodes[self.from - 1].label,
            nodes[self.to - 1].label,
            self.label
        )
    }
}

fn valid_route(nodes: &[RouteNode], links: &[RouteLink]) -> bool {
    if !(2..=3).contains(&nodes.len()) || !(1..=3).contains(&links.len()) {
        return false;
    }
    if nodes
        .iter()
        .any(|node| !short(&node.label, 6) || node.icon_name().is_none())
    {
        return false;
    }
    // 序号从 1 开始，每对相邻对象之间必须有一条或两条箭头。
    let mut counts = vec![0; nodes.len() - 1];
    for link in links {
        let left = link.from.min(link.to);
        if left == 0
            || left >= nodes.len()
            || link.from.abs_diff(link.to) != 1
            || !short(&link.label, 6)
        {
            return false;
        }
        counts[left - 1] += 1;
    }
    counts.iter().all(|n| (1..=2).contains(n))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChainNode {
    label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
}

impl ChainNode {
    pub(super) fn describe(&self) -> String {
        if self.note.is_empty() {
            self.label.clone()
        } else {
            format!("{}：{}", self.label, self.note)
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MatrixLabels {
    row_names: Vec<String>,
    col_names: Vec<String>,
    headings: [String; 3],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Diagram {
    Route {
        nodes: Vec<RouteNode>,
        links: Vec<RouteLink>,
    },
    Flow {
        steps: Vec<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        feedback: String,
    },
    Compare {
        left: Side,
        right: Side,
    },
    Matrix {
        rows: Vec<Vec<f64>>,
        vector: Vec<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        labels: Option<MatrixLabels>,
    },
    Softmax {
        labels: Vec<String>,
        scores: Vec<f64>,
    },
    Bars {
        labels: Vec<String>,
        values: Vec<f64>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        unit: String,
    },
    Chain {
        nodes: Vec<ChainNode>,
    },
}

pub(super) fn short(text: &str, max: usize) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= max
        && !text.contains("<!")
        && !text.split_once('<').is_some_and(|(_, rest)| {
            rest.contains('>') && rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/')
        })
        && !text.contains("://")
        && !text.chars().any(char::is_control)
}

fn labeled(labels: &[String], values: &[f64]) -> bool {
    (2..=4).contains(&labels.len())
        && labels.len() == values.len()
        && labels.iter().all(|l| short(l, 8))
        && values
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 1_000_000.)
}

fn clip(text: String, n: usize) -> String {
    if text.chars().count() > n {
        format!("{}…", text.chars().take(n - 1).collect::<String>())
    } else {
        text
    }
}

impl LessonUi {
    pub(super) fn combine(mut parts: Vec<Lesson>) -> Result<Lesson, String> {
        if parts.len() == 1 {
            return Ok(parts.remove(0));
        }
        let count = parts.len();
        let mut ui = Self {
            version: 0,
            concepts: Vec::new(),
            parts: Vec::new(),
        };
        let mut sources: Vec<Source> = Vec::new();
        for part in &mut parts {
            let mut section = part.ui.take().ok_or("讲解缺少图解")?;
            if section.version == 2 {
                ui.version = 2;
                let mut item = section.parts.pop().ok_or("未收到当前主题")?;
                let link = item
                    .source
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|i| part.sources.get(i))
                    .ok_or("讲解缺少资料")?;
                let index = sources
                    .iter()
                    .position(|s| s.url == link.url)
                    .unwrap_or_else(|| {
                        sources.push(link.clone());
                        sources.len() - 1
                    });
                item.source = Some(index + 1);
                if ui
                    .terms()
                    .any(|term| term.trim().eq_ignore_ascii_case(item.term.trim()))
                {
                    return Err("收到重复的讲解，请重试".into());
                }
                ui.parts.push(item);
            } else {
                ui.version = 1;
                let mut concept = section.concepts.pop().ok_or("未收到当前概念")?;
                let link = concept
                    .source
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|i| part.sources.get(i))
                    .ok_or("讲解缺少资料")?;
                let index = sources
                    .iter()
                    .position(|s| s.url == link.url)
                    .unwrap_or_else(|| {
                        sources.push(link.clone());
                        sources.len() - 1
                    });
                concept.source = Some(index + 1);
                if ui
                    .terms()
                    .any(|term| term.trim().eq_ignore_ascii_case(concept.term.trim()))
                {
                    return Err("收到重复的讲解，请重试".into());
                }
                ui.concepts.push(concept);
            }
        }
        ui.check_teaching(count)?;
        let mut lesson = parts.into_iter().next().ok_or("未收到讲解")?;
        lesson.title = clip(ui.terms().collect::<Vec<_>>().join("、"), 32);
        lesson.explanation = ui.meanings();
        lesson.sources = sources;
        lesson.ui = Some(ui);
        Ok(lesson)
    }

    pub(super) fn parse(value: Value) -> Result<Self, &'static str> {
        let ui: Self = serde_json::from_value(value).map_err(|_| "讲解缺少字段或使用了未知组件")?;
        match ui.version {
            1 => {
                if !(1..=3).contains(&ui.concepts.len()) || !ui.parts.is_empty() {
                    return Err("图解需要 version 1 和 1 至 3 个概念");
                }
                for (i, item) in ui.concepts.iter().enumerate() {
                    if !short(&item.term, 32)
                        || (!item.origin.is_empty() && !short(&item.origin, 72))
                        || !short(&item.meaning, 88)
                        || !short(&item.caption, 64)
                        || (!item.scene.is_empty() && !short(&item.scene, 72))
                    {
                        return Err("概念、释义或图注缺失、过长或含有非纯文本内容");
                    }
                    if ui.concepts[..i]
                        .iter()
                        .any(|c| c.term.trim().eq_ignore_ascii_case(item.term.trim()))
                    {
                        return Err("图解中的概念重复");
                    }
                    if !item.visual.valid() {
                        return Err("图解中的标签、数据范围或矩阵维度不符合组件要求");
                    }
                }
            }
            2 => {
                if !(1..=3).contains(&ui.parts.len()) || !ui.concepts.is_empty() {
                    return Err("讲解需要 version 2 和 1 至 3 个主题");
                }
                for (i, part) in ui.parts.iter().enumerate() {
                    if !short(&part.term, 32)
                        || !short(&part.answer, 60)
                        || part.scenes.is_empty()
                        || part.scenes.len() > 6
                    {
                        return Err("主题、直答或分幕缺失、过长或含有非纯文本内容");
                    }
                    if ui.parts[..i]
                        .iter()
                        .any(|p| p.term.trim().eq_ignore_ascii_case(part.term.trim()))
                    {
                        return Err("讲解中的主题重复");
                    }
                    for (j, scene) in part.scenes.iter().enumerate() {
                        if !short(&scene.title, 24)
                            || part.scenes[..j]
                                .iter()
                                .any(|s| s.title.trim() == scene.title.trim())
                            || scene.text.iter().any(|p| !short(p, 160))
                            || scene
                                .items
                                .iter()
                                .any(|it| !short(&it.name, 12) || !short(&it.text, 60))
                            || scene.figure.as_ref().is_some_and(|f| !f.valid())
                        {
                            return Err("分幕标题、段落、做法或图不符合组件要求");
                        }
                    }
                }
            }
            _ => return Err("讲解版本不受支持"),
        }
        Ok(ui)
    }

    // 新讲解的要求单独校验，旧版本已保存的插图仍然可读。
    pub(super) fn check_teaching(&self, count: usize) -> Result<(), &'static str> {
        if self.version == 2 {
            if self.parts.len() != count {
                return Err("讲解应严格对应 terms，每个主题只讲一次，不添加背景主题");
            }
            let mut figures: Vec<&Diagram> = Vec::new();
            for part in &self.parts {
                if !direct_answer(&part.answer, 60) || part.answer.trim() == part.term.trim() {
                    return Err("请用不超过 60 字的一句白话直接回答问题，不要提问或只重复名词");
                }
                if !(3..=6).contains(&part.scenes.len()) {
                    return Err("每个主题需要三到六幕讲解");
                }
                let mut total = 0usize;
                for scene in &part.scenes {
                    if !(1..=4).contains(&scene.text.len())
                        || scene.text.iter().any(|p| !short(p, 120))
                    {
                        return Err("每一幕需要一到四段、每段不超过 120 字的讲解");
                    }
                    total += scene.text.iter().map(|p| p.chars().count()).sum::<usize>();
                    if !(scene.items.is_empty() || (2..=4).contains(&scene.items.len())) {
                        return Err("具体做法需要列两到四项");
                    }
                    if let Some(figure) = &scene.figure {
                        if figures.iter().any(|f| f.repeats(figure)) {
                            return Err("两幅图重复，请用不同的证据解释各自的原理");
                        }
                        figures.push(figure);
                    }
                }
                if total > 1200 {
                    return Err("讲解过长，请把每幕压到两三句");
                }
                if part.source.is_none() {
                    return Err("每个主题必须引用本次检索到的一份资料");
                }
            }
            return Ok(());
        }
        if self.concepts.len() != count {
            return Err("讲解应严格对应 terms，每个主题只讲一次，不添加背景主题");
        }
        for (i, item) in self.concepts.iter().enumerate() {
            if !concise_answer(&item.meaning) || item.meaning.trim() == item.term.trim() {
                return Err("请用不超过 52 字的一句白话直接回答问题，不要提问或只重复名词");
            }
            if !useful_caption(&item.caption, &item.meaning) {
                return Err("图注请用不超过 44 字的一句话指出图中关键关系，避免重复释义");
            }
            if matches!(item.visual, Diagram::Matrix { labels: None, .. }) {
                return Err("矩阵需要用 labels 指明行、列及三组量的实际含义");
            }
            if self.concepts[..i]
                .iter()
                .any(|old| old.visual.repeats(&item.visual))
            {
                return Err("两段图解重复，请用不同的证据解释各自的原理");
            }
        }
        Ok(())
    }

    pub(super) fn read_saved<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<Option<Self>, D::Error> {
        // 新版本的讲解无法显示时，仍保留整张画布和原有文字。
        Ok(Self::parse(Value::deserialize(d)?).ok())
    }

    pub(in crate::app::logic_canvas) fn is_story(&self) -> bool {
        self.version == 2
    }

    pub(in crate::app::logic_canvas) fn parts(&self) -> &[Part] {
        &self.parts
    }

    pub(in crate::app::logic_canvas) fn terms(&self) -> Box<dyn ExactSizeIterator<Item = &str> + '_> {
        if self.version == 2 {
            Box::new(self.parts.iter().map(|p| p.term.as_str()))
        } else {
            Box::new(self.concepts.iter().map(|c| c.term.as_str()))
        }
    }

    pub(super) fn meanings(&self) -> String {
        let joined = if self.version == 2 {
            self.parts
                .iter()
                .map(|p| p.answer.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            self.concepts
                .iter()
                .map(|c| c.meaning.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        clip(joined, 96)
    }

    pub(in crate::app::logic_canvas) fn notes(&self) -> Box<dyn Iterator<Item = (&str, String)> + '_> {
        if self.version == 2 {
            return Box::new(self.parts.iter().map(|p| (p.term.as_str(), p.outline())));
        }
        Box::new(self.concepts.iter().map(|c| {
            let diagram = c.visual.describe();
            let lines = [&c.meaning, &diagram, &c.caption, &c.origin, &c.scene]
                .into_iter()
                .map(String::as_str)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>();
            (c.term.as_str(), lines.join("\n"))
        }))
    }

    pub(super) fn example() -> &'static Self {
        static EXAMPLE: OnceLock<LessonUi> = OnceLock::new();
        EXAMPLE.get_or_init(|| {
            let json = include_str!("../../../../skills/qingye-study/references/prediction.json");
            Self::parse(serde_json::from_str(json).unwrap()).unwrap()
        })
    }

    // 从给定样例里挑出讲解中点名的概念，用于没有图解的旧笔记。
    pub(in crate::app::logic_canvas) fn local_from(example: &Self, topic: &str) -> Option<Self> {
        let mut example = example.clone();
        let text = topic.to_ascii_lowercase();
        example
            .concepts
            .retain(|c| text.contains(&c.term.to_ascii_lowercase()));
        example
            .parts
            .retain(|p| text.contains(&p.term.to_ascii_lowercase()));
        (!example.concepts.is_empty() || !example.parts.is_empty()).then_some(example)
    }

    // 旧版图解的固定样例。旧笔记和旧版分步动画仍按这份结构工作。
    #[cfg(all(test, feature = "workspace-tests", debug_assertions))]
    pub(super) fn legacy() -> &'static Self {
        static LEGACY: OnceLock<LessonUi> = OnceLock::new();
        LEGACY.get_or_init(|| {
            Self::parse(serde_json::json!({"version":1,"concepts":[
                {"term":"矩阵乘法","meaning":"矩阵乘法把左表的一行和右表的一列逐项相乘再相加，得到结果中的一个数。",
                 "visual":{"type":"matrix","rows":[[2,1],[1,1]],"vector":[1,2],"labels":{"row_names":["猫","狗"],"col_names":["耳朵","胡须"],"headings":["权重","特征值","得分"]}},
                 "caption":"同一张照片，猫这行给耳朵的权重更大，所以猫比狗多得 1 分。","source":1},
                {"term":"Softmax","meaning":"Softmax 把一组分数换成总和为 100% 的概率，分数越高，分到的份额越大。",
                 "visual":{"type":"softmax","labels":["猫","狗"],"scores":[4,3]},
                 "caption":"把分数取指数，再除以这些指数值的总和，猫的得分优势就变成了更长的概率条。","source":2},
                {"term":"反向传播","meaning":"反向传播从预测误差往回算，找出每个参数的微小变化会怎样影响误差。",
                 "visual":{"type":"flow","steps":["参数","预测","误差"],"feedback":"逐层往回算梯度"},
                 "caption":"把狗认成猫时，沿回传箭头算出的梯度能告诉我们该往哪个方向调整权重。","source":3}
            ]}))
            .unwrap()
        })
    }

    pub(super) fn example_sources() -> &'static [Source] {
        static SOURCES: OnceLock<Vec<Source>> = OnceLock::new();
        SOURCES.get_or_init(|| [
            ("矩阵乘法 · 维基百科", "https://zh.wikipedia.org/wiki/矩阵乘法"),
            ("Softmax · Google 机器学习速成课程", "https://developers.google.com/machine-learning/crash-course/neural-networks/multi-class?hl=zh-cn"),
            ("反向传播 · 3Blue1Brown", "https://www.3blue1brown.com/lessons/backpropagation/"),
        ].into_iter().map(|(title, url)| Source { title: title.into(), url: url.into() }).collect())
    }

    pub(super) fn bind_sources(&mut self, hits: &[Material]) -> Result<Vec<Source>, &'static str> {
        let mut sources = Vec::<Source>::new();
        if self.version == 2 {
            for part in &mut self.parts {
                let hit = part
                    .source
                    .and_then(|id| id.checked_sub(1))
                    .and_then(|i| hits.get(i))
                    .filter(|h| safe_url(&h.source.url))
                    .ok_or("每个主题必须引用本次检索到的一份资料")?;
                let index = sources
                    .iter()
                    .position(|s| s.url == hit.source.url)
                    .unwrap_or_else(|| {
                        sources.push(hit.source.clone());
                        sources.len() - 1
                    });
                part.source = Some(index + 1);
            }
            return Ok(sources);
        }
        for concept in &mut self.concepts {
            concept.caption = concept.visual.caption(std::mem::take(&mut concept.caption));
            let hit = concept
                .source
                .and_then(|id| id.checked_sub(1))
                .and_then(|i| hits.get(i))
                .filter(|h| safe_url(&h.source.url))
                .ok_or("每个概念必须引用本次检索到的一份资料")?;
            // 只保存实际用到的资料，编号随去重后的列表一起重排。
            let index = sources
                .iter()
                .position(|s| s.url == hit.source.url)
                .unwrap_or_else(|| {
                    sources.push(hit.source.clone());
                    sources.len() - 1
                });
            concept.source = Some(index + 1);
        }
        Ok(sources)
    }

    pub(in crate::app::logic_canvas) fn source_for<'a>(&self, i: usize, sources: &'a [Source]) -> Option<&'a Source> {
        if self.version == 2 {
            let part = self.parts.get(i)?;
            return part
                .source
                .and_then(|id| id.checked_sub(1))
                .and_then(|index| sources.get(index))
                .filter(|s| safe_url(&s.url));
        }
        let concept = self.concepts.get(i)?;
        let source = if let Some(id) = concept.source {
            sources.get(id.checked_sub(1)?)
        } else if self.concepts.len() == 1 && sources.len() == 1 {
            sources.first()
        } else {
            // 旧笔记只有整篇出处，不能按出现顺序推断对应关系。
            sources
                .iter()
                .find(|s| s.title.trim().eq_ignore_ascii_case(concept.term.trim()))
        };
        source.filter(|s| safe_url(&s.url))
    }
}

impl Diagram {
    fn caption(&self, text: String) -> String {
        if text.is_empty() {
            return text;
        }
        let same = |values: &[f64]| {
            values.len() >= 2 && values.iter().all(|v| (*v - values[0]).abs() < 1e-10)
        };
        match self {
            Self::Matrix {
                rows,
                vector,
                labels: Some(labels),
            } => {
                let results = rows.iter().map(|r| dot(r, vector)).collect::<Vec<_>>();
                if same(&results) {
                    return format!(
                        "各行按同一列顺序相乘再求和，得到的{}都是 {}。",
                        labels.headings[2],
                        number(results[0])
                    );
                }
            }
            Self::Softmax { scores, .. } if same(scores) => {
                return format!(
                    "原始分数相同，归一化后各项的概率相等，都是 {}。",
                    percent(1.0 / scores.len() as f64)
                );
            }
            Self::Softmax { labels, scores } if text.contains(['%', '％']) => {
                let largest = probabilities(scores)
                    .into_iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((index, p)) = largest {
                    return format!(
                        "指数运算会放大分数的差异。归一化后，{}的概率为 {}。",
                        labels[index],
                        percent(p)
                    );
                }
            }
            Self::Bars { values, unit, .. } if same(values) => {
                return format!("每项都是 {}{}，因此各条长度相同。", number(values[0]), unit);
            }
            _ => (),
        }
        text
    }

    fn repeats(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Matrix { rows, vector, .. },
                Self::Matrix {
                    rows: b, vector: v, ..
                },
            ) => rows == b && vector == v,
            _ => {
                let key = |d: &Self| {
                    d.describe()
                        .split_whitespace()
                        .collect::<String>()
                        .to_ascii_lowercase()
                };
                key(self) == key(other)
            }
        }
    }

    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Route { nodes, links } => valid_route(nodes, links),
            Self::Flow { steps, feedback } => {
                (2..=3).contains(&steps.len())
                    && steps.iter().all(|s| short(s, 8))
                    && (feedback.is_empty() || short(feedback, 18))
            }
            Self::Compare { left, right } => [left, right]
                .iter()
                .all(|s| short(&s.label, 12) && short(&s.text, 40)),
            Self::Matrix {
                rows,
                vector,
                labels,
            } => {
                (1..=3).contains(&rows.len())
                    && (2..=3).contains(&vector.len())
                    && labels.as_ref().is_none_or(|l| {
                        l.row_names.len() == rows.len()
                            && l.col_names.len() == vector.len()
                            && l.row_names
                                .iter()
                                .chain(&l.col_names)
                                .chain(&l.headings)
                                .all(|s| short(s, 6))
                    })
                    && rows.iter().all(|row| row.len() == vector.len())
                    && rows
                        .iter()
                        .flatten()
                        .chain(vector)
                        .all(|v| v.abs() <= 9. && (v * 100. - (v * 100.).round()).abs() < 1e-8)
            }
            Self::Softmax { labels, scores } => labeled(labels, scores),
            Self::Bars {
                labels,
                values,
                unit,
            } => {
                labeled(labels, values)
                    && values.iter().all(|v| *v >= 0.)
                    && values.iter().any(|v| *v > 0.)
                    && (unit.is_empty() || short(unit, 6))
            }
            Self::Chain { nodes } => {
                (2..=5).contains(&nodes.len())
                    && nodes
                        .iter()
                        .all(|n| short(&n.label, 12) && (n.note.is_empty() || short(&n.note, 40)))
            }
        }
    }

    pub(super) fn describe(&self) -> String {
        match self {
            Self::Route { nodes, links } => links
                .iter()
                .enumerate()
                .map(|(i, link)| format!("{}. {}", i + 1, link.describe(nodes)))
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Flow { steps, feedback } => {
                let mut line = steps.join(" → ");
                if !feedback.is_empty() {
                    line.push_str(&format!(
                        "\n{} ← {}　{feedback}",
                        steps[0],
                        steps.last().unwrap()
                    ));
                }
                line
            }
            Self::Compare { left, right } => format!(
                "{}　{}\n{}　{}",
                left.label, left.text, right.label, right.text
            ),
            Self::Matrix {
                rows,
                vector,
                labels,
            } => {
                let mut result = Vec::new();
                if let Some(l) = labels {
                    let [a, b, c] = &l.headings;
                    result.push(format!(
                        "{a} × {b} → {c}，列顺序为{}",
                        l.col_names.join("、")
                    ));
                }
                for (i, row) in rows.iter().enumerate() {
                    let name = labels
                        .as_ref()
                        .map(|l| l.row_names[i].clone())
                        .unwrap_or_else(|| format!("第 {} 行", i + 1));
                    result.push(format!("{name}　{}", equation(row, vector)));
                }
                result.join("\n")
            }
            Self::Softmax { labels, scores } => labels
                .iter()
                .zip(scores)
                .zip(probabilities(scores))
                .map(|((label, score), p)| format!("{label}　{} → {}", number(*score), percent(p)))
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Bars {
                labels,
                values,
                unit,
            } => labels
                .iter()
                .zip(values)
                .map(|(label, value)| format!("{label}　{}{unit}", number(*value)))
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Chain { nodes } => nodes
                .iter()
                .map(ChainNode::describe)
                .collect::<Vec<_>>()
                .join("\n↓ "),
        }
    }
}

fn number(n: f64) -> String {
    if n.abs() < 1e-10 {
        "0".to_owned()
    } else {
        format!("{n:.4}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}

fn dot(row: &[f64], vector: &[f64]) -> f64 {
    row.iter().zip(vector).map(|(a, b)| a * b).sum()
}

fn equation(row: &[f64], vector: &[f64]) -> String {
    let operand = |n| {
        if n < 0. {
            format!("({})", number(n))
        } else {
            number(n)
        }
    };
    let addends = row
        .iter()
        .zip(vector)
        .map(|(&a, &b)| format!("{} × {}", operand(a), operand(b)))
        .collect::<Vec<_>>()
        .join(" + ");
    format!("{addends} = {}", number(dot(row, vector)))
}

fn weights(scores: &[f64]) -> Vec<f64> {
    let max = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    scores.iter().map(|s| (s - max).exp()).collect()
}

fn probabilities(scores: &[f64]) -> Vec<f64> {
    let weights = weights(scores);
    let sum: f64 = weights.iter().sum();
    weights.iter().map(|w| w / sum).collect()
}

fn percent(p: f64) -> String {
    if p < 0.0005 {
        "<0.1%".into()
    } else if p > 0.9995 {
        ">99.9%".into()
    } else {
        format!("{:.1}%", 100. * p)
    }
}

#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
#[test]
fn numeric_captions_agree_with_displayed_probabilities_and_ties() {
    let labels = vec!["甲".into(), "乙".into()];
    let probabilities = Diagram::Softmax {
        labels: labels.clone(),
        scores: vec![2., 1.],
    };
    let caption = probabilities.caption("乙的概率约 0.5%".into());
    assert!(caption.contains("73.1%") && !caption.contains("0.5%"));
    let bars = Diagram::Bars {
        labels,
        values: vec![10., 10.],
        unit: "元".into(),
    };
    assert!(bars.caption("甲更高".into()).contains("长度相同"));
}

#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
#[test]
fn story_lessons_keep_old_notes_and_reject_thin_or_broken_scenes() {
    use crate::app::logic_canvas::progress::Stream;
    let old = serde_json::json!({"version":1,"concepts":[{
        "term":"降水","meaning":"云里的水滴落到地面。","visual":{"type":"flow","steps":["云","雨"]},
        "caption":"水滴从云里落向地面。","source":1}]});
    let saved = LessonUi::parse(old.clone()).unwrap();
    assert!(!saved.is_story() && saved.terms().collect::<Vec<_>>() == ["降水"]);

    let mut input = Stream::default();
    let read = |s: &Stream| {
        Preview::read(s.snapshot.as_deref()?).map(|p| {
            p.parts
                .iter()
                .filter(|item| matches!(item, PreviewPart::Story(_)))
                .count()
        })
    };
    input.lesson(r#"{"term":"内网穿透","answer":"让外网也能访问内网服务"#);
    assert_eq!(read(&input), Some(1));
    input.lesson(r#"","scenes":[{"title":"什么是内网穿透","text":["内网电脑主动连上公网服务器"#);
    assert_eq!(read(&input), Some(1));
    input.lesson(r#"。"],"figure":{"type":"chain","nodes":[{"label":"主机","note":"只有内网地址"}"#);
    assert_eq!(read(&input), Some(1));
    input.lesson(r#"}]}}]}"#);
    let preview = Preview::read(input.snapshot.as_deref().unwrap()).unwrap();
    let Some(PreviewPart::Story(part)) = preview.parts.first() else {
        panic!("分幕讲解应当可用");
    };
    assert_eq!(part.scenes.len(), 1);
    assert!(part.scenes[0].figure.is_none());

    let thin = serde_json::json!({"version":2,"parts":[{
        "term":"内网穿透","answer":"让外网也能访问内网服务。","source":1,
        "scenes":[{"title":"什么是内网穿透","text":["只有一幕的讲解不够清楚。"]}]}]});
    assert!(LessonUi::parse(thin.clone()).is_ok());
    assert!(LessonUi::parse(thin).unwrap().check_teaching(1).is_err());
    let broken = serde_json::json!({"version":2,"parts":[{
        "term":"内网穿透","answer":"让外网也能访问内网服务。","source":1,
        "scenes":[
            {"title":"一","text":["内网电脑主动连上公网服务器。"]},
            {"title":"二","text":["外部请求经服务器沿原路送回。"],"figure":{"type":"chain","nodes":[{"label":"主机","note":"只有内网地址"},{"label":"外部网络","note":"只看到转换后的地址"}]}},
            {"title":"三","text":["中转只是其中一种做法。"],"items":[{"name":"隧道","text":"用长连接把内网端口映射到公网。"}]}]}]});
    let broken = LessonUi::parse(broken).unwrap();
    assert!(broken.check_teaching(1).is_err());
    let example = LessonUi::example();
    assert!(example.is_story() && example.check_teaching(example.parts.len()).is_ok());
}
