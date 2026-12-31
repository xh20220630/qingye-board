//! 工作台原生组件。此处只构建外观和控件，宿主负责注入动作、编辑状态和持久化。
//! 预览与正式窗口都调用这里的构造函数，主题重载时不缓存带有配色的 UI 节点。
// 插画走多色图像路径，工具按钮继续用可随文字变色的线性图标。
pub(crate) mod art;
pub(crate) mod desktop;
pub(crate) mod form;
pub(crate) mod home;
mod loading;
pub(crate) use loading::Loading;
pub(crate) mod motion;
// 业务页面和独立预览共用同一套工作区容器。
pub(crate) mod workspace;
pub(crate) use motion::{Slide, ease};

use crate::theme::*;
use gpui::{prelude::*, *};
use gpui_component::{
    Sizable, Size,
    button::{Button, ButtonVariants},
    tab::{Tab, TabBar},
};
use std::sync::{Arc, OnceLock};

/// 预览目录的选中底色只在绘制阶段移动，点击范围始终由原位置决定。
#[cfg(all(debug_assertions, feature = "dev-tools"))]
pub(crate) fn selection_plate(
    axis: Axis,
    offset: f32,
    length: f32,
    radius: f32,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let mut plate = bounds;
            match axis {
                Axis::Horizontal => {
                    plate.origin.x += px(offset);
                    plate.size.width = px(length);
                }
                Axis::Vertical => {
                    plate.origin.y += px(offset);
                    plate.size.height = px(length);
                }
            }
            window.paint_quad(fill(plate, primary_soft()).corner_radii(px(radius)));
        },
    )
    .absolute()
    .inset_0()
}

/// 线性图标全部来自程序自带图标库，按钮和无文字入口共用笔画与尺寸。
pub(crate) fn kit_icon(icon: &'static str, size: f32, color: Rgba) -> Svg {
    svg()
        .path(format!("icons/{icon}.svg"))
        .size(px(size))
        .text_color(color)
}

pub(crate) fn command_button(
    id: impl Into<ElementId>,
    primary: bool,
) -> gpui_component::button::Button {
    Button::new(id)
        .small()
        .h(px(32.))
        .rounded(px(spacing().radius))
        // 与组件预览共用尺寸配置，保留各页面单独设置尺寸的能力。
        .px(px(spacing().button_padding_x))
        .text_size(px(typography().button))
        .when(primary, |b| b.primary())
}

/// 纯图标操作必须提供中文悬浮提示和无障碍名称。
pub(crate) fn mini(
    id: impl Into<ElementId>,
    symbol: &'static str,
    title: &'static str,
) -> gpui_component::button::Button {
    Button::new(id)
        .small()
        .ghost()
        .size(px(32.))
        .p_0()
        .flex_none()
        .accessibility_label(title)
        .tooltip(title)
        .child(kit_icon(symbol, 17., fg_secondary()))
}

/// 带图标的大号动作。次操作保留细描边，主操作的前景色随主题反转。
pub(crate) fn action_button(
    id: impl Into<ElementId>,
    icon: &'static str,
    label: &'static str,
    primary: bool,
) -> Button {
    command_button(id, primary)
        .h(px(38.))
        .px(px(14.))
        .gap(px(8.))
        .text_size(px(typography().body))
        .accessibility_label(label)
        .child(kit_icon(
            icon,
            17.,
            if primary { on_accent() } else { fg_secondary() },
        ))
        .child(label)
}

/// 标签的选中状态由宿主保存。保留 Kit 的键盘切换和可访问性，调用处可选择分段或文件夹形式。
pub(crate) fn text_tabs(
    id: &'static str,
    current: usize,
    labels: &'static [&'static str],
) -> TabBar {
    TabBar::new(id)
        .with_size(Size::Medium)
        .underline()
        .min_w_0()
        .gap(px(12.))
        .selected_index(current)
        .children(labels.iter().enumerate().map(|(i, &title)| {
            Tab::new().aria_label(title).child(
                div()
                    .px(px(5.))
                    .whitespace_nowrap()
                    .text_size(px(14.))
                    .font_weight(if current == i {
                        WEIGHT_SEMIBOLD
                    } else {
                        WEIGHT_MEDIUM
                    })
                    .text_color(if current == i {
                        accent_ink()
                    } else {
                        fg_muted()
                    })
                    .child(title),
            )
        }))
}

fn graphic(cache: &'static OnceLock<Arc<Image>>, bytes: &'static [u8]) -> Img {
    img(cache
        .get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.to_vec())))
        .clone())
}
/// 原生图像缓存只创建一次。稀疏点阵留在窗口边缘，不进入编辑器和可滚动文档。
pub(crate) fn desk_texture() -> Img {
    static TEXTURE: OnceLock<Arc<Image>> = OnceLock::new();
    graphic(&TEXTURE, include_bytes!("../../assets/studio/desk.svg"))
        .absolute()
        .inset_0()
        .size_full()
        .object_fit(ObjectFit::Cover)
}
pub(crate) fn glyph(size: f32) -> impl IntoElement + use<> {
    static ICON: OnceLock<Arc<Image>> = OnceLock::new();
    graphic(&ICON, include_bytes!("../../assets/studio/glyph.svg"))
        .size(px(size))
        .flex_none()
}
pub(crate) fn folded_mark() -> Img {
    static FOLD: OnceLock<Arc<Image>> = OnceLock::new();
    graphic(&FOLD, include_bytes!("../../assets/studio/fold.svg")).object_fit(ObjectFit::Contain)
}

/// 互斥的短选项按容器等分。数量不定、带溢出菜单的长标签继续使用可滚动的下划线页签。
pub(crate) fn segments(
    id: &'static str,
    current: usize,
    items: impl IntoIterator<Item = impl Into<Tab>>,
) -> TabBar {
    TabBar::new(id)
        .segmented()
        .with_size(Size::Medium)
        .min_w_0()
        .gap(px(3.))
        .children(items.into_iter().map(|item| {
            let tab: Tab = item.into();
            tab.flex_1().justify_center()
        }))
        .selected_index(current)
}
