use super::GxboardApp;
use crate::theme::*;
use gpui::{prelude::*, *};
use gpui_component::{
    Sizable,
    checkbox::Checkbox,
    input::{Editor, EditorState, Input, InputEvent, InputState},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app) enum Cell {
    Name,
    Url,
    Pair(usize, usize, bool),
    Before,
    Script,
    AuthUser,
    AuthSecret,
    Timeout,
    Data,
    Search,
    Port,
}

#[derive(Clone, Default)]
pub(super) struct Pair {
    pub enabled: bool,
    pub key: String,
    pub value: String,
}

#[derive(Clone)]
pub(super) struct Draft {
    pub id: uuid::Uuid,
    pub name: String,
    pub method: usize,
    pub url: String,
    pub pairs: [Vec<Pair>; 3],
    pub before: String,
    pub before_selected: bool,
    pub script_log: String,
    pub sent: Option<crate::store::ApiStep>,
    pub script: String,
    pub auth: usize,
    pub user: String,
    pub password: String,
    pub timeout: String,
    pub body: String,
    pub body_kind: usize,
    pub options: [bool; 6],
    pub tab: usize,
    pub result: Option<crate::net::HttpResponse>,
    pub editing: Option<(String, String)>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4(),
            name: "未命名".into(),
            method: 0,
            url: String::new(),
            pairs: std::array::from_fn(|_| vec![Pair::default()]),
            before: String::new(),
            before_selected: false,
            sent: None,
            script_log: String::new(),
            script: String::new(),
            auth: 0,
            user: String::new(),
            password: String::new(),
            timeout: "30000".into(),
            body: String::new(),
            body_kind: 0,
            options: [true; 6],
            tab: 0,
            result: None,
            editing: None,
        }
    }
}

impl Draft {
    pub fn headers(&self) -> String {
        self.pairs[1]
            .iter()
            .filter(|row| row.enabled && !row.key.trim().is_empty())
            .map(|row| format!("{}: {}", row.key.trim(), row.value))
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub fn set_headers(&mut self, headers: &str) {
        let mut pairs = headers
            .lines()
            .filter_map(|line| {
                let (key, value) = line.split_once(':')?;
                Some(Pair {
                    enabled: true,
                    key: key.trim().into(),
                    value: value.trim().into(),
                })
            })
            .collect::<Vec<_>>();
        pairs.push(Pair::default());
        self.pairs[1] = pairs;
    }
    pub fn script_fields(&self) -> (String, String) {
        if !self.options[0] {
            return Default::default();
        }
        let mut status = String::new();
        let mut body = String::new();
        for line in self.script.lines().map(str::trim) {
            if let Some(s) = line.strip_prefix("status ") {
                status = s.trim().to_owned()
            }
            if let Some(s) = line.strip_prefix("body contains ") {
                body = s.trim().to_owned()
            }
        }
        (status, body)
    }
    pub fn update_pair(&mut self, group: usize, index: usize, value: bool, text: String) {
        let rows = &mut self.pairs[group];
        let Some(row) = rows.get_mut(index) else {
            return;
        };
        if value {
            row.value = text
        } else {
            row.key = text
        }
        row.enabled = !(row.key.is_empty() && row.value.is_empty());
        if row.enabled && index + 1 == rows.len() {
            rows.push(Pair::default());
        }
    }
}

#[derive(IntoElement)]
struct Field {
    app: WeakEntity<GxboardApp>,
    cell: Cell,
    key: String,
    focus: bool,
    value: String,
    placeholder: &'static str,
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            app,
            cell,
            key,
            focus,
            value,
            placeholder,
        } = self;
        macro_rules! bind {
            ($state:ident,$config:expr) => {{
                let binding = window.use_keyed_state(key, cx, |window, cx| {
                    let input = cx.new(|cx| {
                        let state = $state::new(window, cx)
                            .placeholder(placeholder)
                            .default_value(value.clone());
                        ($config)(state)
                    });
                    let listener = cx.subscribe(&input, move |_, input, event: &InputEvent, cx| {
                        let _ = app.update(cx, |app, cx| match event {
                            InputEvent::Change => {
                                app.update_api_cell(cell, input.read(cx).value().to_string(), cx);
                            }
                            InputEvent::PressEnter { shift: false, .. } if cell == Cell::Url => {
                                app.send_api_request(cx)
                            }
                            _ => {}
                        });
                    });
                    (input, listener)
                });
                let input = binding.read(cx).0.clone();
                if input.read(cx).value().as_ref() != value.as_str() {
                    input.update(cx, |input, cx| input.set_value(value, window, cx));
                }
                input
            }};
        }
        if matches!(cell, Cell::Before | Cell::Script | Cell::Data) {
            let state = bind!(EditorState, |s: EditorState| s
                .language(if cell == Cell::Data {
                    "plain"
                } else {
                    "javascript"
                })
                .line_number(true));
            Editor::new(&state)
                .aria_label(placeholder)
                .h(px(270.))
                .into_any_element()
        } else {
            let state = bind!(InputState, |s: InputState| s
                .masked(cell == Cell::AuthSecret));
            if focus {
                window.focus(&state.focus_handle(cx), cx);
            }
            let plain = matches!(cell, Cell::Name | Cell::Url | Cell::Pair(..));
            Input::new(&state)
                .aria_label(placeholder)
                .appearance(!plain)
                .bordered(!plain)
                .focus_bordered(true)
                .when(plain && state.focus_handle(cx).is_focused(window), |s| {
                    s.bg(tone(0).opacity(if is_dark() { 0.12 } else { 0.055 }))
                        .rounded(px(5.))
                })
                .h(px(if cell == Cell::Name { 24. } else { 34. }))
                .when(cell == Cell::Name, |s| {
                    s.font_weight(WEIGHT_SEMIBOLD).text_size(px(14.)).px(px(0.))
                })
                .when(cell == Cell::Url, |s| {
                    s.font_family(MONO).text_size(px(13.))
                })
                .when(cell == Cell::AuthSecret, |s| s.mask_toggle())
                .into_any_element()
        }
    }
}

impl GxboardApp {
    pub(in crate::app) fn api_field(
        &self,
        cell: Cell,
        placeholder: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let wb = &self.features.api.workbench;
        let d = wb.current();
        let value = match cell {
            Cell::Name => &d.name,
            Cell::Url => &self.features.forms.api_url,
            Cell::AuthUser => &d.user,
            Cell::AuthSecret => &d.password,
            Cell::Timeout => &d.timeout,
            Cell::Pair(g, i, v) => {
                if v {
                    &d.pairs[g][i].value
                } else {
                    &d.pairs[g][i].key
                }
            }
            Cell::Before => &d.before,
            Cell::Script => &d.script,
            Cell::Data => &wb.data,
            Cell::Search => &wb.search,
            Cell::Port => &wb.port,
        };
        Field {
            cell,
            app: cx.weak_entity(),
            key: format!("api-{}-{cell:?}", d.id),
            focus: cell == Cell::Url && self.features.active_input == Some(super::InputId::ApiUrl),
            value: value.clone(),
            placeholder,
        }
        .into_any_element()
    }
    fn update_api_cell(&mut self, cell: Cell, value: String, cx: &mut Context<Self>) {
        let wb = &mut self.features.api.workbench;
        let f = &mut self.features.forms;
        let d = wb.current_mut();
        match cell {
            Cell::Name => d.name = value,
            Cell::Url => {
                if value.trim_start().starts_with("curl ")
                    && let Ok(step) = super::parse_curl(&value)
                {
                    self.load_request(&step, cx);
                    return;
                }
                f.api_url = value;
            }
            Cell::AuthUser => d.user = value,
            Cell::AuthSecret => d.password = value,
            Cell::Timeout => d.timeout = value,
            Cell::Pair(g, i, v) => d.update_pair(g, i, v, value),
            Cell::Before => d.before = value,
            Cell::Script => d.script = value,
            Cell::Data => wb.data = value,
            Cell::Search => wb.search = value,
            Cell::Port => wb.port = value,
        }
        cx.notify()
    }

    pub(super) fn api_pairs(&self, group: usize, cx: &mut Context<Self>) -> AnyElement {
        let d = self.features.api.workbench.current();
        let pairs = &d.pairs[group];
        let count = pairs.iter().filter(|r| r.enabled).count();
        let header = div()
            .flex()
            .flex_none()
            .h(px(34.))
            .bg(inset_color())
            .border_b_1()
            .border_color(border())
            .text_color(fg_secondary())
            .text_size(px(12.))
            .child(
                div()
                    .w(px(36.))
                    .flex()
                    .items_center()
                    .px(px(8.))
                    .border_r_1()
                    .border_color(border())
                    .child(
                        Checkbox::new(format!("api-all-{group}"))
                            .small()
                            .checked(count == pairs.len())
                            .indeterminate(count > 0 && count < pairs.len())
                            .on_click(cx.listener(move |app, on, _, cx| {
                                for row in
                                    &mut app.features.api.workbench.current_mut().pairs[group]
                                {
                                    row.enabled = *on
                                }
                                cx.notify()
                            })),
                    ),
            )
            .children(["键", "值"].into_iter().map(|text| {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .px(px(8.))
                    .border_r_1()
                    .border_color(border())
                    .child(text)
            }))
            .child(div().w(px(36.)));
        let tools = div()
            .flex()
            .items_center()
            .justify_between()
            .flex_none()
            .h(px(40.))
            .px(px(12.))
            .text_color(fg_muted())
            .text_size(px(12.))
            .child(["参数列表", "请求头", "表单"][group])
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        self.api_icon_button("kv-copy", "CopyOutline", cx, move |app, cx| {
                            let text = app.features.api.workbench.current().pairs[group]
                                .iter()
                                .filter(|r| r.enabled && !r.key.is_empty())
                                .map(|r| {
                                    format!(
                                        "{}{}{}",
                                        r.key,
                                        if group == 1 { ": " } else { "=" },
                                        r.value
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join("\n");
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                            app.set_toast("已复制勾选内容", cx)
                        }),
                    )
                    .child(
                        self.api_icon_button("kv-trash", "TrashOutline", cx, move |app, cx| {
                            let rows = &mut app.features.api.workbench.current_mut().pairs[group];
                            rows.retain(|r| !r.enabled);
                            if rows
                                .last()
                                .is_none_or(|r| !r.key.is_empty() || !r.value.is_empty())
                            {
                                rows.push(Pair::default())
                            }
                            cx.notify()
                        }),
                    ),
            );
        let rows = pairs.iter().enumerate().map(|(i, row)| {
            let id = format!("kv-line-{group}-{i}");
            div()
                .group("api-row")
                .flex()
                .flex_none()
                .h(px(34.))
                .border_b_1()
                .border_color(border())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .px(px(8.))
                        .w(px(36.))
                        .border_r_1()
                        .border_color(border())
                        .child(
                            Checkbox::new(format!("{id}-check"))
                                .small()
                                .checked(row.enabled)
                                .on_click(cx.listener(move |app, on, _, cx| {
                                    if let Some(r) = app.features.api.workbench.current_mut().pairs
                                        [group]
                                        .get_mut(i)
                                    {
                                        r.enabled = *on
                                    }
                                    cx.notify()
                                })),
                        ),
                )
                .children([false, true].into_iter().map(|v| {
                    div()
                        .flex_1()
                        .flex()
                        .min_w(px(0.))
                        .items_center()
                        .border_r_1()
                        .border_color(border())
                        .child(self.api_field(
                            Cell::Pair(group, i, v),
                            if i > 0 {
                                ""
                            } else if v {
                                "值"
                            } else {
                                "键"
                            },
                            cx,
                        ))
                }))
                .child(
                    div()
                        .id(id)
                        .w(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(transparent())
                        .group_hover("api-row", |s| s.text_color(fg_muted()))
                        .child("×")
                        .on_click(cx.listener(move |app, _, _, cx| {
                            let rows = &mut app.features.api.workbench.current_mut().pairs[group];
                            if i < rows.len() {
                                rows.remove(i);
                            }
                            if rows
                                .last()
                                .is_none_or(|r| !r.key.is_empty() || !r.value.is_empty())
                            {
                                rows.push(Pair::default())
                            }
                            cx.notify()
                        })),
                )
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .pt(px(8.))
            .child(tools)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .border_t_1()
                    .border_color(border())
                    .child(header)
                    .children(rows),
            )
            .into_any_element()
    }
}
