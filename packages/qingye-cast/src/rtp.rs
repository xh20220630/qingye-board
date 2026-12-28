use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub w: u32,
    pub h: u32,
    pub fps: u32,
}
pub struct Frame {
    pub format: Format,
    pub stamp: u32,
    pub key: bool,
    pub data: Vec<u8>,
}

#[derive(Default)]
pub struct Stream {
    next: u64,
    pending: BTreeMap<u64, Vec<u8>>,
    waiting: Option<Instant>,
    pub lost: u32,
    pub need_key: bool,
    format: Option<Format>,
    stamp: Option<u32>,
    data: Vec<u8>,
    fragmented: bool,
    key: bool,
    join: bool,
}

impl Stream {
    pub fn new() -> Self {
        Self {
            join: true,
            ..Default::default()
        }
    }
    pub fn highest(&self) -> u32 {
        self.next.saturating_sub(1) as u32
    }
    pub fn resync(&mut self) {
        self.data.clear();
        self.key = false;
        self.fragmented = false;
        self.join = true;
        self.need_key = true;
    }

    // 对端每次协商新密钥，序号从 0 起。展开 16 位序号，跨越回绕时仍只留一个有界乱序窗口。
    pub fn packet(&mut self, packet: &[u8]) -> bool {
        if packet.len() < 13 || packet[0] != 0x80 {
            return false;
        }
        let seq = u16::from_be_bytes([packet[2], packet[3]]);
        let gap = seq.wrapping_sub(self.next as u16);
        if gap >= 32768 {
            return false;
        }
        let std::collections::btree_map::Entry::Vacant(slot) =
            self.pending.entry(self.next + gap as u64)
        else {
            return false;
        };
        slot.insert(packet.to_vec());
        true
    }
    pub fn drain(&mut self, now: Instant, mut submit: impl FnMut(Frame) -> bool) {
        while let Some((&seq, _)) = self.pending.first_key_value() {
            if seq != self.next {
                let since = *self.waiting.get_or_insert(now);
                if self.pending.len() < 256 && now.duration_since(since) < Duration::from_millis(10)
                {
                    break;
                }
                self.lost = self.lost.saturating_add((seq - self.next) as u32);
                self.resync();
            }
            self.waiting = None;
            self.next = seq + 1;
            let (_, packet) = self.pending.pop_first().unwrap();
            if let Some(frame) = self.assemble(&packet)
                && !submit(frame)
            {
                self.resync();
            }
        }
    }

    fn assemble(&mut self, p: &[u8]) -> Option<Frame> {
        let pt = p[1] & 127;
        let payload = &p[12..];
        if pt == 97 {
            self.format = None;
            if let [a, b, c, d, fps] = *payload {
                let w = u16::from_be_bytes([a, b]) as u32;
                let h = u16::from_be_bytes([c, d]) as u32;
                if (64..=4096).contains(&w)
                    && (64..=4096).contains(&h)
                    && w * h <= 3840 * 2160
                    && w.is_multiple_of(2)
                    && h.is_multiple_of(2)
                    && (1..=120).contains(&fps)
                {
                    self.format = Some(Format {
                        w,
                        h,
                        fps: fps as u32,
                    });
                }
            }
            self.resync();
            self.need_key = self.format.is_none();
            self.stamp = None;
            return None;
        }
        if pt != 96 {
            return None;
        }
        let format = self.format?;
        let stamp = u32::from_be_bytes(p[4..8].try_into().unwrap());
        if self.stamp != Some(stamp) {
            if !self.data.is_empty() {
                self.resync();
            }
            self.stamp = Some(stamp);
        }
        if self.data.len() + payload.len() > 4_194_304 {
            self.resync();
            return None;
        }
        // RFC 6184 单 NAL 与 FU-A。丢失任意切片后必须等可独立解码的 IDR。
        match payload[0] & 31 {
            kind @ 1..=23 if !self.fragmented => {
                self.key |= kind == 5;
                self.data.extend_from_slice(&[0, 0, 0, 1]);
                self.data.extend_from_slice(payload);
            }
            28 if payload.len() > 2 => {
                let start = payload[1] & 128 != 0;
                if start == self.fragmented {
                    self.resync();
                    return None;
                }
                if start {
                    let kind = payload[1] & 31;
                    self.key |= kind == 5;
                    self.data
                        .extend_from_slice(&[0, 0, 0, 1, (payload[0] & 0xe0) | kind]);
                }
                self.data.extend_from_slice(&payload[2..]);
                self.fragmented = payload[1] & 64 == 0;
            }
            _ => {
                self.resync();
                return None;
            }
        }
        if p[1] & 128 == 0 {
            return None;
        }
        if self.fragmented || (self.join && !self.key) {
            self.resync();
            return None;
        }
        self.join = false;
        self.need_key = false;
        Some(Frame {
            format,
            stamp,
            key: std::mem::take(&mut self.key),
            data: std::mem::take(&mut self.data),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn packet(seq: u16, pt: u8, payload: &[u8]) -> Vec<u8> {
        let mut p = vec![0x80, pt, 0, 0, 0, 0, 0, 1, 0, 0, 0, 2];
        p[2..4].copy_from_slice(&seq.to_be_bytes());
        p.extend(payload);
        p
    }
    #[test]
    fn reorder_rollover_and_recover_only_at_idr() {
        let mut s = Stream::new();
        s.next = 65534;
        s.packet(&packet(65534, 97, &[2, 208, 6, 64, 120]));
        s.packet(&packet(0, 224, &[124, 69, 12, 13]));
        s.packet(&packet(65535, 96, &[124, 133, 10, 11]));
        let now = Instant::now();
        let mut frames = vec![];
        s.drain(now, |f| {
            frames.push(f);
            true
        });
        assert_eq!(frames[0].data, [0, 0, 0, 1, 101, 10, 11, 12, 13]);
        assert_eq!(frames[0].format.fps, 120);
        s.packet(&packet(2, 224, &[65, 3]));
        s.drain(now, |_| panic!());
        s.drain(now + Duration::from_millis(11), |_| panic!());
        assert_eq!(s.lost, 1);
        assert!(s.need_key);
        s.packet(&packet(3, 224, &[101, 6]));
        s.drain(now + Duration::from_millis(12), |f| {
            frames.push(f);
            true
        });
        assert_eq!(frames.len(), 2);
        assert!(!s.need_key);
    }
}
