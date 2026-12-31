use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub(super) const MAX_DEPTH: usize = 10;

pub(super) fn new_id(prefix: &str) -> String {
    format!(
        "{prefix}{}",
        &uuid::Uuid::new_v4().simple().to_string()[..12]
    )
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    Input,
    #[default]
    Process,
    Decision,
    Output,
    Service,
    Data,
}

impl Kind {
    pub const ALL: [Self; 6] = [
        Self::Input,
        Self::Process,
        Self::Decision,
        Self::Output,
        Self::Service,
        Self::Data,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Input => "输入",
            Self::Process => "处理",
            Self::Decision => "判断",
            Self::Output => "输出",
            Self::Service => "服务",
            Self::Data => "数据",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Input => "log-in",
            Self::Process => "settings-2",
            Self::Decision => "git-branch",
            Self::Output => "circle-check",
            Self::Service => "server",
            Self::Data => "database",
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Node {
    pub id: String,
    pub parent: String,
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    pub input: String,
    pub output: String,
}

impl Node {
    pub fn new(kind: Kind, title: &str) -> Self {
        Self {
            id: new_id("n"),
            kind,
            title: title.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Edge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub label: String,
}

impl Edge {
    pub fn new(from: &str, to: &str, label: &str) -> Self {
        Self {
            id: new_id("e"),
            from: from.into(),
            to: to.into(),
            label: label.into(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Free(String),
    Before(String),
    After(String),
    Branch(String),
    Child(String),
    Split(String),
}

impl Graph {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn edge(&self, id: &str) -> Option<&Edge> {
        self.edges.iter().find(|e| e.id == id)
    }

    pub fn exists(&self, id: &str) -> bool {
        self.node(id).is_some() || self.edge(id).is_some()
    }

    pub fn has_children(&self, parent: &str) -> bool {
        self.nodes.iter().any(|n| n.parent == parent)
    }

    pub fn can_add_inside(&self, parent: &str) -> bool {
        parent.is_empty()
            || (self.node(parent).is_some() && self.ancestors(parent).len() < MAX_DEPTH)
    }

    pub fn scope(&self, id: &str) -> Option<&str> {
        let id = self.edge(id).map_or(id, |e| &e.from);
        self.node(id).map(|n| n.parent.as_str())
    }

    pub fn ancestors(&self, id: &str) -> Vec<String> {
        let mut path = Vec::new();
        let mut current = self.scope(id);
        while let Some(parent) = current.filter(|p| !p.is_empty()) {
            if path.len() >= MAX_DEPTH {
                break;
            }
            path.push(parent.to_owned());
            current = self.scope(parent);
        }
        path.reverse();
        path
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.nodes.len() > 400 || self.edges.len() > 900 {
            return Err("单张画布最多容纳 400 个节点和 900 条连线，请拆成多张画布".into());
        }
        let mut ids = HashSet::new();
        let mut parents = HashMap::new();
        for node in &self.nodes {
            if !valid_id(&node.id) || !ids.insert(&node.id) {
                return Err("节点标识无效或重复".into());
            }
            if node.title.trim().is_empty() || node.title.chars().count() > 120 {
                return Err("节点标题需要 1 至 120 个字符".into());
            }
            if node.detail.chars().count() > 2000
                || node.input.chars().count() > 500
                || node.output.chars().count() > 500
            {
                return Err("说明请控制在 2000 字内，输入与输出各不超过 500 字".into());
            }
            parents.insert(&node.id, &node.parent);
        }
        for node in &self.nodes {
            let mut p = &node.parent;
            for depth in 0..=MAX_DEPTH {
                if p.is_empty() {
                    break;
                }
                if depth == MAX_DEPTH || p == &node.id {
                    return Err(format!("子流程不能包含自身，最多嵌套 {MAX_DEPTH} 层"));
                }
                p = parents.get(p).ok_or("缺少上层节点")?;
            }
        }
        let mut links = HashSet::new();
        for e in &self.edges {
            if !valid_id(&e.id) || !ids.insert(&e.id) {
                return Err("连线标识无效或重复".into());
            }
            if !parents.contains_key(&e.from) || parents.get(&e.from) != parents.get(&e.to) {
                return Err("连线两端必须是同一层中存在的节点".into());
            }
            if e.label.chars().count() > 120 {
                return Err("连线条件不能超过 120 个字符".into());
            }
            if !links.insert((&e.from, &e.to, e.label.trim())) {
                return Err("相同条件的连线已经存在".into());
            }
        }
        Ok(())
    }

    pub fn remove(&mut self, id: &str) {
        let mut gone = HashSet::from([id.to_owned()]);
        loop {
            let count = gone.len();
            for node in &self.nodes {
                if gone.contains(&node.parent) {
                    gone.insert(node.id.clone());
                }
            }
            if count == gone.len() {
                break;
            }
        }
        self.nodes.retain(|n| !gone.contains(&n.id));
        self.edges
            .retain(|e| e.id != id && !gone.contains(&e.from) && !gone.contains(&e.to));
    }

    pub fn insert(&mut self, mut node: Node, place: &Place, label: &str) -> Result<(), String> {
        let id = node.id.as_str();
        node.parent = match place {
            Place::Free(parent) | Place::Child(parent) => parent.clone(),
            Place::Before(target)
            | Place::After(target)
            | Place::Branch(target)
            | Place::Split(target) => self
                .scope(target)
                .ok_or("目标已移除，请重新选择")?
                .to_owned(),
        };
        let split = match place {
            Place::Free(_) | Place::Child(_) => None,
            Place::Split(target) => Some(target.clone()),
            Place::Branch(from) => {
                self.edges.push(Edge::new(from, id, label));
                None
            }
            Place::Before(target) | Place::After(target) => {
                let before = matches!(place, Place::Before(_));
                let adjacent: Vec<_> = self
                    .edges
                    .iter()
                    .filter(|e| {
                        if before {
                            e.to == *target
                        } else {
                            e.from == *target
                        }
                    })
                    .collect();
                match adjacent.as_slice() {
                    [edge] => Some(edge.id.clone()),
                    [] => {
                        self.edges.push(if before {
                            Edge::new(id, target, label)
                        } else {
                            Edge::new(target, id, label)
                        });
                        None
                    }
                    _ => return Err("这里有多条路径，请先选择要插入的连线".into()),
                }
            }
        };
        if let Some(link) = split {
            let edge = self
                .edges
                .iter_mut()
                .find(|e| e.id == link)
                .ok_or("目标连线已移除")?;
            // 保留原连线的标识和条件，插入后分支语义仍落在第一段。
            let to = std::mem::replace(&mut edge.to, id.to_owned());
            self.edges.push(Edge::new(id, &to, ""));
        }
        self.nodes.push(node);
        Ok(())
    }

    pub fn path_to(&self, selected: &str) -> HashSet<String> {
        let mut marked = HashSet::new();
        let mut todo = Vec::new();
        if let Some(edge) = self.edge(selected) {
            marked.insert(edge.id.clone());
            marked.insert(edge.to.clone());
            todo.push(edge.from.clone());
        } else if self.node(selected).is_some() {
            todo.push(selected.to_owned());
        }
        while let Some(id) = todo.pop() {
            if !marked.insert(id.clone()) {
                continue;
            }
            if let Some(parent) = self.scope(&id).filter(|s| !s.is_empty()) {
                todo.push(parent.into());
            }
            for e in self.edges.iter().filter(|e| e.to == id) {
                marked.insert(e.id.clone());
                todo.push(e.from.clone());
            }
        }
        marked
    }

    pub fn changed_since(&self, previous: &Graph) -> HashSet<String> {
        let mut changed = HashSet::new();
        for (graph, other) in [(self, previous), (previous, self)] {
            for node in &graph.nodes {
                if other.node(&node.id) != Some(node) {
                    changed.insert(node.id.clone());
                }
            }
            for e in &graph.edges {
                if other.edge(&e.id) != Some(e) {
                    changed.insert(e.id.clone());
                    changed.insert(e.from.clone());
                    changed.insert(e.to.clone());
                }
            }
        }
        changed
    }
}

pub(super) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
