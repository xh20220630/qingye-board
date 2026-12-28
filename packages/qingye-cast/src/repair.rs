use crate::rtp::Stream;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const MAX: usize = 1200;
const GROUP: usize = 10;

struct Block {
    base: u16,
    start: Instant,
    received: u16,
    mask: u16,
    len: u16,
    data: [u8; MAX],
}

impl Block {
    fn new(base: u16, now: Instant) -> Self {
        Self {
            base,
            start: now,
            received: 0,
            mask: 0,
            len: 0,
            data: [0; MAX],
        }
    }

    fn add(&mut self, index: usize, size: u16, packet: &[u8]) {
        self.received |= 1 << index;
        self.len ^= size;
        for (dst, src) in self.data.iter_mut().zip(packet) {
            *dst ^= src;
        }
    }
}

#[derive(Default)]
pub struct Repair {
    blocks: VecDeque<Block>,
    pub recovered: u32,
}

fn seq(p: &[u8]) -> u16 {
    u16::from_be_bytes([p[2], p[3]])
}
fn valid(p: &[u8], outer: &[u8]) -> bool {
    (13..=MAX).contains(&p.len())
        && p[0] == 128
        && matches!(p[1] & 127, 96..=98)
        && p[8..12] == outer[8..12]
}

impl Repair {
    // 只处理经过 SRTP 验证的包。正常数据即到即交付，校验包丢失不影响视频序列。
    pub fn ingest(&mut self, p: &[u8], now: Instant, stream: &mut Stream) {
        if p.len() < 13 {
            return;
        }
        let (base, index, size, part, count) = match p[1] {
            100 if (p[12] as usize) < GROUP && valid(&p[13..], p) => {
                let inner = &p[13..];
                stream.packet(inner);
                (
                    seq(inner).wrapping_sub(p[12] as u16),
                    p[12] as usize,
                    inner.len() as u16,
                    inner,
                    0,
                )
            }
            101 if (30..=MAX + 17).contains(&p.len()) && (1..=GROUP as u8).contains(&p[14]) => (
                u16::from_be_bytes([p[12], p[13]]),
                GROUP,
                u16::from_be_bytes([p[15], p[16]]),
                &p[17..],
                p[14],
            ),
            _ => return,
        };
        while self
            .blocks
            .front()
            .is_some_and(|b| now.duration_since(b.start) > Duration::from_millis(150))
        {
            self.blocks.pop_front();
        }
        let pos = if let Some(i) = self.blocks.iter().rposition(|b| b.base == base) {
            i
        } else {
            if self.blocks.len() >= 64 {
                self.blocks.pop_front();
            }
            self.blocks.push_back(Block::new(base, now));
            self.blocks.len() - 1
        };
        let block = &mut self.blocks[pos];
        if block.received & (1 << index) != 0 {
            return;
        }
        if count > 0 {
            block.mask = (1 << count) - 1;
        }
        block.add(index, size, part);
        if block.mask == 0 {
            return;
        }
        let missing = block.mask & !block.received;
        if missing.count_ones() > 1 {
            return;
        }
        if missing != 0 && (block.len as usize) <= MAX {
            let inner = &block.data[..block.len as usize];
            if valid(inner, p)
                && seq(inner) == base.wrapping_add(missing.trailing_zeros() as u16)
                && stream.packet(inner)
            {
                self.recovered = self.recovered.saturating_add(1);
            }
        }
        self.blocks.remove(pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap(kind: u8, body: &[u8]) -> Vec<u8> {
        let mut p = vec![0x80, kind, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
        p.extend_from_slice(body);
        p
    }

    #[test]
    fn restore_any_one_erasure_including_payload_header_and_tail() {
        let mut frames = [
            wrap(97, &[15, 0, 8, 112, 120]),
            wrap(96, &[124, 133, 4, 5, 6]),
            wrap(224, &[124, 69, 7, 8]),
        ];
        let mut parity = vec![0; 22];
        parity[2] = 3;
        let mut packets = vec![];
        for (i, f) in frames.iter_mut().enumerate() {
            f[3] = i as u8;
            parity[4] ^= f.len() as u8;
            for (out, v) in parity[5..].iter_mut().zip(f.iter()) {
                *out ^= v;
            }
            let mut data = vec![i as u8];
            data.extend_from_slice(f);
            packets.push(wrap(100, &data));
        }
        packets.push(wrap(101, &parity));
        for lost in 0..4 {
            let now = Instant::now();
            let mut stream = Stream::new();
            let mut repair = Repair::default();
            let mut frames = Vec::new();
            for i in [3, 1, 2, 0] {
                if i == lost {
                    continue;
                }
                repair.ingest(&packets[i], now, &mut stream);
                stream.drain(now, |f| {
                    frames.push(f);
                    true
                });
            }
            assert_eq!(frames.len(), 1);
            assert_eq!(frames[0].format.w, 3840);
            assert_eq!(frames[0].format.h, 2160);
            assert_eq!(frames[0].data, [0, 0, 0, 1, 101, 4, 5, 6, 7, 8]);
            assert_eq!(repair.recovered, u32::from(lost < 3));
            assert_eq!(stream.lost, 0);
        }
    }
}
