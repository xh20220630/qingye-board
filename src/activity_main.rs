#![cfg_attr(not(test), windows_subsystem = "windows")]

mod activity;
mod dpapi;
mod listeners;
mod overlay;

// 独立入口只加载工作台的外观和前台网页识别，不初始化笔记、账户或托盘。
#[allow(dead_code, unused_imports)]
mod theme;
#[allow(dead_code, unused_imports)]
mod ui;
mod bookmarks {
    #[allow(dead_code)]
    pub(crate) mod browser;
}

fn main() {
    activity::run();
}
