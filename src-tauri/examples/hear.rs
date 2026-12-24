// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Developer tool: writes what the speech model heard, before refinement.
//!   cargo run --example hear -- <model file> <wav> <out.json> [prompt]
use std::path::Path;
use std::sync::atomic::AtomicBool;

use wordsplice_lib::core::audio::{RATE, SPEECH_RATE, resample::Resampler, vad::Vad, wav::WavReader};
use wordsplice_lib::core::speech::engine::{Engine, Heard, Options};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let model = Path::new(&a[0]);
    let family = model.file_stem().unwrap().to_str().unwrap().trim_start_matches("ggml-").split("-q").next().unwrap().to_owned();
    // The fixtures are 16-bit, so they go through the importer first.
    let tmp = std::env::temp_dir().join(format!("hear-{}.wav", std::process::id()));
    let no = AtomicBool::new(false);
    wordsplice_lib::core::audio::import::decode(Path::new(&a[1]), &tmp, wordsplice_lib::core::audio::import::Channels::Mono, &no, |_| {}).unwrap();
    let mut r = WavReader::open(&tmp).unwrap();
    let n = r.len() as usize;
    let hi = r.read_vec(0, n).unwrap();
    std::fs::remove_file(&tmp).unwrap();
    let mut x = Vec::new();
    let mut rs = Resampler::new(RATE, SPEECH_RATE);
    rs.push(&hi, 0.0, &mut x);
    rs.flush(&mut x);
    let mut v = Vad::default();
    let mut u = v.push(&x);
    u.extend(v.finish());
    if a[0] == "vad" {
        for u in &u {
            println!("{:.2} {:.2}", u.start as f32 / 16000.0, u.end as f32 / 16000.0);
        }
        return;
    }
    if a[0] == "refine" {
        // Edges only, from words heard earlier: <wav> <heard.json> <out.json>
        let v: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(&a[2]).unwrap()).unwrap();
        let mut w: Vec<Heard> = v.iter().map(|w| Heard { text: w["t"].as_str().unwrap().into(), start_ms: w["s"].as_i64().unwrap(), end_ms: w["e"].as_i64().unwrap(), p: 1.0, d: [0.0; 2] }).collect();
        let pcm: Vec<i16> = x.iter().map(|x| (x * 32767.0) as i16).collect();
        let t = std::time::Instant::now();
        wordsplice_lib::core::speech::align::refine(&pcm, &mut w);
        eprintln!("{} words placed in {:.2}s", w.len(), t.elapsed().as_secs_f32());
        let j: Vec<_> = w.iter().map(|w| serde_json::json!({"t": w.text, "s": w.start_ms, "e": w.end_ms, "d": w.d})).collect();
        std::fs::write(&a[3], serde_json::to_string(&j).unwrap()).unwrap();
        return;
    }
    let mut e = Engine::load(model, &family).unwrap();
    let t = std::time::Instant::now();
    let pcm: Vec<i16> = x.iter().map(|x| (x * 32767.0) as i16).collect();
    let opt = Options { language: Some("en"), prompt: a.get(3).map_or("", |s| s), threads: 4, careful: true };
    let mut out = wordsplice_lib::core::speech::listen::listen(&mut e, &pcm, &u, &opt, &no, |_| {}).unwrap();
    let heard = t.elapsed().as_secs_f32();
    if std::env::var_os("RAW").is_none() {
        wordsplice_lib::core::speech::align::refine(&pcm, &mut out);
    }
    eprintln!("align {:.2}s", t.elapsed().as_secs_f32() - heard);
    eprintln!("{} words in {:.1}s", out.len(), t.elapsed().as_secs_f32());
    let j: Vec<_> = out.iter().map(|w| serde_json::json!({"t": w.text, "s": w.start_ms, "e": w.end_ms, "p": w.p})).collect();
    std::fs::write(&a[2], serde_json::to_string(&j).unwrap()).unwrap();
}
