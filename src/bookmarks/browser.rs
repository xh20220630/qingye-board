use std::{
    collections::VecDeque,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    time::{Duration, Instant},
};
use url::Url;
use windows::Win32::{
    Foundation::HWND,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::Accessibility::*,
};
use windows_sys::Win32::{
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId},
};

pub(crate) fn http_url(raw: &str) -> Option<Url> {
    let raw = raw.trim();
    if raw.len() > 16 * 1024
        || raw.chars().any(|c| c.is_control() || c == '\\')
        || !raw
            .split_once("://")
            .is_some_and(|(_, rest)| !rest.starts_with('/'))
    {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.host_str()?;
    Some(url)
}

#[derive(PartialEq, Eq)]
pub(crate) struct Target {
    handle: usize,
    process: u32,
    title: String,
}

pub(crate) fn foreground() -> Option<Target> {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut process = 0;
        if hwnd.is_null() || GetWindowThreadProcessId(hwnd, &mut process) == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let handle = OwnedHandle::from_raw_handle(handle);
        let mut exe = [0u16; 1024];
        let mut len = exe.len() as u32;
        if QueryFullProcessImageNameW(handle.as_raw_handle(), 0, exe.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&exe[..len as usize]);
        let name = Path::new(&path).file_name()?.to_str()?.to_ascii_lowercase();
        if !matches!(
            name.as_str(),
            "chrome.exe" | "msedge.exe" | "brave.exe" | "firefox.exe" | "chromium.exe"
        ) {
            return None;
        }
        let mut title = [0u16; 2048];
        let n = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
        if n <= 0 {
            return None;
        }
        Some(Target {
            handle: hwnd as usize,
            process,
            title: String::from_utf16_lossy(&title[..n as usize]),
        })
    }
}

fn page_title(raw: &str) -> String {
    let title = raw.replace('\u{200b}', "");
    for suffix in [
        " - Google Chrome",
        " - Microsoft Edge",
        " — Mozilla Firefox",
        " - Brave",
        " - Chromium",
    ] {
        if let Some(page) = title.strip_suffix(suffix) {
            return page.trim().into();
        }
    }
    title
}

fn address_field(class: &str, id: &str, name: &str) -> bool {
    matches!(class, "OmniboxViewViews" | "OmniboxView")
        || matches!(id, "urlbar-input" | "addressEditBox" | "omnibox")
        || matches!(
            name.trim().to_lowercase().as_str(),
            "address and search bar"
                | "search or enter address"
                | "search with google or enter address"
                | "地址和搜索栏"
                | "地址栏和搜索栏"
                | "地址栏和搜索框"
                | "地址栏"
                | "搜索或输入地址"
        )
}

fn link_value(element: &IUIAutomationElement) -> Option<Url> {
    unsafe {
        // 部分浏览器的 ValuePattern 会省略协议，旧版无障碍模式仍能提供完整地址。
        element
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .and_then(|pattern| pattern.CurrentValue())
            .ok()
            .and_then(|value| http_url(&value.to_string()))
            .or_else(|| {
                element
                    .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                        UIA_LegacyIAccessiblePatternId,
                    )
                    .and_then(|pattern| pattern.CurrentValue())
                    .ok()
                    .and_then(|value| http_url(&value.to_string()))
            })
    }
}

enum PageRead {
    Pending,
    Found(Url),
    Ambiguous,
}

fn resolve_page(document: Option<Url>, address: Option<Url>) -> PageRead {
    match (document, address) {
        (Some(page), Some(bar)) if page != bar => PageRead::Ambiguous,
        (Some(link), _) | (None, Some(link)) => PageRead::Found(link),
        (None, None) => PageRead::Pending,
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn read_page(target: &Target, quick: bool, cancelled: &dyn Fn() -> bool) -> Option<Url> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let _apartment = Apartment;
        let automation: IUIAutomation2 =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        automation.SetConnectionTimeout(900).ok()?;
        automation.SetTransactionTimeout(900).ok()?;
        let root = automation
            .ElementFromHandle(HWND(target.handle as *mut _))
            .ok()?;
        let condition = automation.CreateTrueCondition().ok()?;
        let deadline = Instant::now() + Duration::from_millis(if quick { 850 } else { 2400 });
        // Chrome 首次响应时可能只有省略协议的地址栏，稍后才挂载带完整 URL 的文档。
        for delay in [0, 100, 240, 480] {
            let wait = Duration::from_millis(delay);
            if (quick && delay != 0) || cancelled() || Instant::now() + wait >= deadline {
                break;
            }
            if !wait.is_zero() {
                std::thread::sleep(wait);
                if foreground().as_ref() != Some(target) {
                    break;
                }
            }
            match scan_page(
                root.clone(),
                &condition,
                target.process,
                cancelled,
                deadline,
            ) {
                PageRead::Found(link) => return Some(link),
                PageRead::Ambiguous => return None,
                PageRead::Pending => continue,
            }
        }
        None
    }
}

fn scan_page(
    root: IUIAutomationElement,
    condition: &IUIAutomationCondition,
    process: u32,
    cancelled: &dyn Fn() -> bool,
    deadline: Instant,
) -> PageRead {
    unsafe {
        let mut queue = VecDeque::from([(root, 0)]);
        let mut visited = 0;
        let mut document: Option<Url> = None;
        let mut address = None;
        while let Some((parent, depth)) = queue.pop_front() {
            if cancelled() || Instant::now() >= deadline || visited >= 420 {
                break;
            }
            let Ok(children) = parent.FindAll(TreeScope_Children, condition) else {
                continue;
            };
            for i in 0..children.Length().unwrap_or(0).min(420 - visited) {
                visited += 1;
                if cancelled() || Instant::now() >= deadline {
                    break;
                }
                let Ok(child) = children.GetElement(i) else {
                    continue;
                };
                let Ok(kind) = child.CurrentControlType() else {
                    continue;
                };
                // 只查看浏览器外壳和顶层文档，不遍历网页里的输入框、链接和内嵌框架。
                if kind == UIA_DocumentControlTypeId || kind == UIA_EditControlTypeId {
                    if !child.CurrentIsOffscreen().is_ok_and(|v| !v.as_bool())
                        || !child.CurrentIsPassword().is_ok_and(|v| !v.as_bool())
                    {
                        continue;
                    }
                    if kind == UIA_DocumentControlTypeId {
                        if let Some(link) = link_value(&child) {
                            if document.as_ref().is_some_and(|current| current != &link) {
                                return PageRead::Ambiguous;
                            }
                            document = Some(link);
                        }
                    } else if child.CurrentProcessId().ok() == Some(process as i32)
                        && address_field(
                            &child.CurrentClassName().unwrap_or_default().to_string(),
                            &child.CurrentAutomationId().unwrap_or_default().to_string(),
                            &child.CurrentName().unwrap_or_default().to_string(),
                        )
                        && child.CurrentHasKeyboardFocus().is_ok_and(|v| !v.as_bool())
                    {
                        address = link_value(&child);
                    }
                } else if depth < 18
                    && ![
                        UIA_ButtonControlTypeId,
                        UIA_ListControlTypeId,
                        UIA_TabControlTypeId,
                        UIA_MenuBarControlTypeId,
                        UIA_TextControlTypeId,
                        UIA_TreeControlTypeId,
                    ]
                    .contains(&kind)
                {
                    queue.push_back((child, depth + 1));
                }
            }
        }
        resolve_page(document, address)
    }
}

pub(crate) fn capture(target: Target) -> Result<(String, Url), &'static str> {
    let current = read_page(&target, false, &|| false);
    if !foreground().is_some_and(|after| after == target) {
        return Err("页面已切换，请重试");
    }
    current
        .map(|url| (page_title(&target.title), url))
        .ok_or("未识别网址，可在书签页粘贴")
}

// 查询前后都复核前台，切页或暂停后丢弃迟到的结果。只把筛选后的字段交给记录器。
pub(crate) fn observe<R>(
    handle: usize,
    process: u32,
    title: String,
    cancelled: &dyn Fn() -> bool,
    extract: impl FnOnce(&Url) -> R,
) -> Option<R> {
    let target = Target {
        handle,
        process,
        title,
    };
    if cancelled() || foreground().as_ref() != Some(&target) {
        return None;
    }
    let url = read_page(&target, true, cancelled)?;
    if cancelled() || foreground().as_ref() != Some(&target) {
        return None;
    }
    Some(extract(&url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "须先在前台打开具有指定标题的本机 HTTP 测试页"]
    fn foreground_fixture_returns_only_the_host() {
        let deadline = Instant::now() + Duration::from_secs(30);
        let target = loop {
            if let Some(target) =
                foreground().filter(|t| t.title.starts_with("Qingye Activity Fixture"))
            {
                break target;
            }
            assert!(
                Instant::now() < deadline,
                "请将 Qingye Activity Fixture 本机测试页置于前台"
            );
            std::thread::sleep(Duration::from_millis(200));
        };
        let read = |cancelled| {
            observe(
                target.handle,
                target.process,
                target.title.clone(),
                &|| cancelled,
                |url| url.host_str().unwrap().to_owned(),
            )
        };
        assert_eq!(read(true), None);
        // 首次建立无障碍树时，文档可能比窗口标题晚出现。
        let deadline = Instant::now() + Duration::from_secs(5);
        let host = loop {
            let host = read(false);
            if host.is_some() || Instant::now() >= deadline {
                break host;
            }
            std::thread::sleep(Duration::from_millis(300));
        };
        assert_eq!(host.as_deref(), Some("127.0.0.1"));
    }

    #[test]
    fn ambiguous_page_is_never_saved() {
        let document = http_url("https://current.example");
        let address = http_url("https://next.example");
        assert!(matches!(
            resolve_page(document.clone(), address.clone()),
            PageRead::Ambiguous
        ));
        assert!(matches!(
            resolve_page(document.clone(), document.clone()),
            PageRead::Found(_)
        ));
        assert!(matches!(resolve_page(None, address), PageRead::Found(_)));
        assert!(matches!(resolve_page(document, None), PageRead::Found(_)));
    }

    #[test]
    fn wait_for_document_when_chrome_omits_scheme() {
        let bar = http_url("127.0.0.1:8080/test?q=1#hello");
        assert!(matches!(resolve_page(None, bar.clone()), PageRead::Pending));
        let url = "http://127.0.0.1:8080/test?q=1#hello";
        let document = http_url(url);
        assert!(matches!(
            resolve_page(document, bar),
            PageRead::Found(link) if link.as_str() == url
        ));
    }

    #[test]
    fn match_only_address_controls_and_strip_browser_brand() {
        assert!(address_field("OmniboxViewViews", "", ""));
        assert!(address_field("", "urlbar-input", ""));
        assert!(address_field("", "", "地址栏和搜索栏"));
        assert!(!address_field("TextBox", "comment", "搜索"));
        assert_eq!(page_title("设置 - Google Chrome"), "设置");
        assert_eq!(page_title("资料 - Microsoft\u{200b} Edge"), "资料");
        assert_eq!(page_title("A — Mozilla Firefox"), "A");
    }
}
