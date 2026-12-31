use super::GxboardApp;
use gpui::{Context, ParentElement};
use gpui_component::dialog::{Dialog, DialogFooter};

#[derive(Default)]
pub(super) struct Recovery {
    pub(super) exit_warning: Option<String>,
}

impl GxboardApp {
    pub(crate) fn review_quit(&mut self, cx: &mut Context<Self>) -> bool {
        if self.recovery.exit_warning.is_some() {
            return true;
        }
        self.flush_drafts();
        let mut reasons = vec![];
        if !self.features.logic.flush(cx) {
            reasons.push("逻辑画布有未保存的内容");
        }
        let notes = &self.features.notes;
        if notes.draft_error && (notes.written != notes.revision || self.note_dirty()) {
            reasons.push("笔记草稿未能写入本机");
        }
        if self.unsaved_environment() {
            reasons.push("环境变量有未提交的更改");
        }
        if reasons.is_empty() {
            return false;
        }
        self.recovery.exit_warning = Some(format!(
            "{}。退出会丢失未保存的内容，建议先返回处理。",
            reasons.join("。")
        ));
        cx.notify();
        true
    }

    pub(super) fn quit_dialog(
        &self,
        dialog: Dialog,
        warning: String,
        cx: &mut Context<Self>,
    ) -> Dialog {
        dialog.title("仍有内容未保存").description(warning).footer(
            DialogFooter::new()
                .child(self.icon_action(
                    "exit-unsaved",
                    "log-out",
                    "放弃并退出",
                    false,
                    cx,
                    |_, cx| cx.quit(),
                ))
                .child(self.icon_action(
                    "return-to-editor",
                    "arrow-left",
                    "继续编辑",
                    true,
                    cx,
                    |app, cx| {
                        app.recovery.exit_warning = None;
                        cx.notify();
                    },
                )),
        )
    }
}
