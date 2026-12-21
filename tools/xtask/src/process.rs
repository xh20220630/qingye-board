//! 只管理本次启动的子进程。不要按进程名批量终止，用户可能同时开着正式版。
use anyhow::Result;
use std::process::{Child, Command};

pub struct Managed {
    pub child: Child,
    // Windows 在 Ctrl+C 退出时不保证运行 Drop。最后一个句柄关闭时由系统清理进程树。
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
}

impl Managed {
    pub fn start(command: &mut Command) -> Result<Self> {
        let mut child = command.spawn()?;
        #[cfg(windows)]
        let job = match windows::attach(&child) {
            Ok(job) => job,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.into());
            }
        };
        Ok(Self {
            child,
            #[cfg(windows)]
            _job: job,
        })
    }

    pub fn stop(mut self) -> Result<()> {
        if self.child.try_wait()?.is_some() {
            return Ok(());
        }
        #[cfg(windows)]
        if windows::request_close(self.child.id()) {
            // 给 GPUI 留出关闭窗口和清理资源的时间，未响应时才终止当前子进程。
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                if self.child.try_wait()?.is_some() {
                    return Ok(());
                }
            }
        }
        self.child.kill()?;
        self.child.wait()?;
        Ok(())
    }
}

#[cfg(windows)]
mod windows {
    use std::{
        io,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::Child,
        ptr::null,
    };
    use windows_sys::Win32::{
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
        UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE},
    };

    pub fn attach(child: &Child) -> io::Result<OwnedHandle> {
        // 使用匿名、不可继承的作业句柄。OwnedHandle 负责所有早退分支的资源释放。
        unsafe {
            let raw = CreateJobObjectW(null(), null());
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(raw);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of_val(&info) as u32,
            ) == 0
                || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }
    }

    pub fn request_close(pid: u32) -> bool {
        // 标题和 PID 双重匹配，避免同名窗口收到关闭消息。
        let title: Vec<_> = format!("qingye_board Dev · {pid}")
            .encode_utf16()
            .chain([0])
            .collect();
        let mut owner = 0;
        unsafe {
            let window = FindWindowW(null(), title.as_ptr());
            !window.is_null()
                && GetWindowThreadProcessId(window, &mut owner) != 0
                && owner == pid
                && PostMessageW(window, WM_CLOSE, 0, 0) != 0
        }
    }
}
