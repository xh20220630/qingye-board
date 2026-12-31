use super::*;
use crate::app::menus::{command, described};
use std::{fs::File, io::Read, path::Path};

const SAMPLE: &[u8] = include_bytes!("../../../remote/environment_usage.py");
const MAX_BYTES: u64 = 64 * 1024;
const INVALID: &str = "报告格式无效。请导入示例生成的 JSON，仅含进程标识和变量名。";
const STALE: &str = "主机或进程快照已变化，请重新选择进程。";

#[derive(Default)]
pub(super) struct Usage {
    // 文件选择器打开期间可能切换主机或刷新，即使进程标识恰好相同也不能接收旧结果。
    marker: Arc<()>,
    names: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    version: u8,
    boot_id: String,
    pid_namespace: u64,
    pid: u32,
    start_ticks: u64,
    names: Vec<String>,
}

fn valid_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 255
        && bytes
            .next()
            .is_some_and(|b| b == b'_' || b.is_ascii_alphabetic())
        && bytes.all(|b| b == b'_' || b.is_ascii_alphanumeric())
}

fn can_identify(boot: &str, process: &Process) -> bool {
    !boot.is_empty()
        && process.context.namespace.is_some()
        && process.context.pids.first() == Some(&process.pid)
        && !process.start.is_empty()
}

impl Report {
    fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() as u64 > MAX_BYTES {
            return Err("读取报告不能超过 64 KiB");
        }
        if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
            return Err(INVALID);
        }
        let mut report: Self = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        if report.version != 1
            || report.boot_id.len() != 64
            || !report
                .boot_id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || report.pid_namespace == 0
            || !(1..=i32::MAX as u32).contains(&report.pid)
            || report.names.len() > 128
            || report.names.iter().any(|name| !valid_name(name))
        {
            return Err(INVALID);
        }
        report.names.sort_unstable();
        if report.names.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(INVALID);
        }
        Ok(report)
    }

    fn load(path: &Path) -> Result<Self, &'static str> {
        if !path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        {
            return Err("请选择本机的 .json 文件");
        }
        let unreadable = "无法读取此文件，请选择本机的普通 JSON 文件。";
        #[cfg(windows)]
        {
            use std::path::{Component, Prefix};
            if !matches!(path.components().next(), Some(Component::Prefix(p))
                if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
            {
                return Err(unreadable);
            }
        }
        if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
            return Err(unreadable);
        }
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|_| unreadable)?;
        Self::parse(&bytes)
    }

    fn check(self, boot: &str, process: &Process) -> Result<Vec<String>, &'static str> {
        let pids = &process.context.pids;
        if !can_identify(boot, process) {
            return Err("快照缺少主机或进程身份信息，请核对权限并重新扫描。");
        }
        if self.boot_id != boot
            || Some(self.pid_namespace) != process.context.namespace
            || pids.last() != Some(&self.pid)
            || self.start_ticks.to_string() != process.start
        {
            return Err("报告与所选进程的主机、PID 命名空间、PID 或启动时刻不符。");
        }
        Ok(self.names)
    }
}

impl Environment {
    fn usage_target(
        &mut self,
        index: usize,
        marker: &Arc<()>,
    ) -> Result<&mut Process, &'static str> {
        if self.stale || self.running.is_some() || self.selected != Some(Target::Process(index)) {
            return Err(STALE);
        }
        self.data
            .processes
            .get_mut(index)
            .filter(|p| Arc::ptr_eq(&p.usage.marker, marker))
            .ok_or(STALE)
    }
}

impl GxboardApp {
    fn import_usage(&self, index: usize, marker: Arc<()>, cx: &mut Context<Self>) {
        self.open_file(cx, move |_, path, cx| {
            let job = cx.background_spawn(async move { Report::load(&path) });
            cx.spawn(async move |this, cx| {
                let report = job.await;
                let _ = this.update(cx, |app, cx| {
                    let env = &mut app.features.ops.detail.environment;
                    let boot = env.data.boot_id.clone();
                    let result = env.usage_target(index, &marker).and_then(|process| {
                        process.usage.names = Some(report?.check(&boot, process)?);
                        process.usage.marker = Arc::new(());
                        Ok(())
                    });
                    app.set_toast(result.err().unwrap_or("已载入应用自报的读取记录"), cx);
                });
            })
            .detach();
        });
    }

    pub(super) fn usage(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let env = &self.features.ops.detail.environment;
        let process = &env.data.processes[index];
        let marker = process.usage.marker.clone();
        let owner = cx.weak_entity();
        let names = process.usage.names.as_ref();
        let loaded = names.is_some();
        let identified = can_identify(&env.data.boot_id, process);
        let blocked = env.running.is_some() || env.stale;
        let menu = crate::ui::action_button("env-usage", "file-text", "应用读取记录", false)
            .child(crate::app::kit_icon("chevron-down", 14., fg_muted()))
            .dropdown_menu(move |menu, _, _| {
                let import = marker.clone();
                let clear = marker.clone();
                menu.accessibility_label("应用读取记录")
                    .min_w(px(272.))
                    .item(described(
                        &owner,
                        "download",
                        "导出 Python 接入示例",
                        "应用主动调用，仅记录读取到的变量名",
                        |app, cx| app.save_file("environment_usage.py", SAMPLE.to_vec(), cx),
                    ))
                    .item(
                        described(
                            &owner,
                            "upload",
                            "导入本机 JSON 报告",
                            if blocked {
                                "请等待当前采集完成或重新扫描"
                            } else if !identified {
                                "快照缺少身份信息，请核对权限并重新扫描"
                            } else {
                                "核对进程身份，最多 128 项、64 KiB"
                            },
                            move |app, cx| app.import_usage(index, import.clone(), cx),
                        )
                        .disabled(blocked || !identified),
                    )
                    .when(loaded, |menu| {
                        menu.separator().item(
                            command(&owner, "x", "清除本次读取记录", move |app, _| {
                                if let Ok(process) = app
                                    .features
                                    .ops
                                    .detail
                                    .environment
                                    .usage_target(index, &clear)
                                {
                                    process.usage = Usage::default();
                                }
                            })
                            .disabled(blocked),
                        )
                    })
            });
        div()
            .my_2()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(menu)
                    .when_some(names, |s, names| {
                        s.child(caption(format!("应用自报 · {} 项", names.len())))
                    }),
            )
            .child(caption(if loaded {
                "仅代表应用自报。未列出不代表未读取，刷新后清除。"
            } else {
                "可导入应用自报的变量名。启动时携带不代表读取过。"
            }))
            .when_some(names.filter(|names| !names.is_empty()), |s, names| {
                s.child(
                    div()
                        .id("env-usage-list")
                        .max_h(px(164.))
                        .overflow_y_scroll()
                        .children(names.iter().enumerate().map(|(i, key)| {
                            let startup = match &process.links {
                                Some(vars) if vars.contains_key(key) => "启动时携带",
                                Some(_) => "启动快照未见",
                                None => "启动环境不可读",
                            };
                            let label = key.clone();
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .py_1()
                                .child(
                                    cell(key.clone())
                                        .font_family(MONO)
                                        .id(("env-usage-name", i))
                                        .tooltip(move |window, cx| {
                                            gpui_component::tooltip::Tooltip::new(label.clone())
                                                .build(window, cx)
                                        }),
                                )
                                .child(caption(startup))
                        })),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Environment, MAX_BYTES, Process, Report, Target};
    use serde_json::{Value, json};

    fn process() -> Process {
        serde_json::from_value(json!({
            "pid": 2048, "start": "9876", "name": "api", "user": "test",
            "links": null, "context": {"namespace": 4007, "pids": [2048, 17, 1]}
        }))
        .unwrap()
    }

    fn report() -> Value {
        json!({
            "version": 1, "boot_id": "a".repeat(64), "pid_namespace": 4007,
            "pid": 1, "start_ticks": 9876, "names": ["TZ", "LANG"]
        })
    }

    fn read(data: Value) -> Result<Report, &'static str> {
        Report::parse(&serde_json::to_vec(&data).unwrap())
    }

    #[test]
    fn usage_requires_the_same_boot_namespace_inner_pid_and_start_ticks() {
        let p = process();
        let boot = "a".repeat(64);
        assert_eq!(
            read(report()).unwrap().check(&boot, &p).unwrap(),
            ["LANG", "TZ"]
        );
        for (key, value) in [
            ("boot_id", json!("b".repeat(64))),
            ("pid_namespace", json!(4008)),
            ("pid", json!(2048)),
            ("start_ticks", json!(9877)),
        ] {
            let mut data = report();
            data[key] = value;
            assert!(read(data).unwrap().check(&boot, &p).is_err());
        }
        let mut p = process();
        p.context.pids.clear();
        assert!(read(report()).unwrap().check(&boot, &p).is_err());
        p.context.pids = vec![1];
        p.pid = 1;
        assert!(read(report()).unwrap().check(&boot, &p).is_ok());
        p.context.namespace = None;
        assert!(read(report()).unwrap().check(&boot, &p).is_err());
    }

    #[test]
    fn usage_rejects_extra_fields_values_and_invalid_or_unbounded_names() {
        for (field, value) in [
            ("version", json!(2)),
            ("environment", json!({"LANG":"private"})),
            ("names", json!(["KEY=private"])),
            ("names", json!([{"key":"LANG", "value":"private"}])),
            ("names", json!(["A", "A"])),
            ("names", json!(["A".repeat(256)])),
            ("names", json!(["1VAR"])),
            (
                "names",
                json!((0..129).map(|i| format!("VAR_{i}")).collect::<Vec<_>>()),
            ),
        ] {
            let mut data = report();
            data[field] = value;
            assert!(read(data).is_err());
        }
        assert!(Report::parse(&vec![b' '; MAX_BYTES as usize + 1]).is_err());
        assert!(Report::parse(br#"{"version":1,"version":1}"#).is_err());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        std::fs::write(&path, report().to_string()).unwrap();
        assert!(Report::load(&path).is_ok());
        std::fs::write(&path, vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert!(Report::load(&path).is_err());
    }

    #[test]
    fn a_refreshed_process_cannot_receive_a_previous_file_selection() {
        let mut env = Environment::default();
        env.selected = Some(Target::Process(0));
        env.data.processes.push(process());
        let marker = env.data.processes[0].usage.marker.clone();
        assert!(env.usage_target(0, &marker).is_ok());
        env.data.processes[0] = process();
        assert!(env.usage_target(0, &marker).is_err());
        assert!(env.data.processes[0].usage.names.is_none());
    }
}
