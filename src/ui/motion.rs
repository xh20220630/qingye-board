//! 工作台和组件目录共用的动效。直接使用 Kit 底层的时间线，中途反向时从当前采样值继续。
//! 时长按用途划分，键盘操作、隐藏窗口和减少动效直接得到目标值，不额外延迟业务事件。
use gpui::{Animation, App, Window};
use gpui_base::motion::{Easing, Spring, Transition, TransitionState};
use gpui_component::MotionTokens;
use std::time::Duration;

pub(crate) const FEEDBACK: u64 = 120;
pub(crate) const REVEAL: u64 = 200;
pub(crate) const SETTLE: u64 = 320;

// 沿用 drawcast-agent 的快速起步和缓慢收尾。滑动中的控件与新出现的内容分开调节。
const STANDARD: Easing = Easing::CubicBezier {
    x1: 0.22,
    y1: 0.8,
    x2: 0.24,
    y2: 1.,
};
const ENTER: Easing = Easing::CubicBezier {
    x1: 0.22,
    y1: 1.,
    x2: 0.36,
    y2: 1.,
};

/// Kit 的页签、选择控件和弹窗都通过主题取值，切换外观后仍保持同一节奏。
pub(crate) fn sync(tokens: &mut MotionTokens) {
    tokens.duration_fast = Duration::from_millis(FEEDBACK);
    tokens.duration_normal = Duration::from_millis(REVEAL);
    tokens.duration_slow = Duration::from_millis(SETTLE);
    tokens.easing_enter = ENTER;
    tokens.easing_exit = STANDARD;
    tokens.easing_move = STANDARD;
    tokens.spring_control = Spring::new(tokens.duration_fast);
    tokens.spring_move = Spring::new(tokens.duration_slow).with_epsilon(0.1);
}

pub(crate) fn enabled(window: &Window, cx: &App) -> bool {
    window.is_visible() && !window.last_input_was_keyboard() && !cx.reduce_motion()
}

pub(crate) fn transition(ms: u64, enabled: bool) -> Transition {
    Transition::new(Duration::from_millis(if enabled { ms } else { 0 })).easing(STANDARD)
}

/// 一次性入场只用于新内容。GPUI 的动画元素需要非零分母，关闭时首帧直接采样终点。
pub(crate) fn ease(ms: u64, enabled: bool) -> Animation {
    Animation::new(Duration::from_millis(if enabled { ms } else { 1 }))
        .with_easing(move |t| if enabled { ENTER.sample(t) } else { 1. })
}

/// 窗口宿主持有跨帧位置，控件不保存时间戳。首次渲染即就位，静止后不再申请重绘。
#[derive(Default)]
pub(crate) struct Slide {
    pub(crate) value: f32,
    pub(crate) target: f32,
    timeline: TransitionState<f32>,
}

impl Slide {
    pub(crate) fn update(&mut self, target: f32, enabled: bool, window: &mut Window, cx: &mut App) {
        self.target = target;
        self.value = self
            .timeline
            .sample(target, transition(REVEAL, enabled), window, cx)
            .value;
    }

    /// 指针移走时即使上一段反馈尚未结束，也从已显示的进度回落。触屏不产生悬浮位移。
    pub(crate) fn hover(
        &mut self,
        hovered: bool,
        enabled: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let over = hovered && !window.last_input_was_touch() && !window.last_input_was_keyboard();
        self.target = if over { 1. } else { 0. };
        self.value = self
            .timeline
            .sample(self.target, transition(FEEDBACK, enabled), window, cx)
            .value;
    }
}
