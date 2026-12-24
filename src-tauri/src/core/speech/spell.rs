// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The sounds a spelling may stand for.
//!
//! It does not have to be right about pronunciation, only to list what is
//! possible: the sound itself decides. Letters that may be silent can be
//! skipped. Mirrors scripts/align-lab.py, where the rules are measured.

/// Must match CLASSES in scripts/train-sounds.py. "_" is quiet.
pub const CLASSES: &[u8; 26] = b"_iaeou@rlwymnfvTszShpbtdkg";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unit {
    /// One bit for each class.
    pub sounds: u32,
    pub silent: bool,
}

const RULES: &[(&str, &str)] = &[
    ("tion", "S @ n"),
    ("sion", "Sz @ n"),
    ("ture", "St @r r"),
    ("eigh", "ea"),
    ("ough", "ou@a fgk?"),
    ("augh", "oa fgk?"),
    ("igh", "ai"),
    ("tch", "S"),
    ("sch", "sS k?"),
    ("ch", "Sk"),
    ("sh", "S"),
    ("th", "Tt"),
    ("ph", "f"),
    ("wh", "wh"),
    ("ck", "k"),
    ("qu", "k wu"),
    ("ng", "n g?"),
    ("gh", "gf?"),
    ("sc", "s k?"),
    ("dg", "S"),
    ("cc", "k s?"),
    ("x", "kg sz"),
];

fn consonant(c: u8) -> &'static str {
    match c {
        b'b' => "b?",
        b'c' => "ksS",
        b'd' => "dt",
        b'f' => "fv",
        b'g' => "gS",
        b'h' => "h?",
        b'j' => "Sy",
        b'k' | b'q' => "k",
        b'l' => "l?",
        b'm' => "m",
        b'n' => "n",
        b'p' => "p",
        b'r' => "r?",
        b's' => "szS",
        b't' => "tdS",
        b'v' => "vf",
        b'w' => "wuv",
        _ => "zsS",
    }
}

fn vowel(c: u8) -> Option<&'static str> {
    Some(match c {
        b'a' => "ae@oi",
        b'e' => "ei@y",
        b'i' => "ia@y",
        b'o' => "oua@w",
        b'u' => "u@yaw",
        b'y' => "iay",
        _ => return None,
    })
}

fn number(n: u64) -> String {
    const ONES: [&str; 20] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let rest = |by: u64| if !n.is_multiple_of(by) { number(n % by) } else { String::new() };
    match n {
        0..20 => ONES[n as usize].into(),
        20..100 => format!("{}{}", TENS[(n / 10) as usize], rest(10)),
        1100..2000 | 2010..2100 => format!("{}{}", number(n / 100), if !n.is_multiple_of(100) { rest(100) } else { "hundred".into() }),
        100..1000 => format!("{}hundred{}", ONES[(n / 100) as usize], rest(100)),
        1000..1_000_000 => format!("{}thousand{}", number(n / 1000), rest(1000)),
        _ => String::new(),
    }
}

/// Plain letters: digits are read out and accents are dropped.
fn letters(word: &str) -> (String, bool) {
    let (mut out, mut digits, mut foreign) = (String::new(), String::new(), false);
    for c in word.to_lowercase().chars().chain([' ']) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() && c != ',' {
            out.push_str(&digits.parse().map(number).unwrap_or_default());
            digits.clear();
        }
        match c {
            'a'..='z' => out.push(c),
            'à'..='å' | 'ā' | 'ă' | 'ą' => out.push('a'),
            'æ' | 'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => out.push('e'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'ì'..='ï' | 'ī' | 'ı' => out.push('i'),
            'ñ' | 'ń' | 'ň' => out.push('n'),
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => out.push('o'),
            'œ' => out.push_str("oe"),
            'ù'..='ü' | 'ū' | 'ů' | 'ű' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'ß' | 'ś' | 'š' | 'ş' | 'ș' => out.push('s'),
            'ł' => out.push('w'),
            'ž' | 'ź' | 'ż' => out.push('z'),
            'ř' => out.push('r'),
            'ť' | 'ţ' | 'ț' => out.push('t'),
            'ď' | 'đ' => out.push('d'),
            'ğ' => out.push('g'),
            c => foreign |= c.is_alphabetic(),
        }
    }
    (out, foreign)
}

pub fn units(word: &str) -> Vec<Unit> {
    let mut out: Vec<Unit> = Vec::new();
    let add = |out: &mut Vec<Unit>, spec: &str| {
        for s in spec.split(' ') {
            let sounds = s.bytes().filter_map(|c| CLASSES.iter().position(|k| *k == c)).fold(0, |a, k| a | 1 << k);
            out.push(Unit { sounds, silent: s.ends_with('?') });
        }
    };
    let (mut t, foreign) = letters(word);
    if t.is_empty() || foreign {
        // Another script: any voice will do, about one sound a letter.
        let any = Unit { sounds: (1 << CLASSES.len()) - 2, silent: false };
        return vec![any; word.chars().filter(|c| c.is_alphanumeric()).count().clamp(1, 12)];
    }
    for (a, b) in [("kn", "n"), ("wr", "r"), ("gn", "n"), ("ps", "s")] {
        if t.starts_with(a) {
            t = format!("{b}{}", &t[2..]);
        }
    }
    match t.as_str() {
        "um" | "umm" | "uhm" | "erm" => add(&mut out, "@ae m"),
        "uh" | "er" | "ah" | "eh" | "uhh" => add(&mut out, "@aeor"),
        "hm" | "hmm" | "mm" | "mhm" => add(&mut out, "hm? m@"),
        _ => {
            let b = t.as_bytes();
            let mut i = 0;
            while i < b.len() {
                if let Some((a, s)) = RULES.iter().find(|(a, _)| t[i..].starts_with(a)) {
                    add(&mut out, s);
                    i += a.len();
                } else if b[i] == b'y' && i == 0 && b.len() > 1 {
                    add(&mut out, "yi");
                    i += 1;
                } else if vowel(b[i]).is_some() {
                    let from = i;
                    let mut set = String::new();
                    while i < b.len() && (vowel(b[i]).is_some() || b[i] == b'w' && i > from) {
                        set.push_str(vowel(b[i]).unwrap_or("uow"));
                        i += 1;
                    }
                    let last_e = i == b.len() && &t[from..i] == "e" && !out.is_empty() && b.len() > 2;
                    if last_e || matches!(&t[from..], "ed" | "es") {
                        set.push('?');
                    }
                    if from == 0 && t.starts_with("one") {
                        add(&mut out, "w");
                    }
                    add(&mut out, &set);
                } else {
                    let c = b[i];
                    add(&mut out, consonant(c));
                    while i < b.len() && b[i] == c {
                        i += 1;
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(w: &str) -> String {
        units(w)
            .iter()
            .map(|u| CLASSES.iter().enumerate().filter(|(k, _)| u.sounds >> k & 1 == 1).map(|(_, c)| *c as char).collect::<String>() + if u.silent { "?" } else { "" })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn spellings_become_possible_sounds() {
        assert_eq!(show("ship"), "S iay@ p".replace("iay@", "ia@y"));
        assert_eq!(show("Knife,"), "n ia@y fv ie@y?");
        assert_eq!(units("11"), units("eleven"));
        assert_eq!(units("1952"), units("nineteenfiftytwo"));
        assert_eq!(units("1,200"), units("twelvehundred"));
        assert_eq!(units("café"), units("cafe"));
        assert_eq!(units("東京").len(), 2);
        assert_eq!(units("...").len(), 1);
    }
}
