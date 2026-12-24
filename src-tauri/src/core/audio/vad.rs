// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Finds stretches of speech by comparing loudness with the room's noise floor.
use super::SPEECH_RATE as RATE;

const FRAME: usize = RATE as usize / 50; // 20 ms
const HANG_FRAMES: usize = 25; // 500 ms of quiet ends an utterance
const PAD: u64 = RATE as u64 / 5; // 200 ms kept either side
const MIN_SPEECH_FRAMES: usize = 6;
const MAX_FRAMES: usize = 27 * 50;
const FLOOR_MIN_DB: f32 = -75.0;
const SPEECH_MIN_DB: f32 = -52.0;
const MARGIN_DB: f32 = 9.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Utterance {
    pub start: u64,
    pub end: u64,
}

pub struct Vad {
    partial: Vec<f32>,
    frame_at: u64, // sample index of the next frame
    floor: f32,
    active: Option<Active>,
    last_end: u64,
}

struct Active {
    start: u64,
    levels: Vec<f32>,
    voiced: usize,
    quiet: usize,
}

impl Default for Vad {
    fn default() -> Self {
        Self {
            partial: Vec::with_capacity(FRAME),
            frame_at: 0,
            floor: -60.0,
            active: None,
            last_end: 0,
        }
    }
}

pub fn level_db(frame: &[f32]) -> f32 {
    let e = frame.iter().map(|x| x * x).sum::<f32>() / frame.len().max(1) as f32;
    10.0 * (e + 1e-10).log10()
}

impl Vad {
    /// Feed consecutive samples; finished utterances come back in order.
    pub fn push(&mut self, samples: &[f32]) -> Vec<Utterance> {
        let mut done = Vec::new();
        let mut rest = samples;
        while !rest.is_empty() {
            let take = (FRAME - self.partial.len()).min(rest.len());
            self.partial.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if self.partial.len() == FRAME {
                let db = level_db(&self.partial);
                self.partial.clear();
                self.frame(db, &mut done);
            }
        }
        done
    }

    pub fn finish(&mut self) -> Vec<Utterance> {
        let mut done = Vec::new();
        if let Some(a) = self.active.take() {
            let end = self.frame_at + self.partial.len() as u64;
            self.emit(&a, end, end, &mut done);
        }
        done
    }

    fn frame(&mut self, db: f32, done: &mut Vec<Utterance>) {
        let at = self.frame_at;
        self.frame_at += FRAME as u64;
        // The floor drops at once and climbs slowly, slower still during speech.
        let climb = if self.active.is_some() { 0.01 } else { 0.06 };
        self.floor = if db < self.floor {
            self.floor + (db - self.floor) * 0.3
        } else {
            self.floor + climb
        }
        .clamp(FLOOR_MIN_DB, -30.0);
        let voiced = db > SPEECH_MIN_DB && db > self.floor + MARGIN_DB;

        match self.active.as_mut() {
            None if voiced => {
                self.active = Some(Active {
                    start: at,
                    levels: vec![db],
                    voiced: 1,
                    quiet: 0,
                });
            }
            None => {}
            Some(a) => {
                a.levels.push(db);
                if voiced {
                    a.voiced += 1;
                    a.quiet = 0;
                } else {
                    a.quiet += 1;
                }
                if a.quiet >= HANG_FRAMES {
                    let end = at + FRAME as u64 - (a.quiet * FRAME) as u64;
                    if let Some(a) = self.active.take() {
                        self.emit(&a, end, self.frame_at, done);
                    }
                } else if a.levels.len() >= MAX_FRAMES {
                    // Too long for one pass: cut at the quietest recent moment.
                    let from = a.levels.len() - 8 * 50;
                    let cut = (from..a.levels.len())
                        .min_by(|&x, &y| a.levels[x].total_cmp(&a.levels[y]))
                        .unwrap_or(from);
                    let split = a.start + (cut * FRAME) as u64;
                    let levels = a.levels.split_off(cut);
                    if let Some(a) = self.active.take() {
                        done.push(Utterance {
                            start: a.start.saturating_sub(PAD).max(self.last_end),
                            end: split,
                        });
                        self.last_end = split;
                        self.active = Some(Active {
                            start: split,
                            voiced: levels.len(),
                            quiet: 0,
                            levels,
                        });
                    }
                }
            }
        }
    }

    fn emit(&mut self, a: &Active, end: u64, limit: u64, done: &mut Vec<Utterance>) {
        if a.voiced < MIN_SPEECH_FRAMES {
            return;
        }
        let u = Utterance {
            start: a.start.saturating_sub(PAD).max(self.last_end),
            end: (end + PAD).min(limit),
        };
        self.last_end = u.end;
        done.push(u);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize, amp: f32, seed: u32) -> Vec<f32> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                ((s >> 16) as f32 / 32768.0 - 1.0) * amp
            })
            .collect()
    }

    #[test]
    fn finds_two_bursts_over_room_noise() {
        let mut x = noise(RATE as usize * 3, 0.003, 1);
        x.extend(noise(RATE as usize * 2, 0.2, 2));
        x.extend(noise(RATE as usize * 3, 0.003, 3));
        x.extend(noise(RATE as usize, 0.2, 4));
        x.extend(noise(RATE as usize * 2, 0.003, 5));
        let mut v = Vad::default();
        let mut u: Vec<_> = x.chunks(777).flat_map(|c| v.push(c)).collect();
        u.extend(v.finish());
        assert_eq!(u.len(), 2, "{u:?}");
        let sec = |s: u64| s as f32 / RATE as f32;
        assert!((sec(u[0].start) - 2.8).abs() < 0.1 && (sec(u[0].end) - 5.2).abs() < 0.1);
        assert!((sec(u[1].start) - 7.8).abs() < 0.1 && (sec(u[1].end) - 9.2).abs() < 0.1);
    }

    #[test]
    fn silence_and_clicks_are_not_speech() {
        let mut v = Vad::default();
        let mut x = vec![0.0; RATE as usize * 5];
        x[40_000..40_400].fill(0.5);
        assert!(v.push(&x).is_empty() && v.finish().is_empty());
    }

    #[test]
    fn long_speech_is_split_without_loss_or_overlap() {
        let x = noise(RATE as usize * 100, 0.2, 9);
        let mut v = Vad::default();
        let mut u = v.push(&x);
        u.extend(v.finish());
        assert!(u.len() >= 4);
        for w in u.windows(2) {
            assert_eq!(w[0].end, w[1].start);
        }
        assert!(u.iter().all(|u| u.end - u.start <= 28 * u64::from(RATE)));
        assert_eq!(u.last().unwrap().end, x.len() as u64);
    }
}
