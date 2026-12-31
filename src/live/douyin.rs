use super::Update;
use serde_json::{Value, json};
use std::{
    env,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use tokio::sync::mpsc;

fn sdk_root() -> Result<PathBuf, &'static str> {
    let root = if let Some(path) = env::var_os("QINGYE_DOUYIN_SDK") {
        PathBuf::from(path)
    } else {
        let mut path = env::current_exe().map_err(|_| "无法定位青野安装目录")?;
        path.set_file_name("douyin-live-sdk");
        if cfg!(debug_assertions) && !path.exists() {
            path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).with_file_name("douyin-live-sdk");
        }
        path
    };
    if !root.is_absolute() || !root.join("src/sdk.mjs").is_file() {
        return Err("未找到 douyin-live-sdk，请将它放在青野程序旁或设置 QINGYE_DOUYIN_SDK");
    }
    Ok(root)
}

fn companion() -> Result<(PathBuf, u64), &'static str> {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        ProcessRefreshKind::new().with_exe(UpdateKind::Always),
    );
    let mut processes = system
        .processes()
        .values()
        .filter(|p| p.name().eq_ignore_ascii_case("直播伴侣.exe"));
    let Some(first) = processes.next() else {
        return Err("本机未检测到抖音直播伴侣，无法确认是否开播。");
    };
    let path = first
        .exe()
        .ok_or("无法读取直播伴侣路径，请检查两个程序的运行权限")?;
    let mut started = first.start_time();
    for process in processes {
        if process.exe().is_some_and(|p| p != path) {
            return Err("检测到多个版本的直播伴侣，请只保留正在使用的版本");
        }
        started = started.min(process.start_time());
    }
    Ok((path.to_owned(), started))
}

fn cache_path() -> Result<PathBuf, &'static str> {
    Ok(
        PathBuf::from(env::var_os("APPDATA").ok_or("无法定位直播伴侣缓存")?)
            .join("webcast_mate/WBStore/roomStore.json"),
    )
}

fn snapshot(path: &Path, limit: u64, since: u64) -> Option<Value> {
    let file = File::open(path).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file()
        || info.len() > limit
        || info
            .modified()
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_secs()
            < since
    {
        return None;
    }
    let mut text = String::new();
    file.take(limit + 1).read_to_string(&mut text).ok()?;
    if text.len() as u64 > limit {
        return None;
    }
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

fn room_status(cache: &Value) -> &'static str {
    let store = cache.get("roomStore").unwrap_or(cache);
    let status = &store["status"];
    let state = status.as_u64().or_else(|| status.as_str()?.parse().ok());
    let room = &store["liveStatusData"]["currentRoomData"];
    let has_room = ["id_str", "idStr", "id", "room_id"].iter().any(|key| {
        let v = &room[*key];
        v.as_u64()
            .or_else(|| v.as_str()?.parse().ok())
            .is_some_and(|id| id > 0)
    });
    match state {
        Some(2) if has_room => "抖音直播伴侣显示当前正在直播。",
        Some(0 | 1 | 3) => "抖音直播伴侣显示当前未开播。",
        _ => "直播伴侣尚未提供有效的当前场次，暂时无法确认是否开播。",
    }
}

pub(crate) fn companion_status() -> &'static str {
    let (_, started) = match companion() {
        Ok(found) => found,
        Err(reason) => return reason,
    };
    // 旧进程退出后可能留下开播记录，不能凭上一轮的缓存判断本场状态。
    cache_path()
        .ok()
        .and_then(|path| snapshot(&path, 32 * 1024 * 1024, started))
        .as_ref()
        .map(room_status)
        .unwrap_or("未读到本次直播伴侣的有效状态，暂时无法确认是否开播。")
}

pub(crate) fn sdk_status(session: &Path, room: &str) -> &'static str {
    let unknown = "未读到当前房间的有效采集心跳，暂时无法确认是否开播。";
    let Some(state) = snapshot(&session.with_file_name("capture-status.json"), 64 * 1024, 0) else {
        return unknown;
    };
    let age = state["heartbeatAt"]
        .as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|t| chrono::Utc::now().timestamp_millis() - t.timestamp_millis());
    if state["running"] != true || !matches!(age, Some(0..12000)) {
        return unknown;
    }
    let current = state["currentRoomId"].as_str().unwrap_or_default();
    if !room.is_empty() && room != current {
        return unknown;
    }
    match state["lastError"].as_str() {
        Some("room_not_living") => "抖音采集器显示当前未开播。",
        None | Some("" | "message_window_unavailable" | "message_window_hidden")
            if !current.is_empty() && current != "0" =>
        {
            "抖音采集器显示当前正在直播。"
        }
        _ => unknown,
    }
}

pub(super) async fn run(
    session: Option<(PathBuf, String)>,
    tx: &mpsc::Sender<Update>,
) -> Result<(), &'static str> {
    let sdk = sdk_root()?;
    let config = match session {
        Some((session, room)) => json!({"sdk": sdk, "session": session, "room": room}),
        None => {
            let (exe, _) = companion()?;
            let cache = cache_path()?;
            json!({"sdk": sdk, "companion": exe, "cache": cache})
        }
    };
    super::bridge::run(include_str!("douyin.mjs"), config, tx).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_shot_check_requires_a_current_room_and_fresh_heartbeat() {
        let mut store = json!({"roomStore":{"status":2,"liveStatusData":{
            "currentRoomData":{"id_str":"42", "title":"private-title"}
        }}});
        let live = room_status(&store);
        assert!(live.contains("正在直播") && !live.contains("private-title"));
        store["roomStore"]["status"] = json!(0);
        assert!(room_status(&store).contains("未开播"));
        assert!(room_status(&json!({"status":2})).contains("无法确认"));
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("session.json");
        let path = dir.path().join("capture-status.json");
        let mut state = json!({"running":true,"currentRoomId":"42","heartbeatAt":chrono::Utc::now().to_rfc3339()});
        std::fs::write(&path, state.to_string()).unwrap();
        assert!(sdk_status(&session, "42").contains("正在直播"));
        assert!(sdk_status(&session, "88").contains("无法确认"));
        state["lastError"] = json!("room_not_living");
        std::fs::write(&path, state.to_string()).unwrap();
        assert!(sdk_status(&session, "").contains("未开播"));
        state["heartbeatAt"] =
            json!((chrono::Utc::now() - chrono::Duration::seconds(13)).to_rfc3339());
        std::fs::write(&path, state.to_string()).unwrap();
        assert!(sdk_status(&session, "").contains("无法确认"));
        assert!(snapshot(&path, 65536, u64::MAX).is_none());
    }
}
