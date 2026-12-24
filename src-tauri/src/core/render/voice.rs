// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! A recording with its clean-up applied, worked out in blocks as needed.
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::core::audio::RATE;
use crate::core::audio::wav::WavReader;
use crate::core::dsp::chain::{Clean, Profile, process};

const BLOCK: i64 = RATE as i64 * 4;
/// Run before each block so that every filter has settled.
const WARM: i64 = RATE as i64;
/// Blocks overlap this much and are blended, so their borders cannot click.
const BLEND: i64 = 480;

type Key = (u64, i64);
type Made = Arc<Vec<f32>>;
/// Blocks with the time they were last used, and the clock.
type Shelf = (HashMap<Key, (Made, u64)>, u64);

/// Finished blocks, shared by playback, export and measuring.
pub struct Cache {
    blocks: Mutex<Shelf>,
    most: usize,
}

impl Cache {
    /// `mb` is a rough memory limit.
    pub fn new(mb: usize) -> Self {
        Self { blocks: Mutex::default(), most: (mb << 20) / (BLOCK as usize * 4) }
    }

    fn get(&self, k: Key) -> Option<Made> {
        let mut g = self.blocks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        g.1 += 1;
        let now = g.1;
        g.0.get_mut(&k).map(|b| {
            b.1 = now;
            b.0.clone()
        })
    }

    fn put(&self, k: Key, v: Made) {
        let mut g = self.blocks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        g.1 += 1;
        let now = g.1;
        if g.0.len() >= self.most
            && let Some(old) = g.0.iter().min_by_key(|(_, b)| b.1).map(|(k, _)| *k)
        {
            g.0.remove(&old);
        }
        g.0.insert(k, (v, now));
    }
}

/// One recording as one voice hears it.
#[derive(Clone)]
pub struct Recipe {
    pub path: PathBuf,
    pub clean: Clean,
    pub profile: Arc<Profile>,
    pub key: u64,
}

impl Recipe {
    pub fn new(path: &Path, clean: Clean, profile: Arc<Profile>) -> Self {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        path.hash(&mut h);
        format!("{clean:?}{:?}{}", profile.speech, profile.ride.len()).hash(&mut h);
        Self { path: path.into(), clean, profile, key: h.finish() }
    }
}

pub struct VoiceReader {
    wav: WavReader,
    recipe: Recipe,
    cache: Arc<Cache>,
    last: Option<(i64, Made)>,
}

impl VoiceReader {
    pub fn open(recipe: Recipe, cache: Arc<Cache>) -> io::Result<Self> {
        Ok(Self { wav: WavReader::open(&recipe.path)?, recipe, cache, last: None })
    }

    pub fn len(&self) -> i64 {
        self.wav.len() as i64
    }

    pub fn is_empty(&self) -> bool {
        self.wav.is_empty()
    }

    fn block(&mut self, i: i64) -> io::Result<Made> {
        if let Some((k, b)) = &self.last
            && *k == i
        {
            return Ok(b.clone());
        }
        let key = (self.recipe.key, i);
        let made = match self.cache.get(key) {
            Some(b) => b,
            None => {
                let from = i * BLOCK - WARM;
                let mut x = self.wav.read_mono(from, (WARM + BLOCK + BLEND) as usize)?;
                process(&mut x, from, &self.recipe.clean, &self.recipe.profile);
                let b = Arc::new(x.split_off(WARM as usize));
                self.cache.put(key, b.clone());
                b
            }
        };
        self.last = Some((i, made.clone()));
        Ok(made)
    }

    /// Fills `out` from any position. Outside the recording is silence.
    pub fn read(&mut self, at: i64, out: &mut [f32]) -> io::Result<()> {
        let mut done = 0;
        while done < out.len() {
            let pos = at + done as i64;
            if pos < 0 {
                let n = (-pos).min((out.len() - done) as i64) as usize;
                out[done..done + n].fill(0.0);
                done += n;
                continue;
            }
            if pos >= self.len() {
                out[done..].fill(0.0);
                break;
            }
            let (i, inside) = (pos / BLOCK, pos % BLOCK);
            let n = ((BLOCK - inside) as usize).min(out.len() - done);
            if i > 0 && inside < BLEND {
                let prev = self.block(i - 1)?;
                let this = self.block(i)?;
                for (k, o) in out[done..done + n].iter_mut().enumerate() {
                    let p = inside as usize + k;
                    let f = (p as f32 / BLEND as f32).min(1.0);
                    let old = prev.get(BLOCK as usize + p).copied().unwrap_or(0.0);
                    *o = this[p] * f + if f < 1.0 { old * (1.0 - f) } else { 0.0 };
                }
            } else {
                let this = self.block(i)?;
                out[done..done + n].copy_from_slice(&this[inside as usize..][..n]);
            }
            done += n;
        }
        Ok(())
    }
}
