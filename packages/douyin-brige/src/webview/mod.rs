//! 仅在 Windows 专用 STA 线程运行。账号目录由调用方分配，网页登录数据始终交由 WebView2 管理。
pub(crate) mod engine;
mod host;
pub(crate) mod rows;
use crate::{SearchOptions, Video};
use host::Host;
use std::{
    collections::HashSet,
    path::Path,
    time::{Duration, Instant},
};

pub const PENDING: &str = "网页仍在加载，请稍候。";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Progress {
    Check,
    Login,
    Verification,
    Working,
    Reading(usize, usize),
}

fn state(host: &Host<'_>, action: &str) -> Result<String> {
    if !host.ready()? {
        return Ok("wait".into());
    }
    if !host.on_main_site()? {
        return Ok("verify".into());
    }
    let page = host.execute(&format!("{}('{action}')", include_str!("account.js")))?;
    Ok(serde_json::from_str(&page).unwrap_or_else(|_| "wait".into()))
}

fn identify(host: &mut Host<'_>) -> Result<String> {
    let mut deadline = Instant::now() + Duration::from_secs(if host.shown { 240 } else { 30 });
    let mut requested = false;
    let mut asked = false;
    loop {
        host.pump(420)?;
        if Instant::now() > deadline {
            return Err("未能确认官网的抖音号，请重新登录或稍后再试");
        }
        let status = state(host, "status")?;
        match status.as_str() {
            "verify" | "login" => {
                let login = status == "login";
                if !host.shown {
                    deadline = Instant::now() + Duration::from_secs(240);
                    host.show(if login {
                        Progress::Login
                    } else {
                        Progress::Verification
                    })?;
                }
                if login && !asked {
                    asked = true;
                    state(host, "login")?;
                }
                requested = false;
            }
            "home" if !requested => {
                host.hide();
                host.pump(450)?;
                if state(host, "profile")? == "home" {
                    requested = true;
                }
            }
            s if s.starts_with("id:") => {
                let id = &s[3..];
                if !valid_handle(id) {
                    return Err("未能确认当前抖音号");
                }
                host.hide();
                return Ok(id.to_owned());
            }
            _ => {}
        }
    }
}

pub fn valid_handle(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub fn bind(dir: &Path, notify: &dyn Fn(Progress) -> bool) -> Result<String> {
    let fresh = !dir.join("BrowserData").exists();
    let mut host = Host::open(dir, notify)?;
    if fresh {
        host.show(Progress::Login)?;
    }
    identify(&mut host)
}

pub struct Results {
    pub videos: Vec<Video>,
    pub previews: Vec<String>,
}

fn read_page(host: &mut Host<'_>, expected: &str, term: Option<&str>) -> Result<rows::Viewport> {
    for attempt in 0..=1 {
        host.home()?;
        if let Some(page) = wait_for_results(host, term)? {
            return Ok(page);
        }
        if attempt == 1 {
            return Err("官网仍要求验证，请在多账号管理中重新登录");
        }
        // 用户完成验证后只恢复一次原操作，身份变化时不再继续。
        let deadline = Instant::now() + Duration::from_secs(240);
        loop {
            host.pump(400)?;
            if Instant::now() > deadline {
                return Err("等待官网验证超时，已保留原清单");
            }
            match state(host, "check")?.as_str() {
                "login" => {
                    host.show(Progress::Login)?;
                    break;
                }
                "verify" => host.show(Progress::Verification)?,
                "ok" => {
                    host.hide();
                    host.home()?;
                    break;
                }
                _ => {}
            }
        }
        if identify(host)? != expected {
            return Err("抖音号与所选账号不符，已停止读取");
        }
    }
    Err("本次官网验证未完成")
}

fn wait_for_results(host: &mut Host<'_>, term: Option<&str>) -> Result<Option<rows::Viewport>> {
    let keyword = serde_json::to_string(term.unwrap_or("")).map_err(|_| "搜索词无效")?;
    let mut step = if term.is_some() { "submit" } else { "feed" };
    let deadline = Instant::now() + Duration::from_secs(22);
    let mut selected = false;
    let mut last = None;
    loop {
        host.pump(520)?;
        if Instant::now() > deadline {
            return Err("抖音页面未能加载作品，原清单已保留，请稍后重试");
        }
        match state(host, "check")?.as_str() {
            "wait" => continue,
            "verify" | "login" => return Ok(None),
            "ok" => {}
            _ => continue,
        }
        if !selected {
            let command = format!("{}('{step}',{keyword})", include_str!("search.js"));
            let response = host.execute(&command)?;
            match response.as_str() {
                r#""submitted""# => {
                    step = "videos";
                    continue;
                }
                r#""selected""# if step == "videos" => {
                    step = "ready";
                    continue;
                }
                r#""selected""# => {
                    selected = true;
                    host.pump(660)?;
                }
                r#""wait""# => continue,
                _ => return Err("未找到可用的抖音页面控件，请稍后重试"),
            }
        }
        let json = host.execute(include_str!("visible.js"))?;
        if json == "null" {
            continue;
        }
        let screen = rows::parse(&json)?;
        if screen.page
            != if term.is_some() {
                rows::Page::Search
            } else {
                rows::Page::Feed
            }
        {
            continue;
        }
        if screen.ad {
            return Err("本次推荐为广告，没有普通作品，原清单已保留");
        }
        if !screen.rows.is_empty() && screen.rows.iter().any(|r| !r.title.is_empty()) {
            if last == Some(screen.rows.len()) {
                return Ok(Some(screen));
            }
            last = Some(screen.rows.len());
        }
    }
}

pub enum Request<'a> {
    Feed,
    Search(&'a [String], SearchOptions),
}

/// 一个账号的一次推荐或搜索。每个关键词的页面高度和重叠范围可能不同。
#[derive(Clone, Default)]
pub struct Cursor {
    offsets: Vec<usize>,
    seen: HashSet<String>,
}

impl Cursor {
    pub fn is_start(&self) -> bool {
        self.offsets.is_empty()
    }
}

fn item_keys(screen: &rows::Viewport) -> Vec<String> {
    screen
        .rows
        .iter()
        .map(|row| match &row.video {
            Some(v) => v.id.clone(),
            None => format!("title:{}", row.title),
        })
        .collect()
}

fn next_screen(
    mut execute: impl FnMut(&str) -> Result<String>,
    term: Option<&str>,
    offset: &mut usize,
    seen: &HashSet<String>,
    first: rows::Viewport,
) -> Result<rows::Viewport> {
    let mut previous = item_keys(&first);
    // 每次都重新验证登录。推荐页可能已换到新作品，也可能从同一条重新开始。
    if term.is_none() && previous.iter().any(|k| !seen.contains(k)) {
        return Ok(first);
    }
    let keyword = serde_json::to_string(term.unwrap_or("")).map_err(|_| "搜索词无效")?;
    let deadline = Instant::now() + Duration::from_secs(25);
    let mut moved = false;
    let mut player = false;
    let mut edge = None;
    let mut last = None;
    loop {
        if Instant::now() > deadline {
            return Err("等待下一批视频超时，原清单已保留");
        }
        if !moved {
            let command = format!("{}({keyword},{offset})", include_str!("advance.js"));
            match execute(&command)?.as_str() {
                "null" | r#""wait""# | r#""growing""# => {
                    edge = None;
                    continue;
                }
                r#""edge""# => {
                    // 到达已加载内容的末端后，等官网追加卡片再定位。
                    if edge.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(2) {
                        continue;
                    }
                }
                action @ (r#""moved""# | r#""player""#) => {
                    edge = None;
                    player = action == r#""player""#;
                }
                _ => return Err("官网页面已变化，未能继续加载"),
            }
            moved = true;
            continue;
        }
        let json = execute(include_str!("visible.js"))?;
        if json == "null" {
            continue;
        }
        let screen = rows::parse(&json)?;
        if screen.page != first.page {
            return Err("官网页面已变化，未能继续加载");
        }
        if screen.ad {
            return Err("当前推荐为广告，未添加视频");
        }
        if screen.rows.is_empty() || screen.rows.iter().all(|r| r.title.is_empty()) {
            continue;
        }
        let keys = item_keys(&screen);
        if player && edge.is_none() && keys == previous {
            last = None;
            continue;
        }
        if last.as_ref() == Some(&keys) {
            if edge.is_some() || keys.iter().any(|k| !seen.contains(k)) {
                return Ok(screen);
            }
            // 中间一屏可能全部重叠，只有到达官网末尾才把重复结果视为结束。
            previous = keys;
            *offset += 1;
            last = None;
            moved = false;
            continue;
        }
        last = Some(keys);
    }
}

/// 在同一档案中先核对官网身份，再按用户选择读取推荐或逐词搜索。
pub fn fetch(
    dir: &Path,
    expected: &str,
    request: Request<'_>,
    notify: &dyn Fn(Progress) -> bool,
) -> Result<Results> {
    fetch_page(dir, expected, request, Cursor::default(), notify).map(|(results, _)| results)
}

/// 翻页时沿用原查询条件。仅成功时返回新位置，错误或取消后可以从原位置重试。
pub fn fetch_page(
    dir: &Path,
    expected: &str,
    request: Request<'_>,
    mut cursor: Cursor,
    notify: &dyn Fn(Progress) -> bool,
) -> Result<(Results, Cursor)> {
    if !valid_handle(expected) || !dir.join("BrowserData").is_dir() {
        return Err("抖音登录档案不可用，请重新扫码");
    }
    let (terms, options) = match request {
        Request::Feed => (vec![None], SearchOptions::default()),
        Request::Search(words, options) => {
            if words.is_empty()
                || words.len() > 8
                || words.iter().any(|s| {
                    s.trim().is_empty()
                        || s.chars().count() > 100
                        || s.chars().any(char::is_control)
                })
            {
                return Err("请输入 1 至 8 个搜索词，每个最多 100 字");
            }
            (words.iter().map(|s| Some(s.as_str())).collect(), options)
        }
    };
    let mut host = Host::open(dir, notify)?;
    if identify(&mut host)? != expected {
        return Err("抖音号与所选账号不符，已停止读取，请在多账号管理重新扫码");
    }
    let mut groups = vec![];
    let mut previews = vec![];
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = options.published as u64;
    let total = terms.len();
    cursor.offsets.resize(total, 0);
    let mut read = Vec::new();
    for (index, keyword) in terms.into_iter().enumerate() {
        if !notify(Progress::Reading(index + 1, total)) {
            return Err("已取消操作");
        }
        let offset = &mut cursor.offsets[index];
        let mut screen = read_page(&mut host, expected, keyword)?;
        if *offset > 0 {
            screen = next_screen(
                |command| {
                    host.pump(350)?;
                    match state(&host, "check")?.as_str() {
                        "ok" => host.execute(command),
                        "login" | "verify" => Err("官网需要重新验证，请刷新或重新搜索"),
                        _ => Ok("null".into()),
                    }
                },
                keyword,
                offset,
                &cursor.seen,
                screen,
            )?;
        }
        *offset += 1;
        read.extend(item_keys(&screen));
        let mut videos = vec![];
        for row in screen.rows {
            if row.derived && row.title.is_empty() {
                continue;
            }
            if let Some(mut video) = row.video {
                if days > 0
                    && !video
                        .published_at
                        .is_some_and(|t| t >= now.saturating_sub(days * 86400))
                {
                    continue;
                }
                if let Some(word) = keyword {
                    video.keywords.push(word.to_owned());
                }
                videos.push(video);
            } else if days == 0 && !previews.contains(&row.title) {
                previews.push(row.title);
            }
        }
        groups.push(videos);
    }
    cursor.seen.extend(read);
    Ok((
        Results {
            videos: crate::video::merge(groups, options.sort),
            previews,
        },
        cursor,
    ))
}

#[cfg(all(test, feature = "webview-check"))]
mod tests {
    use super::*;

    #[test]
    fn next_screen_passes_overlaps_and_waits_for_the_player_to_change() {
        let known = HashSet::from(["1".to_string(), "2".to_string()]);
        for (keyword, source, movement) in [
            (None, "feed", r#""player""#),
            (Some("AI"), "search", r#""moved""#),
        ] {
            let viewport = |id| {
                serde_json::json!({
                    "page":source, "rows":[{"id":format!("{id}"),"text":"同一标题"}]
                })
                .to_string()
            };
            let mut ids = [1, 2, 2, 3, 3].into_iter();
            let mut moves = 0;
            let mut offset = 1;
            let screen = next_screen(
                |script| {
                    if script == include_str!("visible.js") {
                        Ok(viewport(ids.next().unwrap()))
                    } else {
                        moves += 1;
                        assert!(script.ends_with(&format!(",{moves})")));
                        Ok(movement.into())
                    }
                },
                keyword,
                &mut offset,
                &known,
                rows::parse(&viewport(1)).unwrap(),
            )
            .unwrap();
            assert_eq!(item_keys(&screen), ["3"]);
            assert_eq!((moves, offset), (2, 2));
        }
    }

    #[test]
    fn refreshed_feed_can_offer_a_new_video_without_an_extra_click() {
        let first = rows::parse(r#"{"page":"feed","rows":[{"id":"77","text":"新作品"}]}"#).unwrap();
        let mut offset = 1;
        let screen = next_screen(
            |_| panic!("首条已更新"),
            None,
            &mut offset,
            &HashSet::new(),
            first,
        )
        .unwrap();
        assert_eq!(item_keys(&screen), ["77"]);
    }

    #[test]
    #[ignore = "需访问官网，使用空白临时档案，在请求显示登录窗口时取消"]
    fn fresh_profile_requests_login() {
        let tmp = tempfile::tempdir_in(std::env::var_os("LOCALAPPDATA").unwrap()).unwrap();
        std::fs::create_dir(tmp.path().join("BrowserData")).unwrap();
        let login = std::cell::Cell::new(false);
        let outcome = bind(tmp.path(), &|event| {
            if event == Progress::Login {
                login.set(true);
            }
            matches!(event, Progress::Check | Progress::Working)
        });
        assert!(outcome.is_err());
        assert!(login.get());
        crate::open_check::window::cleanup(tmp).unwrap();
    }

    #[test]
    #[ignore = "需已授权的本机 WebView2 档案，核对官网登录、视频搜索和普通推荐"]
    fn retained_background() {
        let dir = crate::open_check::window::persistent_directory().unwrap();
        let id = bind(&dir, &|p| p == Progress::Check || p == Progress::Working).unwrap();
        assert!(valid_handle(&id));
        let silent = |p| {
            matches!(
                p,
                Progress::Check | Progress::Working | Progress::Reading(..)
            )
        };
        let hits = fetch(
            &dir,
            &id,
            Request::Search(&["AI".to_owned()], SearchOptions::default()),
            &silent,
        )
        .unwrap();
        eprintln!(
            "search={} likes={} dates={}",
            hits.videos.len(),
            hits.videos.iter().filter(|v| v.likes.is_some()).count(),
            hits.videos
                .iter()
                .filter(|v| v.published_at.is_some())
                .count()
        );
        assert!(!hits.videos.is_empty());
        let feed = fetch(&dir, &id, Request::Feed, &silent).unwrap();
        eprintln!(
            "feed={} previews={}",
            feed.videos.len(),
            feed.previews.len()
        );
        assert!(!feed.videos.is_empty());
    }
}
