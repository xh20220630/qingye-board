use super::super::{LogicWindow, Menu};
use super::{Document, search::safe_url};
use gpui::{AppContext, Context};
use std::{fmt::Write, path::PathBuf};

pub(super) fn plain(text: &str) -> String {
    let mut out = String::new();
    for c in text.trim().chars() {
        match c {
            '\r' => (),
            '\n' => out.push_str("  \n"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\\' | '`' | '*' | '_' | '[' | ']' | '#' | '~' | '|' | '!' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

pub(super) fn inline(text: &str) -> String {
    plain(&text.replace(['\r', '\n'], " "))
}

impl Document {
    pub(in crate::app::logic_canvas) fn markdown(&self) -> String {
        self.render_markdown(true)
    }

    pub(in crate::app::logic_canvas) fn outline(&self) -> String {
        self.render_markdown(false)
    }

    fn render_markdown(&self, with_notes: bool) -> String {
        let nodes = self.ordered_nodes();
        let heading = if with_notes {
            "知识讲解与笔记"
        } else {
            "流程大纲"
        };
        let mut out = format!("# {}\n\n## {heading}\n", inline(&self.title));
        for (i, node) in nodes.iter().enumerate() {
            let _ = writeln!(out, "\n### 第 {} 步　{}\n", i + 1, inline(&node.title));
            let path = self
                .graph
                .ancestors(&node.id)
                .iter()
                .filter_map(|id| self.graph.node(id).map(|n| inline(&n.title)))
                .collect::<Vec<_>>();
            if !path.is_empty() {
                let _ = writeln!(out, "**所属流程**　{}\n", path.join(" › "));
            }
            let record = with_notes.then(|| self.study.record(node)).flatten();
            let generated_detail = record
                .and_then(|r| r.lessons.first())
                .is_some_and(|l| l.explanation == node.detail);
            for (label, content) in [
                ("说明", &node.detail),
                ("输入", &node.input),
                ("输出", &node.output),
            ] {
                if !content.is_empty() && !(label == "说明" && generated_detail) {
                    let _ = writeln!(out, "**{label}**　{}\n", plain(content));
                }
            }
            for edge in self.graph.edges.iter().filter(|e| e.from == node.id) {
                if let Some(j) = nodes.iter().position(|n| n.id == edge.to) {
                    let condition = if edge.label.is_empty() {
                        "下一步".into()
                    } else {
                        inline(&edge.label)
                    };
                    let _ = writeln!(
                        out,
                        "- {condition} → 第 {} 步　{}",
                        j + 1,
                        inline(&nodes[j].title)
                    );
                }
            }
            if let Some(record) = record {
                for (j, l) in record.lessons.iter().enumerate() {
                    let _ = writeln!(out, "\n#### {} · 第 {} 次讲解\n", l.date, j + 1);
                    if let Some(script) = l.script() {
                        // 新式讲解按板书的层次导出：图里的对象和关系写成能读的句子，不出现内部编号。
                        let _ = writeln!(out, "**问题**　{}\n", plain(&l.question));
                        let _ = writeln!(out, "{}\n", script.markdown());
                        continue;
                    }
                    for (label, content) in [("问题", &l.question), ("主题", &l.title)] {
                        let _ = writeln!(out, "**{label}**　{}\n", plain(content));
                    }
                    if let Some(text) = l.separate_explanation() {
                        let _ = writeln!(out, "**讲解**　{}\n", plain(text));
                    }
                    if let Some(ui) = &l.ui {
                        for (i, (term, note)) in ui.notes().enumerate() {
                            let _ = writeln!(out, "##### {}\n\n{}\n", inline(term), plain(&note));
                            if let Some(source) = ui.source_for(i, &l.sources) {
                                let _ = writeln!(
                                    out,
                                    "[{}](<{}>)\n",
                                    inline(&source.title),
                                    source.url
                                );
                            }
                        }
                    }
                    for (label, content) in [
                        ("例子", &l.example),
                        ("自测", &l.quiz),
                        ("提示", &l.hint),
                        ("参考答案", &l.answer),
                    ] {
                        if content.is_empty() {
                            continue;
                        }
                        let _ = writeln!(out, "**{label}**　{}\n", plain(content));
                    }
                    for source in l.sources.iter().filter(|s| safe_url(&s.url)) {
                        if l.ui.as_ref().is_some_and(|ui| {
                            ui.terms().enumerate().any(|(i, _)| {
                                ui.source_for(i, &l.sources)
                                    .is_some_and(|cited| cited.url == source.url)
                            })
                        }) {
                            continue;
                        }
                        let _ = writeln!(out, "- [{}](<{}>)", inline(&source.title), source.url);
                    }
                }
            }
        }
        out
    }
}

impl LogicWindow {
    pub(in crate::app::logic_canvas) fn export_study(&mut self, cx: &mut Context<Self>) {
        self.export_markdown(self.active, cx);
    }

    pub(in crate::app::logic_canvas) fn export_markdown(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        self.menu = Menu::None;
        cx.notify();
        let doc = &self.docs[index].doc;
        if doc.graph.nodes.is_empty() {
            self.library_message("请先添加节点再导出", cx);
            return;
        }
        let id = doc.id.clone();
        let content = doc.markdown();
        let name: String = doc
            .title
            .chars()
            .filter(|c| !c.is_control() && !"<>:\"/\\|?*".contains(*c))
            .take(60)
            .collect();
        let folder = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dialog = cx.prompt_for_new_path(&folder, Some(&format!("学习笔记 - {name}.md")));
        cx.spawn(async move |this, cx| {
            let result = match dialog.await {
                Ok(Ok(Some(path))) => {
                    cx.background_spawn(async move {
                        std::fs::write(&path, content)
                            .map(|_| path)
                            .map_err(|e| e.to_string())
                    })
                    .await
                }
                Ok(Err(e)) => Err(e.to_string()),
                _ => return,
            };
            let _ = this.update(cx, |view, cx| {
                if view.current().doc.id != id {
                    view.library_message(
                        if result.is_ok() {
                            "已导出 Markdown"
                        } else {
                            "导出失败，请查看原画布"
                        },
                        cx,
                    );
                }
                if let Some(s) = view.docs.iter_mut().find(|s| s.doc.id == id) {
                    match result {
                        Ok(path) => {
                            s.error.clear();
                            s.feedback = format!("学习笔记已导出到 {}", path.display());
                        }
                        Err(e) => s.error = format!("无法导出学习笔记 · {e}"),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
