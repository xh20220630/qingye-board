use super::{
    graph::{Graph, new_id, valid_id},
    layout::{Locations, View},
    study::Study,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashSet, VecDeque},
    path::Path,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Document {
    pub id: String,
    pub title: String,
    pub graph: Graph,
    pub view: View,
    pub model: String,
    pub draft: String,
    #[serde(default)]
    pub study: Study,
    pub touched: i64,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub unread: bool,
    #[serde(default)]
    pub group: String,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            id: new_id("d"),
            title: "未命名画布".into(),
            graph: Graph::default(),
            view: View::default(),
            model: String::new(),
            draft: String::new(),
            study: Study::default(),
            touched: chrono::Utc::now().timestamp_millis(),
            archived: false,
            pinned: false,
            unread: false,
            group: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    version: u32,
    #[serde(with = "crate::secrets")]
    data: String,
}

impl Document {
    fn read(file: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
        let envelope: Envelope = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if envelope.version != 1 {
            return Err("文件来自其他版本".into());
        }
        let mut doc: Document = serde_json::from_str(&envelope.data).map_err(|e| e.to_string())?;
        if !valid_id(&doc.id) || file.file_stem().and_then(|s| s.to_str()) != Some(&doc.id) {
            return Err("文档标识与文件不一致".into());
        }
        doc.graph.validate()?;
        doc.view.reconcile(&doc.graph);
        Ok(doc)
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        if !valid_id(&self.id) {
            return Err("文档标识无效".into());
        }
        let envelope = Envelope {
            version: 1,
            data: serde_json::to_string(self.for_save().as_ref()).map_err(|e| e.to_string())?,
        };
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        serde_json::to_writer(tmp.as_file_mut(), &envelope).map_err(|e| e.to_string())?;
        tmp.as_file().sync_all().map_err(|e| e.to_string())?;
        tmp.persist(dir.join(format!("{}.json", self.id)))
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_file(&self, dir: &Path) -> Result<(), String> {
        if !valid_id(&self.id) {
            return Err("文档标识无效".into());
        }
        let file = dir.join(format!("{}.json", self.id));
        match std::fs::remove_file(file) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("无法删除本机文件，画布已保留 · {e}")),
        }
    }

    pub fn duplicate(&self, branch: Option<&str>) -> Result<Self, String> {
        let mut copy = self.for_save().into_owned();
        copy.id = new_id("d");
        copy.draft.clear();
        copy.pinned = false;
        copy.unread = false;
        copy.archived = false;
        let (name, suffix) = if let Some(root) = branch {
            let title = self
                .graph
                .node(root)
                .ok_or("分支起点已移除，请重新选择")?
                .title
                .clone();
            copy.graph.nodes.retain(|n| {
                n.id == root || self.graph.ancestors(&n.id).iter().any(|id| id == root)
            });
            let ids: HashSet<_> = copy.graph.nodes.iter().map(|n| &n.id).collect();
            copy.graph
                .edges
                .retain(|e| ids.contains(&e.from) && ids.contains(&e.to));
            if let Some(node) = copy.graph.nodes.iter_mut().find(|n| n.id == root) {
                node.parent.clear();
            }
            copy.study.retain_branch(&copy.graph, root);
            copy.view = View::default();
            copy.view.selected = root.into();
            if copy.graph.has_children(root) {
                copy.view.expanded.insert(root.into());
            }
            copy.graph.validate()?;
            copy.view.reconcile(&copy.graph);
            (title, "分支")
        } else {
            (self.title.clone(), "副本")
        };
        copy.title = format!("{} · {suffix}", name.chars().take(115).collect::<String>());
        Ok(copy)
    }

    pub fn load_all(dir: &Path) -> (Vec<Document>, Option<String>) {
        let mut docs = Vec::new();
        let mut errors = 0;
        match std::fs::read_dir(dir) {
            Ok(files) => {
                for entry in files {
                    let Ok(file) = entry else {
                        errors += 1;
                        continue;
                    };
                    let path = file.path();
                    if path.extension().is_some_and(|e| e == "json") {
                        match Self::read(&path) {
                            Ok(doc) => docs.push(doc),
                            Err(_) => errors += 1,
                        }
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return (docs, Some(format!("无法读取画布目录，原文件已保留 · {e}"))),
        }
        docs.sort_by_key(|d| (d.archived, std::cmp::Reverse(d.touched)));
        (
            docs,
            (errors > 0).then(|| format!("{errors} 张画布暂时无法读取，已保留原文件")),
        )
    }
}

#[derive(Clone)]
struct Snapshot {
    graph: Graph,
    title: String,
    loc: Locations,
    selected: String,
    expanded: HashSet<String>,
    focus: String,
}

pub(super) struct Turn {
    pub question: String,
    pub answer: String,
    pub revision: u64,
    pub study_page: Option<(String, usize)>,
}

pub(super) struct Session {
    pub doc: Document,
    pub revision: u64,
    pub dirty: bool,
    pub highlights: HashSet<String>,
    pub feedback: String,
    pub error: String,
    pub turns: VecDeque<Turn>,
    pub conversation_model: String,
    pub study_review: Option<(String, usize)>,
    undo: VecDeque<Snapshot>,
    redo: VecDeque<Snapshot>,
}

impl Session {
    pub fn new(doc: Document) -> Self {
        Self {
            doc,
            revision: 0,
            dirty: false,
            highlights: HashSet::new(),
            feedback: String::new(),
            error: String::new(),
            turns: VecDeque::new(),
            conversation_model: String::new(),
            study_review: None,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
        }
    }

    pub fn touch(&mut self) {
        self.dirty = true;
        self.doc.touched = chrono::Utc::now().timestamp_millis();
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            graph: self.doc.graph.clone(),
            title: self.doc.title.clone(),
            loc: self.doc.view.loc.clone(),
            selected: self.doc.view.selected.clone(),
            expanded: self.doc.view.expanded.clone(),
            focus: self.doc.view.focus.clone(),
        }
    }

    fn remember(&mut self, before: Snapshot) {
        if self.undo.len() >= 48 {
            self.undo.pop_front();
        }
        self.undo.push_back(before);
        self.redo.clear();
        self.touch();
        self.error.clear();
        self.feedback.clear();
        self.highlights.clear();
    }

    pub fn commit(
        &mut self,
        graph: Graph,
        title: Option<String>,
        selected: &str,
    ) -> Result<(), String> {
        graph.validate()?;
        let title = title.unwrap_or_else(|| self.doc.title.clone());
        if title.trim().is_empty() || title.chars().count() > 120 {
            return Err("画布名称需要 1 至 120 个字符".into());
        }
        if graph != self.doc.graph || title != self.doc.title {
            let changes = graph.changed_since(&self.doc.graph);
            let first = self.doc.graph.nodes.is_empty();
            self.remember(self.snapshot());
            self.revision += 1;
            self.highlights = changes;
            self.doc.graph = graph;
            self.doc.title = title;
            self.doc.view.reconcile(&self.doc.graph);
            if first {
                self.doc.view.cameras.clear();
            }
        }
        if self.doc.graph.exists(selected) {
            self.doc.view.reveal(&self.doc.graph, selected);
        }
        Ok(())
    }

    pub fn tidy(&mut self) {
        let old = self.snapshot();
        self.doc.view.tidy(&self.doc.graph);
        if old.loc != self.doc.view.loc {
            self.remember(old);
        }
        self.touch();
        self.feedback = "已整理整图".into();
    }

    pub fn moved(&mut self, loc: Locations) {
        if self.doc.view.loc != loc {
            let mut before = self.snapshot();
            before.loc = loc;
            self.remember(before);
        }
    }

    pub fn can_step(&self, redo: bool) -> bool {
        !(if redo { &self.redo } else { &self.undo }).is_empty()
    }

    pub fn step(&mut self, redo: bool) {
        let Some(prior) = (if redo { &mut self.redo } else { &mut self.undo }).pop_back() else {
            return;
        };
        let current = self.snapshot();
        if self.doc.graph != prior.graph || self.doc.title != prior.title {
            self.revision += 1;
        }
        self.highlights = prior.graph.changed_since(&self.doc.graph);
        self.doc.graph = prior.graph;
        self.doc.title = prior.title;
        self.doc.view.loc = prior.loc;
        self.doc.view.selected = prior.selected;
        self.doc.view.expanded = prior.expanded;
        self.doc.view.focus = prior.focus;
        self.doc.view.reconcile(&self.doc.graph);
        (if redo { &mut self.undo } else { &mut self.redo }).push_back(current);
        self.touch();
        self.error.clear();
        self.feedback = if redo { "已重做" } else { "已撤销" }.into();
    }

    pub fn new_conversation(&mut self) {
        self.turns.clear();
        self.conversation_model.clear();
        self.highlights.clear();
        self.error.clear();
        self.feedback = "已开始新对话，继续使用当前画布".into();
    }

    pub fn recent(&self, model: &str) -> Vec<(String, String)> {
        if self.conversation_model != model {
            return Vec::new();
        }
        let mut turns = self
            .turns
            .iter()
            .rev()
            .take(3)
            .take_while(|turn| turn.revision == self.revision)
            .map(|turn| (turn.question.clone(), turn.answer.clone()))
            .collect::<Vec<_>>();
        turns.reverse();
        turns
    }
}
