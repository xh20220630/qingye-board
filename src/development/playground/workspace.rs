//! 工作区示例只使用本地样本，切换和搜索都不会建立网络连接。
use super::*;
use crate::ui::workspace as ws;

const SERVERS: [(&str, &str, bool); 3] = [
    ("青野工作室", "studio.local", true),
    ("预发布环境", "staging.local", false),
    ("备份节点", "backup.local", true),
];

pub(super) struct Sample {
    mode: usize,
    current: usize,
    search: Entity<InputState>,
    _search: Subscription,
}

impl Sample {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("搜索名称或主机"));
        let subscription = window.subscribe(&search, cx, |_, ev: &InputEvent, w, _| {
            if matches!(ev, InputEvent::Change) {
                w.refresh()
            }
        });
        Self {
            mode: 0,
            current: 0,
            search,
            _search: subscription,
        }
    }

    fn servers(&self, compact: bool, cx: &mut Context<Playground>) -> Div {
        let empty = self.mode == 1;
        let query = self.search.read(cx).value().trim().to_lowercase();
        let visible = SERVERS.iter().enumerate().filter(|(_, (name, host, _))| {
            !empty && format!("{name} {host}").to_lowercase().contains(&query)
        });
        // 筛选暂时隐藏当前连接时，先预览首项。清空查询仍可回到原来的连接。
        let selected = visible
            .clone()
            .map(|(i, _)| i)
            .find(|i| *i == self.current)
            .or_else(|| visible.clone().next().map(|(i, _)| i));
        let mut items = stack()
            .id("sample-list")
            .flex_1()
            .overflow_y_scroll()
            .gap(px(3.));
        for (i, &(name, host, _)) in visible {
            items = items.child(
                ws::item(("sample-server", i), selected == Some(i))
                    .py(px(9.))
                    .child(
                        stack().gap(px(3.)).child(name).child(
                            div()
                                .text_size(px(12.))
                                .text_color(fg_muted())
                                .truncate()
                                .child(host),
                        ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sample.current = i;
                        cx.notify()
                    })),
            );
        }
        let rail = ws::rail(if compact { 192. } else { 242. })
            .child(
                ws::heading("server", "服务器").child(
                    mini("sample-add", "plus", "新建服务器连接")
                        .on_click(|_, w, cx| show_dialog(w, cx)),
                ),
            )
            .when(!empty, |s| {
                s.child(form::Field::new(&self.search, "搜索服务器").kind(form::Kind::Search))
            })
            .child(items);
        let detail = if let Some(index) = selected {
            let (name, host, online) = SERVERS[index];
            let status = if online {
                ws::status("已连接", success_text_color(), true)
            } else {
                ws::status("连接超时", warning_text(), false)
            };
            ws::document()
                .child(
                    ws::toolbar()
                        .child(div().flex_1().min_w_0().truncate().child(name))
                        .child(status),
                )
                .child(
                    stack()
                        .p(px(18.))
                        .gap(px(10.))
                        .child(form::label("SSH 命令"))
                        .child(ws::code_block().child(format!("ssh {host}"))),
                )
        } else if empty {
            ws::document().child(
                ws::empty(
                    &ui::art::STATION,
                    "暂无服务器",
                    "新建连接后，可在这里浏览远程文件。",
                )
                .flex_1()
                .child(
                    ui::action_button("sample-new", "plus", "新建服务器连接", true)
                        .on_click(|_, w, cx| show_dialog(w, cx)),
                ),
            )
        } else {
            ws::document().child(
                ws::empty(
                    &ui::art::FOLDER,
                    "没有匹配的服务器",
                    "请尝试其他名称或主机地址。",
                )
                .flex_1()
                .child(
                    ui::action_button("sample-clear", "x", "清空搜索", false).on_click(
                        cx.listener(|this, _, w, cx| {
                            this.sample
                                .search
                                .update(cx, |s, cx| s.set_value("", w, cx));
                            cx.notify()
                        }),
                    ),
                ),
            )
        };
        ws::split(true).child(rail).child(detail)
    }
}

impl Playground {
    pub(super) fn workspace(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let sample = &self.sample;
        let compact = window.viewport_size().width.as_f32() < 910.;
        let tabs = text_tabs("sample-pages", sample.mode, &["服务器", "空状态"]).on_click(
            cx.listener(|this, i: &usize, _, cx| {
                this.sample.mode = *i;
                cx.notify()
            }),
        );
        stack()
            .size_full()
            .child(ws::header().child(tabs))
            .child(sample.servers(compact, cx).with_animation(
                ("sample-enter", sample.mode),
                ui::ease(ui::motion::REVEAL, ui::motion::enabled(window, cx)),
                |s, v| s.opacity(0.65 + 0.35 * v),
            ))
            .into_any_element()
    }
}
