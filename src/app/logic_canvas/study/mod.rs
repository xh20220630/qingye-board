mod board;
mod markdown;
// 旧版讲解管线（检索后一次生成整份图解）不再用于新讲解，保留给旧测试。
#[allow(dead_code)]
mod parallel;
#[allow(dead_code)]
mod search;
#[allow(dead_code)]
mod skill;
#[allow(dead_code)]
mod terms;
pub(super) mod script;
mod teach;
#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
mod tests;
mod ui;
mod visuals;

use super::{
    document::{Document, Session},
    graph::{Graph, Kind, Node},
    layout::ranked,
};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::HashMap};

pub(super) const QUICK_LESSON: &str =
    "请讲清当前节点是什么、为什么需要它、它是怎样运作的，并给出具体例子。";

pub(super) use skill::Task;
pub(super) use teach::Live;
pub(super) use visuals::playback::Playback;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Study {
    pub enabled: bool,
    advanced: bool,
    records: HashMap<String, Record>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct Record {
    node: Node,
    lessons: Vec<Lesson>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Lesson {
    date: String,
    question: String,
    #[serde(alias = "goal")]
    title: String,
    explanation: String,
    #[serde(
        default,
        deserialize_with = "visuals::LessonUi::read_saved",
        skip_serializing_if = "Option::is_none"
    )]
    ui: Option<visuals::LessonUi>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    script: Option<Vec<script::Line>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    example: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    quiz: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    hint: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    answer: String,
    sources: Vec<Source>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Source {
    title: String,
    url: String,
}

impl Lesson {
    pub(super) fn ui(&self) -> Option<&visuals::LessonUi> {
        self.ui.as_ref()
    }

    pub(super) fn script(&self) -> Option<script::Script> {
        self.script.clone().map(|lines| script::Script { lines })
    }

    // 追问、引用和导出用的纯文本讲解。
    pub(super) fn outline(&self) -> String {
        match self.script() {
            Some(script) => script.outline(),
            None => self
                .ui
                .as_ref()
                .map(|ui| {
                    ui.notes()
                        .map(|(term, note)| format!("{term}\n{note}"))
                        .collect::<Vec<_>>()
                        .join("\n\n")
                })
                .unwrap_or_else(|| self.explanation.clone()),
        }
    }

    pub(super) fn is_story(&self) -> bool {
        self.ui.as_ref().is_some_and(visuals::LessonUi::is_story)
    }

    pub fn topic_node(&self) -> Node {
        let mut node = Node::new(Kind::Process, &self.title);
        node.detail = self.explanation.clone();
        node
    }

    pub fn source_count(&self) -> usize {
        self.sources.len()
    }

    pub fn summary(&self) -> String {
        if self.script.is_some() {
            return self.outline();
        }
        let mut sections = Vec::new();
        if let Some(text) = self.separate_explanation() {
            sections.push(text.to_owned());
        }
        if let Some(ui) = &self.ui {
            for (term, note) in ui.notes() {
                sections.push(format!("{term}　{note}"));
            }
        }
        sections.join("\n\n")
    }

    fn separate_explanation(&self) -> Option<&str> {
        // 旧版笔记可能有独立摘要，新版直接取图中释义作为节点说明。
        let repeated = self
            .ui
            .as_ref()
            .is_some_and(|ui| ui.meanings() == self.explanation);
        (!repeated).then_some(&self.explanation)
    }
}

impl Study {
    pub fn retain_branch(&mut self, graph: &Graph, root: &str) {
        self.records.retain(|id, _| graph.node(id).is_some());
        if let Some(record) = self.records.get_mut(root) {
            record.node.parent.clear();
        }
    }

    fn record(&self, node: &Node) -> Option<&Record> {
        self.records.get(&node.id).filter(|r| &r.node == node)
    }

    fn record_mut(&mut self, node: &Node) -> &mut Record {
        let entry = self.records.entry(node.id.clone()).or_default();
        if &entry.node != node {
            *entry = Record {
                node: node.clone(),
                ..Record::default()
            };
        }
        entry
    }

    pub fn add_lesson(&mut self, node: &Node, lesson: Lesson) -> usize {
        let record = self.record_mut(node);
        record.lessons.push(lesson);
        record.lessons.len() - 1
    }
}

impl Session {
    pub(super) fn reading(&self, node: &Node) -> Option<(usize, &Lesson)> {
        let lessons = &self.doc.study.record(node)?.lessons;
        let review = self.study_review.as_ref().filter(|(id, _)| id == &node.id);
        let page = review
            .filter(|(_, i)| *i < lessons.len())
            .map_or(lessons.len().saturating_sub(1), |(_, i)| *i);
        lessons.get(page).map(|lesson| (page, lesson))
    }
}

impl Document {
    pub(in crate::app::logic_canvas) fn for_save(&self) -> Cow<'_, Self> {
        // 移除的节点仍可在当前会话撤销恢复，磁盘只保留现有内容匹配的笔记。
        let current = |id: &str, record: &Record| self.graph.node(id) == Some(&record.node);
        if self
            .study
            .records
            .iter()
            .all(|(id, record)| current(id, record))
        {
            return Cow::Borrowed(self);
        }
        let mut snapshot = self.clone();
        snapshot
            .study
            .records
            .retain(|id, record| current(id, record));
        Cow::Owned(snapshot)
    }

    fn ordered_nodes(&self) -> Vec<&Node> {
        fn visit<'a>(graph: &'a Graph, parent: &str, nodes: &mut Vec<&'a Node>) {
            let layer: Vec<_> = graph
                .nodes
                .iter()
                .filter(|n| n.parent == parent)
                .map(|n| n.id.as_str())
                .collect();
            if layer.is_empty() {
                return;
            }
            // 沿用画布的分层顺序，导出回路时每个节点只出现一次。
            for (id, _) in ranked(graph, &layer, false, false) {
                if let Some(node) = graph.node(id) {
                    nodes.push(node);
                    visit(graph, id, nodes);
                }
            }
        }
        let mut result = Vec::with_capacity(self.graph.nodes.len());
        visit(&self.graph, "", &mut result);
        result
    }

    pub(in crate::app::logic_canvas) fn topic(&self) -> Option<&Node> {
        let selected = &self.view.selected;
        self.graph
            .node(selected)
            .or_else(|| {
                self.graph
                    .edge(selected)
                    .and_then(|e| self.graph.node(&e.to))
            })
            .or_else(|| self.graph.node(&self.view.focus))
            .or_else(|| self.graph.nodes.iter().find(|n| n.parent.is_empty()))
    }
}
