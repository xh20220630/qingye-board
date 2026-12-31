use super::{
    capture::{Permit, still_current},
    evidence,
    model::Operation,
    screen,
};
use std::sync::mpsc::{self, Receiver, SyncSender};
use windows::{
    Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    Win32::{
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        },
        UI::Accessibility::*,
    },
};

pub(super) struct Reading {
    pub text: Vec<String>,
    pub selection: Option<Operation>,
    pub ocr_available: bool,
}

struct Query {
    hwnd: usize,
    pid: u32,
    title: String,
    permit: Permit,
    detail: bool,
    reply: SyncSender<Option<Reading>>,
}

impl Query {
    fn current(&self) -> bool {
        !self.permit.cancelled() && still_current(self.hwnd, self.pid, &self.title)
    }
}

fn selection(automation: &IUIAutomation2, pid: u32) -> Result<Option<Operation>, ()> {
    unsafe {
        let element = automation.GetFocusedElement().map_err(|_| ())?;
        if element.CurrentProcessId().ok() != Some(pid as i32)
            || !element.CurrentIsPassword().is_ok_and(|v| !v.as_bool())
        {
            return Err(());
        }
        let kind = element.CurrentControlType().map_err(|_| ())?;
        if kind == UIA_EditControlTypeId {
            return Err(());
        }
        let element = if [
            UIA_ListControlTypeId,
            UIA_TreeControlTypeId,
            UIA_TabControlTypeId,
            UIA_DataGridControlTypeId,
        ]
        .contains(&kind)
        {
            let Ok(selected) = element
                .GetCurrentPatternAs::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId)
                .and_then(|p| p.GetCurrentSelection())
            else {
                return Ok(None);
            };
            if selected.Length().ok() != Some(1) {
                return Ok(None);
            }
            let item = selected.GetElement(0).map_err(|_| ())?;
            if item.CurrentProcessId().ok() != Some(pid as i32)
                || !item.CurrentIsPassword().is_ok_and(|v| !v.as_bool())
            {
                return Err(());
            }
            item
        } else {
            element
        };
        let kind = element.CurrentControlType().map_err(|_| ())?;
        let controls = [
            (UIA_TabItemControlTypeId, "选中标签页"),
            (UIA_ListItemControlTypeId, "选中列表项"),
            (UIA_TreeItemControlTypeId, "选中树节点"),
            (UIA_DataItemControlTypeId, "选中数据项"),
        ];
        let Some((_, verb)) = controls.into_iter().find(|(id, _)| *id == kind) else {
            return Ok(None);
        };
        // 仅有键盘焦点不能说明发生过选择。要求系统明确报告该项已选中。
        let selected = element
            .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
            .and_then(|p| p.CurrentIsSelected())
            .is_ok_and(|v| v.as_bool());
        if !selected {
            return Ok(None);
        }
        let name = element.CurrentName().map_err(|_| ())?.to_string();
        Ok(evidence::selection(&name).map(|target| Operation {
            verb: verb.into(),
            target: Some(target),
            outcome: None,
        }))
    }
}

fn recognize(engine: &OcrEngine, frame: (i32, i32, Vec<u8>)) -> windows::core::Result<Vec<String>> {
    let (width, height, bytes) = frame;
    let writer = DataWriter::new()?;
    writer.WriteBytes(&bytes)?;
    drop(bytes);
    let buffer = writer.DetachBuffer()?;
    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        width,
        height,
        BitmapAlphaMode::Ignore,
    )?;
    let result = engine.RecognizeAsync(&bitmap)?.join()?;
    let mut lines = Vec::new();
    for line in result.Lines()? {
        let Some(first) = line.Words()?.into_iter().next() else {
            continue;
        };
        let bounds = first.BoundingRect()?;
        // 将正文和标题排在边栏、工具条之前，保留同一优先级内的自然阅读顺序。
        let secondary = bounds.X < width as f32 * 0.115 || bounds.X > width as f32 * 0.84;
        lines.push((secondary, line.Text()?.to_string()));
    }
    lines.sort_by_key(|(secondary, _)| *secondary);
    Ok(lines.into_iter().map(|(_, text)| text).collect())
}

fn examine(
    query: &Query,
    automation: &IUIAutomation2,
    engine: Option<&OcrEngine>,
) -> Option<Reading> {
    if !query.current() {
        return None;
    }
    let selected = selection(automation, query.pid).ok()?;
    if !query.current() {
        return None;
    }
    let mut text = Vec::new();
    if query.detail
        && let Some(engine) = engine
    {
        let frame = screen::key_frame(query.hwnd as _)?;
        if !query.current() {
            return None;
        }
        let lines = recognize(engine, frame).ok()?;
        if !query.current() || selection(automation, query.pid).ok()? != selected {
            return None;
        }
        text = evidence::excerpt(lines, &query.title);
    }
    if !query.current() {
        return None;
    }
    Some(Reading {
        text,
        selection: selected,
        ocr_available: engine.is_some(),
    })
}

fn read_loop(rx: Receiver<Query>) {
    let Ok(()) = (unsafe { RoInitialize(RO_INIT_MULTITHREADED) }) else {
        return;
    };
    let automation: windows::core::Result<IUIAutomation2> =
        unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) };
    if let Ok(automation) = automation {
        unsafe {
            let _ = automation.SetConnectionTimeout(450);
            let _ = automation.SetTransactionTimeout(450);
        }
        let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok();
        for query in rx {
            let result = examine(&query, &automation, engine.as_ref());
            let _ = query.reply.send(result);
        }
    }
    unsafe { RoUninitialize() };
}

#[derive(Default)]
pub(super) struct Reader {
    jobs: Option<SyncSender<Query>>,
}

impl Reader {
    pub fn request(
        &mut self,
        hwnd: usize,
        pid: u32,
        title: &str,
        permit: &Permit,
        detail: bool,
    ) -> Option<Receiver<Option<Reading>>> {
        // 只排队窗口身份。像素在后台线程即时采样，不让迟到的任务积压画面。
        if self.jobs.is_none() {
            let (tx, rx) = mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("activity-context".into())
                .spawn(move || read_loop(rx))
                .ok()?;
            self.jobs = Some(tx);
        }
        let (reply, rx) = mpsc::sync_channel(1);
        let query = Query {
            hwnd,
            pid,
            title: title.to_owned(),
            permit: permit.clone(),
            detail,
            reply,
        };
        match self.jobs.as_ref()?.try_send(query) {
            Ok(()) => Some(rx),
            Err(mpsc::TrySendError::Disconnected(_)) => {
                self.jobs = None;
                None
            }
            Err(mpsc::TrySendError::Full(_)) => None,
        }
    }
}
