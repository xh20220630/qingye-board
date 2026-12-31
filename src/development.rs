//! 开发实例的辅助功能。此模块仅在开启 dev-tools 的调试构建中存在。
mod playground;

use crate::{store::PersistentState, theme};
use gpui::{App, AppContext as _, Entity, Window};
use gpui_component::Root;
use notify::{Event, RecursiveMode, Watcher};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

pub fn preview_root(window: &mut Window, cx: &mut App) -> Entity<Root> {
    playground::root(window, cx)
}

pub fn last_page() -> Option<usize> {
    // 索引与 studio::page_index 对应，损坏或不认识的值回到工作台。
    let raw = fs::read_to_string(PersistentState::store_dir().join("dev-desktop-page")).ok()?;
    raw.trim().parse().ok().filter(|&page| page <= 11)
}

pub fn remember_page(page: usize) {
    // 页面索引来自最终导航状态，包含快捷键和笔记等非 go() 入口。
    // 每次实际切页只写一个数字，不在动画帧上重复访问磁盘。
    static LAST: AtomicUsize = AtomicUsize::new(usize::MAX);
    if LAST.swap(page, Ordering::Relaxed) != page {
        let dir = PersistentState::store_dir();
        if let Err(error) = fs::create_dir_all(&dir)
            .and_then(|_| fs::write(dir.join("dev-desktop-page"), page.to_string()))
        {
            eprintln!("[dev] 页面位置未保存：{error}");
        }
    }
}

const THEMES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/themes");

fn read_files() -> anyhow::Result<[String; 4]> {
    use anyhow::Context;
    let read = |name: &'static str| fs::read_to_string(Path::new(THEMES).join(name)).context(name);
    Ok([
        read("light.json")?,
        read("dark.json")?,
        read("spacing.json")?,
        read("typography.json")?,
    ])
}

fn apply_files(files: [String; 4]) -> anyhow::Result<bool> {
    theme::reload(files.each_ref().map(String::as_str))
}

pub fn load_initial_theme() {
    // 在创建窗口前等待首次有效配置，修好启动时损坏的 JSON 即可继续，不必重跑命令。
    let mut last_error = String::new();
    while let Err(error) = read_files().and_then(apply_files) {
        let message = format!("{error:#}");
        if message != last_error {
            eprintln!("[dev] 正等待有效主题：{message}");
            last_error = message;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

pub fn init(cx: &mut App) {
    // dx 将标准错误标成失败，正常的开发状态写入标准输出。
    println!("[dev] 数据目录 {}", PersistentState::store_dir().display());
    if let Err(error) = watch_theme(cx) {
        eprintln!("[dev] 无法监听主题：{error}");
    }
}

fn watch_theme(cx: &mut App) -> anyhow::Result<()> {
    // 监听父目录而非文件句柄，兼容编辑器通过重命名替换文件的保存方式。
    // 有界通道合并重复事件，空闲时不会定时读取文件或重绘窗口。
    let (send, receive) = async_channel::bounded(1);
    let mut watcher =
        notify::recommended_watcher(move |event: notify::Result<Event>| match event {
            Ok(event) if !event.kind.is_access() => {
                let _ = send.try_send(());
            }
            Err(error) => eprintln!("[dev] 主题目录监听错误：{error}"),
            _ => {}
        })?;
    watcher.watch(Path::new(THEMES), RecursiveMode::NonRecursive)?;
    cx.spawn(async move |cx| {
        let _watcher = watcher;
        // 注册监听后立刻补读一次，覆盖启动读取与订阅之间的保存事件。
        loop {
            let files = cx.background_spawn(async { read_files() }).await;
            match files.and_then(apply_files) {
                Ok(true) => {
                    cx.update(theme::sync_components);
                    println!("[dev] 已刷新主题");
                }
                Ok(false) => {}
                Err(error) => eprintln!("[dev] 主题未更新：{error:#}"),
            }
            if receive.recv().await.is_err() {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let _ = receive.try_recv();
        }
    })
    .detach();
    Ok(())
}
