// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Maps the machine clock to recording time, skipping pauses and sleep.
const SLEEP_GAP_NS: i64 = 5_000_000_000;

#[derive(Debug, Clone)]
struct Span {
    start: i64,
    end: Option<i64>,
    offset: i64,
}

#[derive(Debug, Clone)]
pub struct Timeline {
    spans: Vec<Span>,
    last_tick: i64,
}

impl Timeline {
    pub fn start(now: i64) -> Self {
        Self {
            spans: vec![Span {
                start: now,
                end: None,
                offset: 0,
            }],
            last_tick: now,
        }
    }

    pub fn is_paused(&self) -> bool {
        self.spans.last().is_none_or(|s| s.end.is_some())
    }

    pub fn pause(&mut self, now: i64) {
        if let Some(s) = self.spans.last_mut()
            && s.end.is_none()
        {
            s.end = Some(now.max(s.start));
        }
    }

    pub fn resume(&mut self, now: i64) {
        if self.is_paused() {
            let offset = self.elapsed(now);
            self.spans.push(Span {
                start: now,
                end: None,
                offset,
            });
        }
        self.last_tick = now;
    }

    /// Call often. If the computer slept, the missing time is left out.
    /// Returns true when a sleep was detected.
    pub fn tick(&mut self, now: i64) -> bool {
        let slept = !self.is_paused() && now - self.last_tick > SLEEP_GAP_NS;
        if slept {
            self.pause(self.last_tick);
            self.resume(now);
        }
        self.last_tick = now;
        slept
    }

    /// Recording time so far, in nanoseconds.
    pub fn elapsed(&self, now: i64) -> i64 {
        self.spans.last().map_or(0, |s| {
            s.offset + (s.end.unwrap_or(now).max(s.start) - s.start)
        })
    }

    /// Recording time for a clock reading, or None if it fell in a pause.
    pub fn map(&self, at: i64) -> Option<i64> {
        self.spans
            .iter()
            .rev()
            .find(|s| at >= s.start)
            .filter(|s| s.end.is_none_or(|e| at < e))
            .map(|s| s.offset + at - s.start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: i64 = 1_000_000_000;

    #[test]
    fn pauses_are_left_out() {
        let mut t = Timeline::start(100 * S);
        t.pause(110 * S);
        assert_eq!(t.elapsed(500 * S), 10 * S);
        assert_eq!(t.map(111 * S), None);
        t.resume(120 * S);
        assert_eq!(t.map(125 * S), Some(15 * S));
        assert_eq!(t.map(105 * S), Some(5 * S));
        assert_eq!(t.map(99 * S), None);
    }

    #[test]
    fn sleep_is_left_out_but_slow_ticks_are_not() {
        let mut t = Timeline::start(0);
        assert!(!t.tick(2 * S));
        assert!(!t.tick(4 * S));
        assert!(t.tick(4 * S + 3600 * S));
        assert_eq!(t.elapsed(3605 * S), 5 * S);
    }
}
