use std::time::{Duration, Instant};

const MAX_WAIT: Duration = Duration::from_millis(7);

#[derive(Default)]
pub struct Playout {
    reference: Option<(u32, Instant)>,
    last_submit: Option<Instant>,
}

impl Playout {
    // 90 kHz RTP 时间戳只用于帧间差值。手机和电脑各自的单调时钟不必对时。
    pub fn delay(
        &mut self,
        stamp: u32,
        arrived: Instant,
        now: Instant,
        backlogged: bool,
    ) -> Duration {
        let Some((previous, due)) = self.reference else {
            self.reference = Some((stamp, arrived));
            return Duration::ZERO;
        };
        let ticks = stamp.wrapping_sub(previous);
        if !(300..=4950).contains(&ticks)
            || backlogged
            || now.saturating_duration_since(arrived) >= MAX_WAIT
        {
            self.reference = Some((stamp, now));
            return Duration::ZERO;
        }

        let period = Duration::from_nanos(ticks as u64 * 100_000 / 9);
        let predicted = due + period;
        if arrived.saturating_duration_since(predicted) > period + MAX_WAIT {
            self.reference = Some((stamp, now));
            return Duration::ZERO;
        }

        // 留出最多 3 ms 的常态余量。用小幅相位修正吸收抖动，避免把每次迟到传给后续帧。
        let target = arrived + (period / 3).min(Duration::from_millis(3));
        let step = Duration::from_micros(500);
        let aligned = if target >= predicted {
            predicted + ((target - predicted) / 8).min(step)
        } else {
            predicted - ((predicted - target) / 8).min(step)
        };
        let cap = arrived + MAX_WAIT;
        let next = aligned.min(cap).max(arrived);
        self.reference = Some((stamp, next));
        // 一对帧同时出队时留出最小呈现间距，积压时则由调用方直接追到最新画面。
        let spacing = (period / 2).min(Duration::from_millis(4));
        let ready = self
            .last_submit
            .map_or(next, |last| next.max(last + spacing));
        ready.min(cap).saturating_duration_since(now)
    }

    pub fn submitted(&mut self, now: Instant) {
        self.last_submit = Some(now);
    }
}

// 只在明显积压时跳过旧画面。两帧挤在同一次调度中仍有机会分别显示。
pub fn skip_count(waiting: u32, age: Duration) -> u32 {
    if waiting <= 1 && age < Duration::from_millis(12) {
        0
    } else {
        waiting.min(5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_bursts_keep_their_frames_without_queue_growth() {
        let start = Instant::now();
        let mut clock = Playout::default();
        let mut raw = Vec::new();
        let mut paced = Vec::new();
        let mut last = start;
        for i in 0..1200u32 {
            let t = start + Duration::from_nanos(i as u64 * 1_000_000_000 / 120);
            let at = if i % 2 == 0 {
                t
            } else {
                t + Duration::from_millis(4)
            };
            let now = at.max(last);
            let wait = clock.delay(i * 750, at, now, false);
            assert!(wait <= MAX_WAIT);
            let draw = now + wait;
            clock.submitted(draw);
            raw.push(at);
            paced.push(draw);
            last = draw;
        }
        let deviation = |v: &[Instant]| {
            v.windows(2)
                .map(|pair| {
                    let us = (pair[1] - pair[0]).as_micros() as i64;
                    (us - 8333).unsigned_abs()
                })
                .sum::<u64>()
                / (v.len() as u64 - 1)
        };
        println!(
            "120fps jitter mean error input={}us output={}us",
            deviation(&raw),
            deviation(&paced)
        );
        assert!(deviation(&paced) < deviation(&raw) / 4);
        assert!(last.duration_since(*raw.last().unwrap()) <= MAX_WAIT);
        assert_eq!(skip_count(1, Duration::from_millis(2)), 0);
        assert_eq!(skip_count(1, Duration::from_millis(20)), 1);
        assert_eq!(skip_count(10, Duration::ZERO), 5);
    }

    #[test]
    fn idle_rotation_overload_and_clock_wrap_do_not_accrue_debt() {
        let start = Instant::now();
        let mut c = Playout::default();
        assert_eq!(c.delay(u32::MAX - 749, start, start, false), Duration::ZERO);
        c.submitted(start);
        let early = start + Duration::from_millis(3);
        assert!((Duration::from_millis(4)..=MAX_WAIT).contains(&c.delay(0, early, early, false)));
        assert_eq!(c.delay(750, early, early, true), Duration::ZERO);
        let later = start + Duration::from_secs(1);
        assert_eq!(c.delay(1500, later, later, false), Duration::ZERO);
        assert_eq!(c.delay(5, later, later, false), Duration::ZERO);
        assert_eq!(
            c.delay(3005, later, later + Duration::from_millis(23), false),
            Duration::ZERO
        );
    }
}
