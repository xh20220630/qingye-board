use super::Bookmark;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy)]
pub(crate) enum Item {
    Folder(usize),
    Link(usize),
}

#[derive(Default)]
pub(crate) struct Folder {
    pub name: String,
    pub browser: Option<String>,
    pub path: Vec<String>,
    children: Vec<Item>,
    count: usize,
}

#[derive(Default)]
pub(crate) struct Library {
    root: Folder,
    pub folders: Vec<Folder>,
}

pub(crate) struct Row {
    pub item: Item,
    pub depth: usize,
    pub expanded: bool,
    pub count: usize,
}

impl Library {
    pub fn new(links: &[Bookmark]) -> Self {
        let mut tree = Self::default();
        let mut indices = HashMap::new();
        for (index, link) in links.iter().enumerate() {
            let mut parent = None;
            if let Some(origin) = &link.origin {
                let path =
                    std::iter::once(origin.root()).chain(origin.folders.iter().map(String::as_str));
                for name in path {
                    let id = *indices.entry((parent, name)).or_insert_with(|| {
                        let id = tree.folders.len();
                        let folder = tree.parent(parent);
                        folder.children.push(Item::Folder(id));
                        let mut path = folder.path.clone();
                        path.push(name.to_owned());
                        tree.folders.push(Folder {
                            name: name.to_owned(),
                            browser: parent.is_none().then(|| origin.browser.clone()),
                            path,
                            ..Default::default()
                        });
                        id
                    });
                    tree.folders[id].count += 1;
                    parent = Some(id);
                }
            }
            tree.parent(parent).children.push(Item::Link(index));
        }
        tree
    }

    fn parent(&mut self, id: Option<usize>) -> &mut Folder {
        match id {
            Some(id) => &mut self.folders[id],
            None => &mut self.root,
        }
    }

    pub fn rows(
        &self,
        links: &[Bookmark],
        query: &str,
        toggled: &HashSet<Vec<String>>,
    ) -> (Vec<Row>, usize) {
        let mut rows = Vec::new();
        let n = self.collect(&self.root, links, query, toggled, &mut rows);
        (rows, n)
    }

    fn collect(
        &self,
        parent: &Folder,
        links: &[Bookmark],
        query: &str,
        toggled: &HashSet<Vec<String>>,
        rows: &mut Vec<Row>,
    ) -> usize {
        let mut total = 0;
        let depth = parent.path.len();
        for &item in &parent.children {
            match item {
                Item::Link(i) => {
                    if links[i].matches(query) {
                        rows.push(Row {
                            item,
                            depth,
                            expanded: false,
                            count: 1,
                        });
                        total += 1;
                    }
                }
                Item::Folder(i) => {
                    let folder = &self.folders[i];
                    let expanded =
                        !query.is_empty() || ((depth == 0) != toggled.contains(&folder.path));
                    let pos = rows.len();
                    rows.push(Row {
                        item,
                        depth,
                        expanded,
                        count: folder.count,
                    });
                    if expanded {
                        rows[pos].count = self.collect(folder, links, query, toggled, rows);
                    }
                    if rows[pos].count == 0 {
                        rows.pop();
                    } else {
                        total += rows[pos].count;
                    }
                }
            }
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bookmarks::import::Origin;

    #[test]
    fn separate_sources_preserve_paths_counts_and_search_context() {
        let folder = "书签栏 / UI UX 设计 / UX 动效设计";
        let mut chrome = Bookmark::new("动画", "https://a.example", folder).unwrap();
        chrome.origin = Origin::legacy(folder);
        let mut edge = Bookmark::new("动效", "https://b.example", folder).unwrap();
        edge.origin = Origin::legacy(folder);
        edge.origin.as_mut().unwrap().browser = "Microsoft Edge".into();
        let manual = Bookmark::new("手工", "https://c.example", "").unwrap();
        let links = vec![chrome, edge, manual];
        let tree = Library::new(&links);
        assert_eq!(
            tree.folders[2].path,
            ["谷歌（导入）", "UI UX 设计", "UX 动效设计"]
        );
        assert_eq!(
            tree.folders[5].path,
            ["Edge（导入）", "UI UX 设计", "UX 动效设计"]
        );
        let toggled = HashSet::from([tree.folders[0].path.clone()]);
        let (rows, count) = tree.rows(&links, "", &toggled);
        assert_eq!((rows.len(), count), (4, 3));
        assert!(matches!(rows[3].item, Item::Link(2)));
        let (hits, count) = tree.rows(&links, "动画", &toggled);
        assert_eq!((hits.len(), count, hits[3].depth), (4, 1, 3));
        assert!(matches!(hits[3].item, Item::Link(0)));
        assert_eq!(tree.rows(&links, "edge", &toggled).1, 1);
        assert!(!tree.rows(&links, "", &toggled).0[0].expanded);
    }
}
