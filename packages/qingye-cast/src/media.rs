use super::{Phase, Shared, Tls, VIDEO_PORT, hex, random, reply, rtp::Stream, video::Video};
use anyhow::{Context, Result, bail};
use serde_json::json;
use std::{
    io::{ErrorKind, Read, Write},
    net::{IpAddr, Ipv4Addr, UdpSocket},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use webrtc_srtp::{
    context::Context as Srtp, option::srtp_replay_protection, protection_profile::ProtectionProfile,
};

#[derive(Default)]
struct Stats {
    highest: AtomicU32,
    lost: AtomicU32,
    pli: AtomicBool,
    shown: AtomicU32,
    skipped: AtomicU32,
    gpu_us: AtomicU32,
    gpu_fast: AtomicBool,
    received: AtomicU32,
    repaired: AtomicU32,
    bytes: AtomicU32,
    overrun: AtomicBool,
    media_seen: AtomicBool,
    picture_in: AtomicBool,
    picture_out: AtomicBool,
}

fn frame_wait(pending: &mut Option<Instant>, now: Instant, input: bool, output: bool) -> Duration {
    // 静止屏幕可能只发送保活，计时从真正有视频数据需要显示时开始。
    if output {
        *pending = None;
    } else if input {
        pending.get_or_insert(now);
    }
    pending.map_or(Duration::ZERO, |start| now.duration_since(start))
}

pub(super) enum End {
    Stopped,
    Network(&'static str),
}

#[derive(PartialEq, Debug)]
enum Health {
    Good,
    Stalled,
    Timeout(&'static str),
}

fn health(control: Duration, media: Duration) -> Health {
    // 滚动或重建编码器时只有一路阻塞，不能把另一条仍在工作的通道当成掉线。
    if control.min(media) >= Duration::from_secs(8) {
        Health::Timeout("手机和电脑之间的网络连接超时")
    } else if media >= Duration::from_secs(12) {
        Health::Timeout("未收到视频，请检查 Wi-Fi 和 UDP 43992")
    } else if control >= Duration::from_secs(15) {
        Health::Timeout("手机控制连接超时")
    } else if media >= Duration::from_millis(1800) {
        Health::Stalled
    } else {
        Health::Good
    }
}

fn sender_flow(packet: &[u8]) -> Option<super::SenderFlow> {
    let rtt_ms = match packet.len() {
        20 => None,
        22 => Some(u16::from_be_bytes([packet[20], packet[21]])),
        _ => return None,
    };
    let [sent, tier, high, low, a, b, c, d] = packet[12..20] else {
        return None;
    };
    Some(super::SenderFlow {
        sent,
        tier,
        peak_ms: u16::from_be_bytes([high, low]),
        rtt_ms,
        dropped: u32::from_be_bytes([a, b, c, d]),
    })
}

#[derive(Default)]
struct Recovery {
    last: Option<Instant>,
    attempts: u32,
}

impl Recovery {
    fn request(&mut self, now: Instant, need_key: bool) -> bool {
        if !need_key {
            self.attempts = 0;
            return false;
        }
        let delay = match self.attempts {
            0 => 60,
            1 => 80,
            2 => 160,
            _ => 240,
        };
        if self
            .last
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(delay))
        {
            return false;
        }
        self.last = Some(now);
        self.attempts = self.attempts.saturating_add(1);
        true
    }
}

// RFC 4571 在已配对的 TLS 控制连接上分帧。旧手机固定发 1，不会收到扩展反馈。
fn probe_reply(id: u8, repaired: u32, lost: u32) -> [u8; 26] {
    let mut p = [0; 26];
    p[..14].copy_from_slice(&[0, 24, 0x80, 204, 0, 5, 0, 0, 0, 1, b'Q', b'R', b'T', b'T']);
    p[17] = id;
    p[18..22].copy_from_slice(&repaired.to_be_bytes());
    p[22..26].copy_from_slice(&lost.to_be_bytes());
    p
}

fn feedback(
    tls: &mut Tls,
    source: u32,
    stats: &Stats,
    last: &mut (u32, u32),
    periodic: bool,
) -> Result<()> {
    // 紧急请求不能缩短统计窗口，否则单个丢包会被放大为高丢包率。
    if periodic {
        let highest = stats.highest.load(Relaxed);
        let lost = stats.lost.load(Relaxed);
        let expected = highest.wrapping_sub(last.0).max(1);
        let fraction = (lost.saturating_sub(last.1).saturating_mul(256) / expected).min(255);
        *last = (highest, lost);
        let mut report = [0u8; 34];
        report[..6].copy_from_slice(&[0, 32, 0x81, 201, 0, 7]);
        report[6..10].copy_from_slice(&1u32.to_be_bytes());
        report[10..14].copy_from_slice(&source.to_be_bytes());
        report[14..18].copy_from_slice(&lost.min(0x7fffff).to_be_bytes());
        report[14] = fraction as u8;
        report[18..22].copy_from_slice(&highest.to_be_bytes());
        tls.write_all(&report)?;
    }
    if stats.pli.swap(false, Relaxed) {
        let mut pli = [0, 12, 0x81, 206, 0, 2, 0, 0, 0, 1, 0, 0, 0, 0];
        pli[10..].copy_from_slice(&source.to_be_bytes());
        tls.write_all(&pli)?;
    }
    if stats.overrun.swap(false, Relaxed) {
        tls.write_all(&[0, 12, 0x80, 204, 0, 2, 0, 0, 0, 1, b'S', b'L', b'O', b'W'])?;
    }
    tls.flush()?;
    Ok(())
}

fn context(key: &[u8; 30]) -> Result<Srtp> {
    Ok(Srtp::new(
        &key[..16],
        &key[16..],
        ProtectionProfile::Aes128CmHmacSha1_80,
        Some(srtp_replay_protection(256)),
        None,
    )?)
}

fn nack_packet(source: u32, first: u16, mask: u16) -> [u8; 18] {
    let mut packet = [0, 16, 0x81, 205, 0, 3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0];
    packet[10..14].copy_from_slice(&source.to_be_bytes());
    packet[14..16].copy_from_slice(&first.to_be_bytes());
    packet[16..].copy_from_slice(&mask.to_be_bytes());
    packet
}

pub(super) fn receive(
    shared: &Shared,
    tls: &mut Tls,
    peer: IpAddr,
    stop: Arc<AtomicBool>,
    ticket: Option<String>,
    nack: bool,
) -> Result<End> {
    let socket =
        UdpSocket::bind((Ipv4Addr::UNSPECIFIED, VIDEO_PORT)).context("视频端口 43992 被占用")?;
    socket2::SockRef::from(&socket).set_recv_buffer_size(4 * 1024 * 1024)?;
    socket.set_read_timeout(Some(Duration::from_millis(if nack { 2 } else { 6 })))?;
    let source = u32::from_be_bytes(random()?) | 2;
    let key = random::<30>()?;
    let mut srtp = context(&key)?;
    let stats = Stats::default();
    let exit = AtomicBool::new(false);
    // 只在解码器建好第一张纹理之前容纳额外的压缩参考帧，播放阶段仍限制为六帧。
    let (send, frames) = mpsc::sync_channel::<(crate::rtp::Frame, Instant)>(18);
    let queued = AtomicU32::new(0);
    let primed = AtomicBool::new(false);
    // 短轮询让丢包后的关键帧请求不必等下一次手机心跳。
    tls.sock
        .set_read_timeout(Some(Duration::from_millis(if nack { 2 } else { 20 })))?;
    let (missing, requests) = mpsc::sync_channel(2);
    let (warm, ready) = mpsc::sync_channel(1);
    thread::scope(|scope| {
        let udp = scope.spawn(|| -> Result<()> {
            let mut stream = Stream::new();
            stream.retries = nack;
            let mut repair = crate::repair::Repair::default();
            let mut packet = [0u8; 2048];
            let mut recovery = Recovery::default();
            let mut last_encoding = None;
            let mut last_flow = None;
            while !exit.load(Relaxed) {
                match socket.recv_from(&mut packet) {
                    Ok((len, addr))
                        if addr.ip() == peer
                            && (23..=1500).contains(&len)
                            && packet[0] == 128
                            && packet[8..12] == source.to_be_bytes() =>
                    {
                        if let Ok(plain) = srtp.decrypt_rtp(&packet[..len]) {
                            let last_valid = Instant::now();
                            stats.media_seen.store(true, Relaxed);
                            stats.bytes.fetch_add(len as u32, Relaxed);
                            match plain[1] {
                                100 | 101 => repair.ingest(&plain, last_valid, &mut stream),
                                102 if plain.len() == 19 => {
                                    last_encoding = Some(last_valid);
                                    let mut state = shared.state.lock().unwrap();
                                    state.view.phone_hz = plain[12];
                                    state.view.capture_hz = plain[13];
                                    state.view.encoded = Some(plain[14]);
                                    state.view.target_mbps =
                                        u32::from_be_bytes(plain[15..19].try_into().unwrap())
                                            / 1_000_000;
                                }
                                103 => {
                                    if let Some(flow) = sender_flow(&plain) {
                                        last_flow = Some(last_valid);
                                        shared.state.lock().unwrap().view.flow = Some(flow);
                                    }
                                }
                                96..=98 | 224 => {
                                    stream.packet(&plain);
                                }
                                _ => {}
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
                    Err(e) if e.raw_os_error() == Some(10040) => continue,
                    Err(e) => return Err(e.into()),
                }
                let now = Instant::now();
                if last_encoding.is_some_and(|t| now.duration_since(t) >= Duration::from_secs(3)) {
                    let mut state = shared.state.lock().unwrap();
                    state.view.encoded = None;
                    state.view.phone_hz = 0;
                    state.view.capture_hz = 0;
                    state.view.target_mbps = 0;
                    last_encoding = None;
                }
                if last_flow.is_some_and(|t| now.duration_since(t) >= Duration::from_secs(3)) {
                    shared.state.lock().unwrap().view.flow = None;
                    last_flow = None;
                }
                stream.drain(now, |frame| {
                    stats.picture_in.store(true, Relaxed);
                    stats.received.fetch_add(1, Relaxed);
                    let depth = queued.fetch_add(1, Relaxed);
                    if (depth < 6 || !primed.load(Relaxed)) && send.try_send((frame, now)).is_ok() {
                        true
                    } else {
                        queued.fetch_sub(1, Relaxed);
                        stats.overrun.store(true, Relaxed);
                        stats.skipped.fetch_add(1, Relaxed);
                        false
                    }
                });
                if let Some((first, mask)) = stream.missing(now) {
                    let _ = missing.try_send((now, first, mask));
                }
                stats.highest.store(stream.highest(), Relaxed);
                stats.repaired.store(repair.recovered, Relaxed);
                stats.lost.store(stream.lost, Relaxed);
                if recovery.request(now, stream.need_key) {
                    stats.pli.store(true, Relaxed);
                }
            }
            Ok(())
        });
        let decode = scope.spawn({
            let exit = &exit;
            let stats = &stats;
            let queued = &queued;
            let primed = &primed;
            move || -> Result<()> {
                let mut video = Video::new(shared.hwnd)?;
                warm.send(())?;
                let mut format = None;
                let mut refresh_ms = 80;
                let mut playout = crate::pacing::Playout::default();
                while !exit.load(Relaxed) {
                    let (mut frame, mut arrived) =
                        match frames.recv_timeout(Duration::from_millis(refresh_ms)) {
                            Ok(f) => f,
                            Err(mpsc::RecvTimeoutError::Timeout) => {
                                refresh_ms = 80;
                                video.options = shared.options.load(Relaxed);
                                if video.refresh()? {
                                    let (us, fast) = video.gpu();
                                    stats.gpu_us.store(us, Relaxed);
                                    stats.gpu_fast.store(fast, Relaxed);
                                    let mut state = shared.state.lock().unwrap();
                                    state.view.output(video.sizes);
                                    format = None;
                                }
                                continue;
                            }
                            Err(_) => break,
                        };
                    queued.fetch_sub(1, Relaxed);
                    video.options = shared.options.load(Relaxed);
                    let skip = crate::pacing::skip_count(queued.load(Relaxed), arrived.elapsed());
                    for _ in 0..skip {
                        let Ok((newer, newer_at)) = frames.try_recv() else {
                            break;
                        };
                        arrived = newer_at;
                        queued.fetch_sub(1, Relaxed);
                        if !newer.key {
                            video.push(frame, false)?;
                        }
                        stats.skipped.fetch_add(1, Relaxed);
                        frame = newer;
                    }
                    let f = frame.format;
                    if format.is_none_or(|(old, _)| old != f) {
                        playout = crate::pacing::Playout::default();
                    }
                    let wait = playout.delay(
                        frame.stamp,
                        arrived,
                        Instant::now(),
                        skip > 0 || queued.load(Relaxed) > 0,
                    );
                    if !wait.is_zero() {
                        thread::sleep(wait);
                    }
                    let shown = video.push(frame, true)?;
                    refresh_ms = if shown { 80 } else { 8 };
                    let (us, fast) = video.gpu();
                    stats.gpu_us.store(us, Relaxed);
                    stats.gpu_fast.store(fast, Relaxed);
                    if shown {
                        playout.submitted(Instant::now());
                        primed.store(true, Relaxed);
                        stats.shown.fetch_add(1, Relaxed);
                        stats.picture_out.store(true, Relaxed);
                        if format != Some((f, video.sizes)) {
                            let mut state = shared.state.lock().unwrap();
                            state.view.output(video.sizes);
                            state.view.format = format!("{} × {} · 上限 {} FPS", f.w, f.h, f.fps);
                            state.view.phase = Phase::Live;
                            format = Some((f, video.sizes));
                        }
                    }
                }
                Ok(())
            }
        });
        let control = (|| -> Result<End> {
            // GPU 冷启动可能超过六帧。准备好设备再允许手机发送，避免首个关键帧之后立即积压。
            ready
                .recv_timeout(Duration::from_secs(3))
                .context("等待显卡就绪超时")?;
            if reply(
                tls,
                json!({"ssrc":source,"key":hex(&key),"port":VIDEO_PORT,
                    "media": if ticket.is_some(){3}else{2},"resume":ticket,"nack":nack,"flow":true,"pace":true}),
            )
            .is_err()
            {
                return Ok(End::Network("手机未收到投屏参数"));
            }
            let mut tick = Instant::now();
            let mut report = Instant::now() - Duration::from_secs(1);
            let mut last = (0, 0);
            let start = Instant::now();
            let mut heartbeat = start;
            let mut last_echo = start - Duration::from_secs(1);
            let mut media = start;
            let mut pending = Some(start);
            let mut retries = 0u32;
            let mut last_probe = start - Duration::from_secs(1);
            while !shared.quit.load(Relaxed)
                && !stop.load(Relaxed)
                && !udp.is_finished()
                && !decode.is_finished()
            {
                let mut signal = [0u8; 1];
                match tls.read(&mut signal) {
                    Ok(0) => return Ok(End::Network("手机连接已关闭")),
                    Ok(_) if signal[0] == 0 => return Ok(End::Stopped),
                    Ok(_) => {
                        heartbeat = Instant::now();
                        if signal[0] >= 2 && last_echo.elapsed() >= Duration::from_millis(50) {
                            let echo = probe_reply(
                                signal[0],
                                stats.repaired.load(Relaxed),
                                stats.lost.load(Relaxed),
                            );
                            if tls.write_all(&echo).and_then(|_| tls.flush()).is_err() {
                                return Ok(End::Network("发往手机的延迟反馈超时"));
                            }
                            last_echo = heartbeat;
                        }
                    }
                    Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
                    Err(_) => return Ok(End::Network("手机控制连接中断")),
                }
                let now = Instant::now();
                for (sent, first, mask) in requests.try_iter().take(2) {
                    if sent.elapsed() > Duration::from_millis(15) {
                        continue;
                    }
                    if tls
                        .write_all(&nack_packet(source, first, mask))
                        .and_then(|_| tls.flush())
                        .is_err()
                    {
                        return Ok(End::Network("请求手机补发超时"));
                    }
                    retries = retries.saturating_add(1 + mask.count_ones());
                }
                if stats.media_seen.swap(false, Relaxed) {
                    media = now;
                }
                let waiting = frame_wait(
                    &mut pending,
                    now,
                    stats.picture_in.swap(false, Relaxed),
                    stats.picture_out.swap(false, Relaxed),
                );
                let status = health(now.duration_since(heartbeat), now.duration_since(media));
                if let Health::Timeout(reason) = status {
                    return Ok(End::Network(reason));
                }
                let stalled = status == Health::Stalled || waiting >= Duration::from_secs(2);
                if stalled && last_probe.elapsed() >= Duration::from_millis(750) {
                    stats.pli.store(true, Relaxed);
                    stats.overrun.store(true, Relaxed);
                    last_probe = now;
                }
                let periodic = report.elapsed() >= Duration::from_millis(500);
                if periodic || stats.pli.load(Relaxed) {
                    if feedback(tls, source, &stats, &mut last, periodic).is_err() {
                        return Ok(End::Network("发往手机的网络反馈超时"));
                    }
                    if periodic {
                        report = Instant::now();
                    }
                }
                let dt = tick.elapsed().as_secs_f32();
                if dt >= 1.0 {
                    let mut state = shared.state.lock().unwrap();
                    state.view.phase = if stalled {
                        Phase::Buffering
                    } else if state.view.format.is_empty() {
                        Phase::Starting
                    } else {
                        Phase::Live
                    };
                    state.view.sampled = true;
                    state.view.fps = (stats.shown.swap(0, Relaxed) as f32 / dt).round() as u32;
                    state.view.mbps = stats.bytes.swap(0, Relaxed) as f32 * 8. / dt / 1e6;
                    state.view.lost = stats.lost.load(Relaxed);
                    state.view.received =
                        (stats.received.swap(0, Relaxed) as f32 / dt).round() as u32;
                    state.view.gpu_us = stats.gpu_us.load(Relaxed);
                    state.view.gpu_fast = stats.gpu_fast.load(Relaxed);
                    state.view.skipped = stats.skipped.load(Relaxed);
                    state.view.repaired = stats.repaired.load(Relaxed);
                    state.view.retries = retries;
                    if waiting > Duration::from_secs(13) {
                        bail!("未能恢复画面，请在手机上选择均衡档后重试")
                    }
                    tick = Instant::now();
                }
            }
            Ok(End::Stopped)
        })();
        // 明确结束与网络故障必须可区分，避免用户在电脑上停止后，手机再次发起请求。
        if !matches!(control, Ok(End::Network(_))) {
            let _ = tls.write_all(&[0, 8, 0x81, 203, 0, 1, 0, 0, 0, 1]);
            let _ = tls.flush();
        }
        exit.store(true, Relaxed);
        let _ = tls.sock.shutdown(std::net::Shutdown::Both);
        let media = udp
            .join()
            .map_err(|_| anyhow::anyhow!("视频接收线程已退出"))?;
        let video = decode
            .join()
            .map_err(|_| anyhow::anyhow!("视频解码线程已退出"))?;
        media?;
        video?;
        control
    })
}

#[test]
fn flow_requires_exact_payload() {
    let mut bytes = vec![0; 12];
    bytes.extend([110, 2, 0, 35, 0, 0, 3, 231]);
    let f = sender_flow(&bytes).unwrap();
    assert_eq!((f.sent, f.tier, f.peak_ms, f.dropped), (110, 2, 35, 999));
    assert_eq!(sender_flow(&bytes[..19]), None);
    bytes.push(0);
    assert_eq!(sender_flow(&bytes), None);
    bytes[20] = 1;
    bytes.push(55);
    assert_eq!(sender_flow(&bytes).unwrap().rtt_ms, Some(311));
    assert_eq!(f.rtt_ms, None);
    assert_eq!(
        probe_reply(2, 3, 9),
        [
            0, 24, 0x80, 204, 0, 5, 0, 0, 0, 1, b'Q', b'R', b'T', b'T', 0, 0, 0, 2, 0, 0, 0, 3, 0,
            0, 0, 9
        ]
    );
}

#[test]
fn recovery_starts_immediately_and_backs_off() {
    let mut r = Recovery::default();
    let t = Instant::now();
    let at = |ms| t + Duration::from_millis(ms);
    assert!(r.request(t, true));
    assert!(!r.request(at(79), true));
    assert!(r.request(at(80), true));
    assert!(!r.request(at(170), true));
    assert!(r.request(at(240), true));
    assert!(!r.request(at(241), false));
    assert!(!r.request(at(250), true));
    assert!(r.request(at(300), true));
}

#[test]
fn static_screen_does_not_trigger_video_timeout() {
    let start = Instant::now();
    let mut pending = Some(start);
    let t = start + Duration::from_secs(60);
    assert_eq!(frame_wait(&mut pending, start, true, true), Duration::ZERO);
    assert_eq!(frame_wait(&mut pending, t, false, false), Duration::ZERO);
    assert_eq!(frame_wait(&mut pending, t, true, false), Duration::ZERO);
    let gap = Duration::from_secs(3);
    assert_eq!(frame_wait(&mut pending, t + gap, true, false), gap);
    assert_eq!(
        frame_wait(&mut pending, t + gap, false, true),
        Duration::ZERO
    );
}

#[cfg(test)]
pub(super) fn check_loopback_retry(link: &mut impl Read, config: &serde_json::Value) -> Result<()> {
    let source = config["ssrc"].as_u64().unwrap() as u32;
    let raw = config["key"].as_str().unwrap();
    let key = std::array::from_fn(|i| u8::from_str_radix(&raw[2 * i..2 * i + 2], 16).unwrap());
    let mut sender = context(&key)?;
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    socket.connect((Ipv4Addr::LOCALHOST, VIDEO_PORT))?;
    let mut saved = Vec::new();
    // 跳过 1、3 号保活包。没有校验包，接收端只能经 TLS 请求补发。
    for seq in 0u8..5 {
        let mut p = [
            0x80, 100, 0, seq, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x80, 98, 0, seq, 0, 0, 0, 0, 0, 0, 0, 0,
            1,
        ];
        p[8..12].copy_from_slice(&source.to_be_bytes());
        p[21..25].copy_from_slice(&source.to_be_bytes());
        let sealed = sender.encrypt_rtp(&p)?;
        if seq == 1 || seq == 3 {
            saved.push(sealed);
        } else {
            socket.send(&sealed)?;
        }
    }
    for _ in 0..6 {
        let mut size = [0u8; 2];
        link.read_exact(&mut size)?;
        let mut message = vec![0; u16::from_be_bytes(size) as usize];
        link.read_exact(&mut message)?;
        if message[1] == 205 {
            assert_eq!(message, nack_packet(source, 1, 2)[2..]);
            for packet in saved {
                socket.send(&packet)?;
            }
            return Ok(());
        }
    }
    bail!("未收到补发请求")
}

#[test]
fn heartbeats_and_video_can_stall_independently() {
    let secs = Duration::from_secs;
    assert_eq!(health(secs(4), secs(0)), Health::Good);
    assert_eq!(health(secs(0), secs(4)), Health::Stalled);
    assert_eq!(health(secs(0), secs(0)), Health::Good);
    assert!(matches!(health(secs(9), secs(8)), Health::Timeout(_)));
    assert!(matches!(health(secs(0), secs(12)), Health::Timeout(_)));
    assert!(matches!(health(secs(15), secs(0)), Health::Timeout(_)));
}

#[test]
fn media_accepts_only_session_packets_once() {
    let key = random().unwrap();
    let mut enc = context(&key).unwrap();
    let mut dec = context(&key).unwrap();
    let packet = [0x80, 224, 0, 1, 0, 0, 0, 1, 0, 0, 0, 2, 0x65, 7, 12];
    let sealed = enc.encrypt_rtp(&packet).unwrap();
    let mut changed = sealed.to_vec();
    changed[12] ^= 1;
    assert!(dec.decrypt_rtp(&changed).is_err());
    assert_eq!(&dec.decrypt_rtp(&sealed).unwrap()[..], packet);
    assert!(dec.decrypt_rtp(&sealed).is_err());
}
