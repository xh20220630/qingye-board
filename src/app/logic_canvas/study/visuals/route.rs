use super::super::{RouteLink, RouteNode};
use super::{Focus, LogicWindow, Mark, col, kit_icon, label, row, seek_item, strokes};
use crate::theme::*;
use gpui::{prelude::*, *};

fn arrow(reverse: bool, ink: Rgba, progress: Option<f32>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let w = bounds.size.width.as_f32();
            if w < 16. {
                return;
            }
            let point_at = |x, y| {
                point(
                    bounds.left() + px(if reverse { w - x } else { x }),
                    bounds.center().y + px(y),
                )
            };
            let mut path = PathBuilder::stroke(px(if progress.is_some() { 2.6 } else { 1.8 }));
            path.move_to(point_at(2., 0.));
            path.line_to(point_at(w - 3., 0.));
            path.move_to(point_at(w - 11., -5.));
            path.line_to(point_at(w - 3., 0.));
            path.line_to(point_at(w - 11., 5.));
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
            if let Some(t) = progress.filter(|t| *t < 1.) {
                let at = point_at(6. + (w - 12.) * ease_in_out(t), 0.);
                for (r, color) in [(px(8.), ink.opacity(0.2)), (px(4.), ink)] {
                    let area = Bounds::new(at - point(r, r), size(r * 2., r * 2.));
                    window.paint_quad(fill(area, color).corner_radii(r));
                }
            }
        },
    )
    .w_full()
    .h(px(16.))
}

pub(super) fn figure(
    nodes: &[RouteNode],
    links: &[RouteLink],
    focus: Option<Focus>,
    t: f32,
    owner: Option<&WeakEntity<LogicWindow>>,
) -> Div {
    let mut diagram = row().w_full().items_stretch().gap(px(4.)).py(px(6.));
    for (i, node) in nodes.iter().enumerate() {
        if i > 0 {
            // 箭头按端点归位，编号和播放顺序始终沿用原始事件顺序。
            let mut lane = col().flex_1().flex_grow(1.5).justify_center().gap(px(12.));
            for (n, link) in links.iter().enumerate() {
                if link.from.min(link.to) != i {
                    continue;
                }
                let active = focus == Some(Focus::Item(n));
                let ink = if active || focus.is_none() {
                    tone(link.from - 1)
                } else {
                    fg_secondary()
                };
                let action = row()
                    .justify_center()
                    .gap(px(3.))
                    .child(
                        row()
                            .relative()
                            .flex_none()
                            .size(px(21.))
                            .justify_center()
                            .child(strokes(Mark::Ring, ink))
                            .child(label((n + 1).to_string(), ink).font_weight(WEIGHT_SEMIBOLD)),
                    )
                    .child(
                        label(link.label.clone(), ink)
                            .text_center()
                            .font_weight(WEIGHT_MEDIUM),
                    );
                let path = col()
                    .rounded(px(8.))
                    .py(px(4.))
                    .when(active, |s| s.bg(ink.opacity(0.10)))
                    .child(action)
                    .child(arrow(link.from > link.to, ink, active.then_some(t)));
                lane = lane.child(seek_item(path, n, &link.describe(nodes), owner));
            }
            diagram = diagram.child(lane);
        }
        let ink = tone(i);
        diagram = diagram.child(
            col()
                .id(("study-route-node", i))
                .debug_selector(move || format!("study-route-node-{i}"))
                .flex_1()
                .max_w(px(126.))
                .min_h(px(108.))
                .rounded(px(14.))
                .border_1()
                .border_color(ink.opacity(0.30))
                .bg(ink.opacity(0.08))
                .justify_center()
                .items_center()
                .gap(px(10.))
                .child(kit_icon(node.icon_name().unwrap_or("globe"), 34., ink).flex_none())
                .child(
                    label(node.label.clone(), fg_color())
                        .w_full()
                        .text_center()
                        .text_size(px(14.))
                        .font_weight(WEIGHT_SEMIBOLD),
                ),
        );
    }
    diagram
}

#[cfg(all(test, feature = "workspace-tests", debug_assertions))]
mod tests {
    use super::RouteNode;
    use gpui::AssetSource;

    #[test]
    fn route_icons_are_bundled() {
        for name in [
            "phone", "computer", "server", "cloud", "database", "user", "file", "globe",
        ] {
            let node = RouteNode {
                label: String::new(),
                icon: name.into(),
            };
            let path = format!("icons/{}.svg", node.icon_name().unwrap());
            let asset = crate::DesktopAssets.load(&path).unwrap();
            assert!(asset.is_some_and(|bytes| !bytes.is_empty()), "{path}");
        }
    }
}
