//! 资源栏与弹窗的双层折页。原生路径跟随控件边界重算，只负责绘制，
//! 不参与排版、滚动和焦点处理。弹窗与左栏共享曲线，窄面板仅压缩肩部宽度。
use super::{border, fg_color, is_dark, palette, rail_color, relief, spacing, transparent};
use gpui::{prelude::*, *};
use gpui_component::dialog::{Dialog, DialogEntrance};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sheet {
    Panel,
    // 宽资源区的两个页签共用抬高的左肩，工具条从较低的右肩下方开始。
    Collection,
    Dialog,
}

/// 背页只露出顶部的一条窄边，前页覆盖其下沿。独立描边避免叠色改变正文底色。
fn paint(window: &mut Window, path: PathBuilder, color: impl Into<Background>) {
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn shape(window: &mut Window, bounds: Bounds<Pixels>, kind: Sheet) {
    let width = bounds.size.width;
    let height = bounds.size.height;
    if width < px(2.) || height < px(2.) {
        return;
    }
    let dialog = kind == Sheet::Dialog;
    let x = bounds.left() + px(0.5);
    let y = bounds.top() + px(0.5);
    let right = bounds.right() - px(0.5);
    let bottom = bounds.bottom() - px(0.5);
    let colors = palette();
    let ink = fg_color();
    let base = if dialog {
        colors.dialog
    } else {
        colors.surface
    };
    // 布局过渡中可能只有几像素宽，退化为纯底色，避免倒置的三次曲线穿过正文。
    if width < px(120.) || height < px(58.) {
        window.paint_quad(fill(bounds, base));
        return;
    }
    let radius = px(spacing().radius_lg)
        .clamp(px(6.), px(20.))
        .min(height * 0.2);
    let (drop, shoulder, tab) = match kind {
        Sheet::Dialog => (dialog_step(), px(38.), width * 0.41),
        Sheet::Collection => (px(17.), px(34.), px(218.)),
        Sheet::Panel => (px(14.), px(27.), width * 0.5),
    };
    let bend = x + tab.min(width - shoulder - px(51.));
    let rim = y + drop;
    let back = right - px(9.);
    let top = y + drop * 0.21;
    let cut = back - px(10.);
    let join = cut - (rim - top);

    // 背页轮廓与折线共用端点，在 125% 等非整数缩放下也不露缝。
    let rear = |mut path: PathBuilder| {
        path.move_to(point(bend, top));
        path.line_to(point(cut, top));
        path.curve_to(point(back, top + px(10.)), point(back, top));
        path.line_to(point(back, rim + radius));
        path.line_to(point(bend, rim + radius));
        path.close();
        path
    };
    paint(
        window,
        rear(PathBuilder::fill()),
        relief(base, colors.inset),
    );
    paint(window, rear(PathBuilder::stroke(px(1.))), border());
    glint(window, point(cut, top), point(join, rim), px(30.));

    // 整块前页使用一条闭合路径，顶部从平直标签连续过渡到较低的右肩。
    // 填色和外沿复用几何，避免用两个圆角容器拼接时在中间产生水平断线。
    let face = |mut path: PathBuilder| {
        path.move_to(point(x, y + radius));
        path.curve_to(point(x + radius, y), point(x, y));
        path.line_to(point(bend, y));
        path.cubic_bezier_to(
            point(bend + shoulder, rim),
            point(bend + shoulder * 0.52, y),
            point(bend + shoulder * 0.48, rim),
        );
        path.line_to(point(right - radius, rim));
        path.curve_to(point(right, rim + radius), point(right, rim));
        path.line_to(point(right, bottom - radius));
        path.curve_to(point(right - radius, bottom), point(right, bottom));
        path.line_to(point(x + radius, bottom));
        path.curve_to(point(x, bottom - radius), point(x, bottom));
        path.close();
        path
    };
    // 大面积底板只保留很小的明度差。纸张的层次主要来自肩部和折角，不让正文底色上下跳变。
    let sheen = if is_dark() { 0.016 } else { 0.006 };
    paint(
        window,
        face(PathBuilder::fill()),
        relief(base.blend(ink.opacity(sheen)), base),
    );
    // 微弱斜纹仅保留在左栏和弹窗，主内容区保持平整，密集列表不叠加纹理。
    if is_dark() && kind != Sheet::Collection {
        paint(
            window,
            face(PathBuilder::fill()),
            pattern_slash(ink.opacity(0.006), 0.75, 3.),
        );
    }
    paint(
        window,
        face(PathBuilder::stroke(px(1.))),
        relief(
            ink.opacity(if is_dark() { 0.22 } else { 0.15 }),
            colors.border_soft,
        ),
    );
}

/// 用渐隐的窄三角模拟斜切处的反光。亮边跟随明暗主题，与用户自选的按钮色分离。
fn glint(window: &mut Window, tip: Point<Pixels>, base: Point<Pixels>, length: Pixels) {
    let ink = fg_color();
    let mut plane = PathBuilder::fill();
    plane.add_polygon(
        &[
            point(tip.x - length, tip.y),
            tip,
            base,
            point(base.x - length, base.y),
        ],
        true,
    );
    paint(
        window,
        plane,
        linear_gradient(
            72.,
            linear_color_stop(ink.opacity(0.), 0.),
            linear_color_stop(ink.opacity(if is_dark() { 0.18 } else { 0.07 }), 1.),
        ),
    );
    let mut line = PathBuilder::stroke(px(1.));
    line.move_to(base);
    line.line_to(tip);
    paint(
        window,
        line,
        ink.opacity(if is_dark() { 0.88 } else { 0.51 }),
    );
}

fn layer(kind: Sheet) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| shape(window, bounds, kind),
    )
    .absolute()
    .inset_0()
}

/// 容器先添加此层，再添加列表。滚动条放在列表内，不能随列表移动整个文件夹。
pub(crate) fn folder_surface() -> impl IntoElement {
    layer(Sheet::Panel)
}

/// 宽面板锚定左侧标题长度，窗口放大时不拉伸文件夹的标签。
#[cfg(all(debug_assertions, feature = "dev-tools"))]
pub(crate) fn collection_surface() -> impl IntoElement {
    layer(Sheet::Collection)
}

fn dialog_step() -> Pixels {
    px(spacing().dialog_padding).clamp(px(8.), px(22.))
}

pub(crate) fn dialog_surface(dialog: Dialog, entrance: DialogEntrance) -> Dialog {
    // 近影贴住纸面，远影将浮层与桌面分开。Kit 会同时淡入遮罩、折页和这两层阴影。
    let shadow = |y, blur, strength| {
        BoxShadow::new(px(0.), px(y), black().opacity(strength)).blur_radius(px(blur))
    };
    // 保留 Kit 的大小限制、焦点圈和原生关闭行为，仅换掉会填平缺角的矩形底板。
    dialog
        .centered()
        .p(px(spacing().dialog_padding))
        .rounded(px(spacing().radius_lg))
        .bg(transparent())
        .border_0()
        .entrance(entrance)
        .shadow(vec![
            shadow(2., 6., if is_dark() { 0.32 } else { 0.06 }),
            shadow(16., 44., if is_dark() { 0.56 } else { 0.18 }),
        ])
        .surface_layer(layer(Sheet::Dialog), dialog_step() + px(3.))
}

/// 外框的右上角只压一条折痕，不覆盖实际的工具栏按钮。
pub(crate) fn folded_corner() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |b, _, window, _| {
            let tip = point(b.right() - px(5.), b.top() + px(2.));
            let end = point(tip.x - px(24.), tip.y + px(24.));
            let mut shade = PathBuilder::fill();
            shade.add_polygon(
                &[
                    point(tip.x - px(74.), tip.y + px(40.)),
                    end,
                    tip,
                    point(tip.x - px(6.), tip.y + px(37.)),
                ],
                true,
            );
            paint(window, shade, relief(rail_color(), transparent()));
            glint(window, tip, end, px(52.));
        },
    )
    .absolute()
    .right_0()
    .top_0()
    .w(px(89.))
    .h(px(44.))
}
