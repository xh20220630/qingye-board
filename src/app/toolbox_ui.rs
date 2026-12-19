use super::{GxboardApp, state::InputId};
use crate::theme::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, tab::TabBar};

pub(super) fn image_link(path: &str, markdown: bool) -> Result<String, String> {
    let path = std::path::Path::new(path.trim());
    if std::fs::metadata(path)
        .map_err(|_| "没有找到图片文件")?
        .len()
        > 32 * 1024 * 1024
    {
        return Err("请选择 32 MiB 以内的图片".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mime = ::image::guess_format(&bytes)
        .map_err(|_| "无法识别图片格式")?
        .to_mime_type();
    let src = format!("data:{mime};base64,{}", STANDARD.encode(bytes));
    Ok(if markdown {
        format!("![图片]({src})")
    } else {
        src
    })
}

impl GxboardApp {
    pub(super) fn pick_tool(&mut self, id: usize, cx: &mut Context<Self>) {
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
        let width = window.viewport_size().width.as_f32() - self.rail_width(window) - self.dock_width(window);
        let tabs = TabBar::new("toolbox-pages")
            .underline()
            .children(["AI 工具集", "图床", "笔记"])
            .selected_index(if current == 2 { 1 } else { 0 })
            .on_click(cx.listener(|app, i: &usize, _, cx| app.pick_tool([0, 2, 1][*i], cx)));
        div()
            .size_full()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .bg(surface_color())
            .child(div().px(px(18.)).flex_none().child(tabs))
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
        div()
            .id("image-host")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(26.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .text_size(px(21.))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .child("图床"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(fg_muted())
                    .child("生成本地链接，或上传到已保存的 WebDAV 目录。"),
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
                            app.open_file(cx, |a, p, _| {
                                a.features.forms.tool_input = p.display().to_string();
                                a.features.toolbox.output.clear();
                                a.features.toolbox.error.clear();
                            })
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
                            a.features.toolbox.error.clear();
                            a.features.toolbox.output.clear();
                            cx.notify()
                        })
                        .disabled(state.busy),
                    ),
            )
            .when(!state.error.is_empty(), |s| {
                s.child(div().text_color(rgb(0xd34238)).child(state.error.clone()))
            })
            .when(!state.output.is_empty(), |s| {
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .p(px(14.))
                        .rounded(px(10.))
                        .bg(inset_color())
                        .child(
                            div()
                                .flex_1()
                                .truncate()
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
            })
            .child(self.storage_panel(false, cx))
            .into_any_element()
    }

    fn image_action(&mut self, i: usize, cx: &mut Context<Self>) {
        let state = &mut self.features.toolbox;
        if state.busy {
            return;
        }
        state.busy = true;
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
                        Ok(out) => state.output = out,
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
