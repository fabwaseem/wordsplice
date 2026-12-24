// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The finished words as text: transcript, subtitles, chapters, show notes.
use std::fmt::Write as _;

use serde::Serialize;

use super::edit::doc::{Doc, Material};
use super::edit::plan::Plan;
use super::render::mixer::word_time;

#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub text: String,
    pub s: i64,
    pub e: i64,
    pub voice: u8,
}

/// The kept words in playing order with their times in the programme.
pub fn words(doc: &Doc, m: &Material, plan: &Plan) -> Vec<Said> {
    let who = doc.speakers(m);
    doc.kept()
        .filter_map(|w| {
            let (s, e) = *plan.words.get(&w)?;
            let text = doc.word_text(m, w).trim().to_owned();
            (!text.is_empty()).then(|| Said { text, s, e, voice: who[w as usize] })
        })
        .collect()
}

fn ends(t: &str) -> bool {
    t.trim_end_matches(['"', '\'', ')', '\u{201d}', '\u{2019}']).ends_with(['.', '?', '!', '\u{2026}', '\u{3002}', '\u{ff1f}', '\u{ff01}'])
}

/// A cut can leave a sentence starting in lower case or doubled commas.
fn mend(words: &[Said]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    for (i, w) in words.iter().enumerate() {
        let start = i == 0 || ends(&words[i - 1].text) || (words[i - 1].voice != w.voice);
        let mut c = w.text.chars();
        out.push(match c.next() {
            Some(f) if start && f.is_lowercase() => f.to_uppercase().chain(c).collect(),
            _ => w.text.clone(),
        });
    }
    out
}

pub struct Paragraph {
    pub voice: u8,
    pub s: i64,
    pub text: String,
}

pub fn paragraphs(words: &[Said]) -> Vec<Paragraph> {
    let text = mend(words);
    let mut out: Vec<Paragraph> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let new = i == 0 || {
            let p = &words[i - 1];
            p.voice != w.voice || (ends(&p.text) && (w.s - p.e > 1200 || out.last().is_some_and(|q| q.text.len() > 420)))
        };
        if new {
            out.push(Paragraph { voice: w.voice, s: w.s, text: text[i].clone() });
        } else if let Some(p) = out.last_mut() {
            p.text.push(' ');
            p.text.push_str(&text[i]);
        }
    }
    out
}

pub fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn stamp(ms: i64, comma: char) -> String {
    let ms = ms.max(0);
    format!("{:02}:{:02}:{:02}{comma}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

fn name(doc: &Doc, v: u8) -> &str {
    doc.voices.get(usize::from(v)).map_or("Speaker", |v| v.name.as_str())
}

pub fn transcript(doc: &Doc, words: &[Said], markdown: bool) -> String {
    let mut out = String::new();
    if !doc.notes.title.is_empty() {
        let _ = writeln!(out, "{}{}\n", if markdown { "# " } else { "" }, doc.notes.title);
    }
    for p in paragraphs(words) {
        let _ = if markdown { writeln!(out, "**{}** {}\n\n{}\n", name(doc, p.voice), clock(p.s), p.text) } else { writeln!(out, "{} ({})\n{}\n", name(doc, p.voice), clock(p.s), p.text) };
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub s: i64,
    pub e: i64,
    pub voice: u8,
    pub lines: Vec<String>,
    /// Which words it holds, for highlighting them one at a time.
    pub words: (usize, usize),
}

/// Splits into subtitles: at most `width` letters a line, two lines, 6 seconds.
pub fn cues(words: &[Said], width: usize, rows: usize) -> Vec<Cue> {
    let text = mend(words);
    let mut out: Vec<Cue> = Vec::new();
    let mut from = 0;
    let len = |a: usize, b: usize| text[a..b].iter().map(|t| t.chars().count() + 1).sum::<usize>();
    for i in 0..words.len() {
        let last = i + 1 == words.len() || {
            let n = &words[i + 1];
            let w = &words[i];
            let long = len(from, i + 1);
            n.voice != w.voice || n.s - w.e > 900 || (ends(&w.text) && long > width / 2) || long + text[i + 1].chars().count() > width * rows || n.e - words[from].s > 6000 || (w.text.ends_with(',') && long > width * rows * 3 / 4)
        };
        if last {
            let mut lines = vec![String::new()];
            let total = len(from, i + 1);
            // Two lines of about the same length read better than long and short.
            let goal = if total > width { (total / rows.max(1) + 3).min(width) } else { width };
            for t in &text[from..=i] {
                let l = lines.last().map_or(0, |l| l.chars().count());
                if l > 0 && l + t.chars().count() + 1 > goal && lines.len() < rows {
                    lines.push(String::new());
                }
                if let Some(l) = lines.last_mut() {
                    if !l.is_empty() {
                        l.push(' ');
                    }
                    l.push_str(t);
                }
            }
            out.push(Cue { s: words[from].s, e: words[i].e, voice: words[i].voice, lines, words: (from, i + 1) });
            from = i + 1;
        }
    }
    // Hold each one a moment, but never into the next.
    for i in 0..out.len() {
        let next = out.get(i + 1).map_or(i64::MAX, |n| n.s);
        out[i].e = (out[i].e + 350).max(out[i].s + 900).min(next.saturating_sub(40)).max(out[i].s + 100);
    }
    out
}

pub fn srt(words: &[Said]) -> String {
    let mut out = String::new();
    for (i, c) in cues(words, 42, 2).iter().enumerate() {
        let _ = write!(out, "{}\r\n{} --> {}\r\n{}\r\n\r\n", i + 1, stamp(c.s, ','), stamp(c.e, ','), c.lines.join("\r\n"));
    }
    out
}

pub fn vtt(doc: &Doc, words: &[Said]) -> String {
    let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut out = String::from("WEBVTT\n\n");
    for c in cues(words, 42, 2) {
        let _ = write!(out, "{} --> {}\n<v {}>{}\n\n", stamp(c.s, '.'), stamp(c.e, '.'), safe(name(doc, c.voice)).replace('.', ""), safe(&c.lines.join("\n")));
    }
    out
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Mark {
    pub ms: i64,
    pub title: String,
}

/// Chapters in time order. The first always starts at zero, as players expect.
pub fn chapters(doc: &Doc, plan: &Plan) -> Vec<Mark> {
    let mut out: Vec<Mark> = doc
        .chapters
        .iter()
        .filter(|c| !c.title.trim().is_empty())
        .map(|c| Mark { ms: c.word.map_or(0, |w| word_time(w, plan, doc)), title: c.title.trim().to_owned() })
        .collect();
    out.sort_by_key(|c| c.ms);
    out.dedup_by_key(|c| c.ms);
    if let Some(first) = out.first_mut()
        && first.ms < 5000
    {
        first.ms = 0;
    }
    if out.first().is_some_and(|f| f.ms > 0) {
        out.insert(0, Mark { ms: 0, title: "Start".into() });
    }
    out
}

pub fn chapters_text(marks: &[Mark]) -> String {
    marks.iter().fold(String::new(), |mut s, c| {
        let _ = writeln!(s, "{} {}", clock(c.ms), c.title);
        s
    })
}

/// The Podcasting 2.0 chapter file.
pub fn chapters_json(marks: &[Mark]) -> String {
    let list: Vec<_> = marks.iter().map(|c| serde_json::json!({ "startTime": c.ms as f64 / 1000.0, "title": c.title })).collect();
    serde_json::to_string_pretty(&serde_json::json!({ "version": "1.2.0", "chapters": list })).unwrap_or_default()
}

pub fn show_notes(doc: &Doc, marks: &[Mark], length: i64, words: &[Said]) -> String {
    let n = &doc.notes;
    let mut out = String::new();
    let _ = writeln!(out, "# {}\n", if n.title.is_empty() { "Untitled episode" } else { &n.title });
    let mut heard: Vec<u8> = Vec::new();
    for w in words {
        if !heard.contains(&w.voice) {
            heard.push(w.voice);
        }
    }
    let people = heard.iter().map(|v| name(doc, *v)).collect::<Vec<_>>().join(", ");
    let mut facts = Vec::new();
    if !n.show.is_empty() {
        facts.push(n.show.clone());
    }
    facts.push(clock(length));
    if !people.is_empty() {
        facts.push(format!("with {people}"));
    }
    let _ = writeln!(out, "{}\n", facts.join(", "));
    if !n.summary.trim().is_empty() {
        let _ = writeln!(out, "{}\n", n.summary.trim());
    }
    if !marks.is_empty() {
        let _ = writeln!(out, "## Chapters\n");
        for c in marks {
            let _ = writeln!(out, "- {} {}", clock(c.ms), c.title);
        }
        out.push('\n');
    }
    let links: Vec<&str> = n.links.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if !links.is_empty() {
        let _ = writeln!(out, "## Links\n");
        for l in links {
            let _ = writeln!(out, "- {l}");
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(text: &str, voice: u8, at: i64) -> Vec<Said> {
        text.split(' ').enumerate().map(|(i, t)| Said { text: t.into(), s: at + i as i64 * 300, e: at + i as i64 * 300 + 280, voice }).collect()
    }

    #[test]
    fn subtitles_are_short_ordered_and_apart() {
        let mut w = say("today we are going to talk about old radios and why anybody would still want to repair one of them at home.", 0, 0);
        w.extend(say("hello there.", 1, 9000));
        let c = cues(&w, 42, 2);
        assert!(c.iter().all(|c| c.lines.len() <= 2 && c.lines.iter().all(|l| l.chars().count() <= 46)), "{c:?}");
        assert!(c.windows(2).all(|p| p[0].e < p[1].s));
        assert_eq!(c.last().unwrap().lines, ["Hello there."]);
        let s = srt(&w);
        assert!(s.starts_with("1\r\n00:00:00,000 --> 00:00:0") && s.contains("Today we are"));
    }

    #[test]
    fn times_and_chapters_read_well() {
        assert_eq!(clock(65_000), "1:05");
        assert_eq!(clock(3_725_000), "1:02:05");
        assert_eq!(stamp(3_725_007, ','), "01:02:05,007");
        let marks = [Mark { ms: 0, title: "Start".into() }, Mark { ms: 90_500, title: "Radios".into() }];
        assert_eq!(chapters_text(&marks), "0:00 Start\n1:30 Radios\n");
        assert!(chapters_json(&marks).contains("90.5"));
    }
}
