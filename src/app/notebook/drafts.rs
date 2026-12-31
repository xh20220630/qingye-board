use super::*;
use std::path::Path;

type Draft = (String, String, Option<String>);

#[derive(serde::Serialize, serde::Deserialize)]
struct PrivateDrafts(#[serde(with = "crate::secrets")] String);

fn path() -> std::path::PathBuf {
    PersistentState::store_dir().join("note-drafts.json")
}
impl NotesUi {
    pub(in crate::app) fn load_drafts(&mut self, saved: &[Note]) {
        self.draft_id = uuid::Uuid::new_v4().to_string();
        self.read_cache(&path(), saved);
    }
    fn read_cache(&mut self, path: &Path, saved: &[Note]) {
        let load = || -> std::io::Result<_> {
            let bytes = std::fs::read(path)?;
            let data = serde_json::from_slice::<PrivateDrafts>(&bytes)?;
            Ok(serde_json::from_str(&data.0)?)
        };
        match load() {
            Ok(drafts) => {
                self.drafts = drafts;
                // 主文件落盘和清理缓存之间可能意外退出。只清理同一文档的完全相同版本。
                let count = self.drafts.len();
                for note in saved {
                    if self.drafts.get(&note.id).is_some_and(|(title, body, xml)| {
                        title == &note.title && body == &note.body && xml == &note.quiet_xml
                    }) {
                        self.drafts.remove(&note.id);
                    }
                }
                if count != self.drafts.len() {
                    self.revision += 1;
                    self.write_cache(path, None);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                self.draft_load_error = true;
                self.draft_error = true;
            }
        }
    }
    pub(super) fn key(&self) -> &str {
        self.selected.as_ref().unwrap_or(&self.draft_id)
    }
    pub(super) fn save_id(&self, saved: &[Note]) -> String {
        if let Some(id) = &self.selected {
            return id.clone();
        }
        if uuid::Uuid::parse_str(&self.draft_id).is_ok()
            && !saved.iter().any(|note| note.id == self.draft_id)
        {
            return self.draft_id.clone();
        }
        format!("note-{}", uuid::Uuid::new_v4())
    }
    fn write_cache(&mut self, path: &Path, active: Option<Draft>) -> bool {
        // 读取失败时不能覆盖未恢复的草稿。临时写入失败则保留修订号，允许下一次重试。
        if self.draft_load_error {
            return false;
        }
        let mut drafts = self.drafts.clone();
        if let Some(draft) = active {
            drafts.insert(self.key().to_owned(), draft);
        } else {
            drafts.remove(self.key());
        }
        let write = || -> std::io::Result<()> {
            let dir = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
            std::fs::create_dir_all(dir)?;
            let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer(
                tmp.as_file_mut(),
                &PrivateDrafts(serde_json::to_string(&drafts)?),
            )?;
            tmp.as_file().sync_all()?;
            tmp.persist(path)?;
            Ok(())
        };
        self.draft_error = write().is_err();
        if !self.draft_error {
            self.written = self.revision;
        }
        !self.draft_error
    }
    pub(super) fn discard_draft(&mut self) -> bool {
        self.revision += 1;
        if !self.write_cache(&path(), None) {
            return false;
        }
        let key = self.key().to_owned();
        self.drafts.remove(&key);
        true
    }
}

pub(in crate::app) struct DocumentHit {
    pub id: String,
    pub title: String,
    pub draft: bool,
    pub snippet: String,
}
fn excerpt(text: &str, q: &str) -> String {
    let lower = q.to_lowercase();
    let terms = lower.split_whitespace().collect::<Vec<_>>();
    for (row, line) in text.lines().enumerate() {
        let folded = line.to_lowercase();
        let at = if terms.is_empty() {
            Some(0)
        } else {
            terms.iter().filter_map(|t| folded.find(*t)).min()
        };
        if let Some(at) = at {
            let col = folded[..at].chars().count();
            let start = col.saturating_sub(10);
            let part = line.chars().skip(start).take(72).collect::<String>();
            return format!(
                "第 {} 行 · {}{}",
                row + 1,
                if start > 0 { "…" } else { "" },
                part.trim()
            );
        }
    }
    if q.is_empty() {
        "空白正文".into()
    } else {
        "标题匹配".into()
    }
}

impl GxboardApp {
    pub(in crate::app) fn schedule_drafts(&mut self, cx: &mut Context<Self>) {
        self.features.notes.revision += 1;
        let token = self.features.notes.revision;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(700))
                .await;
            let _ = this.update(cx, |a, cx| {
                if token == a.features.notes.revision {
                    a.flush_drafts();
                    cx.notify()
                }
            });
        })
        .detach()
    }
    pub(in crate::app) fn flush_drafts(&mut self) {
        let n = &self.features.notes;
        if n.draft_load_error || n.written == n.revision {
            return;
        }
        let active = self.note_dirty().then(|| {
            let f = &self.features.forms;
            (
                f.note_title.clone(),
                f.note_body.clone(),
                n.quiet_xml.clone(),
            )
        });
        self.features.notes.write_cache(&path(), active);
    }
    pub(in crate::app) fn documents(&self, query: &str) -> Vec<DocumentHit> {
        let q = query.trim().to_lowercase();
        let mut hits = Vec::new();
        let mut add = |id: &str, title: &str, body: &str, draft: bool| {
            let title = if title.trim().is_empty() {
                if draft {
                    "未命名草稿"
                } else {
                    "未命名笔记"
                }
            } else {
                title.trim()
            };
            if !q.is_empty() {
                let hay = format!(
                    "{title} {body} 笔记 markdown {}",
                    if draft { "草稿" } else { "" }
                )
                .to_lowercase();
                if !q.split_whitespace().all(|t| hay.contains(t)) {
                    return;
                }
            }
            hits.push(DocumentHit {
                id: id.into(),
                title: title.into(),
                draft,
                snippet: excerpt(body, &q),
            });
        };
        let n = &self.features.notes;
        let dirty = self.note_dirty();
        if dirty {
            add(
                n.key(),
                &self.features.forms.note_title,
                &self.features.forms.note_body,
                true,
            )
        }
        let mut parked = n.drafts.iter().collect::<Vec<_>>();
        parked.sort_by_key(|v| v.0);
        for (id, (title, body, _)) in parked {
            add(id, title, body, true)
        }
        for note in &self.state.notes {
            if !n.drafts.contains_key(&note.id) && (!dirty || note.id != n.key()) {
                add(&note.id, &note.title, &note.body, false)
            }
        }
        hits
    }
}
#[cfg(test)]
mod tests {
    use super::{Note, NotesUi, PrivateDrafts, excerpt};

    #[test]
    fn a_failed_write_can_retry_and_discard_keeps_other_drafts() {
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join("blocked");
        std::fs::write(&blocked, "file").unwrap();
        let path = dir.path().join("drafts.json");
        let mut ui = NotesUi {
            draft_id: "active".into(),
            revision: 3,
            ..Default::default()
        };
        let draft = ("草稿".into(), "未保存".into(), Some("<draft/>".into()));
        ui.drafts.insert("parked".into(), draft.clone());
        assert!(!ui.write_cache(&blocked.join("drafts.json"), Some(draft.clone())));
        assert!(ui.draft_error && !ui.draft_load_error);
        assert_ne!(ui.written, ui.revision);
        assert!(ui.write_cache(&path, Some(draft.clone())));
        assert!(!ui.draft_error);
        assert_eq!(ui.written, ui.revision);
        let mut restored = NotesUi::default();
        restored.read_cache(&path, &[]);
        assert_eq!(restored.drafts.get("active"), Some(&draft));
        ui.revision += 1;
        assert!(ui.write_cache(&path, None));
        restored.read_cache(&path, &[]);
        assert!(!restored.drafts.contains_key("active"));
        assert_eq!(restored.drafts.get("parked"), Some(&draft));
    }

    #[test]
    fn unreadable_drafts_are_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("drafts.json");
        std::fs::write(&path, "broken").unwrap();
        let mut ui = NotesUi::default();
        ui.read_cache(&path, &[]);
        assert!(ui.draft_load_error && ui.draft_error);
        assert!(!ui.write_cache(&path, None));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "broken");
    }

    #[test]
    fn reloading_only_removes_exact_matches_for_the_same_document() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("drafts.json");
        let mut ui = NotesUi {
            draft_id: uuid::Uuid::new_v4().to_string(),
            ..Default::default()
        };
        let saved = Note {
            id: ui.save_id(&[]),
            title: "同名笔记".into(),
            body: "正文".into(),
            quiet_xml: None,
        };
        assert_eq!(saved.id, ui.draft_id);
        let docs = [
            saved.clone(),
            Note {
                id: "edited".into(),
                ..saved.clone()
            },
        ];
        assert_ne!(ui.save_id(&docs), saved.id);
        let draft = (saved.title.clone(), saved.body.clone(), None);
        let edited = (
            saved.title.clone(),
            saved.body.clone(),
            Some("<style/>".into()),
        );
        ui.drafts.insert("edited".into(), edited.clone());
        ui.drafts.insert("unrelated".into(), draft.clone());
        assert!(ui.write_cache(&path, Some(draft.clone())));
        let mut restored = NotesUi::default();
        restored.read_cache(&path, &docs);
        assert!(!restored.drafts.contains_key(&saved.id));
        assert_eq!(restored.drafts.get("edited"), Some(&edited));
        assert_eq!(restored.drafts.get("unrelated"), Some(&draft));
        restored.read_cache(&path, &[]);
        assert!(!restored.drafts.contains_key(&saved.id));
    }

    #[test]
    fn snippet_keeps_line_number_and_unicode() {
        let text = "引言\n第二段📚案例检索\n";
        assert_eq!(excerpt(text, "案例"), "第 2 行 · 第二段📚案例检索");
        assert_eq!(excerpt(text, "title"), "标题匹配");
        let v = serde_json::to_string(&PrivateDrafts(text.into())).unwrap();
        assert!(!v.contains("案例"));
        assert_eq!(serde_json::from_str::<PrivateDrafts>(&v).unwrap().0, text)
    }
}
