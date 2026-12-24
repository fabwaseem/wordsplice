// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Are cuts exact and free of clicks? Cuts every word of the generated speech,
//! one at a time, with the edges the app found by itself, and compares what is
//! left with the true word times. Run scripts/make-speech.py first.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use wordsplice_lib::core::audio::import::{Channels, decode};
use wordsplice_lib::core::dsp::chain::{Clean, Profile};
use wordsplice_lib::core::edit::doc::{Cut, Doc, Material, Run, Take, TakeTrack, Voice, Word};
use wordsplice_lib::core::edit::plan::{MS, plan};
use wordsplice_lib::core::edit::seam::ASK;
use wordsplice_lib::core::render::mixer::{Mixer, Scene, SourceInfo, TakePeek, find_tone};
use wordsplice_lib::core::render::voice::Cache;

/// Kokoro marks a sound about this long after it can first be heard.
const LATE: i64 = 40;

struct Set {
    doc: Doc,
    m: Material,
    sources: HashMap<String, SourceInfo>,
    /// For each heard word, the true start and end, if it matched.
    truth: Vec<Option<(i64, i64)>>,
    wav: PathBuf,
}

fn norm(t: &str) -> String {
    t.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase()
}

fn load(name: &str, track: usize) -> Option<Set> {
    let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.fixtures");
    let heard = std::fs::read(fx.join(format!("heard/ref-{name}-track{track}.json"))).ok()?;
    let heard: Vec<serde_json::Value> = serde_json::from_slice(&heard).ok()?;
    let truth: serde_json::Value = serde_json::from_slice(&std::fs::read(fx.join(format!("{name}/truth.json"))).ok()?).ok()?;
    let truth: Vec<(String, i64, i64)> = truth["words"].as_array()?.iter().filter(|w| w["track"] == track).map(|w| (norm(w["text"].as_str().unwrap()), w["s"].as_i64().unwrap() - LATE, w["e"].as_i64().unwrap() - LATE)).collect();
    let dir = std::env::temp_dir().join(format!("wordsplice-cuts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let wav = dir.join(format!("{name}{track}.wav"));
    decode(&fx.join(format!("{name}/track{track}.wav")), &wav, Channels::Mono, &AtomicBool::new(false), |_| {}).ok()?;
    let words: Vec<Word> = heard.iter().map(|w| Word { t: w["t"].as_str().unwrap().into(), s: w["s"].as_i64().unwrap(), e: w["e"].as_i64().unwrap(), p: 1.0, v: 0, d: [0, 1].map(|i| w["d"][i].as_f64().unwrap_or(0.0) as f32) }).collect();
    let mut from = 0;
    let matched = words
        .iter()
        .map(|w| {
            let i = (from..(from + 6).min(truth.len())).find(|i| truth[*i].0 == norm(&w.t) && (truth[*i].1 - w.s).abs() < 600)?;
            from = i + 1;
            Some((truth[i].1, truth[i].2))
        })
        .collect();
    let len_ms = wordsplice_lib::core::audio::wav::WavReader::open(&wav).ok()?.len() as i64 / MS;
    let n = words.len() as u32;
    let take = Take { id: "t".into(), name: "t".into(), base: 0, count: n, len_ms, tracks: vec![TakeTrack { source: "s".into(), voice: "v".into(), offset_ms: 0 }], transcribed: true };
    let voice = Voice { id: "v".into(), name: "v".into(), colour: 0, gain: 0.0, mute: false, solo: false, clean: Clean { on: false, ..Clean::default() } };
    let doc = Doc { tape: vec![Run { a: 0, b: n, cut: None }], voices: vec![voice], ..Doc::default() };
    let tone = find_tone(&wav).ok()?;
    let sources = HashMap::from([("s".to_owned(), SourceInfo { path: wav.clone(), profile: Arc::new(Profile::default()), tone })]);
    Some(Set { doc, m: Material { takes: vec![take], words }, sources, truth: matched, wav })
}

fn scene(s: &Set, gone: u32) -> Scene {
    let n = s.m.words.len() as u32;
    let mut doc = s.doc.clone();
    doc.tape = vec![Run { a: 0, b: gone, cut: None }, Run { a: gone, b: gone + 1, cut: Some(Cut::Hand) }, Run { a: gone + 1, b: n, cut: None }];
    doc.tape.retain(|r| r.a < r.b);
    let p = plan(&doc, &s.m, &mut TakePeek::new(&s.sources, &s.m, Arc::default()));
    Scene::new(&doc, &s.m, s.sources.clone(), p)
}

/// The sharpest jump near `at`: energy above 9 kHz in half a millisecond, dB.
fn snap(x: &[f32], at: usize) -> f32 {
    let from = at.saturating_sub(720).max(2);
    let d: Vec<f32> = (from..(at + 720).min(x.len())).map(|i| x[i] - 2.0 * x[i - 1] + x[i - 2]).collect();
    d.chunks(24).map(|c| 10.0 * (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32 + 1e-12).log10()).fold(-120.0, f32::max)
}

fn pct(v: &mut [f32], p: f32) -> f32 {
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f32 * p) as usize]
}

fn check(name: &str, track: usize) {
    let Some(s) = load(name, track) else {
        eprintln!("skipped: run scripts/make-speech.py to make {name}");
        return;
    };
    let (mut leak, mut loss, mut hard, mut soft) = (vec![], vec![], vec![], vec![]);
    let cache = Arc::new(Cache::new(64));
    let mut original = wordsplice_lib::core::audio::wav::WavReader::open(&s.wav).unwrap();
    let mut worst = Vec::new();
    let mut judged: Vec<(f32, u8)> = Vec::new();
    let all = original.read_vec(0, original.len() as usize).unwrap();
    let level: Vec<f32> = all.chunks(240).map(|c| 10.0 * (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32 + 1e-12).log10()).collect();
    let (floor, top) = (pct(&mut level.clone(), 0.05), pct(&mut level.clone(), 0.95));
    let line = (floor + 6.0).max(top - 30.0);
    let loud: Vec<bool> = level.iter().map(|l| *l > line).collect();
    for w in 1..s.m.words.len() as u32 - 1 {
        let around = [w - 1, w, w + 1].map(|k| s.truth[k as usize]);
        let [Some(a), Some(g), Some(b)] = around else { continue };
        let scene = scene(&s, w);
        // Only sound that can be heard counts, not the silence of a full stop.
        let covered = |from: i64, to: i64| (from..to).filter(|t| loud.get((*t / 5) as usize) == Some(&true)).filter(|t| scene.plan.pieces.iter().any(|p| p.from <= t * MS && t * MS < p.from + p.len)).count() as f32;
        let heard = |from: i64, to: i64| (from..to).filter(|t| loud.get((*t / 5) as usize) == Some(&true)).count() as f32;
        // Ten ms at each edge is shared by both words in flowing speech.
        let (gs, ge) = (g.0 + 10, (g.1 - 10).max(g.0 + 11));
        let left = covered(gs, ge);
        let missing = |x: (i64, i64)| {
            let (s, e) = (x.0 + 10, (x.1 - 10).max(x.0 + 11));
            heard(s, e) - covered(s, e)
        };
        let lost = missing(a).max(missing(b));
        leak.push(left);
        loss.push(lost);
        if left.max(lost) > 60.0 {
            worst.push(format!("{} ({left:.0}/{lost:.0})", s.m.words[w as usize].t));
        }
        let sp = &scene.plan.splices[0];
        if std::env::var_os("SEAMS").is_some() {
            let d = |k: u32| s.m.words[k as usize].d;
            println!("SEAM {name}{track} {} d {:.2} {:.2} {:.2} {:.2} leak {left:.0} loss {lost:.0} risk {} {:?}", s.m.words[w as usize].t, d(w - 1)[1], d(w)[0], d(w)[1], d(w + 1)[0], sp.risk, sp.why);
        }
        judged.push((left.max(lost), sp.risk));
        let join = scene.plan.joins[0] * MS;
        let mut mixer = Mixer::new(Arc::new(scene), cache.clone());
        let mut out = vec![[0f32; 2]; 9600];
        mixer.render(join - 4800, &mut out).unwrap();
        let y: Vec<f32> = out.iter().map(|f| f[0]).collect();
        // The same place cut hard, and the recording itself nearby.
        let p = &mixer_pieces(&s, w);
        let (end, start) = (p.0, p.1);
        let mut chop = original.read_mono(end - 4800, 4800).unwrap();
        chop.extend(original.read_mono(start, 4800).unwrap());
        let near = original.read_mono(end - 24_000, 48_000 + (start - end) as usize).unwrap();
        let mut usual: Vec<f32> = (1..near.len() / 720 - 1).map(|k| snap(&near, k * 720)).collect();
        // A word that starts with a t or d is sharp in the recording as well.
        let own = original.read_mono(start - 1500, 3000).unwrap();
        let usual = pct(&mut usual, 0.95).max(snap(&own, 1500));
        let sharp = snap(&y, 4800) - usual;
        if sharp > 2.0 && std::env::var_os("SEAMS").is_some() {
            println!("SHARP {} before {} {sharp:.1}", s.m.words[w as usize].t, s.m.words[w as usize + 1].t);
        }
        soft.push(sharp);
        hard.push(snap(&chop, 4800) - usual);
    }
    let n = leak.len();
    let within = |v: &[f32], ms: f32| v.iter().filter(|x| **x <= ms).count() * 100 / v.len();
    println!("{name}{track}: {n} single words cut");
    println!("  left behind: {}% under 20 ms, {}% under 50 ms, median {:.0} ms", within(&leak, 20.0), within(&leak, 50.0), pct(&mut leak.clone(), 0.5));
    println!("  lost from the neighbours: {}% under 20 ms, {}% under 50 ms", within(&loss, 20.0), within(&loss, 50.0));
    println!("  sharpest edge at the join against speech nearby: median {:.1} dB, 99% {:.1} dB, worst {:.1} dB (cut hard: median {:.1}, worst {:.1})", pct(&mut soft, 0.5), pct(&mut soft, 0.99), pct(&mut soft, 1.0), pct(&mut hard, 0.5), pct(&mut hard, 1.0));
    let bad = judged.iter().filter(|j| j.0 > 35.0).count();
    let caught = judged.iter().filter(|j| j.0 > 35.0 && j.1 >= ASK).count();
    let asked = judged.iter().filter(|j| j.1 >= ASK).count();
    println!("  the app asks a person about {asked} of {n}; {bad} are really off by more than 35 ms and {caught} of those are among them");
    let strict = |v: &(f32, u8)| v.1 >= 20;
    println!("  strict: asks about {}, finds {} of {bad}", judged.iter().filter(|j| strict(j)).count(), judged.iter().filter(|j| j.0 > 35.0 && strict(j)).count());
    println!("  furthest off: {}", worst.join(", "));
    assert!(within(&leak, 50.0) >= 88 && within(&loss, 50.0) >= 88, "word edges");
    assert!(pct(&mut soft, 0.95) < 2.0 && pct(&mut soft, 1.0) < 6.0, "a join is sharper than the speech around it");
    let _ = std::fs::remove_file(&s.wav);
    let _ = std::fs::remove_dir(s.wav.parent().unwrap());
}

/// End and start of the two sides of the first join.
fn mixer_pieces(s: &Set, w: u32) -> (i64, i64) {
    let sc = scene(s, w);
    (sc.plan.pieces[0].from + sc.plan.pieces[0].len, sc.plan.pieces.get(1).map_or(0, |p| p.from))
}

#[test]
fn cuts_in_speech_nothing_was_tuned_on() {
    check("fresh", 0);
    check("fresh", 1);
}

#[test]
fn cuts_in_flowing_speech() {
    check("talk", 0);
}

#[test]
fn cuts_in_a_noisy_room() {
    check("noisy", 0);
}

#[test]
fn cuts_in_conversation() {
    check("show", 0);
    check("show", 1);
}
