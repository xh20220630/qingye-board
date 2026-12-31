use super::*;
use gpui_component::{Disableable, tooltip::Tooltip};
use std::time::Instant;

const LIMIT: usize = 65_536;
const INVALID: &str = "输出不完整或格式不符，请在空闲提示符重新采样";
const OVERSIZE: &str = "名称总长超过 64 KB 或多于 2,048 项，未更新快照";

#[derive(Clone)]
struct Snapshot {
    names: Arc<Vec<String>>,
    time: String,
}

#[derive(Default)]
pub(super) struct Sample {
    pending: Option<Probe>,
    snapshot: Option<Snapshot>,
    error: Option<&'static str>,
}

struct Probe {
    started: Instant,
    begin: String,
    end: String,
    offset: usize,
    reading: bool,
    escape: usize,
    body: String,
}

impl Sample {
    fn begin(&mut self) -> String {
        let token = uuid::Uuid::new_v4().simple().to_string();
        self.error = None;
        self.pending = Some(Probe {
            started: Instant::now(),
            begin: format!("<Q{token}>"),
            end: format!("</Q{token}>"),
            offset: 0,
            reading: false,
            escape: 0,
            body: String::new(),
        });
        // 命令回显不含完整边界。隔离模式禁用用户启动配置，-B 禁止写入字节码。
        format!(
            r#"python3 -ISB -c 'import os,re;t="{token}";s=",".join(sorted(k for k in os.environ if re.fullmatch("[A-Za-z_][A-Za-z0-9_]*",k)));print("<Q"+t+">"+str(len(s))+":"+s[:{LIMIT}]+"</Q"+t+">")'"#
        )
    }

    pub(super) fn cancel(&mut self) {
        self.pending = None;
    }

    pub(super) fn expire(&mut self) -> bool {
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.started.elapsed() >= Duration::from_secs(90))
        {
            self.cancel();
            self.error = Some("未在 90 秒内收到结果，请检查此会话的 Python 3 或重新复制命令");
            return true;
        }
        false
    }

    pub(super) fn observe(&mut self, bytes: &[u8]) {
        if self.expire() {
            return;
        }
        let Some(probe) = &mut self.pending else {
            return;
        };
        if let Some(result) = bytes.iter().find_map(|&b| probe.push(b)) {
            self.cancel();
            match result {
                Ok(names) => {
                    self.snapshot = Some(Snapshot {
                        names: Arc::new(names),
                        time: chrono::Local::now().format("%m-%d %H:%M:%S").to_string(),
                    })
                }
                Err(error) => self.error = Some(error),
            }
        }
    }
}

impl Probe {
    // 标记以外的输出只比较前缀，不保存命令行、提示符或其他终端内容。
    fn push(&mut self, byte: u8) -> Option<Result<Vec<String>, &'static str>> {
        match byte {
            b'\r' | b'\n' => return None,
            b'=' if self.reading => return Some(Err(INVALID)),
            0x1b => {
                self.escape = 1;
                return None;
            }
            _ if self.escape == 1 => {
                if self.reading && byte != b'[' {
                    return Some(Err(INVALID));
                }
                self.escape = if byte == b'[' { 2 } else { 0 };
                return None;
            }
            _ if self.escape >= 2 => {
                self.escape = if self.escape < 48 && (0x20..=0x3f).contains(&byte) {
                    self.escape + 1
                } else {
                    0
                };
                return None;
            }
            _ => {}
        }
        if !self.reading {
            if byte == self.begin.as_bytes()[self.offset] {
                self.offset += 1;
                if self.offset == self.begin.len() {
                    self.reading = true;
                    self.offset = 0;
                }
            } else {
                self.offset = usize::from(byte == b'<');
            }
            return None;
        }
        if self.offset > 0 || byte == b'<' {
            if byte != self.end.as_bytes()[self.offset] {
                return Some(Err(INVALID));
            }
            self.offset += 1;
            return (self.offset == self.end.len()).then(|| self.finish());
        }
        if !byte.is_ascii_alphanumeric() && !matches!(byte, b'_' | b',' | b':') {
            return Some(Err(INVALID));
        }
        if self.body.len() >= LIMIT + 16 {
            return Some(Err(OVERSIZE));
        }
        self.body.push(char::from(byte));
        None
    }

    fn finish(&self) -> Result<Vec<String>, &'static str> {
        let (size, names) = self.body.split_once(':').ok_or(INVALID)?;
        let size = size.parse::<usize>().map_err(|_| INVALID)?;
        if size > LIMIT {
            return Err(OVERSIZE);
        }
        if size != names.len() {
            return Err(INVALID);
        }
        let mut result = Vec::new();
        if !names.is_empty() {
            for name in names.split(',') {
                if result.len() >= 2048 {
                    return Err(OVERSIZE);
                }
                if name.is_empty()
                    || name.as_bytes()[0].is_ascii_digit()
                    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    || result
                        .last()
                        .is_some_and(|last: &String| last.as_str() >= name)
                {
                    return Err(INVALID);
                }
                result.push(name.to_owned());
            }
        }
        Ok(result)
    }
}

impl Sessions {
    pub(super) fn hide_exports(&mut self) {
        if self.exports_open
            && let Some(session) = self.items.get(self.active())
            && let Ok(mut sample) = session.exports.lock()
        {
            sample.cancel();
        }
        self.exports_open = false;
    }
}

impl GxboardApp {
    fn export_target(&self, target: &Arc<Mutex<Sample>>) -> bool {
        let t = &self.features.studio.terminal;
        self.terminal_visible()
            && t.items
                .get(t.active())
                .is_some_and(|s| Arc::ptr_eq(&s.exports, target))
    }

    pub(super) fn open_exports(&mut self, target: &Arc<Mutex<Sample>>, cx: &mut Context<Self>) {
        if !self.export_target(target) {
            self.set_toast("会话已切换，请重新选择", cx);
            return;
        }
        let t = &mut self.features.studio.terminal;
        if t.pending_paste.is_some() {
            self.set_toast("请先处理待确认的粘贴内容", cx);
            return;
        }
        t.searching = false;
        t.closing = false;
        t.exports_open = true;
        self.features.forms.terminal_exports_search.clear();
        self.features.studio.refocus = true;
        cx.notify();
    }

    pub(super) fn close_exports(&mut self, cx: &mut Context<Self>) {
        self.features.studio.terminal.hide_exports();
        self.features.studio.refocus = true;
        cx.notify();
    }

    fn request_exports(&mut self, target: &Arc<Mutex<Sample>>, cx: &mut Context<Self>) {
        let t = &self.features.studio.terminal;
        if !self.export_target(target)
            || !t.exports_open
            || t.items[t.active()].done
            || t.pending_paste.is_some()
        {
            return;
        }
        if let Ok(mut sample) = target.lock() {
            if sample.pending.is_some() {
                sample.cancel();
            } else {
                cx.write_to_clipboard(ClipboardItem::new_string(sample.begin()));
                self.features.studio.refocus = true;
            }
            cx.notify();
        }
    }

    pub(super) fn export_panel(
        &self,
        session: &Session,
        stacked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::ui::mini;
        let target = session.exports.clone();
        let Ok(sample) = target.lock() else {
            return div().child("无法读取此会话的采样状态").into_any_element();
        };
        let pending = sample.pending.is_some();
        let error = sample.error;
        let snapshot = sample.snapshot.clone();
        drop(sample);
        let account = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| Some(&p.id) == self.features.ops.selected_ssh.as_ref())
            .map(|p| {
                if p.username.is_empty() {
                    p.address()
                } else {
                    format!("{}@{}", p.username, p.address())
                }
            })
            .unwrap_or_default();
        let target_for_action = target.clone();
        let (icon, label) = if pending {
            ("circle-stop", "取消等待")
        } else if snapshot.is_some() {
            ("copy", "复制新命令")
        } else {
            ("copy", "复制采样命令")
        };
        let status = if session.done {
            Some(("会话已结束，无法再次采样", warning_text()))
        } else if pending {
            Some((
                "命令已复制。90 秒内在此会话的空闲提示符粘贴并按回车。",
                warning_text(),
            ))
        } else if let Some(reason) = error {
            Some((reason, danger_text()))
        } else if snapshot.is_none() {
            Some((
                "需要 POSIX Shell 和 Python 3。复制后在此会话的空闲提示符粘贴并按回车。只显示已导出的标准变量名，不含变量值和未导出的局部变量。",
                fg_secondary(),
            ))
        } else {
            None
        };
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_none()
            .min_h_0()
            .min_w_0()
            .bg(surface_color())
            .text_color(fg_color())
            .border_color(border_soft())
            .when(stacked, |s| {
                s.border_t_1().h(px(224.)).max_h(relative(0.55))
            })
            .when(!stacked, |s| s.border_l_1().w(px(346.)))
            .child(
                ws::toolbar()
                    .h(px(42.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(WEIGHT_SEMIBOLD)
                            .child(format!("{} · 导出变量", session.name)),
                    )
                    .child(
                        self.icon_action(
                            "shell-sample",
                            icon,
                            label,
                            !pending,
                            cx,
                            move |app, cx| {
                                app.request_exports(&target_for_action, cx);
                            },
                        )
                        .disabled(
                            session.done || self.features.studio.terminal.pending_paste.is_some(),
                        ),
                    )
                    .child(
                        mini("shell-hide-exports", "x", "关闭面板并取消等待")
                            .on_click(cx.listener(|app, _, _, cx| app.close_exports(cx))),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .py_1()
                    .min_w_0()
                    .truncate()
                    .text_color(fg_muted())
                    .text_size(px(12.))
                    .child(format!("SSH 连接 · {account}")),
            )
            .when_some(status, |s, (text, color)| {
                s.child(
                    div()
                        .px_3()
                        .py_1()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(color)
                        .child(text),
                )
            });
        if let Some(snapshot) = snapshot {
            let query = self
                .features
                .forms
                .terminal_exports_search
                .trim()
                .to_ascii_lowercase();
            let names = snapshot.names;
            let matches = names
                .iter()
                .enumerate()
                .filter_map(|(i, name)| {
                    (query.is_empty() || name.to_ascii_lowercase().contains(&query)).then_some(i)
                })
                .collect::<Vec<_>>();
            let count = matches.len();
            let total = names.len();
            let stamp = if status.is_some() { "上次" } else { "采于" };
            panel = panel.child(
                ws::toolbar()
                    .h(px(40.))
                    .child(div().flex_1().min_w_0().child(self.input_box(
                        state::InputId::TerminalExportsSearch,
                        "搜索变量名",
                        cx,
                    )))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(fg_muted())
                            .child(format!("{count}/{total} · {stamp} {}", snapshot.time)),
                    ),
            );
            if count == 0 {
                panel = panel.child(div().p_3().text_color(fg_muted()).child(if total == 0 {
                    "未返回符合格式的导出变量名"
                } else {
                    "没有匹配的变量名"
                }));
            } else {
                panel = panel.child(
                    uniform_list(
                        "shell-export-list",
                        count,
                        cx.processor(move |_, range: Range<usize>, _, cx| {
                            range
                                .map(|i| {
                                    let name = names[matches[i]].clone();
                                    let copy = name.clone();
                                    let target = target.clone();
                                    ws::item(("shell-export", i), false)
                                        .h(px(32.))
                                        .child(
                                            div()
                                                .font_family(MONO)
                                                .min_w_0()
                                                .flex_1()
                                                .truncate()
                                                .child(name.clone()),
                                        )
                                        .child(
                                            mini(("shell-copy-key", i), "copy", "复制变量名")
                                                .on_click(cx.listener(move |app, _, _, cx| {
                                                    cx.stop_propagation();
                                                    cx.write_to_clipboard(
                                                        ClipboardItem::new_string(copy.clone()),
                                                    );
                                                    app.set_toast("已复制变量名", cx);
                                                })),
                                        )
                                        .child(kit_icon("arrow-up-right", 15., fg_muted()))
                                        .tooltip(|window, cx| {
                                            Tooltip::new("在主机环境页搜索此名称（新 SSH 会话）")
                                                .build(window, cx)
                                        })
                                        .on_click(cx.listener(move |app, _, _, cx| {
                                            if app.export_target(&target) {
                                                app.show_host_variable(&name, cx);
                                            }
                                        }))
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .flex_1()
                    .min_h_0()
                    .w_full(),
                );
            }
        }
        panel.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, INVALID, LIMIT, OVERSIZE, Sample};

    fn frame(sample: &Sample, names: &str) -> String {
        let p = sample.pending.as_ref().unwrap();
        format!("{}{}:{}{}", p.begin, names.len(), names, p.end)
    }

    #[test]
    fn sampling_ignores_echo_and_requires_matching_session_boundaries() {
        let mut left = Sample::default();
        let mut right = Sample::default();
        let command = left.begin();
        right.begin();
        assert!(command.starts_with("python3 -ISB -c "));
        assert!(!command.contains(['\r', '\n']));
        assert!(!command.contains(&left.pending.as_ref().unwrap().begin));
        assert!(!command.contains("os.environ["));
        assert!(!command.contains(".items()"));
        left.observe(command.as_bytes());
        let reply = frame(&left, "A,LANG,PATH,_TMP1");
        right.observe(reply.as_bytes());
        assert!(right.snapshot.is_none() && right.pending.is_some());
        assert!(left.snapshot.is_none() && left.pending.is_some());
        let wrapped = reply.replace("LANG", "LA\r\n\x1b[32mNG\x1b[0m");
        for byte in wrapped.bytes() {
            left.observe(&[byte]);
        }
        let snapshot = left.snapshot.unwrap();
        assert_eq!(snapshot.names.as_slice(), &["A", "LANG", "PATH", "_TMP1"]);
        assert!(!snapshot.time.is_empty());
    }

    #[test]
    fn invalid_or_oversized_samples_never_replace_the_last_good_names() {
        let mut sample = Sample::default();
        sample.begin();
        sample.observe(frame(&sample, "GOOD").as_bytes());
        for bad in [
            "KEY=secret",
            "1BAD",
            "A,A",
            "B,A",
            "ABC:VALUE",
            "A,,B",
            "A B",
            "A-",
        ] {
            sample.begin();
            sample.observe(frame(&sample, bad).as_bytes());
            assert_eq!(sample.error, Some(INVALID));
            assert_eq!(
                sample.snapshot.as_ref().unwrap().names.as_slice(),
                &["GOOD"]
            );
        }
        sample.begin();
        sample.observe(frame(&sample, &"A".repeat(LIMIT + 1)).as_bytes());
        assert_eq!(sample.error, Some(OVERSIZE));
        assert!(sample.pending.is_none());
        sample.begin();
        sample.observe(
            frame(&sample, "GOOD")
                .replace("4:GOOD", "5:GOOD")
                .as_bytes(),
        );
        assert_eq!(sample.error, Some(INVALID));
    }

    #[test]
    fn cancelled_timed_out_and_incomplete_frames_cannot_be_replayed() {
        let mut sample = Sample::default();
        sample.begin();
        let old = frame(&sample, "STALE");
        sample.cancel();
        sample.begin();
        sample.observe(old.as_bytes());
        assert!(sample.snapshot.is_none());
        let late = frame(&sample, "LATE");
        sample.observe(&late.as_bytes()[..late.len() - 1]);
        assert!(sample.snapshot.is_none());
        sample.pending.as_mut().unwrap().started -= Duration::from_secs(95);
        sample.observe(&late.as_bytes()[late.len() - 1..]);
        assert!(sample.error.is_some() && sample.pending.is_none());
        sample.begin();
        sample.observe(frame(&sample, "").as_bytes());
        assert!(sample.snapshot.unwrap().names.is_empty());
    }
}
