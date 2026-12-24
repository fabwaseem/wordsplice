// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Finds filler words, repeats, false starts and long pauses. It only ever
//! suggests: nothing is cut until somebody has seen it.
use serde::{Deserialize, Serialize};

use super::edit::doc::{Doc, Material};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Filler,
    /// Words that are fillers only sometimes, such as "like".
    Maybe,
    Repeat,
    /// A sentence that was started over and said again.
    Retake,
    Pause,
    /// A sound the speech model wrote nothing for: often an "um" or a breath.
    Sound,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Find {
    pub kind: Kind,
    /// Words `a..b` to cut. For a pause, `a` is the word before it.
    pub a: u32,
    pub b: u32,
    pub text: String,
    /// Length of what would go, ms.
    pub ms: i64,
    /// Ticked at first. Doubtful finds are listed but left for a person.
    pub sure: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    /// Pauses longer than this are listed, ms.
    pub pause_over: i64,
    /// And are shortened to this, ms.
    pub pause_to: i64,
    /// The user's own filler words, separated by commas.
    pub extra: String,
    /// Two letters, such as "en". Set by the app, not the user.
    pub language: String,
}

impl Default for Options {
    fn default() -> Self {
        Self { pause_over: 1200, pause_to: 600, extra: String::new(), language: "en".into() }
    }
}

pub fn norm(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric() || *c == '\'').flat_map(char::to_lowercase).collect::<String>().trim_matches('\'').to_owned()
}

/// Sounds people make while thinking. "um" and "er" are real words in German,
/// Dutch and Portuguese, so the language matters.
fn is_filler(w: &str, language: &str) -> bool {
    let mut squeezed = String::new();
    for c in w.chars() {
        if !squeezed.ends_with(c) {
            squeezed.push(c);
        }
    }
    let s = squeezed.as_str();
    if matches!(s, "hm" | "uh" | "uhm" | "ehm" | "mhm") || matches!(w, "mm" | "mmm") {
        return s != "mhm";
    }
    match language {
        "de" => matches!(s, "äh" | "ähm" | "öh" | "öhm"),
        "nl" => matches!(s, "eh"),
        "pt" | "es" | "it" => matches!(s, "eh" | "em"),
        "fr" => matches!(s, "euh" | "heu"),
        "sv" | "da" | "no" | "nb" => matches!(s, "eh" | "öh" | "øh" | "äh"),
        _ => matches!(s, "um" | "er" | "erm" | "ahm"),
    }
}

const PHRASES: &[&[&str]] = &[&["you", "know"], &["i", "mean"], &["sort", "of"], &["kind", "of"], &["like"], &["basically"], &["actually"], &["literally"], &["right"], &["so"], &["well"]];

/// "had had" and "that that" are ordinary English.
fn may_double(w: &str) -> bool {
    matches!(w, "had" | "that" | "very" | "really" | "no" | "yes" | "bye" | "so" | "many" | "far" | "yeah" | "ha" | "more" | "again")
}

/// Longest run of words that appear in both, in order but with gaps allowed.
fn shared(a: &[&str], b: &[&str]) -> usize {
    let mut row = vec![0usize; b.len() + 1];
    for x in a {
        let mut corner = 0;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = if x == y { corner + 1 } else { up.max(row[j]) };
            corner = up;
        }
    }
    row[b.len()]
}

/// Sentences said again shortly afterwards, as positions `a..b` in `kept` with
/// `b` where the better version starts. The last version is the one to keep.
fn retakes(kept: &[u32], raw: &[&str], words: &[String], who: &[u8], m: &Material) -> Vec<(usize, usize)> {
    let mut parts: Vec<(usize, usize)> = Vec::new();
    let mut from = None;
    for i in 0..kept.len() {
        if raw[i].is_empty() {
            continue;
        }
        let a = *from.get_or_insert(i);
        let next = (i + 1..kept.len()).find(|k| !raw[*k].is_empty());
        let stop = raw[i].ends_with(['.', '?', '!', '\u{2026}', '-'])
            || next.is_none_or(|n| kept[n] as usize - kept[i] as usize != n - i || who[kept[n] as usize] != who[kept[i] as usize] || m.words[kept[n] as usize].s - m.words[kept[i] as usize].e > 900);
        if stop {
            parts.push((a, i + 1));
            from = None;
        }
    }
    let list = |p: (usize, usize)| -> Vec<&str> { (p.0..p.1).map(|k| words[k].as_str()).filter(|w| !w.is_empty() && !matches!(*w, "um" | "uh" | "er" | "erm")).collect() };
    let mut out = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let a = list(*p);
        if a.len() < 4 {
            continue;
        }
        for q in parts.iter().skip(i + 1).take(3) {
            let b = list(*q);
            let (x, y) = (kept[p.0] as usize, kept[q.0] as usize);
            let near = who[x] == who[y] && y > x && y - x == q.0 - p.0 && m.words[y].s - m.words[x].s < 60_000;
            let head = &b[..b.len().min(a.len() + 2 + a.len() / 3)];
            // Most of the first try comes back, from its first words to its last.
            let whole = a.last().is_some_and(|l| head.contains(l));
            if near && whole && b.len() * 10 >= a.len() * 7 && shared(&a, head) * 100 >= a.len() * 72 && shared(&a[..3], &head[..head.len().min(4)]) >= 2 {
                out.push((p.0, q.0));
                break;
            }
        }
    }
    out
}

pub fn find(doc: &Doc, m: &Material, opt: &Options) -> Vec<Find> {
    let kept: Vec<u32> = doc.kept().collect();
    let who = doc.speakers(m);
    let raw: Vec<&str> = kept.iter().map(|w| doc.word_text(m, *w)).collect();
    let words: Vec<String> = raw.iter().map(|t| norm(t)).collect();
    let extra: Vec<Vec<String>> = opt.extra.split(',').map(|p| p.split_whitespace().map(norm).filter(|x| !x.is_empty()).collect()).filter(|p: &Vec<String>| !p.is_empty()).collect();
    let time = |a: usize, b: usize| (a..b).map(|k| &m.words[kept[k] as usize]).map(|w| w.e - w.s).sum::<i64>();
    let together = |a: usize, b: usize| (a + 1..b).all(|k| kept[k] == kept[k - 1] + 1 && who[kept[k] as usize] == who[kept[a] as usize]);
    let text = |a: usize, b: usize| raw[a..b].join(" ");
    let mut out = Vec::new();
    let mut taken = vec![false; kept.len()];
    let push = |out: &mut Vec<Find>, taken: &mut Vec<bool>, kind, a: usize, b: usize, sure| {
        if taken[a..b].iter().any(|t| *t) {
            return;
        }
        taken[a..b].fill(true);
        out.push(Find { kind, a: kept[a], b: kept[b - 1] + 1, text: text(a, b), ms: time(a, b), sure });
    };
    for i in 0..kept.len() {
        let w = &m.words[kept[i] as usize];
        if raw[i].is_empty() {
            if w.e - w.s < 1500 {
                push(&mut out, &mut taken, Kind::Sound, i, i + 1, false);
            }
        } else if is_filler(&words[i], &opt.language) {
            push(&mut out, &mut taken, Kind::Filler, i, i + 1, true);
        }
        for p in &extra {
            if words[i..].len() >= p.len() && words[i..i + p.len()] == p[..] && together(i, i + p.len()) {
                push(&mut out, &mut taken, Kind::Filler, i, i + p.len(), true);
            }
        }
    }
    for (a, b) in retakes(&kept, &raw, &words, &who, m) {
        // A whole sentence is a decision for a person, so it is never ticked.
        taken[a..b].fill(false);
        out.retain(|f| f.a < kept[a] || f.a >= kept[b]);
        push(&mut out, &mut taken, Kind::Retake, a, b, false);
    }
    // The first saying goes and the last one stays, up to six words long.
    // Fillers between the two are skipped over and go as well.
    let solid: Vec<usize> = (0..kept.len()).filter(|i| !taken[*i] && !words[*i].is_empty()).collect();
    let mut k = 0;
    while k < solid.len() {
        let mut found = 0;
        for n in (1..=6).rev() {
            let (Some(a), Some(b)) = (solid.get(k..k + n), solid.get(k + n..k + 2 * n)) else { continue };
            let same = a.iter().zip(b).all(|(x, y)| words[*x] == words[*y]);
            let whole = who[kept[a[0]] as usize] == who[kept[b[n - 1]] as usize] && kept[b[n - 1]] as usize - kept[a[0]] as usize == b[n - 1] - a[0];
            // "Four hours for one wire. Four hours..." is a new sentence, not a slip.
            let ends = raw[a[n - 1]].ends_with(['.', '!', '?']);
            if same && whole && !(ends && n < 6) && !(n == 1 && may_double(&words[a[0]])) {
                let near = m.words[kept[b[0]] as usize].s - m.words[kept[a[n - 1]] as usize].e;
                if near < 1500 {
                    push(&mut out, &mut taken, Kind::Repeat, a[0], b[0].min(a[n - 1] + 1), true);
                    found = n;
                    break;
                }
            }
        }
        // A word broken off and said again: "Th- the".
        if found == 0
            && let Some(&j) = solid.get(k + 1)
            && raw[solid[k]].ends_with(['-', '\u{2013}', '\u{2014}'])
            && words[j].starts_with(&words[solid[k]])
            && together(solid[k], j + 1)
        {
            push(&mut out, &mut taken, Kind::Repeat, solid[k], solid[k] + 1, true);
        }
        k += found.max(1);
    }
    for i in 0..kept.len() {
        for p in PHRASES {
            let n = p.len();
            if words.len() < i + n || !words[i..i + n].iter().zip(*p).all(|(a, b)| a == b) || !together(i, i + n) {
                continue;
            }
            // Only when it stands apart: set off by commas or pauses.
            let before = i == 0 || kept[i - 1] + 1 != kept[i] || raw[i - 1].ends_with([',', '.', '?', '!']) || m.words[kept[i] as usize].s - m.words[kept[i - 1] as usize].e > 180;
            let after = raw[i + n - 1].ends_with(',') || kept.get(i + n).is_some_and(|x| *x == kept[i + n - 1] + 1 && m.words[*x as usize].s - m.words[kept[i + n - 1] as usize].e > 220) && !raw[i + n - 1].ends_with(['.', '?', '!']);
            if before && after {
                push(&mut out, &mut taken, Kind::Maybe, i, i + n, false);
            }
        }
    }
    let mut loud = 0;
    for i in 0..kept.len().saturating_sub(1) {
        let (x, y) = (kept[i], kept[i + 1]);
        let w = &m.words[x as usize];
        loud = if i > 0 && kept[i - 1] + 1 == x { w.e.max(loud) } else { w.e };
        let gap = match doc.pauses.get(&x) {
            Some(p) => *p,
            None if y == x + 1 && m.take_of(x) == m.take_of(y) => m.words[y as usize].s - loud,
            None => continue,
        };
        if gap > opt.pause_over && opt.pause_to < gap {
            out.push(Find { kind: Kind::Pause, a: x, b: x + 1, text: format!("{} \u{2026} {}", raw[i], raw[i + 1]), ms: gap - opt.pause_to, sure: true });
        }
    }
    let order: std::collections::HashMap<u32, usize> = kept.iter().enumerate().map(|(i, w)| (*w, i)).collect();
    out.sort_by_key(|f| order.get(&f.a).copied());
    out
}

#[cfg(test)]
mod tests {
    use super::super::edit::doc::{Run, Take, TakeTrack, Voice, Word};
    use super::*;

    /// Words 300 ms long with a 60 ms gap; "|" adds a two second pause.
    pub fn talk(text: &str) -> (Doc, Material) {
        let mut at = 0;
        let mut words = Vec::new();
        for t in text.split(' ') {
            if t == "|" {
                at += 2000;
                continue;
            }
            let t = if t == "~" { "" } else { t };
            words.push(Word { t: t.into(), s: at, e: at + 300, p: 1.0, v: 0, d: [0.0; 2] });
            at += 360;
        }
        let n = words.len() as u32;
        let m = Material {
            takes: vec![Take { id: "t".into(), name: String::new(), base: 0, count: n, len_ms: at + 500, tracks: vec![TakeTrack { source: "s".into(), voice: "v".into(), offset_ms: 0 }], transcribed: true }],
            words,
        };
        let voice = Voice { id: "v".into(), name: "A".into(), colour: 0, gain: 0.0, mute: false, solo: false, clean: Default::default() };
        (Doc { tape: vec![Run { a: 0, b: n, cut: None }], voices: vec![voice], ..Doc::default() }, m)
    }

    fn found(text: &str) -> Vec<(Kind, String)> {
        let (d, m) = talk(text);
        find(&d, &m, &Options::default()).into_iter().map(|f| (f.kind, f.text)).collect()
    }

    #[test]
    fn finds_fillers_repeats_and_pauses() {
        assert_eq!(found("So Um, uhh I think errr yes"), [(Kind::Filler, "Um,".into()), (Kind::Filler, "uhh".into()), (Kind::Filler, "errr".into())]);
        assert_eq!(found("how did you, how did you start"), [(Kind::Repeat, "how did you,".into())]);
        assert_eq!(found("the um the wire"), [(Kind::Repeat, "the".into()), (Kind::Filler, "um".into())].into_iter().collect::<Vec<_>>());
        assert_eq!(found("Wor- words matter"), [(Kind::Repeat, "Wor-".into())]);
        assert_eq!(found("one | two"), [(Kind::Pause, "one \u{2026} two".into())]);
        assert_eq!(found("one ~ two"), [(Kind::Sound, String::new())]);
    }

    #[test]
    fn leaves_ordinary_speech_alone() {
        for t in [
            "I know that that is what he had had before",
            "It was very very cold",
            "Four hours for one wire. Four happy hours.",
            "Come home. Home is warm.",
            "I like the way you know him",
            "Turn right at the hummus umbrella",
        ] {
            assert_eq!(found(t), [], "{t}");
        }
        // Set apart by commas it is offered, but not ticked.
        let (d, m) = talk("It was, like, enormous");
        let f = find(&d, &m, &Options::default());
        assert_eq!((f.len(), f[0].kind, f[0].sure), (1, Kind::Maybe, false));
    }

    #[test]
    fn finds_sentences_said_again() {
        let r = |t: &str| found(t).into_iter().filter(|f| f.0 == Kind::Retake).map(|f| f.1).collect::<Vec<_>>();
        assert_eq!(r("Hello. The first thing we need is. The first thing we need is money. Then time."), ["The first thing we need is."]);
        // The apology in between goes as well.
        assert_eq!(r("This week we talk to Anna Berg about whales. Sorry, again. This week we talk with Anna Berg about blue whales. She dives."), ["This week we talk to Anna Berg about whales. Sorry, again."]);
        assert_eq!(r("One take of this line here. One take of this line here. One take of this line here."), ["One take of this line here."; 2]);
        for t in ["We went to the shop. We went to the beach and swam all day long.", "It is cold. It is cold.", "Four hours for one single wire. Four very happy hours in the shop."] {
            assert_eq!(r(t), Vec::<String>::new(), "{t}");
        }
    }

    #[test]
    fn german_um_is_a_word() {
        let (d, m) = talk("Es geht um ähm Radios er kommt");
        let f = find(&d, &m, &Options { language: "de".into(), ..Default::default() });
        assert_eq!(f.iter().map(|f| f.text.as_str()).collect::<Vec<_>>(), ["ähm"]);
    }

    #[test]
    fn own_words_and_cut_words_are_respected() {
        let (mut d, m) = talk("Well um to be honest it works");
        let o = Options { extra: "to be honest, Zug".into(), ..Default::default() };
        assert_eq!(find(&d, &m, &o).len(), 2);
        d.tape = vec![Run { a: 0, b: 1, cut: None }, Run { a: 1, b: 2, cut: Some(super::super::edit::doc::Cut::Filler) }, Run { a: 2, b: 7, cut: None }];
        assert_eq!(find(&d, &m, &o).len(), 1);
        d.pauses.insert(3, 5000);
        let f = find(&d, &m, &o);
        assert!(f.iter().any(|f| f.kind == Kind::Pause && f.a == 3 && f.ms == 4400));
    }
}
