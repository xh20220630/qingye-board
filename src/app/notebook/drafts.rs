use super::*;
use crate::{app::state::NotesUi, store::PersistentState};

#[derive(serde::Serialize, serde::Deserialize)]
struct PrivateDrafts(#[serde(with = "crate::secrets")] String);

fn path() -> std::path::PathBuf {
    PersistentState::store_dir().join("note-drafts.json")
}
impl NotesUi {
    pub(in crate::app) fn load_drafts(&mut self) {
        self.draft_id = uuid::Uuid::new_v4().to_string();
        if !path().exists() {
            return;
        }
        let result = std::fs::read(path())
            .ok()
            .and_then(|b| serde_json::from_slice::<PrivateDrafts>(&b).ok())
            .and_then(|v| serde_json::from_str(&v.0).ok());
        if let Some(drafts) = result {
            self.drafts = drafts
        } else {
            self.draft_error = true
        }
    }
    pub(super) fn key(&self) -> &str {
        self.selected.as_ref().unwrap_or(&self.draft_id)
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
        if n.draft_error || n.written == n.revision {
            return;
        }
        let mut drafts = n.drafts.clone();
        if self.note_dirty() {
            let f = &self.features.forms;
            drafts.insert(
                n.key().to_string(),
                (
                    f.note_title.clone(),
                    f.note_body.clone(),
                    n.quiet_xml.clone(),
                ),
            );
        }
        let write = || -> std::io::Result<()> {
            let dir = PersistentState::store_dir();
            std::fs::create_dir_all(&dir)?;
            let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer(
                tmp.as_file_mut(),
                &PrivateDrafts(serde_json::to_string(&drafts)?),
            )?;
            tmp.as_file().sync_all()?;
            tmp.persist(path())?;
            Ok(())
        };
        if write().is_ok() {
            self.features.notes.written = self.features.notes.revision
        } else {
            self.features.notes.draft_error = true
        }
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
    use super::{PrivateDrafts, excerpt};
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
