//! 语言与偏好。
//!
//! 从上游 `settings.rs` 抽出渲染层需要的部分：语言枚举（`Lang`）、文案表
//! （`text` / `tr` / `label` / `translate` / `localize`）、偏好读写
//! （`Preferences` / `prefs` / `load` / `save`）与诊断文案（`diagnostic`）。
//!
//! 剪掉的都是宿主外壳：设置窗口（`Page` / `Workspace` / `PrefMenu` / 各页控件）、
//! 主题文件监听（`watch_themes`）、外观切换用的窗口遍历等。

use gpui::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::RwLock;
use crate::theme;
use crate::themes;

// ---- preferences

static FEISHU: AtomicBool = AtomicBool::new(false);
static EMBEDDED: AtomicBool = AtomicBool::new(false);
static LANG: AtomicU8 = AtomicU8::new(Lang::En as u8);
static MOTION_HIGH: AtomicBool = AtomicBool::new(false);
static PREFS: RwLock<Option<Preferences>> = RwLock::new(None);

/// The active document theme draws blocks the 飞书 way (else Craft's).
pub fn feishu() -> bool { FEISHU.load(Ordering::Relaxed) }
pub(crate) fn set_base(feishu: bool) { FEISHU.store(feishu, Ordering::Relaxed); }

/// 嵌入宿主（Reminder 等）：隐藏 quiet-md 自己的页面标题 / 封面，页面边距
/// 收窄成和宿主容器一致的量级 —— 标题、留白交给宿主画。
pub fn embedded() -> bool { EMBEDDED.load(Ordering::Relaxed) }
pub(crate) fn set_embedded(on: bool) { EMBEDDED.store(on, Ordering::Relaxed); }
/// 界面语言，与主程序 `i18n/` 的 locale 一一对应：文件名就是 `code() + ".json"`。
///
/// `LANG` 里存的是 `#[repr(u8)]` 的编号，因此顺序不能改；新语言只往末尾追加。
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Lang {
    Da = 0,
    DeCh,
    De,
    El,
    En,
    Es,
    Fi,
    Fr,
    Hi,
    Hu,
    Id,
    It,
    Ja,
    Ko,
    Ms,
    Nl,
    No,
    Pt,
    Ru,
    Th,
    Tr,
    Uk,
    Vi,
    Zh,
    ZhTw,
}

impl Lang {
    pub const COUNT: usize = 25;
    pub const ALL: [Lang; Lang::COUNT] = [
        Lang::Da, Lang::DeCh, Lang::De, Lang::El, Lang::En, Lang::Es, Lang::Fi, Lang::Fr,
        Lang::Hi, Lang::Hu, Lang::Id, Lang::It, Lang::Ja, Lang::Ko, Lang::Ms, Lang::Nl,
        Lang::No, Lang::Pt, Lang::Ru, Lang::Th, Lang::Tr, Lang::Uk, Lang::Vi, Lang::Zh,
        Lang::ZhTw,
    ];
    /// The `language` preference value == 语言包文件名。
    pub fn code(self) -> &'static str {
        match self {
            Lang::Da => "da",
            Lang::DeCh => "de-CH",
            Lang::De => "de",
            Lang::El => "el",
            Lang::En => "en",
            Lang::Es => "es",
            Lang::Fi => "fi",
            Lang::Fr => "fr",
            Lang::Hi => "hi",
            Lang::Hu => "hu",
            Lang::Id => "id",
            Lang::It => "it",
            Lang::Ja => "ja",
            Lang::Ko => "ko",
            Lang::Ms => "ms",
            Lang::Nl => "nl",
            Lang::No => "no",
            Lang::Pt => "pt",
            Lang::Ru => "ru",
            Lang::Th => "th",
            Lang::Tr => "tr",
            Lang::Uk => "uk",
            Lang::Vi => "vi",
            Lang::Zh => "zh-CN",
            Lang::ZhTw => "zh-TW",
        }
    }
    /// The language's own name, as Settings lists it.
    pub fn name(self) -> &'static str {
        match self {
            Lang::Da => "Dansk",
            Lang::DeCh => "Schweizerdeutsch",
            Lang::De => "Deutsch",
            Lang::El => "Ελληνικά",
            Lang::En => "English",
            Lang::Es => "Español",
            Lang::Fi => "Suomi",
            Lang::Fr => "Français",
            Lang::Hi => "हिन्दी",
            Lang::Hu => "Magyar",
            Lang::Id => "Bahasa Indonesia",
            Lang::It => "Italiano",
            Lang::Ja => "日本語",
            Lang::Ko => "한국어",
            Lang::Ms => "Bahasa Melayu",
            Lang::Nl => "Nederlands",
            Lang::No => "Norsk",
            Lang::Pt => "Português",
            Lang::Ru => "Русский",
            Lang::Th => "ไทย",
            Lang::Tr => "Türkçe",
            Lang::Uk => "Українська",
            Lang::Vi => "Tiếng Việt",
            Lang::Zh => "简体中文",
            Lang::ZhTw => "繁體中文",
        }
    }
    /// `zh-CN` / `zh_TW` / `ja` → 语言。先精确匹配，再退到语言前缀。
    pub fn from_code(code: &str) -> Option<Lang> {
        let lower = code.replace('_', "-").to_ascii_lowercase();
        if let Some(found) = Lang::ALL.into_iter().find(|l| l.code().eq_ignore_ascii_case(&lower)) {
            return Some(found);
        }
        let prefix = lower.split('-').next().unwrap_or("");
        if prefix == "zh" {
            return Some(Lang::Zh);
        }
        Lang::ALL.into_iter().find(|l| l.code().split('-').next() == Some(prefix))
    }
    /// 中文（简繁）用中文原文；其余语言查语言包。
    pub fn is_chinese(self) -> bool { matches!(self, Lang::Zh | Lang::ZhTw) }
}

pub fn lang() -> Lang { Lang::ALL.get(LANG.load(Ordering::Relaxed) as usize).copied().unwrap_or(Lang::En) }
/// Not Chinese: English, or a language that shows English where it has no string yet.
pub fn english() -> bool { !lang().is_chinese() }
/// 外观 › 动画 is 丰富: folding, the selection and hover animate too (else they answer at once).
pub fn motion_high() -> bool { MOTION_HIGH.load(Ordering::Relaxed) }
/// `localized_format!` for a given language: 中文 / 英文直接用原文，其余语言
/// 用语言包里的模板回填（数值从中文那份已格式化的文本里读回来）。
pub fn localized(lang: Lang, template: &str, zh: impl FnOnce() -> String, en: impl FnOnce() -> String) -> String {
    match lang {
        Lang::Zh | Lang::ZhTw => zh(),
        Lang::En => en(),
        l => crate::i18n::refill(l, template, &zh()).unwrap_or_else(en),
    }
}

/// Browsers 打开链接 can offer, by the name `open -a` takes. Only the ones
/// this Mac actually has are listed; anything else is the system default.
const BROWSERS: [&str; 8] = ["Safari", "Google Chrome", "Microsoft Edge", "Firefox", "Arc", "Brave Browser", "Vivaldi", "Opera"];

/// At most this many besides 系统默认, so the row stays one line.
const BROWSERS_SHOWN: usize = 3;

/// The browsers installed here, in [`BROWSERS`] order (empty off macOS).
pub fn browsers() -> Vec<&'static str> {
    if !cfg!(target_os = "macos") {
        return vec![];
    }
    let user = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Applications"));
    BROWSERS
        .into_iter()
        .filter(|name| {
            let app = format!("{name}.app");
            Path::new("/Applications").join(&app).exists() || user.as_ref().is_some_and(|u| u.join(&app).exists())
        })
        .take(BROWSERS_SHOWN)
        .collect()
}

/// The browser a 打开链接 segment stands for (`0`: the system default, "").
pub fn browser_at(i: usize) -> String {
    i.checked_sub(1).and_then(|i| browsers().get(i).copied()).unwrap_or_default().to_string()
}
/// Whether ⌘N should make a Markdown file: the preferred 快捷新建 type, or the
/// last one created from the 新建 menu when no fixed type is set.
pub fn quick_new_markdown() -> bool {
    let p = prefs();
    match p.new_default.as_str() { "markdown" => true, "doc" => false, _ => p.last_new == "markdown" }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// Document theme id (themes.rs); empty in files from before themes, see `feishu`.
    pub theme: String,
    /// The old two-way switch, still written so older builds keep the base style.
    pub feishu: bool,
    /// Still written (true unless Chinese) so older builds show English for a language they lack.
    pub english: bool,
    /// `Lang::code`; empty in files from before it, where `english` decides.
    #[serde(default)]
    pub language: String,
    /// Fetch `http(s)` images referenced by documents.
    pub remote_images: bool,
    /// The system-wide quick note hotkey is registered.
    pub quick_hotkey: bool,
    /// Look for a new version now and then (update.rs).
    pub auto_update: bool,
    /// Light or dark look: "light", "dark", or empty to follow the system.
    pub appearance: String,
    /// The last version that opened this library (changelog.rs).
    pub seen_version: String,
    /// 动画: "high" animates folding, the selection and hover; empty keeps them instant.
    pub motion: String,
    /// 快捷新建 (⌘N) 的默认类型: "doc", "markdown", or empty to repeat the last one.
    pub new_default: String,
    /// The type last created from the 新建 menu: "doc" or "markdown" (empty before any).
    pub last_new: String,
    /// 网页搜索 engine: "baidu", "bing", "duckduckgo"; empty is Google.
    pub search_engine: String,
    /// 打开链接: the browser a link opens in ("Safari", "Microsoft Edge"…),
    /// empty for the system default.
    pub browser: String,
    /// 外观 › 窗口背景: paint the window opaque instead of letting the desktop
    /// show through the sidebar material.
    pub opaque_window: bool,
    /// 外观 › 界面字号: "small" or "large"; empty is the 13pt standard.
    pub ui_font: String,
    /// When 稍后 put off moving the library to real folders (Unix seconds; 0 never).
    pub migrate_later: u64,
}

/// A week between asks to move the library to real folders.
const MIGRATE_ASK_EVERY: u64 = 7 * 24 * 3600;
fn unix_now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

/// 稍后 on the move to real folders: remember when.
pub fn migrate_later() {
    let mut p = prefs();
    p.migrate_later = unix_now();
    let _ = save(&p);
}

/// Whether to ask about the move now: never put off, or a week since.
pub fn migrate_ask_due() -> bool { unix_now().saturating_sub(prefs().migrate_later) >= MIGRATE_ASK_EVERY }

/// Pick the first supported system language; saved preferences still win.
fn system_lang() -> Lang {
    sys_locale::get_locales()
        .find_map(|locale| Lang::from_code(&locale))
        .unwrap_or(Lang::En)
}

impl Default for Preferences {
    fn default() -> Self {
        let lang = system_lang();
        Preferences { theme: String::new(), feishu: true, english: !lang.is_chinese(), language: lang.code().into(), remote_images: false, quick_hotkey: true, auto_update: false, appearance: String::new(), seen_version: String::new(), motion: String::new(), new_default: String::new(), last_new: String::new(), search_engine: String::new(), browser: String::new(), opaque_window: false, ui_font: String::new(), migrate_later: 0 }
    }
}

impl Preferences {
    pub fn theme_id(&self) -> String {
        if !self.theme.is_empty() { self.theme.clone() } else if self.feishu { "feishu".into() } else { "craft".into() }
    }
    pub fn lang(&self) -> Lang {
        Lang::from_code(&self.language).unwrap_or(if self.english { Lang::En } else { Lang::Zh })
    }
    pub fn set_lang(&mut self, lang: Lang) {
        self.language = lang.code().into();
        self.english = !lang.is_chinese();
    }
}

fn path() -> std::path::PathBuf { crate::store::Store::internal_dir().join("preferences.json") }

/// Show the interface in `lang` without saving it (first launch, before the library exists).
pub(crate) fn show_lang(lang: Lang) {
    let mut p = prefs();
    p.set_lang(lang);
    apply(p);
}

pub fn load() {
    let p = std::fs::read(path()).ok().and_then(|b| serde_json::from_slice::<Preferences>(&b).ok()).unwrap_or_default();
    apply(p);
}

fn apply(p: Preferences) {
    FEISHU.store(p.feishu, Ordering::Relaxed);
    LANG.store(p.lang() as u8, Ordering::Relaxed);
    MOTION_HIGH.store(p.motion == "high", Ordering::Relaxed);
    // Before the themes are read (startup) the base comes from `feishu`.
    themes::select(&p.theme_id());
    *PREFS.write().unwrap() = Some(p);
}

/// Tell the OS which look the app wants (macOS: the window material, menus
/// and dialogs follow it); empty follows the system.
pub fn apply_appearance(pref: &str) {
    #[cfg(target_os = "macos")]
    unsafe {
        use objc::{class, msg_send, sel, sel_impl};
        use objc::runtime::Object;
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        let name = match pref { "light" => Some(c"NSAppearanceNameAqua"), "dark" => Some(c"NSAppearanceNameDarkAqua"), _ => None };
        let look: *mut Object = match name {
            Some(n) => { let s: *mut Object = msg_send![class!(NSString), stringWithUTF8String: n.as_ptr()]; msg_send![class!(NSAppearance), appearanceNamed: s] }
            None => std::ptr::null_mut(),
        };
        let _: () = msg_send![app, setAppearance: look];
    }
    #[cfg(not(target_os = "macos"))]
    let _ = pref;
}

/// Draw light or dark as the preference and the system say; true when the look changed.
pub fn sync_dark(cx: &App) -> bool {
    let on = match prefs().appearance.as_str() {
        "light" => false,
        "dark" => true,
        _ => matches!(cx.window_appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark),
    };
    let changed = theme::set_dark(on);
    if changed { themes::touch(); }
    changed
}

/// The current preferences (loaded on first use).
pub fn prefs() -> Preferences {
    if PREFS.read().unwrap().is_none() { load(); }
    PREFS.read().unwrap().clone().unwrap_or_default()
}

pub(crate) fn save(p: &Preferences) -> anyhow::Result<()> {
    use std::io::Write;
    let root = crate::store::Store::internal_dir();
    std::fs::create_dir_all(&root)?;
    let tmp = root.join("preferences.json.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(&serde_json::to_vec_pretty(p)?)?;
    f.sync_all()?;
    std::fs::rename(tmp, path())?;
    apply(p.clone());
    Ok(())
}

/// Redraw every window's document after the theme or language changed.
pub fn label(text: impl AsRef<str>) -> String { translate(text.as_ref(), lang()).to_string() }

pub fn text(text: &str) -> &str { translate(text, lang()) }

/// Text looked up by key or by Chinese source string (whichever the caller
/// passes); a missing entry shows the string itself.
pub(crate) fn translate(text: &str, lang: Lang) -> &str {
    crate::i18n::lookup(lang, text).unwrap_or(text)
}

/// English words for a Chinese string (search keywords use both spellings).
pub(crate) fn localize(text: &str, english: bool) -> &str {
    if !english { return text; }
    crate::i18n::lookup(Lang::En, text).unwrap_or(text)
}

#[macro_export]
macro_rules! localized_format {
    ($zh:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        // Other languages translate the Chinese template; the values are read back out of the Chinese text.
        $crate::settings::localized($crate::settings::lang(), $zh, || format!($zh $(, $arg)*), || format!($en $(, $arg)*))
    };
}

/// User titles are content, not translation keys.
pub fn display_title(title: &str) -> String {
    let title = title.trim();
    if title.is_empty() { text(crate::model::UNTITLED).to_string() } else { title.to_string() }
}

/// Core diagnostics stay independent of UI language. Known message templates
/// are translated (values read back out and refilled); captured paths, document
/// IDs and OS errors are preserved.
pub fn diagnostic(message: &str) -> String {
    let l = lang();
    crate::i18n::lookup(l, message)
        .map(str::to_string)
        .or_else(|| crate::i18n::refill_any(l, message))
        .unwrap_or_else(|| message.to_string())
}
