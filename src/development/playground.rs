//! 只挂载实际组件和本地示例数据，不创建业务工作区或连接后台服务。
use crate::theme::*;
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, Root, WindowExt,
    button::{Button, ButtonVariants},
    dialog::DialogFooter,
    table::{Column, DataTable, TableDelegate, TableState},
};

pub(super) fn root(window: &mut Window, cx: &mut App) -> Entity<Root> {
    apply_theme("dark", "ink");
    sync_components(cx);
    let table = cx.new(|cx| TableState::new(Samples, window, cx));
    let view = cx.new(|_| Playground { table, clicks: 0 });
    cx.new(|cx| Root::new(view, window, cx))
}

struct Playground {
    table: Entity<TableState<Samples>>,
    clicks: usize,
}

// 使用 Kit 的虚拟表格和真实列配置，列拖动、选择与主题刷新均可直接检验。
struct Samples;
const ROWS: [[&str; 3]; 5] = [
    ["工作区", "background", "页面底色"],
    ["侧栏", "sidebar", "导航背景"],
    ["弹窗", "dialog", "正文与操作栏"],
    ["边框", "border", "控件轮廓"],
    ["次要文字", "muted", "说明文字"],
];

impl TableDelegate for Samples {
    fn columns_count(&self, _: &App) -> usize {
        3
    }
    fn rows_count(&self, _: &App) -> usize {
        ROWS.len()
    }

    fn column(&self, index: usize, _: &App) -> Column {
        let (key, name) = [("element", "组件"), ("token", "主题字段"), ("use", "用途")][index];
        Column::new(key, name).width(px(210.)).resizable(true)
    }

    fn render_td(
        &mut self,
        row: usize,
        column: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        div().child(ROWS[row][column])
    }
}

impl Render for Playground {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = if is_dark() {
            "切换浅色"
        } else {
            "切换深色"
        };
        let row = || div().flex().items_center().gap_3();
        div()
            .id("preview")
            .size_full()
            .overflow_y_scroll()
            .bg(bg_color())
            .font_family(FONT)
            .text_color(fg_color())
            .text_size(px(typography().body))
            .child(
                div()
                    .mx_auto()
                    .max_w(px(930.))
                    .p_8()
                    .flex()
                    .flex_col()
                    .gap_5()
                    .child(
                        row()
                            .justify_between()
                            .child(
                                div()
                                    .text_2xl()
                                    .font_weight(WEIGHT_BOLD)
                                    .child("GXboard  /  组件预览"),
                            )
                            .child(Button::new("mode").label(mode).on_click(|_, _, cx| {
                                apply_theme(if is_dark() { "light" } else { "dark" }, "ink");
                                sync_components(cx);
                            })),
                    )
                    .child(
                        div()
                            .text_color(fg_muted())
                            .child("编辑 assets/themes 下的 JSON，保存后可直接查看效果。"),
                    )
                    .child(div().h(px(1.)).bg(border()))
                    .child(div().font_weight(WEIGHT_SEMIBOLD).child("按钮与弹窗"))
                    .child(
                        row()
                            .child(Button::new("dialog").primary().label("打开弹窗").on_click(
                                |_, window, cx| {
                                    window.open_dialog(cx, |dialog, _, _| {
                                        // 弹窗保持打开时也重新读取参数，便于连续调试间距和颜色。
                                        dialog
                                            .p(px(spacing().dialog_padding))
                                            .title("弹窗预览")
                                            .description("修改主题文件，检查背景、圆角和操作栏。")
                                            .child(
                                                div()
                                                    .bg(inset_color())
                                                    .rounded(px(spacing().radius))
                                                    .p_3()
                                                    .child(format!(
                                                        "内边距 {} px   ·   圆角 {} px",
                                                        spacing().dialog_padding,
                                                        spacing().radius_lg
                                                    )),
                                            )
                                            .footer(
                                                DialogFooter::new().child(
                                                    Button::new("done")
                                                        .primary()
                                                        .label("完成")
                                                        .on_click(|_, window, cx| {
                                                            window.close_dialog(cx)
                                                        }),
                                                ),
                                            )
                                    });
                                },
                            ))
                            .child(
                                crate::app::command_button("count", false)
                                    .label(format!("点击 {} 次", self.clicks))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.clicks += 1;
                                        cx.notify();
                                    })),
                            )
                            .child(Button::new("reset").danger().label("清零").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.clicks = 0;
                                    cx.notify();
                                }),
                            ))
                            .child(Button::new("disabled").disabled(true).label("禁用")),
                    )
                    .child(
                        div()
                            .font_weight(WEIGHT_SEMIBOLD)
                            .child("数据表格 · 可拖动列宽"),
                    )
                    .child(
                        div()
                            .h(px(270.))
                            .bg(surface_color())
                            .child(DataTable::new(&self.table).stripe(true)),
                    ),
            )
    }
}
