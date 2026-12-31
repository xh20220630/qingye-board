use crate::listeners::{creation_time, process, sockets};
use super::{
    Change, Listener, Snapshot,
    classify::{Hint, process_hint},
};
use std::{
    collections::HashMap,
    io,
    mem::size_of,
    os::windows::{
        io::{AsRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Wdk::System::Threading::{
    NtQueryInformationProcess, ProcessCommandLineInformation,
};
use windows_sys::Win32::{
    Foundation::UNICODE_STRING,
    System::{
        RemoteDesktop::ProcessIdToSessionId,
        Threading::{
            CREATE_NO_WINDOW, IsProcessCritical,
            PROCESS_TERMINATE, QueryFullProcessImageNameW,
            TerminateProcess,
        },
    },
};

fn command_line(handle: &OwnedHandle) -> String {
    // 返回的 UNICODE_STRING 与 UTF-16 内容共用查询缓冲区，按实际长度检查偏移。
    let mut buffer = vec![0usize; (65536 + size_of::<UNICODE_STRING>()) / size_of::<usize>()];
    let capacity = std::mem::size_of_val(buffer.as_slice());
    let mut used = 0u32;
    let status = unsafe {
        NtQueryInformationProcess(
            handle.as_raw_handle(),
            ProcessCommandLineInformation,
            buffer.as_mut_ptr().cast(),
            capacity as u32,
            &mut used,
        )
    };
    if status < 0 || (used as usize) < size_of::<UNICODE_STRING>() || used as usize > capacity {
        return String::new();
    }
    let value = unsafe { buffer.as_ptr().cast::<UNICODE_STRING>().read() };
    let offset = (value.Buffer as usize).wrapping_sub(buffer.as_ptr() as usize);
    let len = value.Length as usize;
    if offset < size_of::<UNICODE_STRING>()
        || offset % 2 != 0
        || len % 2 != 0
        || offset.saturating_add(len) > used as usize
    {
        return String::new();
    }
    let units = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<u16>().add(offset / 2), len / 2)
    };
    String::from_utf16_lossy(units)
}

pub(super) fn same_instance(pid: u32, birth: u64) -> bool {
    process(pid, 0).and_then(|h| creation_time(&h)) == Some(birth)
}

fn inspect(pid: u32) -> Option<(String, u64, bool, Hint)> {
    let handle = process(pid, 0)?;
    let birth = creation_time(&handle)?;
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    if unsafe { QueryFullProcessImageNameW(handle.as_raw_handle(), 0, path.as_mut_ptr(), &mut len) }
        == 0
    {
        return None;
    }
    let path = String::from_utf16_lossy(&path[..len as usize]);
    let name = Path::new(&path).file_name()?.to_string_lossy().into_owned();
    let (mut current, mut session, mut critical) = (0, 0, 1);
    let can_stop = pid > 4
        && pid != std::process::id()
        && unsafe {
            ProcessIdToSessionId(std::process::id(), &mut current) != 0
                && ProcessIdToSessionId(pid, &mut session) != 0
                && session != 0
                && session == current
                && IsProcessCritical(handle.as_raw_handle(), &mut critical) != 0
                && critical == 0
        };
    let hint = process_hint(&name, &path, || command_line(&handle));
    Some((name, birth, can_stop, hint))
}

fn snapshot() -> Result<Snapshot, String> {
    let mut snapshot = Snapshot::default();
    let mut info = HashMap::new();
    for (ip, port, pid) in sockets()? {
        let (name, birth, can_stop, hint) = info.entry(pid).or_insert_with(|| {
            inspect(pid).unwrap_or_else(|| ("进程不可读".into(), 0, false, Hint::None))
        });
        snapshot.listeners.push(Listener {
            ip,
            port,
            pid,
            name: name.clone(),
            birth: *birth,
            can_stop: *can_stop,
            hint: *hint,
            cwd: String::new(),
            project_name: String::new(),
            restart: String::new(),
        });
    }
    Ok(snapshot)
}

pub(super) fn run(change: Option<&Change>, cancel: &AtomicBool) -> Result<Snapshot, String> {
    let Some(action) = change else {
        let mut data = snapshot()?;
        super::discovery::inspect(&mut data);
        return Ok(data);
    };
    let mut child = if let Some(pid) = action.pid {
        // 先取得同一个进程对象的句柄再复核快照，PID 回收也不会把结束请求送给新进程。
        let handle = process(pid, PROCESS_TERMINATE).ok_or("无权结束此进程，或进程已退出")?;
        action.check(&snapshot()?)?;
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消操作".into());
        }
        if creation_time(&handle) != action.expected.first().map(|v| v.2) {
            return Err("进程已变化，请刷新".into());
        }
        if unsafe { TerminateProcess(handle.as_raw_handle(), 1) } == 0 {
            return Err(format!("结束失败 · {}", io::Error::last_os_error()));
        }
        None
    } else {
        let shell = PathBuf::from(std::env::var_os("SystemRoot").ok_or("找不到 Windows 目录")?)
            .join("System32")
            .join("cmd.exe");
        let mut cmd = Command::new(shell);
        if !action.directory.is_empty() {
            if !Path::new(&action.directory).is_dir() {
                return Err("源码目录不存在或无权访问".into());
            }
            let path = super::shell_path(&action.directory);
            if path.starts_with(r"\\") {
                return Err("cmd 不支持将网络共享路径用作工作目录，请先映射盘符".into());
            }
            cmd.current_dir(path);
        } else if let Some(home) = std::env::var_os("USERPROFILE") {
            cmd.current_dir(home);
        }
        action.check(&snapshot()?)?;
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消操作".into());
        }
        Some(
            cmd.args(["/D", "/S", "/C"])
                .raw_arg(format!("\"{}\"", action.command))
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("执行失败 · {e}"))?,
        )
    };
    let started = Instant::now();
    let mut message = String::new();
    while started.elapsed() < Duration::from_secs(5) && !cancel.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(200));
        if let Some(status) = child.as_mut().and_then(|c| c.try_wait().ok().flatten())
            && !status.success()
        {
            message = format!("命令退出异常 · {status}");
            break;
        }
        let sockets = sockets()?;
        let active = |p: &u16| sockets.iter().any(|s| s.1 == *p);
        if action
            .ports
            .iter()
            .all(|port| active(port) == action.starting())
        {
            break;
        }
    }
    let mut data = snapshot()?;
    super::discovery::inspect(&mut data);
    data.message = message;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::{command_line, process};

    #[test]
    fn runtime_hint_can_read_the_current_process_arguments() {
        let handle = process(std::process::id(), 0).unwrap();
        let cmd = command_line(&handle);
        let exe = std::env::current_exe().unwrap();
        assert!(cmd.contains(exe.file_name().unwrap().to_str().unwrap()));
    }
}
