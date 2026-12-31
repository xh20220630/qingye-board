use super::{art::Illustration, kit_icon, motion};
use crate::theme::*;
use gpui::{prelude::*, *};
use std::time::Duration;

#[derive(IntoElement)]
pub(crate) struct Loading {
    label: SharedString,
    art: Option<&'static Illustration>,
    centered: bool,
}

impl Loading {
    pub(crate) fn inline(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            art: None,
            centered: false,
        }
    }

    pub(crate) fn banner(label: impl Into<SharedString>, art: &'static Illustration) -> Self {
        Self {
            art: Some(art),
            ..Self::inline(label)
        }
    }

    pub(crate) fn panel(label: impl Into<SharedString>, art: &'static Illustration) -> Self {
        Self {
            centered: true,
            ..Self::banner(label, art)
        }
    }
}

impl RenderOnce for Loading {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let animate = window.is_visible() && !cx.reduce_motion();
        let indicator = kit_icon(
            if animate { "loader-circle" } else { "clock" },
            16.,
            tone(0),
        )
        .flex_none()
        .when(animate, |icon| {
            icon.with_timed_transformation(
                TimedTransformation::rotation(
                    Duration::from_millis(motion::REVEAL * 4),
                    Transformation::default(),
                )
                .with_max_fps(30.),
            )
        });
        let label = div()
            .flex()
            .items_center()
            .min_w_0()
            .gap(px(8.))
            .text_size(px(if self.centered { 15. } else { 13. }))
            .text_color(fg_color())
            .child(indicator)
            .child(div().min_w_0().child(self.label));
        let mut view = div()
            .flex()
            .items_center()
            .min_w_0()
            .gap(px(10.))
            .when(self.centered, |s| s.flex_col().justify_center().w_full());
        if let Some(art) = self.art {
            let width = if self.centered { 196. } else { 86. };
            let mut scene = div()
                .relative()
                .flex_none()
                .w(px(width))
                .h(px(width * 0.55))
                .child(art.image().size_full());
            // 只让绘制层的星光移动，等待期间无需反复布局整张清单。
            if self.centered {
                for (i, x, y) in [(0, 0.08, 0.15), (1, 0.84, 0.54)] {
                    let rise = Transformation::translate(point(px(0.), px(-4.)));
                    let dim = Transformation::alpha(0.3);
                    let (from, to) = if i == 0 { (dim, rise) } else { (rise, dim) };
                    scene = scene.child(
                        kit_icon("sparkles", 15., tone(if i == 0 { 0 } else { 3 }))
                            .absolute()
                            .left(px(x * width))
                            .top(px(y * width * 0.55))
                            .when(animate && !window.last_input_was_keyboard(), |icon| {
                                icon.with_timed_transformation(
                                    TimedTransformation::new(Duration::from_millis(
                                        motion::SETTLE * 4,
                                    ))
                                    .from(from)
                                    .to(to)
                                    .alternate()
                                    .with_easing(Easing::EaseInOut)
                                    .with_max_fps(30.),
                                )
                            }),
                    );
                }
            }
            view = view.child(scene);
        }
        view.child(label)
    }
}
