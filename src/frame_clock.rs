use std::collections::VecDeque;

#[derive(Default)]
pub struct FrameClock {
    pub limit: u32,
    next: Option<f64>,
    last: f64,
    sample_start: f64,
    callbacks: u32,
    frames: u32,
    pub raf_rate: u32,
    pub history: VecDeque<f64>,
    cpu: VecDeque<f64>,
}

impl FrameClock {
    pub fn new(now: f64, limit: u32) -> Self {
        Self {
            limit,
            last: now,
            sample_start: now,
            ..Self::default()
        }
    }

    // Same rolling window and percentile definition as the JS frame-timing module.
    pub fn record_cpu(&mut self, ms: f64) {
        if self.cpu.len() == 240 {
            self.cpu.pop_front();
        }
        self.cpu.push_back(ms);
    }

    pub fn cpu_summary(&self) -> Vec<f64> {
        let mut sorted: Vec<_> = self.cpu.iter().copied().collect();
        if sorted.is_empty() {
            return Vec::new();
        }
        sorted.sort_unstable_by(f64::total_cmp);
        let last = sorted.len() - 1;
        vec![sorted[last / 2], sorted[last * 95 / 100]]
    }

    pub fn set_limit(&mut self, limit: u32) {
        if limit != self.limit {
            self.limit = limit;
            self.next = None;
        }
    }

    // Advance from the scheduled slot so a late callback cannot shift the cadence.
    pub fn advance(&mut self, now: f64) -> Option<(f64, f64)> {
        self.callbacks += 1;
        if self.limit > 0 {
            let deadline = self.next.unwrap_or(now);
            if now + 0.5 < deadline {
                return None;
            }
            let interval = 1000.0 / self.limit as f64;
            self.next =
                Some(deadline + interval * (((now - deadline) / interval).floor() + 1.0).max(1.0));
        }
        let elapsed = now - self.last;
        self.last = now;
        if elapsed > 0.0 && elapsed < 500.0 {
            if self.history.len() == 2000 {
                self.history.pop_front();
            }
            self.history.push_back(elapsed);
        }
        self.frames += 1;
        let span = now - self.sample_start;
        let mut fps = 0.0;
        if span >= 250.0 {
            fps = self.frames as f64 * 1000.0 / span;
            self.raf_rate = (self.callbacks as f64 * 1000.0 / span).round() as u32;
            self.frames = 0;
            self.callbacks = 0;
            self.sample_start = now;
        }
        Some(((elapsed / 1000.0).clamp(0.0, 0.05), fps))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cpu_uses_last_240_completed_frames() {
        let mut clock = FrameClock::default();
        assert!(clock.cpu_summary().is_empty());
        for i in 0..250 {
            clock.record_cpu(i as f64);
        }
        assert_eq!(clock.cpu_summary(), [129.0, 237.0]);
    }
    #[test]
    fn slots_and_switch() {
        let mut clock = FrameClock::new(0.0, 60);
        for i in 1..=120 {
            assert_eq!(
                clock.advance(i as f64 * 1000.0 / 120.0).is_some(),
                i % 2 == 1
            );
        }
        assert_eq!(clock.history.len(), 60);
        clock.set_limit(120);
        assert!(clock.advance(1001.0).is_some());
        assert!(clock.advance(1002.0).is_none());
        clock.set_limit(0);
        assert!(clock.advance(1003.0).is_some());
    }
    #[test]
    fn sleep_and_capacity() {
        let mut clock = FrameClock::new(1.0, 0);
        assert_eq!(clock.advance(0.0).unwrap().0, 0.0);
        assert_eq!(clock.advance(2000.0).unwrap().0, 0.05);
        assert!(clock.history.is_empty());
        for i in 1..=2100 {
            clock.advance(2000.0 + i as f64);
        }
        assert_eq!(clock.history.len(), 2000);
    }
}
