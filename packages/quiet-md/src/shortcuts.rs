//! 快捷键提示（`hint` / `pc_binding` / `keys`）。
//!
//! 从上游 `shortcuts.rs` 保留编辑器需要的一半：解析/格式化按键、绑定重建。
//! 剪掉的是宿主外壳：快捷键设置页（`impl Workspace`）、全局快速笔记热键、
//! 设置页的搜索图标等。

use gpui::*;
use std::collections::BTreeMap;

pub struct Shortcuts { base: Vec<KeyBinding>, custom: BTreeMap<String, String> }
impl Global for Shortcuts {}
fn path() -> std::path::PathBuf { crate::store::Store::internal_dir().join("shortcuts.json") }
/// The system-wide quick note hotkey unless the user picked another.
pub const GLOBAL_DEFAULT: &str = "alt-space";
pub fn global_key() -> String { saved("global").unwrap_or_else(|| GLOBAL_DEFAULT.into()) }
/// 打开上次使用的文档 from anywhere: its id in the shortcuts file, and its default. Empty: off.
pub const LAST_ID: &str = "global-last";
pub const LAST_DEFAULT: &str = "cmd-alt-space";
pub fn last_key() -> String { saved(LAST_ID).unwrap_or_else(|| LAST_DEFAULT.into()) }
fn saved(id: &str) -> Option<String> {
    std::fs::read(path()).ok().and_then(|b| serde_json::from_slice::<BTreeMap<String,String>>(&b).ok()).and_then(|m| m.get(id).cloned())
}
/// The system-wide hotkeys: one stroke, kept apart from the app's.
pub fn init(cx: &mut App) {
    let base = cx.key_bindings().borrow().bindings().cloned().collect::<Vec<_>>();
    let custom = std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    cx.set_global(Shortcuts { base, custom });
    rebuild(cx);
}

/// Mac key notation (⌘ ⌥ ⇧ ⌃, "⌘ + Shift + 7") as Windows writes it, the way
/// `pc_binding` maps the keys: ⌘ is Ctrl, ⌘ ⌃ C (inline code) is
/// Ctrl+Shift+C, ⌘ with an arrow is Home / End. "⌘ + B" stays spaced
/// ("Ctrl + B"), "⌘ B" becomes "Ctrl+B". A combination Windows has no twin
/// for (⌘ ⌃ ⇧ 4, the macOS screenshot) is left as written.
pub fn windows_keys(s: &str) -> String {
    const SYMBOLS: [(&str, usize); 4] = [("⌘", 0), ("⌃", 1), ("⌥", 2), ("⇧", 3)];
    let modifier = |t: &str, first: bool| -> Option<(usize, usize)> {
        SYMBOLS.iter().find(|(m, _)| t.starts_with(m)).map(|(m, i)| (*i, m.len()))
            .or_else(|| if first { None } else { [("Control", 1), ("Shift", 3)].iter().find(|(w, _)| t.starts_with(w) && !t[w.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())).map(|(w, i)| (*i, w.len())) })
    };
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        let Some(_) = modifier(&s[i..], true) else {
            let c = s[i..].chars().next().unwrap();
            out.push(c);
            i += c.len_utf8();
            continue;
        };
        let (start, mut j, mut held, mut spaced) = (i, i, [false; 4], false);
        while let Some((m, n)) = modifier(&s[j..], j == start) {
            held[m] = true;
            j += n;
            let rest = &s[j..];
            let gap = rest.len() - rest.trim_start_matches(' ').len();
            // "⌘ + B" separates with " + "; in "⌘ +" the plus is the key.
            if rest[gap..].starts_with("+ ") { spaced = true; j += gap + 1; j += s[j..].len() - s[j..].trim_start_matches(' ').len(); } else { j += gap; }
        }
        let rest = &s[j..];
        let key_len = if rest.starts_with('&') { rest.find(';').map_or(0, |e| e + 1) } else {
            rest.chars().next().filter(|c| !c.is_whitespace() && *c != '<').map_or(0, |c| c.len_utf8() + rest[c.len_utf8()..].chars().take_while(|c| c.is_ascii_alphanumeric()).map(char::len_utf8).sum::<usize>())
        };
        let mut key = rest[..key_len].to_string();
        let [cmd, mut ctrl, alt, mut shift] = held;
        if key.is_empty() || cmd && ctrl && !(key.eq_ignore_ascii_case("c") && !alt && !shift) {
            out.push_str(&s[start..j + key_len]);
            i = j + key_len;
            continue;
        }
        if cmd && ctrl { shift = true; }
        else if cmd { match key.as_str() {
            "←" => key = "Home".into(), "→" => key = "End".into(),
            "↑" => { key = "Home".into(); ctrl = true; } "↓" => { key = "End".into(); ctrl = true; }
            _ => ctrl = true,
        } }
        let parts: Vec<&str> = [(ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift")].into_iter().filter(|(on, _)| *on).map(|(_, n)| n).chain(Some(key.as_str())).collect();
        out.push_str(&parts.join(if spaced { " + " } else { "+" }));
        i = j + key_len;
    }
    out
}

/// A UI label's keys for this platform: `windows_keys` on non-macOS platforms (cached,
/// labels are `'static`), the text itself elsewhere.
pub fn keys(s: &'static str) -> &'static str {
    if !cfg!(not(target_os = "macos")) { return s }
    static CACHE: std::sync::Mutex<BTreeMap<&'static str, &'static str>> = std::sync::Mutex::new(BTreeMap::new());
    let mut cache = CACHE.lock().unwrap();
    cache.entry(s).or_insert_with(|| Box::leak(windows_keys(s).into_boxed_str()))
}

/// The user's keys, for `hint` (which runs where no `App` is at hand).
static CUSTOM: std::sync::RwLock<BTreeMap<String, String>> = std::sync::RwLock::new(BTreeMap::new());
static HINTS: std::sync::Mutex<BTreeMap<String, &'static str>> = std::sync::Mutex::new(BTreeMap::new());

/// 当前操作系统，给 `Keystroke::parse_with_os` 解析运行期字符串用。
fn os() -> OperatingSystem {
    if cfg!(target_os = "macos") {
        OperatingSystem::Mac
    } else if cfg!(target_os = "windows") {
        OperatingSystem::Windows
    } else {
        OperatingSystem::Linux
    }
}

/// The key hint the UI shows for `action`: `default` (its built-in key,
/// written as the UI writes it) unless the user changed it in 设置.
pub fn hint(action: &str, default: &'static str) -> &'static str {
    let Some(key) = CUSTOM.read().unwrap().get(action).cloned() else { return keys(default) };
    let mut cache = HINTS.lock().unwrap();
    if let Some(h) = cache.get(&key) { return h }
    let text = key.split(' ').map(|stroke| {
        // gpui-pre 0.3.12：`Keystroke::parse` 只收 `&'static str`，运行期字符串走
        // `parse_with_os`（它按宿主 OS 解析 `secondary-`）。
        let Ok(k) = Keystroke::parse_with_os(stroke, os()) else { return stroke.to_string() };
        let m = k.modifiers;
        let names = if cfg!(not(target_os = "macos")) { [(m.control, "Ctrl"), (m.alt, "Alt"), (m.shift, "Shift"), (m.platform, if cfg!(target_os = "windows") { "Win" } else { "Super" })] } else { [(m.platform, "⌘"), (m.alt, "⌥"), (m.shift, "Shift"), (m.control, "Control")] };
        let mut parts: Vec<String> = names.into_iter().filter(|(on, _)| *on).map(|(_, s)| s.to_string()).collect();
        parts.push(match k.key.as_str() { "space" => "Space".into(), "enter" => "Enter".into(), k if k.chars().count() == 1 => k.to_uppercase(), k => { let mut c = k.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() } });
        parts.join(" + ")
    }).collect::<Vec<_>>().join(", ");
    let leaked: &'static str = Box::leak(text.into_boxed_str());
    cache.insert(key, leaked);
    leaked
}

pub fn rebuild(cx: &mut App) {
    *CUSTOM.write().unwrap() = cx.global::<Shortcuts>().custom.clone();
    let s = cx.global::<Shortcuts>();
    let bindings: Vec<_> = s.base.iter().filter(|b| !s.custom.get(b.action().name()).is_some_and(|key| key.is_empty())).map(|b| {
        s.custom.get(b.action().name()).and_then(|key| KeyBinding::load(key, b.action().boxed_clone(), b.predicate(), false, b.action_input(), cx).ok()).unwrap_or_else(|| b.clone())
    }).collect();
    cx.clear_key_bindings(); cx.bind_keys(bindings);
}

