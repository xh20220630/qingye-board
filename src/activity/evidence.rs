use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};

static RESTRICTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?ix)(?:password|passphrase|api[\s_-]*key|bearer\s|access[\s_-]*token|auth[\s_-]*token|secret|verification\s*code|private\s*key|cookie\s*[:=]|session[_-]?id|otp\b|验证码|口令|密码|密钥|身份证|银行卡|支付|登录|登陆|安全码|短信码|授权码|助记词|恢复码|[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}|(?:\d[\s-]?){7,}|[a-z0-9_-]{32,})"
).unwrap()
});
static PATH_OR_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:[a-z][a-z0-9.+-]{1,14}://|[a-z]:[\\/]|\\\\|/home/|/Users/|\S+\?[a-z0-9_%-]+=)\S+",
    )
    .unwrap()
});
static DECORATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\(\d{1,4}\)\s*|\[\d{1,4}\]\s*|\d{1,2}:\d\d(?::\d\d)?\s+|[●•◉*]\s*)+").unwrap()
});

fn clean(text: &str, limit: usize) -> Option<String> {
    let cleaned = text.chars().filter(|ch| (!ch.is_control() || ch.is_whitespace()) && !matches!(ch, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() || RESTRICTED.is_match(&cleaned) || PATH_OR_LINK.is_match(&cleaned) {
        return None;
    }
    let mut chars = cleaned.chars();
    let mut brief = chars.by_ref().take(limit).collect::<String>();
    if chars.next().is_some() {
        brief.push('…');
    }
    Some(brief)
}

pub(super) fn selection(text: &str) -> Option<String> {
    let value = clean(&readable(text), 74)?;
    (value.chars().any(char::is_alphabetic) && !value.contains("•••")).then_some(value)
}

pub(super) fn title(raw: &str, app: &str) -> Option<String> {
    let mut raw = raw.trim();
    for suffix in [
        " - Google Chrome",
        " - Microsoft Edge",
        " — Mozilla Firefox",
        " - Chromium",
        " - Brave",
    ] {
        if let Some(value) = raw.strip_suffix(suffix) {
            raw = value;
            break;
        }
    }
    let title = clean(&DECORATION.replace(raw, ""), 108)?;
    if title.eq_ignore_ascii_case(app)
        || matches!(
            title.as_str(),
            "新标签页" | "New Tab" | "空白页" | "Program Manager"
        )
    {
        return None;
    }
    Some(title)
}

pub(super) fn location(url: &url::Url) -> Option<String> {
    let mut base = format!("{}://{}", url.scheme(), url.host_str()?);
    if let Some(port) = url.port() {
        base.push_str(&format!(":{port}"));
    }
    // 仅保留简短可辨的路径。不可读的标识符与账户路径不适合作为上下文。
    for part in url.path_segments()?.take(5) {
        if part.is_empty() {
            continue;
        }
        if part.len() > 44
            || RESTRICTED.is_match(part)
            || !part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
            || matches!(
                part.to_ascii_lowercase().as_str(),
                "auth"
                    | "oauth"
                    | "signin"
                    | "login"
                    | "invite"
                    | "reset"
                    | "token"
                    | "account"
                    | "user"
                    | "users"
                    | "profile"
                    | "settings"
            )
            || (part.len() > 16 && part.chars().any(|ch| ch.is_ascii_digit()))
        {
            break;
        }
        base.push('/');
        base.push_str(part);
    }
    Some(base)
}

fn han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

fn readable(line: &str) -> String {
    // 部分本机识别器会在每个汉字之间插入空格。
    let mut s = String::new();
    let mut last = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == ' ' && last.is_some_and(han) && chars.peek().is_some_and(|c| han(*c)) {
            continue;
        }
        s.push(c);
        last = Some(c);
    }
    s
}

pub(super) fn excerpt(lines: impl IntoIterator<Item = String>, title: &str) -> Vec<String> {
    let mut out = vec![];
    for line in lines {
        let line = readable(&line);
        if super::classify::blocked("", &line) {
            return Vec::new();
        }
        let Some(text) = clean(&line, 74) else {
            continue;
        };
        if text.chars().filter(|c| c.is_alphabetic()).count() < 4
            || title.contains(&text)
            || text == "青野足迹"
            || text.contains("记录中 ·")
            || text.matches(['|', '｜', '丨', '·']).count() > 2
            || out.contains(&text)
        {
            continue;
        }
        if out.len() < 3 {
            out.push(text);
        }
    }
    out
}

pub(super) fn different(before: &[String], after: &[String]) -> bool {
    // 相同画面的少量识别差异、进度数字和计时更新不拆分轨迹。
    let pairs = |lines: &[String]| {
        let mut pairs = HashSet::new();
        for line in lines {
            let mut chars = line
                .chars()
                .filter(|c| c.is_alphabetic())
                .flat_map(char::to_lowercase);
            let mut last = chars.next();
            for c in chars {
                if let Some(prev) = last {
                    pairs.insert((prev, c));
                }
                last = Some(c);
            }
        }
        pairs
    };
    let a = pairs(before);
    let b = pairs(after);
    let n = a.len().min(b.len());
    n >= 6 && a.intersection(&b).count() * 3 < n
}
