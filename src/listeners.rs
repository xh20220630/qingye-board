use std::{
    io,
    mem::size_of,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, FILETIME},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        TCP_TABLE_OWNER_PID_LISTENER,
    },
    Networking::WinSock::{AF_INET, AF_INET6},
    System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
};

fn tcp_table(family: u16) -> Result<Vec<u32>, String> {
    // 两张 OWNER_PID 表都按 DWORD 对齐，首项为行数。查询大小和填充之间监听数可能增长。
    let mut buffer = vec![0u32; 1024];
    for _ in 0..5 {
        let mut bytes = (buffer.len() * 4) as u32;
        let code = unsafe {
            GetExtendedTcpTable(
                buffer.as_mut_ptr().cast(),
                &mut bytes,
                0,
                family.into(),
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        match code {
            0 => return Ok(buffer),
            ERROR_INSUFFICIENT_BUFFER => buffer.resize((bytes as usize).div_ceil(4) + 64, 0),
            _ => {
                return Err(format!(
                    "无法读取 TCP 监听表 · {}",
                    io::Error::from_raw_os_error(code as i32)
                ));
            }
        }
    }
    Err("端口变化频繁，请重新刷新".into())
}

pub(crate) fn sockets() -> Result<Vec<(IpAddr, u16, u32)>, String> {
    let mut rows = vec![];
    for family in [AF_INET, AF_INET6] {
        let table = tcp_table(family)?;
        let size = if family == AF_INET {
            size_of::<MIB_TCPROW_OWNER_PID>()
        } else {
            size_of::<MIB_TCP6ROW_OWNER_PID>()
        };
        let count = table[0] as usize;
        if count > (table.len() - 1) * 4 / size {
            return Err("TCP 监听表不完整".into());
        }
        for data in table[1..].chunks_exact(size / 4).take(count) {
            // 表行只包含整数和字节数组。IP 和端口是网络序，PID 和表头是本机序。
            let (ip, port, pid) = if family == AF_INET {
                let r = unsafe { data.as_ptr().cast::<MIB_TCPROW_OWNER_PID>().read() };
                (
                    IpAddr::V4(Ipv4Addr::from(r.dwLocalAddr.to_ne_bytes())),
                    r.dwLocalPort,
                    r.dwOwningPid,
                )
            } else {
                let r = unsafe { data.as_ptr().cast::<MIB_TCP6ROW_OWNER_PID>().read() };
                (
                    IpAddr::V6(Ipv6Addr::from(r.ucLocalAddr)),
                    r.dwLocalPort,
                    r.dwOwningPid,
                )
            };
            rows.push((ip, u16::from_be(port as u16), pid));
        }
    }
    Ok(rows)
}

pub(crate) fn process(pid: u32, access: u32) -> Option<OwnedHandle> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | access, 0, pid) };
    (!handle.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(handle) })
}

pub(crate) fn creation_time(handle: &OwnedHandle) -> Option<u64> {
    let [mut created, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    let ok = unsafe {
        GetProcessTimes(
            handle.as_raw_handle(),
            &mut created,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    };
    (ok != 0)
        .then_some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}
