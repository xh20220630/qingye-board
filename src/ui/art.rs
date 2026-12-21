//! 原版工作台插画的统一入口。保留 SVG 中的色块、网点和描边，避免线性图标的
//! 单色着色器覆盖它们。桌面、各业务页面和 cargo ui 共用同一份已解码的图像资源。
use crate::theme::is_dark;
use gpui::{Image, ImageFormat, Img, ObjectFit, StyledImage, img};
use std::sync::{Arc, OnceLock};

pub(crate) struct Illustration {
    source: &'static str,
    variants: [OnceLock<Arc<Image>>; 2],
}

impl Illustration {
    const fn new(source: &'static str) -> Self {
        Self {
            source,
            variants: [const { OnceLock::new() }; 2],
        }
    }

    /// 仅在首次使用时调整暗背景上容易消失的装饰线，不改变主体色和轮廓。
    /// 亮暗分开缓存，来回切主题不重新分配 SVG，也不会在每次悬停时重建图像。
    pub(crate) fn image(&'static self) -> Img {
        let dark = is_dark();
        let image = self.variants[usize::from(dark)].get_or_init(|| {
            let bytes = if dark {
                self.source
                    .replace("#2e404b", "#b0c5cc")
                    .replace("#5985a5", "#95bbcd")
                    .replace("#dc5933", "#ff997a")
                    .into_bytes()
            } else {
                self.source.as_bytes().to_vec()
            };
            Arc::new(Image::from_bytes(ImageFormat::Svg, bytes))
        });
        img(image.clone()).object_fit(ObjectFit::Contain)
    }
}

// 场景插画和快捷入口分开命名。即便调整按钮顺序，图案也不能跟着序号串位。
pub(crate) static HELPER: Illustration =
    Illustration::new(include_str!("../../assets/studio/helper.svg"));
pub(crate) static FOLDER: Illustration =
    Illustration::new(include_str!("../../assets/studio/art-folder.svg"));
pub(crate) static STATION: Illustration =
    Illustration::new(include_str!("../../assets/studio/art-station.svg"));
pub(crate) static FLIGHT: Illustration =
    Illustration::new(include_str!("../../assets/studio/art-fly.svg"));
pub(crate) static DATABASE: Illustration =
    Illustration::new(include_str!("../../assets/studio/art-db.svg"));
pub(crate) static TERMINAL: Illustration =
    Illustration::new(include_str!("../../assets/studio/art-term.svg"));
pub(crate) static REQUEST: Illustration =
    Illustration::new(include_str!("../../assets/studio/art-api.svg"));
pub(crate) static SERVER: Illustration =
    Illustration::new(include_str!("../../assets/studio/art-server.svg"));
