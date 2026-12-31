use super::evidence;
use super::model::{Action, Activity, Category, Source};

pub(super) fn blocked(exe: &str, title: &str) -> bool {
    let title = title.to_lowercase();
    matches!(
        exe,
        "lockapp"
            | "logonui"
            | "credentialuibroker"
            | "consent"
            | "keepass"
            | "keepassxc"
            | "1password"
            | "bitwarden"
            | "dashlane"
            | "lastpass"
            | "authenticator"
            | "passwordsafe"
            | "enpass"
            | "windowssecurity"
            | "searchhost"
            | "startmenuexperiencehost"
            | "shellexperiencehost"
            | "textinputhost"
            | "taskhostw"
            | "sihost"
            | "screenclippinghost"
    ) || [
        "inprivate",
        "incognito",
        "private browsing",
        "private window",
        "隐身",
        "无痕",
        "隐私窗口",
        "隐私浏览",
        "密码",
        "密钥",
        "验证码",
        "登录",
        "支付",
        "密码库",
        "password",
        "sign in",
        "log in",
        "login",
        "credential",
        "secret",
        "token=",
        "api_key",
        "passkey",
        ".env",
        ".pem",
        ".pfx",
        "id_rsa",
        "id_ed25519",
    ]
    .iter()
    .any(|s| title.contains(s))
}

pub(super) fn browser(exe: &str) -> bool {
    matches!(exe, "chrome" | "msedge" | "firefox" | "brave" | "chromium")
}

fn file_label(raw: &str) -> Option<String> {
    let value = raw
        .trim()
        .trim_start_matches(['*', '•', '●', '○', ' '])
        .trim_end_matches(['*', ' '])
        .rsplit(['/', '\\'])
        .next()?
        .trim();
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.chars().count() > 140
        || value.contains(['?', '#', '=', '@', ':', '|', '<', '>'])
        || value.chars().any(|c| {
            c.is_control() || matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    Some(value.to_owned())
}

fn document_name(raw: &str) -> Option<String> {
    let value = file_label(raw)?;
    let ext = value.rsplit_once('.')?.1.to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "md" | "mdx"
            | "markdown"
            | "pdf"
            | "doc"
            | "docx"
            | "dotx"
            | "rtf"
            | "txt"
            | "xls"
            | "xlsx"
            | "csv"
            | "ppt"
            | "pptx"
            | "epub"
            | "odt"
            | "odp"
            | "ods"
            | "pages"
            | "mobi"
            | "tex"
            | "rst"
    )
    .then_some(value)
}

fn editor_context(exe: &str, title: &str) -> (Option<String>, Option<String>) {
    let title = title.replace(" — ", " - ").replace(" – ", " - ");
    let mut parts = title
        .split(" - ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if let Some(last) = parts.last() {
        let suffix = last.to_ascii_lowercase();
        if [
            "visual studio code",
            "cursor",
            "windsurf",
            "vscodium",
            "microsoft visual studio",
            "pycharm",
            "webstorm",
            "intellij idea",
            "rustrover",
            "goland",
            "clion",
            "rider",
            "android studio",
            "zed",
            "sublime text",
            "trae",
        ]
        .iter()
        .any(|name| suffix.starts_with(name))
        {
            parts.pop();
        }
    }
    if parts.first().is_some_and(|s| {
        matches!(
            *s,
            "Welcome" | "欢迎" | "Getting Started" | "开始" | "Untitled-1"
        )
    }) {
        return (None, None);
    }
    match parts.as_slice() {
        [] => (None, None),
        [only] if only.contains('.') => (None, file_label(only)),
        [only] => (file_label(only), None),
        [project, rest @ ..]
            if matches!(
                exe,
                "idea64"
                    | "pycharm64"
                    | "webstorm64"
                    | "goland64"
                    | "clion64"
                    | "rider64"
                    | "rustrover64"
                    | "studio64"
            ) =>
        {
            let project = project.split(" [").next().and_then(file_label);
            (project, rest.last().and_then(|name| file_label(name)))
        }
        [file, rest @ ..] => {
            let project = rest
                .last()
                .and_then(|name| name.split(" [").next())
                .and_then(file_label);
            (project, file_label(file))
        }
    }
}

pub(super) fn classify(exe: &str, title: &str, host: Option<&str>) -> Activity {
    use Category::*;
    let (app, category) = match exe {
        "chrome" => ("Chrome", Browsing),
        "msedge" => ("Edge", Browsing),
        "brave" => ("Brave", Browsing),
        "firefox" => ("Firefox", Browsing),
        "chromium" => ("Chromium", Browsing),
        "code" | "code - insiders" => ("VS Code", Development),
        "cursor" => ("Cursor", Development),
        "idea64" => ("IntelliJ IDEA", Development),
        "devenv" => ("Visual Studio", Development),
        "pycharm64" => ("PyCharm", Development),
        "webstorm64" => ("WebStorm", Development),
        "studio64" => ("Android Studio", Development),
        "windsurf" | "goland64" | "clion64" | "rider64" | "rustrover64" | "vscodium" | "zed"
        | "sublime_text" | "trae" => (exe.trim_end_matches("64"), Development),
        "windowsterminal" | "powershell" | "pwsh" | "cmd" | "conhost" | "wezterm-gui" => {
            ("终端", Development)
        }
        "excel" => ("Excel", Documents),
        "winword" => ("Word", Documents),
        "powerpnt" => ("PowerPoint", Documents),
        "acrord32" | "acrobat" => ("Acrobat", Documents),
        "wps" | "et" | "wpp" => ("WPS", Documents),
        "notepad" => ("记事本", Documents),
        "notepad++" | "sumatrapdf" | "typora" | "obsidian" | "foxitpdfreader" | "soffice"
        | "soffice.bin" => (exe, Documents),
        "wechat" | "weixin" => ("微信", Communication),
        "qq" | "telegram" | "outlook" | "feishu" | "lark" | "slack" | "dingtalk" | "zoom"
        | "ms-teams" | "teams" | "discord" => (exe, Communication),
        "figma" | "photoshop" | "illustrator" | "affinity" | "blender" | "jianyingpro"
        | "mspaint" | "premiere" | "obs64" => (exe, Creation),
        "vlc" | "cloudmusic" | "spotify" | "potplayermini64" | "qqmusic" | "mpv" | "bilibili" => {
            (exe, Media)
        }
        "explorer" => ("资源管理器", Tools),
        "gxboard-studio" => ("青野 Board", Tools),
        "taskmgr" | "systemsettings" | "calculatorapp" | "snippingtool" => (exe, Tools),
        _ => (exe, Other),
    };
    let mut result = Activity::new(Action::App, category, Source::Foreground, app);
    if !matches!(app, "终端") && category != Communication {
        result.title = evidence::title(title, app);
    }
    if browser(exe) {
        if let Some(domain) = host {
            result.domain = Some(domain.into());
            result.action = Action::Site;
            result.source = Source::Browser;
            result.category = match domain.trim_start_matches("www.") {
                "github.com" | "gitlab.com" | "gitee.com" | "docs.rs" | "stackoverflow.com"
                | "localhost" | "127.0.0.1" | "[::1]" => Development,
                "docs.google.com" | "docs.qq.com" | "www.notion.so" | "notion.so" | "yuque.com" => {
                    Documents
                }
                "figma.com" | "canva.com" => Creation,
                "youtube.com" | "bilibili.com" | "douyin.com" => Media,
                "mail.google.com" | "outlook.live.com" | "web.telegram.org" => Communication,
                _ => Browsing,
            };
        }
        return result;
    }
    if category == Development && app != "终端" {
        let (project, file) = editor_context(exe, title);
        result.project = project;
        result.document = file;
        if result.project.is_some() {
            result.action = Action::Workspace;
        } else if result.document.is_some() {
            result.action = Action::Document;
        }
    } else if category == Documents {
        let name = title
            .rsplit_once(" - ")
            .map_or(title, |(s, _)| s)
            .split(" [")
            .next()
            .unwrap_or_default();
        result.document = document_name(name).or_else(|| {
            if matches!(
                exe,
                "winword" | "excel" | "powerpnt" | "wps" | "et" | "wpp" | "typora"
            ) && name != title
            {
                file_label(name)
            } else {
                None
            }
        });
        if result.document.is_some() {
            result.action = Action::Document;
        }
    }
    if result.project.is_some() || result.document.is_some() {
        result.title = None;
    }
    if result.action != Action::App || result.title.is_some() {
        result.source = Source::WindowTitle;
    }
    result
}
