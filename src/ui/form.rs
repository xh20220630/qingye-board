//! 桌面应用和组件预览共用的原生表单控件。数据、校验和提交仍归各业务页面管理。
//! 输入外框不另建编辑器、不抢焦点，保留输入法、光标、选择、撤销和键盘导航。
use super::{command_button, kit_icon, motion};
use crate::theme::*;
use gpui::{prelude::*, *};
use gpui_base::input::{InputBaseState, InputModeKind};
use gpui_component::{
    button::Button,
    checkbox::Checkbox,
    input::{Input, InputState, Textarea, TextareaState},
    radio::Radio,
    switch::Switch,
};

pub(crate) const HEIGHT: f32 = 36.;
pub(crate) const COMPACT: f32 = 32.;
pub(crate) const ROW_GAP: f32 = 12.;

pub(crate) fn needs_value_sync<M: InputModeKind>(input: &InputBaseState<M>, value: &str) -> bool {
    // 组词时编辑器含有尚未提交的文本。回写旧值会清空选区和撤销记录。
    !input.is_composing() && input.text() != value
}

pub(crate) fn resume_draft<M: InputModeKind>(
    input: &mut InputBaseState<M>,
    cx: &mut Context<InputBaseState<M>>,
) {
    let end = input.text().len();
    if !input.is_composing() && input.selected_range() != (end..end) {
        input.set_selections(vec![(end..end, false)], cx);
    }
}

/// 独立字段和工具栏使用不同密度。数字只改变排版，不改变允许输入的字符。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Text,
    Compact,
    Search,
    Palette,
    Secret,
    Number,
}

impl Kind {
    fn height(self) -> f32 {
        match self {
            Self::Compact | Self::Search => COMPACT,
            Self::Palette => 42.,
            _ => HEIGHT,
        }
    }
}

/// 状态只改变明暗和阴影，边界始终占用一像素。校验失败的提示不会被悬停或焦点覆盖。
#[derive(Default, Clone, Copy)]
struct Status {
    invalid: bool,
    disabled: bool,
    readonly: bool,
}

/// 输入区只用一层中性色井。焦点靠轮廓辨认，正文背景始终保持平整，没有内外两条高光。
fn surface(focused: bool, readonly: bool) -> Rgba {
    if readonly {
        rail_color()
    } else if is_dark() {
        surface_color().blend(fg_color().opacity(if focused { 0.065 } else { 0.042 }))
    } else {
        dialog_color()
    }
}

fn hover_line() -> Rgba {
    fg_color().opacity(if is_dark() { 0.36 } else { 0.34 })
}

/// 焦点轮廓单独绘制，光标和输入法保留在同一个编辑器里。键盘连续 Tab 时直接就位。
/// 校验失败时用红色轮廓、图标和原因，避免与普通聚焦混淆。
#[derive(IntoElement)]
struct FocusRing {
    focused: bool,
    tone: Rgba,
}

impl RenderOnce for FocusRing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let policy = motion::transition(motion::FEEDBACK, motion::enabled(window, cx));
        let strength = gpui_base::motion::transition(
            "field-halo",
            if self.focused { 1_f32 } else { 0. },
            policy,
            window,
            cx,
        );
        // 透明层的阴影会从内部透出，把输入区染亮。直接画空心描边，向外让出原边框的 1 px。
        div()
            .absolute()
            .inset(px(-3.))
            .rounded(px(spacing().radius + 2.))
            .border_2()
            .border_color(self.tone.opacity(0.18 * strength))
    }
}

fn frame(
    id: EntityId,
    focused: bool,
    status: Status,
    height: DefiniteLength,
    content: impl IntoElement,
) -> Stateful<Div> {
    let focused = focused && !status.disabled;
    let tone = if status.invalid {
        danger_text()
    } else {
        accent_ink()
    };
    let stroke = if status.disabled {
        border_soft()
    } else if status.invalid || focused {
        tone.opacity(if focused { 0.94 } else { 0.82 })
    } else if status.readonly {
        border()
    } else {
        field_border()
    };
    div()
        .id(("field-shell", id))
        .relative()
        .flex()
        .items_center()
        .min_w_0()
        .w_full()
        .h(height)
        .rounded(px(spacing().radius))
        .border_1()
        .border_color(stroke)
        .bg(surface(focused, status.readonly))
        .when(!status.disabled, |s| s.child(FocusRing { focused, tone }))
        .when(
            !focused && !status.invalid && !status.disabled && !status.readonly,
            |s| s.hover(|s| s.border_color(hover_line())),
        )
        .when(status.disabled, |s| s.bg(rail_color()).cursor_not_allowed())
        .child(content)
}

#[derive(IntoElement)]
pub(crate) struct Field {
    state: Entity<InputState>,
    label: SharedString,
    kind: Kind,
    status: Status,
}

impl Field {
    pub(crate) fn new(state: &Entity<InputState>, label: impl Into<SharedString>) -> Self {
        Self {
            state: state.clone(),
            label: label.into(),
            kind: Kind::Text,
            status: Status::default(),
        }
    }

    pub(crate) fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }
    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.status.disabled = disabled;
        self
    }
    pub(crate) fn invalid(mut self, invalid: bool) -> Self {
        self.status.invalid = invalid;
        self
    }
    #[cfg(all(debug_assertions, feature = "dev-tools"))]
    pub(crate) fn readonly(mut self) -> Self {
        self.status.readonly = true;
        self
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kind = self.kind;
        let status = self.status;
        let focused = self.state.focus_handle(cx).is_focused(window) && !status.disabled;
        let search = matches!(kind, Kind::Search | Kind::Palette);
        let compact = matches!(kind, Kind::Compact | Kind::Search);
        // 单行控件的固有 h 方法只处理多行高度，使用 Styled 让输入区域填满外框的有效命中区。
        let input = Input::new(&self.state)
            .aria_label(self.label)
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .disabled(status.disabled)
            .readonly(status.readonly)
            .cleanable(!status.readonly && kind != Kind::Secret && (focused || search))
            .px(px(if compact || kind == Kind::Number {
                9.
            } else {
                11.
            }))
            .py_0()
            .min_w_0()
            .text_size(px(if compact {
                typography().button
            } else {
                typography().body
            }))
            .when(search, |s| {
                s.prefix(kit_icon(
                    "search",
                    if compact { 15. } else { 17. },
                    if focused { fg_color() } else { fg_muted() },
                ))
            })
            .when(kind == Kind::Secret, |s| s.mask_toggle())
            .when(kind == Kind::Number, |s| {
                s.font_family(MONO).text_size(px(15.))
            })
            .when(status.readonly, |s| s.text_color(fg_secondary()))
            .when(status.disabled, |s| s.text_color(fg_muted()));
        frame(
            self.state.entity_id(),
            focused,
            status,
            px(kind.height()).into(),
            Styled::h(input, relative(1.)),
        )
        .into_any_element()
    }
}

/// 多行输入与单行输入共享外框。聊天输入和全屏编辑器由各自的工具栏负责外沿。
pub(crate) fn textarea(
    state: &Entity<TextareaState>,
    label: &'static str,
    height: DefiniteLength,
    disabled: bool,
    invalid: bool,
    window: &Window,
    cx: &App,
) -> impl IntoElement + use<> {
    frame(
        state.entity_id(),
        state.focus_handle(cx).is_focused(window),
        Status {
            invalid,
            disabled,
            readonly: false,
        },
        height,
        Textarea::new(state)
            .aria_label(label)
            .disabled(disabled)
            .appearance(false)
            .bordered(false)
            .h(relative(1.))
            .text_size(px(typography().body)),
    )
}

/// 名称尾部的星号沿用业务页面已有的必填说明，不据此推断新的校验规则。
pub(crate) fn label(text: &'static str) -> Div {
    let required = text.ends_with('*');
    let title = text.trim_end_matches('*').trim_end();
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .min_w_0()
        .text_size(px(13.))
        .line_height(px(19.))
        .font_weight(WEIGHT_MEDIUM)
        .text_color(fg_secondary())
        .child(title)
        .when(required, |s| {
            s.child(div().text_color(danger_text()).child("*"))
        })
}

pub(crate) fn stacked(name: &'static str, control: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(6.))
        .child(label(name))
        .child(control)
}

/// 标签与第一个输入框对齐。控件下方出现多行校验说明时，标签和相邻字段都不下移。
#[cfg(all(debug_assertions, feature = "dev-tools"))]
pub(crate) fn row(name: &'static str, label_width: f32, control: impl IntoElement) -> Div {
    div()
        .flex()
        .w_full()
        .min_w_0()
        .items_start()
        .gap(px(12.))
        .child(label(name).w(px(label_width)).h(px(HEIGHT)).flex_none())
        .child(div().flex_1().min_w_0().child(control))
}

pub(crate) fn error(message: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(6.))
        .min_w_0()
        .text_color(danger_text())
        .text_size(px(12.))
        .line_height(px(18.))
        .child(
            kit_icon("circle-alert", 14., danger_text())
                .flex_none()
                .mt(px(2.)),
        )
        .child(div().min_w_0().flex_1().child(message.into()))
}

/// 与文本框同高的选择器。由宿主绑定实际菜单，长名称为箭头预留固定空间。
pub(crate) fn select(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Button {
    let value = value.into();
    select_base(id)
        .accessibility_label(value.clone())
        .child(div().min_w_0().truncate().child(value))
        .child(div().flex_1().min_w(px(5.)))
        .child(kit_icon("chevron-down", 15., fg_secondary()).flex_none())
}

/// 有前缀图标的筛选器沿用相同的描边与按压反馈，只替换内部内容。
pub(crate) fn select_base(id: impl Into<ElementId>) -> Button {
    // Kit 按钮在渲染时统一注册悬停样式。这里只定制常态和按压态，
    // 再调用 GPUI 的 hover 会在首次布局时触发重复注册断言。
    command_button(id, false)
        .h(px(HEIGHT))
        .min_w_0()
        .text_size(px(typography().body))
        .px(px(11.))
        .bg(surface(false, false))
        .border_1()
        .border_color(field_border())
        .active(|s| s.border_color(accent_ink()).bg(picked_color()))
}

/// 对话框按钮与表单等高。主次使用相同的内边距，按下时仅改变明暗，不改变几何。
pub(crate) fn action(id: impl Into<ElementId>, primary: bool) -> Button {
    command_button(id, primary)
        .h(px(HEIGHT))
        .px(px(16.))
        .text_size(px(typography().body))
        .when(primary, |s| s.font_weight(WEIGHT_SEMIBOLD))
        // 次按钮同样沿用 Kit 的悬停处理，避免打开弹窗时重复注册。
        .when(!primary, |s| s.border_color(field_border()))
}

/// 选择控件沿用 Kit 的键盘焦点、无障碍角色和动效。单选用实心圆，复选保留勾号和半选横线。
pub(crate) fn checkbox(id: impl Into<ElementId>) -> Checkbox {
    Checkbox::new(id)
        .unchecked_background(surface(false, false))
        .text_size(px(typography().body))
}
pub(crate) fn radio(id: impl Into<ElementId>) -> Radio {
    Radio::new(id)
        .dot_indicator(surface(false, false))
        .text_size(px(typography().body))
}
pub(crate) fn switch(id: impl Into<ElementId>) -> Switch {
    Switch::new(id)
        .color(accent_color())
        .thumb_color(on_accent())
}
