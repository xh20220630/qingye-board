// 教学脚本：一行一个 JSON 指令。模型边写，界面边画。
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub(in crate::app::logic_canvas) enum Line {
    Title { text: String },
    Say { text: String },
    Scene { text: String },
    P { text: String },
    Term { word: String, text: String },
    // 一张具体的表：每行是同一组东西的一种写法，读者先看见数字再听道理。
    Rows {
        #[serde(default)]
        labels: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Box {
        id: String,
        text: String,
        #[serde(default)]
        note: String,
    },
    Arrow {
        from: String,
        to: String,
        label: String,
    },
    Vs {
        left: String,
        right: String,
        text: String,
    },
    Item { name: String, text: String },
    Key { text: String },
}

fn plain(text: &str, max: usize) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= max
        && !text.contains("://")
        && !text.contains('<')
        && !text.chars().any(char::is_control)
}

fn ident(id: &str) -> bool {
    id.len() == 1 && id.bytes().all(|b| b.is_ascii_lowercase())
}

impl Line {
    // 只接受纯文本和规定长度。超长、带链接或带标记的一行直接丢弃。
    pub(in crate::app::logic_canvas) fn sound(&self) -> bool {
        match self {
            Self::Title { text } | Self::Scene { text } => plain(text, 24),
            Self::Say { text } => plain(text, 60),
            Self::P { text } => plain(text, 140),
            Self::Term { word, text } => plain(word, 16) && plain(text, 60),
            Self::Rows { labels, rows } => {
                let cols = rows.first().map_or(0, Vec::len);
                (1..=4).contains(&rows.len())
                    && (1..=6).contains(&cols)
                    && (labels.is_empty() || labels.len() == rows.len())
                    && labels.iter().all(|l| plain(l, 6))
                    && rows
                        .iter()
                        .all(|row| row.len() == cols && row.iter().all(|cell| plain(cell, 8)))
            }
            Self::Box { id, text, note } => {
                ident(id) && plain(text, 12) && (note.is_empty() || plain(note, 28))
            }
            Self::Arrow { from, to, label } => ident(from) && ident(to) && plain(label, 8),
            Self::Vs { left, right, text } => {
                plain(left, 12) && plain(right, 12) && plain(text, 60)
            }
            Self::Item { name, text } => plain(name, 14) && plain(text, 80),
            Self::Key { text } => plain(text, 80),
        }
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Title { text } | Self::Say { text } | Self::Scene { text } | Self::P { text } => {
                let _ = writeln!(out, "{text}");
            }
            Self::Term { word, text } => {
                let _ = writeln!(out, "{word}：{text}");
            }
            Self::Rows { labels, rows } => {
                for (i, row) in rows.iter().enumerate() {
                    let name = labels
                        .get(i)
                        .map_or_else(|| format!("第 {} 行", i + 1), Clone::clone);
                    let _ = writeln!(out, "{name}：{}", row.join(" "));
                }
            }
            Self::Box { id, text, note } => {
                let _ = writeln!(out, "[{id}] {text}　{note}");
            }
            Self::Arrow { from, to, label } => {
                let _ = writeln!(out, "{from} → {to}　{label}");
            }
            Self::Vs { left, right, text } => {
                let _ = writeln!(out, "{left} ｜ {right}　{text}");
            }
            Self::Item { name, text } => {
                let _ = writeln!(out, "· {name}　{text}");
            }
            Self::Key { text } => {
                let _ = writeln!(out, "结论：{text}");
            }
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(in crate::app::logic_canvas) struct Script {
    pub(super) lines: Vec<Line>,
}

impl Script {
    pub(in crate::app::logic_canvas) fn title(&self) -> &str {
        self.lines
            .iter()
            .find_map(|l| match l {
                Line::Title { text } => Some(text.as_str()),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub(in crate::app::logic_canvas) fn say(&self) -> &str {
        self.lines
            .iter()
            .find_map(|l| match l {
                Line::Say { text } => Some(text.as_str()),
                _ => None,
            })
            .unwrap_or_default()
    }

    // 每一幕的起止下标。结论行之前的内容都算最后一幕。
    pub(in crate::app::logic_canvas) fn scenes(&self) -> Vec<(usize, usize)> {
        let starts: Vec<usize> = self
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| matches!(l, Line::Scene { .. }))
            .map(|(i, _)| i)
            .collect();
        let end = self
            .lines
            .iter()
            .position(|l| matches!(l, Line::Key { .. }))
            .unwrap_or(self.lines.len());
        starts
            .iter()
            .enumerate()
            .map(|(n, &start)| (start, starts.get(n + 1).copied().unwrap_or(end).min(end)))
            .filter(|(start, stop)| start < stop)
            .collect()
    }

    pub(in crate::app::logic_canvas) fn scene_title(&self, scene: usize) -> &str {
        self.scenes()
            .get(scene)
            .and_then(|&(start, _)| self.lines.get(start))
            .and_then(|l| match l {
                Line::Scene { text } => Some(text.as_str()),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub(in crate::app::logic_canvas) fn scene_text(&self, scene: usize) -> String {
        let Some(&(start, stop)) = self.scenes().get(scene) else {
            return String::new();
        };
        let mut out = format!("【{}】", self.scene_title(scene));
        for line in &self.lines[start + 1..stop] {
            out.push('\n');
            line.write(&mut out);
        }
        out
    }

    // 一份完整讲解至少要有标题、直答、三幕和结论。
    pub(in crate::app::logic_canvas) fn complete(&self) -> bool {
        !self.title().is_empty()
            && !self.say().is_empty()
            && self.scenes().len() >= 3
            && self.lines.iter().any(|l| matches!(l, Line::Key { .. }))
    }

    // 导出用的 Markdown：标题、直答、每一幕的图和讲解、结论。
    // 图里的对象和箭头写成能读的句子，不出现内部编号。
    pub(in crate::app::logic_canvas) fn markdown(&self) -> String {
        use super::markdown::{inline, plain};
        let mut out = String::new();
        if !self.title().is_empty() {
            let _ = writeln!(out, "##### {}\n", inline(self.title()));
        }
        if !self.say().is_empty() {
            let _ = writeln!(out, "{}\n", plain(self.say()));
        }
        for (start, stop) in self.scenes() {
            let _ = writeln!(out, "###### {}\n", inline(self.scene_title_by_index(start)));
            let mut names: Vec<(&str, &str)> = Vec::new();
            for line in &self.lines[start + 1..stop] {
                match line {
                    Line::Box { id, text, note } => {
                        names.push((id.as_str(), text.as_str()));
                        if note.is_empty() {
                            let _ = writeln!(out, "- **{}**", inline(text));
                        } else {
                            let _ = writeln!(out, "- **{}**　{}", inline(text), plain(note));
                        }
                    }
                    Line::Arrow { from, to, label } => {
                        fn find<'a>(names: &[(&'a str, &'a str)], id: &'a str) -> &'a str {
                            names
                                .iter()
                                .find(|(other, _)| *other == id)
                                .map_or(id, |(_, text)| *text)
                        }
                        let _ = writeln!(
                            out,
                            "- {} → {}　{}",
                            inline(find(&names, from)),
                            inline(find(&names, to)),
                            plain(label)
                        );
                    }
                    Line::P { text } => {
                        let _ = writeln!(out, "\n{}\n", plain(text));
                    }
                    Line::Term { word, text } => {
                        let _ = writeln!(out, "\n**{}**　{}\n", inline(word), plain(text));
                    }
                    Line::Rows { labels, rows } => {
                        let cols = rows.first().map_or(0, Vec::len);
                        let head = (0..cols)
                            .map(|_| "---")
                            .collect::<Vec<_>>()
                            .join(" | ");
                        let _ = writeln!(out, "| | {head} |");
                        for (i, row) in rows.iter().enumerate() {
                            let name = labels.get(i).map_or("", String::as_str);
                            let cells = row
                                .iter()
                                .map(|cell| inline(cell))
                                .collect::<Vec<_>>()
                                .join(" | ");
                            let _ = writeln!(out, "| {} | {cells} |", inline(name));
                        }
                        out.push('\n');
                    }
                    Line::Vs { left, right, text } => {
                        let _ = writeln!(
                            out,
                            "- **{}** ｜ **{}**　{}",
                            inline(left),
                            inline(right),
                            plain(text)
                        );
                    }
                    Line::Item { name, text } => {
                        let _ = writeln!(out, "- **{}**　{}", inline(name), plain(text));
                    }
                    Line::Title { .. }
                    | Line::Say { .. }
                    | Line::Scene { .. }
                    | Line::Key { .. } => {}
                }
            }
            out.push('\n');
        }
        if let Some(Line::Key { text }) = self
            .lines
            .iter()
            .rev()
            .find(|l| matches!(l, Line::Key { .. }))
        {
            let _ = writeln!(out, "> **结论**　{}\n", plain(text));
        }
        out.trim().to_owned()
    }

    fn scene_title_by_index(&self, start: usize) -> &str {
        self.lines
            .get(start)
            .and_then(|l| match l {
                Line::Scene { text } => Some(text.as_str()),
                _ => None,
            })
            .unwrap_or_default()
    }

    // 追问和引用用的纯文本全文。
    pub(in crate::app::logic_canvas) fn outline(&self) -> String {
        let mut out = String::new();
        if !self.title().is_empty() {
            let _ = writeln!(out, "{}", self.title());
        }
        if !self.say().is_empty() {
            let _ = writeln!(out, "{}", self.say());
        }
        for scene in 0..self.scenes().len() {
            let _ = writeln!(out, "\n{}", self.scene_text(scene));
        }
        if let Some(Line::Key { text }) = self
            .lines
            .iter()
            .rev()
            .find(|l| matches!(l, Line::Key { .. }))
        {
            let _ = writeln!(out, "\n结论：{text}");
        }
        out.trim().to_owned()
    }
}

// 把模型输出切成一行一个指令。未写完的一行留在缓冲里等后续片段。
#[derive(Default)]
pub(super) struct ScriptStream {
    pending: String,
    closed: bool,
}

impl ScriptStream {
    pub(in crate::app::logic_canvas) fn push(&mut self, delta: &str, mut emit: impl FnMut(Line)) -> bool {
        if self.closed {
            return false;
        }
        if self.pending.len() + delta.len() > 200_000 {
            self.closed = true;
            return false;
        }
        self.pending.push_str(delta);
        let mut progressed = false;
        loop {
            let Some(start) = self.pending.find('{') else {
                self.pending.clear();
                return progressed;
            };
            if start > 0 {
                self.pending.drain(..start);
            }
            // 由 JSON 解码器确定对象边界，字符串里的引号和括号不参与切分。
            let mut entries = serde_json::Deserializer::from_str(&self.pending).into_iter::<Line>();
            match entries.next() {
                Some(Ok(line)) => {
                    let end = entries.byte_offset();
                    self.pending.drain(..end);
                    if line.sound() {
                        emit(line);
                        progressed = true;
                    }
                }
                Some(Err(error)) if error.is_eof() => return progressed,
                _ => {
                    // 这一行写坏了：跳到下一个换行再看，没有换行就等后续片段。
                    match self.pending.find('\n') {
                        Some(end) => {
                            self.pending.drain(..=end);
                        }
                        None if self.pending.len() > 4000 => self.pending.clear(),
                        None => return progressed,
                    }
                }
            }
        }
    }
}

#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
mod tests {
    use super::*;

    #[test]
    fn lines_are_emitted_as_soon_as_each_object_closes() {
        let mut stream = ScriptStream::default();
        let mut got = Vec::new();
        let feed = |stream: &mut ScriptStream, got: &mut Vec<Line>, text: &str| {
            stream.push(text, |line| got.push(line));
        };
        feed(&mut stream, &mut got, "[json]\n{\"t\":\"title\",\"text\":\"内网");
        assert!(got.is_empty());
        feed(
            &mut stream,
            &mut got,
            "穿透\"}\n{\"t\":\"say\",\"text\":\"让外网也能访问内网服务。\"}\n{\"t\":\"p\",\"text\":\"半行",
        );
        assert_eq!(got.len(), 2);
        assert!(matches!(&got[0], Line::Title { text } if text == "内网穿透"));
        feed(&mut stream, &mut got, "还没写完");
        assert_eq!(got.len(), 2);
        feed(&mut stream, &mut got, "。\"}\n");
        assert_eq!(got.len(), 3);
        // 写坏的一行、未知类型和带链接的一行都被丢弃，后面的行照常解析。
        feed(
            &mut stream,
            &mut got,
            "{\"t\":\"p\",\"text\":\"坏行\n{\"t\":\"html\",\"text\":\"x\"}\n{\"t\":\"p\",\"text\":\"https://example.org\"}\n{\"t\":\"key\",\"text\":\"结论。\"}\n",
        );
        assert_eq!(got.len(), 4);
        assert!(matches!(&got[3], Line::Key { .. }));
    }

    #[test]
    fn scenes_are_grouped_and_a_lesson_needs_title_answer_three_scenes_and_key() {
        let script = Script {
            lines: vec![
                Line::Title { text: "内网穿透".into() },
                Line::Say { text: "让外网也能访问内网服务。".into() },
                Line::Scene { text: "是什么".into() },
                Line::P { text: "第一句。".into() },
                Line::Scene { text: "为什么".into() },
                Line::P { text: "第二句。".into() },
                Line::Scene { text: "怎么运作".into() },
                Line::Box { id: "a".into(), text: "内网电脑".into(), note: String::new() },
                Line::Arrow { from: "a".into(), to: "b".into(), label: "主动连接".into() },
                Line::Key { text: "内网先连出去。".into() },
            ],
        };
        assert_eq!(script.scenes(), [(2, 4), (4, 6), (6, 9)]);
        assert_eq!(script.scene_title(2), "怎么运作");
        assert!(script.scene_text(2).contains("a → b　主动连接"));
        assert!(script.complete());
        assert!(script.outline().contains("结论：内网先连出去。"));
        let thin = Script { lines: script.lines[..6].to_vec() };
        assert!(!thin.complete());
    }
}
