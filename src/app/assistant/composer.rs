use super::*;
use gpui_component::Disableable;
use studio::mini;
#[derive(Clone)]
enum Choice {
    Command(&'static Tool),
    Ref(Resource),
}
impl Choice {
    fn label(&self) -> (usize, String, String) {
        match self {
            Self::Command(t) => (
                t.page,
                format!("/{}", t.name),
                format!("{} · {}", PAGES[t.page], t.title),
            ),
            Self::Ref(r) => (r.page, r.label.clone(), PAGES[r.page].to_owned()),
        }
    }
}
pub(super) const ICONS: [&str; 9] = [
    "house",
    "database",
    "server",
    "square-terminal",
    "flask-conical",
    "boxes",
    "wrench",
    "notebook-pen",
    "settings",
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
    pub(in crate::app) fn composer_changed(&mut self) {
        let a = &mut self.features.assistant;
        a.cursor = 0;
        a.dismissed = false;
        a.error.clear();
        a.menu = ""
    }
    pub(in crate::app) fn composer_focused(&self, w: &Window, cx: &App) -> bool {
        self.features.home.panel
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
        let choices = self.choices();
        let n = choices.len();
        let a = &mut self.features.assistant;
        match key.key.as_str() {
            "escape"
                if !a.menu.is_empty()
                    || (!a.dismissed && token(&self.features.forms.chat_input).is_some()) =>
            {
                a.menu = "";
                a.dismissed = true
            }
            "escape" => self.features.home.panel = false,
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
        let p = self.page_index();
        if symbol == '/' {
            let mut tools = TOOLS
                .iter()
                .filter(|t| {
                    format!("{} {} {} {}", t.name, t.title, PAGES[t.page], KEYS[t.page])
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
        } else {
            let mut out = vec![];
            let mut pages = (1..=8).collect::<Vec<_>>();
            pages.sort_by_key(|n| *n != p);
            for i in pages {
                for r in self.assistant_resources(i) {
                    let mut related = vec![];
                    if r.kind == "database" && self.features.db.selected.as_ref() == Some(&r.id) {
                        if !self.stale_rows() && !self.features.db.result_columns.is_empty() {
                            related.push(r.clone().child("选取结果", "当前查询"))
                        }
                        related.push(r.clone().child("SQL 选区", "选中片段"));
                        related.extend(
                            self.features
                                .db
                                .tables
                                .iter()
                                .map(|n| r.clone().child("表", n)),
                        )
                    }
                    if r.kind == "server" && self.features.ops.selected_ssh.as_ref() == Some(&r.id)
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
                    if r.kind == "terminal" {
                        related.push(r.clone().child("终端选区", "选中片段"))
                    }
                    if r.kind == "suite"
                        && self.features.api.suite_selected.as_ref() == Some(&r.id)
                        && !self.features.api.response_body.is_empty()
                    {
                        related.push(r.clone().child("接口响应", "当前内容"))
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
                Choice::Ref(r) => (
                    r.page != p,
                    r.page == 6,
                    r.page == 5 || r.page == 8,
                    !r.item.is_empty(),
                ),
                _ => Default::default(),
            });
            out
        }
    }
    fn choose(&mut self, item: Choice, cx: &mut Context<Self>) {
        let s = &mut self.features.forms.chat_input;
        match item {
            Choice::Command(t) => *s = format!("/{} ", t.name),
            Choice::Ref(mut r) => {
                if r.item == "选中片段" {
                    let selected = if r.kind == "terminal" {
                        self.features.studio.terminal.selection_text(&r.id)
                    } else {
                        self.features
                            .db
                            .editor
                            .borrow()
                            .as_ref()
                            .and_then(|e| e.upgrade())
                            .and_then(|e| {
                                let st = e.read(cx);
                                (!st.selected_range().is_empty())
                                    .then(|| st.selected_text().to_string())
                            })
                    };
                    let Some(text) = selected.filter(|v| !v.is_empty()) else {
                        self.features.assistant.error = "未检测到选区，请先选择要引用的文本".into();
                        cx.notify();
                        return;
                    };
                    r.excerpt = Some(clip(&text, 5000))
                } else if r.label.starts_with("选取结果 · ") {
                    r.excerpt = Some(clip(
                        &database::table(
                            &self.features.db.result_columns,
                            &self.features.db.result_rows,
                        ),
                        5000,
                    ))
                } else if r.label.starts_with("接口响应 · ") {
                    r.excerpt = Some(clip(&self.features.api.response_body, 5000))
                }
                if let Some((i, _, _)) = token(s) {
                    s.truncate(i)
                }
                if !r.item.is_empty() && matches!(s.trim(), "/schema" | "/logs" | "/read_file") {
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
    fn suggestions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = &self.features.assistant;
        if a.dismissed || !a.menu.is_empty() {
            return None;
        }
        let (_, sym, _) = token(&self.features.forms.chat_input)?;
        let choices = self.choices();
        let n = choices.len();
        let start = a.cursor.saturating_sub(4);
        let mut list = div()
            .id("ai-options")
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
                    .child(if n == 0 {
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
            list = list.child(
                div()
                    .id(format!("ai-item-{i}"))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(32.))
                    .px(px(9.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(i == a.cursor, |s| s.bg(primary_soft()))
                    .hover(|s| s.bg(picked_color()))
                    .child(kit_icon(ICONS[p], 14., fg_secondary()))
                    .child(div().flex_1().truncate().child(label))
                    .child(div().text_size(px(11.)).text_color(fg_muted()).child(help))
                    .on_click(cx.listener(move |app, _, _, cx| app.choose(c.clone(), cx))),
            )
        }
        Some(list.into_any_element())
    }
    pub(super) fn assistant_composer(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let a = &self.features.assistant;
        let active = a.task.is_some();
        let current = self.current_resource();
        let icon = ICONS[current.page];
        let focused = self.composer_focused(window, cx);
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
        let can_send = !self.features.forms.chat_input.trim().is_empty();
        let send = command_button("ai-send", true)
            .size(px(33.))
            .p_0()
            .rounded_full()
            .disabled(!active && !can_send)
            .accessibility_label(if active { "停止任务" } else { "发送" })
            .tooltip(if active {
                "停止任务"
            } else {
                "Enter 发送 · Shift+Enter 换行"
            })
            .child(kit_icon(
                if active { "square" } else { "arrow-up" },
                17.,
                on_accent(),
            ))
            .on_click(cx.listener(move |app, _, _, cx| {
                if active {
                    app.stop_task(cx)
                } else {
                    app.send_ai_message(cx)
                }
            }));
        let toolbar = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .w_full()
            .child(
                mini("at-res", "at-sign", "添加上下文")
                    .on_click(cx.listener(|app, _, _, cx| app.trigger('@', cx))),
            )
            .child(
                mini("slash-cmd", "slash", "内置命令")
                    .on_click(cx.listener(|app, _, _, cx| app.trigger('/', cx))),
            )
            .child(div().h(px(15.)).w(px(1.)).bg(border()).mx(px(3.)))
            .child(
                command_button("chat-model", false)
                    .ghost()
                    .px(px(5.))
                    .text_size(px(11.))
                    .min_w_0()
                    .max_w(px(180.))
                    .tooltip(format!("{model} · 模型设置与工具调用检测"))
                    .child(div().min_w_0().truncate().child(model))
                    .child(kit_icon("chevron-down", 12., fg_muted()))
                    .on_click(cx.listener(|app, _, _, cx| app.open_ai_settings(cx))),
            )
            .child(div().flex_1())
            .child(
                command_button("chat-mode", false)
                    .ghost()
                    .px(px(6.))
                    .text_size(px(12.))
                    .tooltip("操作权限")
                    .child(kit_icon("shield-check", 14., fg_secondary()))
                    .child(if self.state.settings.ai_acp.is_empty() {
                        self.state.assistant.mode.label()
                    } else {
                        "本地命令权限"
                    })
                    .on_click(cx.listener(|app, _, _, cx| app.assistant_menu("permissions", cx))),
            )
            .child(send);
        let suggestions = self.suggestions(cx);
        let mut area = div()
            .flex_none()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(824.))
            .px(px(16.))
            .pb(px(13.))
            .gap(px(6.));
        if !a.error.is_empty() {
            area = area.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(0xd97706))
                    .child(a.error.clone()),
            )
        }
        if let Some(v) = suggestions {
            area = area.child(
                div()
                    .bg(surface_color())
                    .border_1()
                    .border_color(border())
                    .rounded(px(12.))
                    .shadow_sm()
                    .child(v),
            )
        }
        if a.menu == "permissions" {
            area = area.child(
                div()
                    .p(px(6.))
                    .rounded(px(12.))
                    .bg(surface_color())
                    .border_1()
                    .border_color(border())
                    .shadow_sm()
                    .child(self.mode_picker(cx)),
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
                div()
                    .text_size(px(11.))
                    .text_color(fg_secondary())
                    .child(format!(
                        "{}  {}  {}",
                        c.title,
                        if c.target.is_empty() { "" } else { "@目标" },
                        c.input
                    )),
            )
        }
        area.child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .p(px(9.))
                .rounded(px(15.))
                .bg(surface_color())
                .border_1()
                .border_color(if focused { primary_ring() } else { border() })
                .shadow_sm()
                .child(tags)
                .child(self.input_box(InputId::ChatInput, "输入任务，@ 引用资源，/ 选择命令", cx))
                .child(toolbar),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::token;
    #[test]
    fn mention_does_not_match_email_or_path() {
        assert!(token("a@example.org").is_none());
        assert!(token("/query SELECT").is_none());
        assert_eq!(token("请查看 @server").unwrap().2, "server")
    }
}
