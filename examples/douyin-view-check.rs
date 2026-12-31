#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("此实验依赖 Windows WebView2");
}

#[cfg(windows)]
fn main() {
    demo::run();
}

#[cfg(windows)]
mod demo {
    use douyin_brige::open_check::visible::{Item, PENDING, Page, Step, Update, Viewer, Viewport};
    use gpui::{prelude::*, *};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{
        io::Write,
        sync::{Arc, mpsc},
        time::Duration,
    };

    const PANEL: f32 = 344.;
    const SUB: u32 = 0xadaeba;
    const MINT: u32 = 0x76eed6;

    fn log(message: &str) {
        let _ = writeln!(std::io::stdout().lock(), "{message}");
    }

    fn row() -> Div {
        div().flex().items_center().gap(px(8.)).min_w_0()
    }

    fn col() -> Div {
        div().flex().flex_col().min_w_0().gap(px(8.))
    }

    fn icon(name: &str, color: u32) -> Svg {
        svg()
            .path(format!("icons/{name}.svg"))
            .size(px(16.))
            .text_color(rgb(color))
    }

    fn action(
        id: &'static str,
        symbol: &str,
        label: &'static str,
        primary: bool,
    ) -> impl IntoElement + InteractiveElement + StatefulInteractiveElement {
        let fg = if primary { 0x171621 } else { 0xe9e9ee };
        row()
            .id(id)
            .cursor_pointer()
            .aria_label(label)
            .justify_center()
            .h(px(37.))
            .flex_1()
            .rounded(px(9.))
            .bg(rgb(if primary { 0xeeeaff } else { 0x313137 }))
            .text_color(rgb(fg))
            .hover(move |s| s.bg(rgb(if primary { 0xd8d0ff } else { 0x42424c })))
            .child(icon(symbol, fg))
            .child(label)
    }

    struct Preview {
        viewer: Option<Viewer>,
        logo: Arc<Image>,
        status: String,
        running: bool,
        generation: u64,
        feed: Vec<Item>,
        search: Vec<Item>,
        detail: Vec<Item>,
        page: Page,
    }

    impl Preview {
        fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
            cx.on_next_frame(window, |this, window, cx| {
                let hwnd =
                    HasWindowHandle::window_handle(&*window)
                        .ok()
                        .and_then(|h| match h.as_raw() {
                            RawWindowHandle::Win32(handle) => Some(handle.hwnd),
                            _ => None,
                        });
                // Viewer 在此窗口所属的 UI 线程上创建，并在关窗回调中先于 HWND 释放。
                let first = if std::env::args().nth(1).as_deref() == Some("--search-ai") {
                    Page::Search
                } else {
                    Page::Feed
                };
                let result = hwnd
                    .ok_or("窗口句柄无效")
                    .and_then(|h| unsafe { Viewer::open(h) });
                match result {
                    Ok(viewer) => {
                        this.viewer = Some(viewer);
                        this.resize(window);
                        this.status =
                            "已复用本机浏览器档案。看到头像后可直接读取，官网提示未登录时再扫码。"
                                .into();
                        log("ui=ready");
                        this.read_when_ready(Some(first), true, cx);
                    }
                    Err(e) => {
                        log(e);
                        this.status = e.into();
                    }
                }
                cx.notify();
            });
            cx.observe_window_bounds(window, |a, w, _| a.resize(w))
                .detach();
            let weak = cx.weak_entity();
            window.on_window_should_close(cx, move |_, cx| {
                let _ = weak.update(cx, |a, _| {
                    a.generation += 1;
                    a.viewer.take();
                    log("ui=closed");
                });
                cx.quit();
                false
            });
            Self {
                viewer: None,
                logo: Arc::new(Image::from_bytes(
                    ImageFormat::Png,
                    include_bytes!("../assets/studio/douyin.png").to_vec(),
                )),
                status: "正在打开 www.douyin.com…".into(),
                running: false,
                generation: 0,
                feed: vec![],
                search: vec![],
                detail: vec![],
                page: Page::Feed,
            }
        }

        fn resize(&self, window: &Window) {
            if let Some(viewer) = &self.viewer {
                let s = window.viewport_size();
                let scale = window.scale_factor();
                viewer.resize(
                    ((f32::from(s.width) - PANEL) * scale).round() as i32,
                    (f32::from(s.height) * scale).round() as i32,
                );
            }
        }

        fn received(
            &mut self,
            result: Result<Viewport, &'static str>,
            expected: Option<Page>,
            cx: &mut Context<Self>,
        ) {
            self.running = false;
            match result {
                Err(message) => {
                    log(message);
                    self.status = message.into();
                }
                Ok(batch) if expected.is_some_and(|p| p != batch.page) => {
                    self.status = "页面还没切换，请确认左侧内容后重新读取。".into();
                    log("ui=unexpected_page");
                }
                Ok(batch) if batch.ad => {
                    log("page=Feed ad=true");
                    self.status = "当前播放器显示广告。普通作品未更新，可切换视频后再读。".into();
                }
                Ok(batch) => {
                    let count = batch.rows.len();
                    let links = batch.rows.iter().filter(|r| r.video.is_some()).count();
                    let titles = batch.rows.iter().filter(|r| !r.title.is_empty()).count();
                    let complete = batch
                        .rows
                        .iter()
                        .filter(|r| r.video.is_some() && !r.title.is_empty())
                        .count();
                    let derived = batch
                        .rows
                        .iter()
                        .filter(|r| r.video.is_some() && r.derived)
                        .count();
                    log(&format!(
                        "page={:?} rows={count} titles={titles} links={links} complete={complete} derived={derived}",
                        batch.page
                    ));
                    if count == 0 {
                        self.status = if batch.page == Page::Feed {
                            "请点左侧「推荐」，切换到普通视频后点击「读取本页」。".into()
                        } else {
                            "未找到可见作品，请等页面加载完再读。上次结果已保留。".into()
                        };
                    } else {
                        self.page = batch.page;
                        match batch.page {
                            Page::Feed => self.feed = batch.rows,
                            Page::Search => self.search = batch.rows,
                            Page::Detail => self.detail = batch.rows,
                        }
                        self.status = if complete == count {
                            format!("已读取 {count} 条作品，均有标题和链接。")
                        } else if links == 0 {
                            format!("已读取 {titles} 个标题。当前页面未提供作品链接。")
                        } else {
                            format!("已读取 {titles} 个标题、{links} 个链接，{complete} 条完整。")
                        };
                    }
                }
            }
            cx.notify();
        }

        fn scan(&mut self, target: Option<Page>, cx: &mut Context<Self>) {
            let Some(viewer) = &self.viewer else { return };
            if self.running {
                return;
            }
            if target.is_some()
                && let Err(e) = viewer.home()
            {
                self.status = e.into();
                cx.notify();
                return;
            }
            self.read_when_ready(target, target.is_some(), cx);
        }

        fn read_when_ready(&mut self, target: Option<Page>, loading: bool, cx: &mut Context<Self>) {
            self.generation += 1;
            let stamp = self.generation;
            self.running = true;
            self.status = match target {
                Some(Page::Search) => "正在打开抖音官网的 AI 视频搜索…",
                Some(_) => "正在打开抖音首页…",
                None if loading => "正在重新加载官网…",
                None => "正在读取当前一屏…",
            }
            .into();
            cx.notify();
            cx.spawn(async move |owner, cx| {
                let mut step = if target == Some(Page::Search) {
                    Step::SubmitAi
                } else {
                    Step::Read
                };
                let mut retries = if loading { 9 } else { 0 };
                let outcome = loop {
                    if loading {
                        cx.background_executor()
                            .timer(Duration::from_millis(1050))
                            .await;
                    }
                    let Ok(rx) = owner.update(cx, |this, _| {
                        if this.generation != stamp {
                            return Err("操作已取消");
                        }
                        this.viewer.as_ref().ok_or("窗口已关闭")?.scan(step)
                    }) else {
                        return;
                    };
                    let outcome = match rx {
                        Err(e) => Err(e),
                        Ok(rx) => {
                            let mut result = Err("读取超时，原清单已保留");
                            for _ in 0..80 {
                                cx.background_executor()
                                    .timer(Duration::from_millis(80))
                                    .await;
                                match rx.try_recv() {
                                    Ok(data) => {
                                        result = data;
                                        break;
                                    }
                                    Err(mpsc::TryRecvError::Disconnected) => {
                                        result = Err("页面已切换，请重新读取");
                                        break;
                                    }
                                    Err(mpsc::TryRecvError::Empty) => {}
                                }
                            }
                            result
                        }
                    };
                    let outcome = match outcome {
                        Ok(Update::Loaded(batch)) => Ok(batch),
                        Ok(Update::Next(next)) => {
                            step = next;
                            Err(PENDING)
                        }
                        Err(e) => Err(e),
                    };
                    // 等待官网异步渲染，每次提交和分类选择完成后只进入下一步。
                    if retries > 0
                        && (matches!(&outcome, Err(e) if *e == PENDING)
                            || outcome.as_ref().is_ok_and(|batch| {
                                !batch.ad
                                    && (target.is_some_and(|page| page != batch.page)
                                        || batch.rows.is_empty()
                                        || batch.rows.iter().all(|r| r.title.is_empty()))
                            }))
                    {
                        retries -= 1;
                        continue;
                    }
                    if target == Some(Page::Search) && matches!(outcome, Err(PENDING)) {
                        break Err(douyin_brige::open_check::visible::MANUAL);
                    }
                    break outcome;
                };
                let _ = owner.update(cx, |this, cx| {
                    if this.generation == stamp {
                        this.received(outcome, target, cx);
                    }
                });
            })
            .detach();
        }

        fn list(&self, page: Page) -> &[Item] {
            match page {
                Page::Feed => &self.feed,
                Page::Search => &self.search,
                Page::Detail => &self.detail,
            }
        }
    }

    impl Render for Preview {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut tabs = row().gap(px(14.));
            for (i, (page, label)) in [
                (Page::Feed, "首页"),
                (Page::Search, "搜索"),
                (Page::Detail, "作品"),
            ]
            .into_iter()
            .enumerate()
            {
                let n = self.list(page).len();
                if page == Page::Detail && n == 0 {
                    continue;
                }
                let active = page == self.page;
                tabs = tabs.child(
                    div()
                        .id(("result-tab", i))
                        .cursor_pointer()
                        .py(px(7.))
                        .text_color(rgb(if active { MINT } else { SUB }))
                        .border_b_2()
                        .border_color(rgb(if active { MINT } else { 0x1e1e22 }))
                        .on_click(cx.listener(move |a, _, _, c| {
                            a.page = page;
                            c.notify();
                        }))
                        .child(format!("{label}  {n}")),
                );
            }
            let rows = self.list(self.page);
            let mut list = col()
                .id("dy-view-rows")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll();
            if rows.is_empty() {
                list = list.child(
                    col()
                        .pt(px(38.))
                        .items_center()
                        .text_color(rgb(SUB))
                        .child(icon("layers", SUB))
                        .child("本次窗口还没有结果"),
                );
            }
            for (i, item) in rows.iter().enumerate() {
                let mut card = col()
                    .flex_none()
                    .bg(rgb(0x29292e))
                    .rounded(px(10.))
                    .p(px(12.))
                    .child(div().line_clamp(3).child(if item.title.is_empty() {
                        "标题未显示".to_string()
                    } else {
                        item.title.clone()
                    }));
                if let Some(video) = &item.video {
                    let url = video.url();
                    let work = video.clone();
                    card = card.child(
                        row()
                            .id(("verify", i))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(rgb(0xc7befc))
                            .child(icon("arrow-up-right", 0xc7befc))
                            .child(if item.derived {
                                "按作品编号核对原页"
                            } else {
                                "在左侧打开原页"
                            })
                            .on_click(cx.listener(move |a, _, _, cx| {
                                if a.running {
                                    return;
                                }
                                if let Some(v) = &a.viewer {
                                    a.status = match v.open_work(&work) {
                                        Ok(()) => {
                                            log("ui=opened_work");
                                            "请在左侧核对作品是否与标题一致。".into()
                                        }
                                        Err(e) => e.into(),
                                    };
                                    cx.notify();
                                }
                            })),
                    );
                    card = card.child(
                        row()
                            .id(("copy", i))
                            .cursor_pointer()
                            .text_color(rgb(MINT))
                            .text_size(px(12.))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                a.status = "已复制作品原链接。".into();
                                cx.notify();
                            }))
                            .child(icon("copy", MINT))
                            .child("复制链接")
                            .child(div().flex_1())
                            .child(format!("#{}", video.id)),
                    );
                } else {
                    card = card.child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(SUB))
                            .child("仅预览 · 页面未提供原链接"),
                    );
                }
                list = list.child(card);
            }
            let side = col()
                .w(px(PANEL))
                .h_full()
                .flex_none()
                .p(px(18.))
                .gap(px(13.))
                .bg(rgb(0x1e1e22))
                .text_color(rgb(0xf2f2f6))
                .text_size(px(14.))
                .line_height(px(21.))
                .child(
                    row()
                        .gap(px(11.))
                        .child(img(self.logo.clone()).size(px(40.)).rounded(px(10.)))
                        .child(
                            col()
                                .gap_0()
                                .child(
                                    div()
                                        .text_size(px(17.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("抖音 · 本机档案"),
                                )
                                .child(
                                    div()
                                        .text_color(rgb(SUB))
                                        .text_size(px(12.))
                                        .child("青野  /  douyin-brige"),
                                ),
                        ),
                )
                .child(
                    row().child(
                        action(
                            "read",
                            "layers",
                            if self.running {
                                "读取中…"
                            } else {
                                "读取本页"
                            },
                            true,
                        )
                        .on_click(cx.listener(|a, _, _, c| a.scan(None, c))),
                    ),
                )
                .child(
                    row()
                        .child(
                            action("home", "house", "官网首页", false)
                                .on_click(cx.listener(|a, _, _, c| a.scan(Some(Page::Feed), c))),
                        )
                        .child(
                            action("search", "search", "搜索 AI", false)
                                .on_click(cx.listener(|a, _, _, c| a.scan(Some(Page::Search), c))),
                        ),
                )
                .when(
                    self.viewer.as_ref().is_some_and(Viewer::can_reload) && !self.running,
                    |side| {
                        side.child(row().child(
                            action("reload", "refresh-cw", "重新加载官网", false).on_click(
                                cx.listener(|a, _, _, cx| {
                                    if let Some(v) = &a.viewer {
                                        if let Err(e) = v.reload() {
                                            a.status = e.into();
                                            cx.notify();
                                            return;
                                        }
                                        a.read_when_ready(None, true, cx);
                                    }
                                }),
                            ),
                        ))
                    },
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(0xc5c6d2))
                        .child(self.status.clone()),
                )
                .child(tabs)
                .child(list)
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(SUB))
                        .child("登录保留在本机，关窗仅清空结果。退出账号请在左侧官网操作。"),
                );
            row()
                .size_full()
                .gap_0()
                .bg(rgb(0x111114))
                .child(div().flex_1())
                .child(side)
        }
    }

    pub fn run() {
        gpui_platform::application()
            .with_assets(gpui_kit_assets::AllAssets)
            .run(|cx| {
                let bounds = Bounds::centered(None, size(px(1240.), px(752.)), cx);
                cx.open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        titlebar: Some(TitlebarOptions {
                            title: Some("青野 · 抖音本机档案   |   www.douyin.com".into()),
                            ..Default::default()
                        }),
                        window_min_size: Some(size(px(980.), px(560.))),
                        ..Default::default()
                    },
                    |window, cx| cx.new(|cx| Preview::new(window, cx)),
                )
                .detach_and_log_err(cx);
                cx.activate(true);
            });
    }
}
