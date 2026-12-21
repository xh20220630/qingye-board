//! 纯图标操作复用工作台线性图标和提示。只在这里绑定动作、控件 ID 和可访问名称，
//! 避免复制完成的反馈由图标文件名决定，或把清空记录误读为删除选中行。
#[derive(Clone, Copy)]
pub(in crate::app) enum RequestTool {
    CopyRows,
    RemoveRows,
    CopyResponse,
    EditPort,
    ClearCapture,
}

impl RequestTool {
    pub(super) fn presentation(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::CopyRows => ("kv-copy", "copy", "复制勾选内容"),
            Self::RemoveRows => ("kv-trash", "trash", "删除勾选行"),
            Self::CopyResponse => ("copy-response", "copy", "复制响应"),
            Self::EditPort => ("edit-port", "pencil", "编辑监听端口"),
            Self::ClearCapture => ("capture-clear", "trash", "清空抓包记录"),
        }
    }

    pub(super) fn is_copy(self) -> bool {
        matches!(self, Self::CopyRows | Self::CopyResponse)
    }
}
