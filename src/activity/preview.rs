use super::{
    capture::{Permit, Signal},
    classify::classify,
    model::Activity,
    storage::Vault,
    timeline::{Observation, Sample},
    worker::{Input, Worker},
};
use anyhow::{Context as _, ensure};
use gpui::{px, size};

#[derive(Default)]
struct Synthetic(usize);
impl Input for Synthetic {
    fn poll(&mut self, _: &Permit) -> (Sample, Signal, Vec<Activity>) {
        let i = self.0 / 6 % 4;
        self.0 += 1;
        let activity = match i {
            0 => classify(
                "msedge",
                "Web 开发文档 - Microsoft Edge",
                Some("developer.mozilla.org"),
            ),
            1 => classify("acrord32", "组件交互说明.pdf - Adobe Acrobat", None),
            2 => classify("code", "index.ts - greenhouse - Visual Studio Code", None),
            _ => classify("figma", "交互稿", None),
        };
        (
            Sample::from(Observation {
                key: i as u64,
                activity,
                scene_changed: false,
            }),
            Signal::Observing,
            vec![],
        )
    }
}

pub(super) fn show() -> anyhow::Result<()> {
    let root = std::path::PathBuf::from(
        std::env::var_os("QINGYE_ACTIVITY_REVIEW").context("请先运行 preview_journal")?,
    )
    .canonicalize()?;
    ensure!(
        root.starts_with(std::env::temp_dir().canonicalize()?)
            && root.join("record.json").is_file(),
        "验收只能使用临时样例目录"
    );
    let vault = Vault(root.join("GXboard").join("activity"));
    let initial = if std::env::var_os("QINGYE_ACTIVITY_NARROW").is_some() {
        size(px(720.), px(520.))
    } else {
        size(px(1080.), px(740.))
    };
    super::app::open(vault, Worker::with_input::<Synthetic>, initial)
}
