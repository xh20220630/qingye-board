use super::*;
use gpui_component::Disableable;
use studio::mini;
#[derive(Clone)]
enum Choice {
    Command(&'static Tool),
    Ref(Resource),
    Bookmarks(Vec<Resource>),
}
impl Choice {
    fn label(&self) -> (usize, String, String) {
        match self {
            Self::Command(t) => (
                t.page,
                format!("/{}", t.name),
                format!("{} · {}", page_name(t.page), t.title),
            ),
            Self::Bookmarks(rows) => (
                5,
                format!("一起引用前 {} 条书签", rows.len()),
                "多选".into(),
            ),
            Self::Ref(r) if r.kind == "bookmark" => {
                let host = r.bookmark_data().map(|b| b.host()).unwrap_or_default();
                (r.page, r.label.clone(), host)
            }
            Self::Ref(r) => (r.page, r.label.clone(), page_name(r.page).to_owned()),
        }
    }
}
pub(super) const ICONS: [&str; KEYS.len()] = [
    "house",
    "workflow",
    "server",
    "audio-lines",
    "cast",
    "bookmark",
    "notebook-pen",
    "settings",
    "network",
    "popcorn",
    "cloud-upload",
    "rotate-ccw-clock",
    "route",
];
fn token(text: &str) -> Option<(usize, char, &str)> {
    if let Some(q) = text.strip_prefix('/')
        && !q.contains(char::is_whitespace)
        && !q.contains(['/', '\\', '.'])
    {
        return Some((0, '/', q));
    }
    let i = text.rfind('@')?;
    let q = &text[i + 1..];
    if q.contains(char::is_whitespace)
        || text[..i].split_whitespace().last().is_some_and(|v| {
            !text[..i].ends_with(char::is_whitespace) && v.contains(['/', '\\', ':'])
        })
        || text[..i].ends_with(|c: char| c.is_ascii_alphanumeric())
    {
        return None;
    }
    Some((i, '@', q))
}
impl GxboardApp {
    pub(super) fn choosing_bookmark(&self) -> bool {
        !self.features.assistant.dismissed
            && token(&self.features.forms.chat_input).is_some_and(|(_, symbol, q)| {
                symbol == '@' && bookmarks::mention_query(&q.to_lowercase()).is_some()
            })
    }
    pub(in crate::app) fn load_mention_bookmarks(&mut self, cx: &mut Context<Self>) {
        if let Some((_, '@', q)) = token(&self.features.forms.chat_input)
            && !q.is_empty()
            && self.bookmarks.load_error.is_none()
        {
            self.load_bookmarks(cx);
        }
    }

    pub(in crate::app) fn composer_changed(&mut self) {
        let a = &mut self.features.assistant;
        a.cursor = 0;
        a.dismissed = false;
        a.error.clear();
        a.menu = "";
        a.history = false;
    }
    pub(in crate::app) fn composer_focused(&self, w: &Window, cx: &App) -> bool {
        self.features.assistant.visible
            && self
                .features
                .assistant
                .composer
                .borrow()
                .as_ref()
                .and_then(|e| e.upgrade())
                .is_some_and(|e| e.focus_handle(cx).is_focused(w))
    }
    pub(in crate::app) fn composer_key(
        &mut self,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.features.assistant.voice.is_some() {
            if event.keystroke.key == "escape" {
                self.end_voice_input(cx);
                return true;
            }
            return false;
        }
        if self
            .features
            .assistant
            .composer
            .borrow()
            .as_ref()
            .and_then(|e| e.upgrade())
            .is_some_and(|e| e.read(cx).is_composing())
        {
            return false;
        }
        let key = &event.keystroke;
        if !matches!(key.key.as_str(), "escape" | "enter" | "tab" | "up" | "down") {
            return false;
        }
        if self.features.assistant.history {
            if key.key != "escape" {
                return false;
            }
            self.features.assistant.history = false;
            self.features.active_input = Some(InputId::ChatInput);
            cx.notify();
            return true;
        }
        let choices = self.choices();
        let n = choices.len();
        let a = &mut self.features.assistant;
        match key.key.as_str() {
            "escape"
                if !a.dismissed
                    && let Some((i, '@', q)) = token(&self.features.forms.chat_input)
                    && bookmarks::mention_query(&q.to_lowercase()).is_some() =>
            {
                self.features.forms.chat_input.truncate(i);
                a.dismissed = true;
            }
            "escape"
                if !a.menu.is_empty()
                    || (!a.dismissed && token(&self.features.forms.chat_input).is_some()) =>
            {
                a.menu = "";
                a.dismissed = true
            }
            "escape" => self.dismiss_assistant(),
            "up" if n > 0 => a.cursor = (a.cursor + n - 1) % n,
            "down" if n > 0 => a.cursor = (a.cursor + 1) % n,
            "enter" | "tab" if n > 0 && !key.modifiers.shift => {
                let i = a.cursor.min(n - 1);
                self.choose(choices[i].clone(), cx)
            }
            "enter" if !key.modifiers.shift => self.send_ai_message(cx),
            _ => return false,
        }
        cx.notify();
        true
    }
    fn choices(&self) -> Vec<Choice> {
        let a = &self.features.assistant;
        if a.dismissed || !a.menu.is_empty() {
            return vec![];
        }
        let Some((_, symbol, q)) = token(&self.features.forms.chat_input) else {
            return vec![];
        };
        let q = q.to_lowercase();
        let p = self.desktop.page() as usize;
        if symbol == '/' {
            let mut tools = TOOLS
                .iter()
                .filter(|t| {
                    format!(
                        "{} {} {} {}",
                        t.name,
                        t.title,
                        page_name(t.page),
                        KEYS[t.page]
                    )
                    .contains(q.strip_prefix('查').filter(|v| !v.is_empty()).unwrap_or(&q))
                })
                .collect::<Vec<_>>();
            tools.sort_by_key(|t| {
                (
                    t.name != q,
                    self.state
                        .assistant
                        .recent
                        .iter()
                        .position(|v| v == t.name)
                        .unwrap_or(10),
                    t.page != p,
                )
            });
            tools.into_iter().map(Choice::Command).collect()
        } else if let Some(query) = bookmarks::mention_query(&q) {
            let mut out = Vec::new();
            let rows = self.bookmark_choices(query);
            let together = rows.len().min(5).min(12usize.saturating_sub(a.refs.len()));
            if together > 1 && !query.is_empty() {
                out.push(Choice::Bookmarks(rows[..together].to_vec()));
            }
            out.extend(rows.into_iter().map(Choice::Ref));
            out
        } else {
            let mut out = vec![];
            if !q.is_empty() {
                out.extend(self.bookmark_choices(&q).into_iter().map(Choice::Ref));
            }
            let mut pages = (1..KEYS.len()).collect::<Vec<_>>();
            pages.sort_by_key(|n| *n != p);
            for i in pages {
                for r in self.assistant_resources(i) {
                    let mut related = vec![];
                    if r.kind == "server"
                        && self.route != crate::app::Route::LocalProjects
                        && self.features.ops.selected_ssh.as_ref() == Some(&r.id)
                    {
                        if let Some(path) = self.features.ops.browser.selected_path() {
                            related.push(r.clone().child("文件", &path))
                        }
                        related.extend(
                            self.visible_containers()
                                .iter()
                                .map(|n| r.clone().child("容器", n)),
                        )
                    }
                    for sub in related {
                        if sub.label.to_lowercase().contains(&q)
                            && !a
                                .refs
                                .iter()
                                .any(|x| x.label == sub.label && x.id == sub.id)
                        {
                            out.push(Choice::Ref(sub))
                        }
                    }
                    if format!("{} {} {} {}", r.display(), r.kind, r.id, KEYS[i])
                        .to_lowercase()
                        .contains(&q)
                        && !a.refs.contains(&r)
                    {
                        out.push(Choice::Ref(r))
                    }
                }
            }
            out.sort_by_key(|c| match c {
                Choice::Ref(r) => (r.page != p, r.page == 5, r.page == 7, !r.item.is_empty()),
                _ => Default::default(),
            });
            out
        }
    }
    fn choose(&mut self, item: Choice, cx: &mut Context<Self>) {
        let s = &mut self.features.forms.chat_input;
        match item {
            Choice::Command(t) => *s = format!("/{} ", t.name),
            Choice::Bookmarks(rows) => {
                if let Some((i, _, _)) = token(s) {
                    s.truncate(i);
                }
                self.add_bookmark_refs(rows, cx);
                return;
            }
            Choice::Ref(r) if r.kind == "bookmark" => {
                if let Some((i, _, _)) = token(s) {
                    s.truncate(i);
                }
                self.add_bookmark_refs(vec![r], cx);
                return;
            }
            Choice::Ref(r) => {
                if let Some((i, _, _)) = token(s) {
                    s.truncate(i)
                }
                if !r.item.is_empty() && matches!(s.trim(), "/logs" | "/read_file") {
                    s.push_str(&r.item)
                }
                if self.features.assistant.refs.len() < 12 {
                    self.features.assistant.refs.push(r)
                }
            }
        }
        self.features.assistant.cursor = 0;
        self.features.active_input = Some(InputId::ChatInput);
        cx.notify()
    }
    fn trigger(&mut self, symbol: char, cx: &mut Context<Self>) {
        let s = &mut self.features.forms.chat_input;
        if symbol == '/' && !s.is_empty() {
            if s.starts_with('/') && !s.contains(char::is_whitespace) {
                s.clear()
            } else {
                self.features.assistant.error =
                    "在空白输入框中输入 / 选择命令，当前草稿已保留。".into();
                cx.notify();
                return;
            }
        }
        if symbol == '@' && !s.is_empty() && !s.ends_with(char::is_whitespace) {
            s.push(' ')
        }
        s.push(symbol);
        self.composer_changed();
        self.features.active_input = Some(InputId::ChatInput);
        cx.notify()
    }
    fn bookmark_menu(&mut self, cx: &mut Context<Self>) {
        let text = &mut self.features.forms.chat_input;
        if let Some((i, '@', _)) = token(text) {
            text.truncate(i);
        }
        if !text.is_empty() && !text.ends_with(char::is_whitespace) {
            text.push(' ');
        }
        text.push_str("@书签:");
        self.composer_changed();
        self.features.active_input = Some(InputId::ChatInput);
        self.load_bookmarks(cx);
        cx.notify();
    }

    fn suggestions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = &self.features.assistant;
        if a.dismissed || !a.menu.is_empty() {
            return None;
        }
        let (_, sym, term) = token(&self.features.forms.chat_input)?;
        let bookmark_mode = sym == '@' && bookmarks::mention_query(&term.to_lowercase()).is_some();
        let choices = self.choices();
        let n = choices.len();
        let start = a.cursor.saturating_sub(4);
        let mut list = div()
            .id("ai-options")
            .debug_selector(|| "ai-options".into())
            .flex()
            .flex_col()
            .w_full()
            .max_h(px(208.))
            .overflow_y_scroll()
            .gap(px(2.))
            .p(px(5.))
            .child(
                div()
                    .px(px(9.))
                    .py(px(5.))
                    .text_size(px(11.))
                    .text_color(fg_muted())
                    .child(if bookmark_mode {
                        if let Some(error) = self.bookmarks.load_error {
                            error.to_string()
                        } else if self.bookmarks.entries.is_none() {
                            "正在读取青野书签…".into()
                        } else if n == 0 {
                            "没有可选书签 · 试试标题、目录或域名".into()
                        } else {
                            "青野书签 · 继续输入关键词，如「设计」 · Enter 引用".into()
                        }
                    } else if n == 0 {
                        "未找到匹配项 · Esc 收起".into()
                    } else {
                        format!(
                            "{}  ·  {}    ↑ ↓ 选择    Enter 插入",
                            if sym == '/' {
                                "内置命令"
                            } else {
                                "添加上下文"
                            },
                            n
                        )
                    }),
            );
        for (i, c) in choices.into_iter().enumerate().skip(start) {
            let (p, label, help) = c.label();
            let icon = if matches!(&c, Choice::Bookmarks(_))
                || matches!(&c,Choice::Ref(r) if r.kind=="bookmark")
            {
                "bookmark"
            } else {
                ICONS[p]
            };
            list = list.child(
                // 与全局命令面板保持同一选中反馈，单行高度不变，避免键盘选中项超出建议窗口。
                ws::item(format!("ai-item-{i}"), i == a.cursor)
                    .h(px(32.))
                    .text_size(px(13.))
                    .child(kit_icon(icon, 14., fg_secondary()))
                    .child(div().flex_1().truncate().child(label))
                    .child(
                        div()
                            .max_w(px(145.))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(fg_muted())
                            .child(help),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| app.choose(c.clone(), cx))),
            )
        }
        Some(list.into_any_element())
    }
    pub(super) fn composer_sheet(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = &self.features.assistant;
        if a.history || a.voice.is_some() {
            return None;
        }
        let sheet = ui::floating_surface().min_h_0().overflow_hidden();
        match a.menu {
            "voice" => Some(self.voice_intro(cx).into_any_element()),
            "permissions" => Some(
                sheet
                    .p(px(9.))
                    .child(
                        ui::col()
                            .id("agent-permissions")
                            .min_h_0()
                            .max_h(px(240.))
                            .overflow_y_scroll()
                            .child(self.mode_picker(cx)),
                    )
                    .into_any_element(),
            ),
            "tools" => {
                let tools = ui::row()
                    .flex_wrap()
                    .gap(px(5.))
                    .child(
                        mini("at-res", "at-sign", "添加上下文")
                            .w(px(78.))
                            .gap_1()
                            .child("引用")
                            .on_click(cx.listener(|app, _, _, cx| app.trigger('@', cx))),
                    )
                    .child(
                        mini("bookmark-res", "bookmark", "引用青野书签")
                            .w(px(78.))
                            .gap_1()
                            .child("书签")
                            .on_click(cx.listener(|app, _, _, cx| app.bookmark_menu(cx))),
                    )
                    .child(
                        mini("slash-cmd", "slash", "内置命令")
                            .w(px(78.))
                            .gap_1()
                            .child("命令")
                            .on_click(cx.listener(|app, _, _, cx| app.trigger('/', cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        mini("ai-create", "square-pen", "新建对话，保留待发送内容")
                            .disabled(a.task.is_some())
                            .on_click(cx.listener(|app, _, _, cx| app.change_chat(None, cx))),
                    )
                    .child(
                        mini("ai-archive", "rotate-ccw-clock", "历史对话")
                            .disabled(a.task.is_some())
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.features.assistant.menu = "";
                                app.features.assistant.history = true;
                                app.features.active_input = Some(InputId::ChatInput);
                                cx.notify();
                            })),
                    )
                    .child(
                        mini("ai-preferences", "settings-2", "模型、指令与授权").on_click(
                            cx.listener(|app, _, _, cx| app.assistant_menu("settings", cx)),
                        ),
                    );
                Some(sheet.p(px(12.)).gap(px(6.)).child(tools).into_any_element())
            }
            _ => self
                .suggestions(cx)
                .map(|v| sheet.p(px(4.)).child(v).into_any_element()),
        }
    }

    fn text_composer(&self, mut area: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let a = &self.features.assistant;
        let active = a.task.is_some();
        let current = self.current_resource();
        let icon = ICONS[current.page];
        let mut tags = div().flex().items_center().gap(px(5.)).flex_wrap();
        if !a.hint_off {
            let label = if current.id.is_empty() {
                current.label
            } else {
                current.display()
            };
            tags = tags.child(
                command_button("hint-page", false)
                    .ghost()
                    .h(px(25.))
                    .px(px(6.))
                    .bg(inset_color())
                    .text_color(fg_secondary())
                    .text_size(px(11.))
                    .tooltip(format!("{label} · 点击取消自动引用"))
                    .child(kit_icon(icon, 13., fg_secondary()))
                    .child(div().max_w(px(205.)).truncate().child(label))
                    .child(kit_icon("x", 11., fg_muted()))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.features.assistant.hint_off = true;
                        cx.notify()
                    })),
            )
        } else {
            tags = tags.child(
                self.action("restore-hint", "恢复页面感知", false, cx, |a, cx| {
                    a.features.assistant.hint_off = false;
                    cx.notify()
                })
                .ghost()
                .text_size(px(11.))
                .h(px(24.)),
            )
        }
        for (i, r) in a.refs.iter().enumerate() {
            if let Some(link) = r.bookmark_data() {
                tags = tags.child(self.bookmark_tag(i, r, link, cx));
                continue;
            }
            tags = tags.child(
                command_button(format!("ref-{i}"), false)
                    .ghost()
                    .bg(primary_soft())
                    .text_color(accent_color())
                    .h(px(25.))
                    .px(px(6.))
                    .text_size(px(11.))
                    .tooltip(r.display())
                    .child(kit_icon(ICONS[r.page], 13., accent_color()))
                    .child(div().max_w(px(134.)).truncate().child(r.label.clone()))
                    .child(kit_icon("x", 11., accent_color()))
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.features.assistant.refs.remove(i);
                        cx.notify()
                    })),
            )
        }
        let configured = self.state.settings.ai_configured;
        let model = if let Some(agent) = crate::app::acp::agent(&self.state.settings.ai_acp) {
            format!("ACP · {}", agent.name)
        } else if configured {
            self.state.settings.ai_model.clone()
        } else {
            "选择模型".into()
        };
        let can_send = !self.features.forms.chat_input.trim().is_empty()
            && a.bookmark_loading.is_none()
            && !self.choosing_bookmark();
        let draft = !self.features.forms.chat_input.is_empty();
        let chat = !active && !draft && a.refs.is_empty() && a.bookmark_loading.is_none();
        let (symbol, label, tip) = if active {
            ("square", "停止任务", "停止任务")
        } else if chat {
            ("audio-lines", "语音对话", "语音对话 · 停顿后发送并朗读回答")
        } else {
            ("arrow-up", "发送", "Enter 发送 · Shift+Enter 换行")
        };
        let send = command_button(if chat { "ai-voice-chat" } else { "ai-send" }, true)
            .size(px(33.))
            .p_0()
            .rounded_full()
            .disabled(!active && !can_send && !chat)
            .accessibility_label(label)
            .tooltip(tip)
            .child(kit_icon(symbol, 17., on_accent()))
            .on_click(cx.listener(move |app, _, _, cx| {
                if active {
                    app.stop_task(cx)
                } else if chat {
                    app.assistant_menu("voice", cx)
                } else {
                    app.send_ai_message(cx)
                }
            }));
        let context = draft || !a.refs.is_empty() || a.menu == "tools" || a.menu == "permissions";
        if context {
            let model_button = command_button("chat-model", false)
                .ghost()
                .h(px(26.))
                .px(px(6.))
                .text_size(px(12.))
                .min_w_0()
                .max_w(px(164.))
                .tooltip(format!("{model} · 模型设置与工具调用检测"))
                .child(kit_icon("cpu", 14., fg_muted()))
                .child(div().min_w_0().truncate().child(model))
                .child(kit_icon("chevron-down", 12., fg_muted()))
                .on_click(cx.listener(|app, _, _, cx| app.open_ai_settings(cx)));
            let mode_button = command_button("chat-mode", false)
                .ghost()
                .h(px(26.))
                .px(px(6.))
                .text_size(px(12.))
                .tooltip("操作权限")
                .child(kit_icon("shield-check", 14., fg_secondary()))
                .child(if self.state.settings.ai_acp.is_empty() {
                    self.state.assistant.mode.label()
                } else {
                    "本地命令权限"
                })
                .on_click(cx.listener(|app, _, _, cx| app.assistant_menu("permissions", cx)));
            area = area.child(
                ui::row()
                    .items_start()
                    .gap(px(3.))
                    .child(
                        tags.id("agent-refs")
                            .flex_1()
                            .min_w_0()
                            .max_h(px(62.))
                            .overflow_y_scroll(),
                    )
                    .child(model_button)
                    .child(mode_button),
            );
        }
        if a.bookmark_loading.is_some() {
            area = area.child(ui::muted("正在读取公开网页摘要…"));
        } else if a.refs.iter().any(|r| r.kind == "bookmark") {
            area = area.child(ui::muted("书签已去除查询参数和锚点 · 发送前可预览"));
        }
        if !a.error.is_empty() {
            area = area.child(
                ui::row()
                    .id("agent-error")
                    .debug_selector(|| "agent-error".into())
                    .px(px(6.))
                    .text_size(px(13.))
                    .text_color(warning_text())
                    .child(kit_icon("circle-alert", 15., warning_text()).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .max_h(px(52.))
                            .id("agent-error-text")
                            .overflow_y_scroll()
                            .child(a.error.clone()),
                    )
                    .when(!configured && self.state.settings.ai_acp.is_empty(), |s| {
                        s.child(
                            mini("init-model", "settings-2", "设置模型")
                                .w(px(92.))
                                .gap_1()
                                .child("设置模型")
                                .on_click(cx.listener(|app, _, _, cx| app.open_ai_settings(cx))),
                        )
                    }),
            )
        }
        if let Some(c) = self
            .features
            .forms
            .chat_input
            .strip_prefix('/')
            .and_then(|s| s.split_once(char::is_whitespace))
            .and_then(|(name, _)| tool(name))
        {
            area = area.child(
                ui::muted(format!(
                    "{}  {}  {}",
                    c.title,
                    if c.target.is_empty() { "" } else { "@目标" },
                    c.input
                ))
                .truncate()
                .pl(px(6.)),
            );
        }

        let collapsed = !a.conversation_visible && !self.state.messages.is_empty() && !active;
        let line = ui::row()
            .gap(px(6.))
            .min_h(px(40.))
            .child(ui::orb(38.))
            .child(div().flex_1().min_w_0().child(self.input_box(
                InputId::ChatInput,
                "问青野 AI，或让它操作工作台…",
                cx,
            )))
            .when(collapsed, |s| {
                s.child(
                    mini("ai-resume", "messages-square", "展开当前对话")
                        .when(draft, |b| b.w(px(78.)).gap_1().child("继续"))
                        .on_click(cx.listener(|app, _, _, cx| app.reveal_conversation(cx))),
                )
            })
            .child(
                mini(
                    "agent-tools",
                    if a.menu == "tools" { "x" } else { "plus" },
                    "引用、命令与对话设置",
                )
                .when(a.menu == "tools", |s| s.bg(primary_soft()))
                .on_click(cx.listener(|app, _, _, cx| app.assistant_menu("tools", cx))),
            )
            .when(!active, |s| {
                s.child(
                    mini(
                        "ai-dictate",
                        "mic",
                        "听写到输入框 · Ctrl+Shift+J · 不自动发送",
                    )
                    .disabled(a.bookmark_loading.is_some())
                    .on_click(cx.listener(|app, _, w, cx| app.begin_voice_input(false, w, cx))),
                )
            })
            .child(send);
        area.child(line)
    }

    pub(super) fn assistant_composer(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let a = &self.features.assistant;
        let focused = self.composer_focused(window, cx);
        let active = a.task.is_some() || a.voice.is_some();
        let area = ui::col()
            .id("agent-composer")
            .debug_selector(|| "agent-composer".into())
            .flex_none()
            .px(px(13.))
            .py(px(11.))
            .gap(px(6.))
            .rounded(px(24.))
            .bg(if is_dark() {
                rgb(0x20242d)
            } else {
                rgb(0xfdfefe)
            });
        let area = match &a.voice {
            Some(voice) => area.child(self.voice_strip(voice, cx)),
            None => self.text_composer(area, cx),
        };
        let (mint, violet) = if is_dark() {
            (0x58e6c9, 0xa99afa)
        } else {
            (0x24b2af, 0x8e72e9)
        };
        let alpha = if focused || active { 0.96 } else { 0.72 };
        ui::col()
            .flex_none()
            .rounded(px(26.))
            .p(px(1.6))
            .bg(linear_gradient(
                112.,
                linear_color_stop(rgb(mint).opacity(alpha), 0.),
                linear_color_stop(rgb(violet).opacity(alpha), 1.),
            ))
            .shadow(vec![
                BoxShadow::new(px(-10.), px(0.), rgb(mint).opacity(0.15).into())
                    .blur_radius(px(25.)),
                BoxShadow::new(px(10.), px(1.), rgb(violet).opacity(0.18).into())
                    .blur_radius(px(25.)),
                BoxShadow::new(px(0.), px(8.), black().opacity(0.2)).blur_radius(px(24.)),
            ])
            .child(area)
    }
}
#[cfg(test)]
mod tests {
    use super::token;
    #[test]
    fn mention_does_not_match_email_or_path() {
        assert!(token("a@example.org").is_none());
        assert!(token("/logs orders").is_none());
        assert_eq!(token("请查看 @server").unwrap().2, "server")
    }
}
