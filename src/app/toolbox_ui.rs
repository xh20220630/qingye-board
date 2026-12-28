use super::{GxboardApp, cast, state::InputId};
use crate::theme::*;
use crate::ui::workspace as ws;
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{prelude::*, *};
use gpui_component::Disableable;

pub(super) fn image_link(path: &str, markdown: bool) -> Result<String, String> {
    let (bytes, format) = crate::image_import::read(path)?;
    let mime = format.to_mime_type();
    let src = format!("data:{mime};base64,{}", STANDARD.encode(bytes));
    Ok(if markdown {
        format!("![图片]({src})")
    } else {
        src
    })
}

impl GxboardApp {
    pub(super) fn pick_tool(&mut self, id: usize, cx: &mut Context<Self>) {
        if id == cast::TOOL {
            self.open_cast(cx);
            return;
        }
        self.features.toolbox.category = match id {
            1 | 2 => id,
            _ => 0,
        };
        self.features.active_input = None;
        if id == 2 {
            self.remember("tool:data-url".into());
        }
        cx.notify();
    }
    pub(super) fn render_toolbox_workspace(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self.features.toolbox.category;
        if current == 1 {
            return self.render_notes_manager(cx);
        }
        let width = window.viewport_size().width.as_f32()
            - self.rail_width(window)
            - self.dock_width(window);
        // 顶部 tab 只控制工具切换，笔记仍使用独立的沉浸式编辑区。
        let tabs = crate::ui::text_tabs(
            "toolbox-pages",
            if current == 2 { 1 } else { 0 },
            &["AI 工具集", "图床", "青野投屏", "笔记"],
        )
        .on_click(cx.listener(|app, i: &usize, _, cx| app.pick_tool([0, 2, cast::TOOL, 1][*i], cx)));
        div()
            .size_full()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .bg(surface_color())
            .child(ws::header().child(tabs))
            .child(if current == 2 {
                self.image_host(cx)
            } else {
                self.render_ai_catalog(width, window, cx)
            })
            .into_any_element()
    }
    fn image_host(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.features.toolbox;
        let disabled = state.busy || self.features.forms.tool_input.trim().is_empty();
        // 图片转换和存储设置按同一列宽排版。输出只截短显示，复制时保留完整文本。
        let intro = "选择图片后自动生成 Data URL。也可以粘贴路径，上传需单独操作。";
        let card = ws::panel()
            .flex_none()
            .gap(px(16.))
            .p(px(20.))
            .child(ws::heading("file-image", "图床"))
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(fg_muted())
                    .child(intro),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(self.input_box(
                        InputId::ToolInput,
                        "选择图片或输入本地文件路径",
                        cx,
                    )))
                    .child(
                        self.action("pick-image", "选择图片", false, cx, |app, cx| {
                            app.pick_image(cx)
                        })
                        .disabled(state.busy),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .children(
                        ["Data URL", "Markdown 链接", "上传图片"]
                            .into_iter()
                            .enumerate()
                            .map(|(i, l)| {
                                self.action(("image-action", i), l, i == 2, cx, move |a, cx| {
                                    a.image_action(i, cx)
                                })
                                .disabled(disabled)
                            }),
                    )
                    .when(state.busy, |s| {
                        s.child(gpui_component::spinner::Spinner::new())
                    })
                    .child(div().flex_1())
                    .child(
                        self.action("reset-image", "清空", false, cx, |a, cx| {
                            a.features.forms.tool_input.clear();
                            a.state.last_image.clear();
                            a.persist();
                            a.features.toolbox.error.clear();
                            a.features.toolbox.output.clear();
                            cx.notify()
                        })
                        .disabled(state.busy),
                    ),
            )
            .when(
                !self.state.last_image.is_empty()
                    && self.state.last_image != self.features.forms.tool_input,
                |s| {
                    s.child(
                        self.action(
                            "last-image",
                            "恢复上次图片路径",
                            false,
                            cx,
                            |a, cx| {
                                a.features.forms.tool_input = a.state.last_image.clone();
                                a.features.toolbox.error.clear();
                                a.features.toolbox.output.clear();
                                cx.notify()
                            },
                        )
                        .disabled(state.busy),
                    )
                },
            )
            .when(!state.error.is_empty(), |s| {
                s.child(
                    super::feedback::notice(true, "处理失败", state.error.clone()).child(
                        self.action("retry-image", "重试", false, cx, |a, cx| {
                            if let Some(i) = a.features.toolbox.last_action {
                                a.image_action(i, cx)
                            } else {
                                a.pick_image(cx)
                            }
                        })
                        .disabled(state.busy),
                    ),
                )
            })
            .when(!state.output.is_empty(), |s| {
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .p(px(14.))
                        .rounded(px(spacing().radius))
                        .border_1()
                        .border_color(border_soft())
                        .bg(inset_color())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_family(MONO)
                                .text_size(px(13.))
                                .child(state.output.chars().take(180).collect::<String>()),
                        )
                        .child(self.action(
                            "copy-image-link",
                            "复制链接",
                            false,
                            cx,
                            |a, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    a.features.toolbox.output.clone(),
                                ));
                                a.set_toast("已复制完整链接", cx)
                            },
                        )),
                )
            });
        div()
            .id("image-host")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(18.))
            .flex()
            .flex_col()
            .items_center()
            .bg(rail_color())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w_full()
                    .max_w(px(884.))
                    .gap(px(16.))
                    .child(card)
                    .child(self.storage_panel(false, cx)),
            )
            .into_any_element()
    }

    fn pick_image(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.features.toolbox;
        if state.busy {
            return;
        }
        state.busy = true;
        state.error.clear();
        state.last_action = None;
        let before = self.features.forms.tool_input.clone();
        let task = cx.background_spawn(async { crate::image_import::choose() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |a, cx| {
                a.features.toolbox.busy = false;
                if before == a.features.forms.tool_input {
                    match result {
                        Ok(Some(path)) => {
                            a.features.forms.tool_input = path.clone();
                            a.features.toolbox.output.clear();
                            a.image_action(0, cx)
                        }
                        Ok(None) => {}
                        Err(e) => a.features.toolbox.error = e,
                    }
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn image_action(&mut self, i: usize, cx: &mut Context<Self>) {
        let state = &mut self.features.toolbox;
        if state.busy {
            return;
        }
        state.busy = true;
        state.last_action = Some(i);
        state.error.clear();
        state.output.clear();
        let path = self.features.forms.tool_input.clone();
        let current_path = path.clone();
        let storage = self.state.webdav.clone();
        let task = cx.background_spawn(async move {
            if i == 2 {
                super::storage::upload_image(&storage, &path)
            } else {
                image_link(&path, i == 1)
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |a, cx| {
                let state = &mut a.features.toolbox;
                state.busy = false;
                if a.features.forms.tool_input == current_path {
                    match result {
                        Ok(out) => {
                            state.output = out;
                            a.state.last_image = current_path.clone();
                            a.persist()
                        }
                        Err(e) => state.error = e,
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
