// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Draws the frames of an audiogram: a short clip with a moving tape and the
//! words as they are said.
use ab_glyph::{Font, FontRef, FontVec, GlyphId, PxScale, ScaleFont, point};
use serde::{Deserialize, Serialize};
use tiny_skia::{Color, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

use crate::core::script::{Cue, Said};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Size {
    Square,
    Tall,
    Wide,
}

impl Size {
    pub fn pixels(self) -> (u32, u32) {
        match self {
            Self::Square => (1080, 1080),
            Self::Tall => (1080, 1920),
            Self::Wide => (1920, 1080),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Look {
    Cream,
    Oxide,
    Steel,
}

struct Colours {
    ground: [u8; 3],
    ink: [u8; 3],
    quiet: [u8; 3],
    tape: [u8; 3],
    wave: [u8; 3],
}

impl Look {
    fn colours(self) -> Colours {
        match self {
            Self::Cream => Colours { ground: [0xe9, 0xda, 0xbb], ink: [0x2b, 0x18, 0x10], quiet: [0x6b, 0x4e, 0x3a], tape: [0x68, 0x40, 0x2a], wave: [0xff, 0xf3, 0xdc] },
            Self::Oxide => Colours { ground: [0x4a, 0x2c, 0x1b], ink: [0xff, 0xf3, 0xdc], quiet: [0xdc, 0xc4, 0xa0], tape: [0x7d, 0x50, 0x35], wave: [0xff, 0xf3, 0xdc] },
            Self::Steel => Colours { ground: [0x24, 0x2d, 0x31], ink: [0xf1, 0xf4, 0xf3], quiet: [0xa9, 0xb6, 0xb9], tape: [0x68, 0x40, 0x2a], wave: [0xff, 0xf3, 0xdc] },
        }
    }
}

const RED: [u8; 3] = [0xd4, 0x2a, 0x1c];

enum Face {
    Built(Box<FontRef<'static>>),
    Windows(FontVec),
}

impl Face {
    fn glyph(&self, c: char) -> GlyphId {
        match self {
            Self::Built(f) => f.glyph_id(c),
            Self::Windows(f) => f.glyph_id(c),
        }
    }
}

/// Our own type first, then what Windows has for other scripts.
pub struct Fonts {
    text: Vec<Face>,
    bold: Vec<Face>,
}

impl Fonts {
    pub fn load(windows: Option<&std::path::Path>) -> Self {
        let own = |a: &'static [u8], b: &'static [u8]| [a, b].into_iter().filter_map(|x| FontRef::try_from_slice(x).ok().map(|f| Face::Built(Box::new(f)))).collect::<Vec<_>>();
        let mut f = Self {
            text: own(include_bytes!("../../../assets/bricolage-latin-text.ttf"), include_bytes!("../../../assets/bricolage-latin-ext-text.ttf")),
            bold: own(include_bytes!("../../../assets/bricolage-latin-bold.ttf"), include_bytes!("../../../assets/bricolage-latin-ext-bold.ttf")),
        };
        for name in ["segoeui.ttf", "msyh.ttc", "YuGothM.ttc", "malgun.ttf", "Nirmala.ttc"] {
            for list in [&mut f.text, &mut f.bold] {
                if let Some(x) = windows.and_then(|d| std::fs::read(d.join(name)).ok()).and_then(|b| FontVec::try_from_vec_and_index(b, 0).ok()) {
                    list.push(Face::Windows(x));
                }
            }
        }
        f
    }
}

struct Pen<'a> {
    map: &'a mut Pixmap,
    fonts: &'a Fonts,
}

fn paint(c: [u8; 3], a: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(c[0], c[1], c[2], a));
    p.anti_alias = true;
    p
}

impl Pen<'_> {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: [u8; 3], a: u8) {
        if let Some(r) = Rect::from_xywh(x, y, w.max(0.1), h.max(0.1)) {
            self.map.fill_rect(r, &paint(c, a), Transform::identity(), None);
        }
    }

    /// Draws text and returns its width. `ink` of None only measures.
    fn text(&mut self, s: &str, x: f32, base: f32, px: f32, bold: bool, ink: Option<([u8; 3], u8)>) -> f32 {
        let faces = if bold { &self.fonts.bold } else { &self.fonts.text };
        let mut at = x;
        for c in s.chars() {
            let f = faces.iter().find(|f| f.glyph(c).0 != 0).or(faces.first());
            let (adv, outline) = match f {
                Some(Face::Built(f)) => shape(f.as_ref(), c, px, at, base, ink.is_some()),
                Some(Face::Windows(f)) => shape(f, c, px, at, base, ink.is_some()),
                None => (0.0, None),
            };
            if let (Some(o), Some((rgb, alpha))) = (outline, ink) {
                let b = o.px_bounds();
                let (w, h) = (self.map.width() as i32, self.map.height() as i32);
                let data = self.map.data_mut();
                o.draw(|gx, gy, cover| {
                    let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                    if px < 0 || py < 0 || px >= w || py >= h {
                        return;
                    }
                    let i = ((py * w + px) * 4) as usize;
                    let a = cover.clamp(0.0, 1.0) * f32::from(alpha) / 255.0;
                    for k in 0..3 {
                        data[i + k] = (f32::from(data[i + k]) * (1.0 - a) + f32::from(rgb[k]) * a) as u8;
                    }
                });
            }
            at += adv;
        }
        at - x
    }

    /// Cuts a line that is too long and ends it with an ellipsis.
    fn fit(&mut self, s: &str, px: f32, bold: bool, room: f32) -> String {
        let mut t = s.to_owned();
        while !t.is_empty() && self.text(&t, 0.0, 0.0, px, bold, None) > room {
            t = t.trim_end_matches('\u{2026}').to_owned();
            t.pop();
            t = format!("{}\u{2026}", t.trim_end());
            if t == "\u{2026}" {
                break;
            }
        }
        t
    }
}

fn shape<F: Font>(f: &F, c: char, px: f32, x: f32, y: f32, draw: bool) -> (f32, Option<ab_glyph::OutlinedGlyph>) {
    let scale = PxScale::from(px);
    let id = f.glyph_id(c);
    let adv = f.as_scaled(scale).h_advance(id);
    let o = draw.then(|| f.outline_glyph(id.with_scale_and_position(scale, point(x, y)))).flatten();
    (adv, o)
}

pub struct Clip<'a> {
    pub size: Size,
    pub look: Look,
    pub title: &'a str,
    pub show: &'a str,
    /// Loudness from 0 to 1, a hundred a second, from the clip's start.
    pub levels: &'a [f32],
    pub words: &'a [Said],
    pub cues: &'a [Cue],
    pub names: &'a [String],
    /// Programme time of the clip, ms.
    pub from: i64,
    pub to: i64,
}

/// How many letters fit in a caption line.
pub fn caption_width(size: Size) -> usize {
    match size {
        Size::Wide => 38,
        _ => 24,
    }
}

/// The picture `at` milliseconds into the clip.
pub fn draw(clip: &Clip, fonts: &Fonts, at: i64, map: &mut Pixmap) {
    let c = clip.look.colours();
    let (w, h) = (map.width() as f32, map.height() as f32);
    let m = w.min(h) * 0.074;
    map.fill(Color::from_rgba8(c.ground[0], c.ground[1], c.ground[2], 255));
    let mut p = Pen { map, fonts };
    // Heading
    let show = p.fit(clip.show, 34.0, false, w - m * 2.0);
    let title = p.fit(clip.title, 58.0, true, w - m * 2.0);
    let top = if matches!(clip.size, Size::Tall) { h * 0.13 } else { m + 30.0 };
    p.text(&title, m, top + 24.0, 58.0, true, Some((c.ink, 255)));
    p.text(&show, m, top + 76.0, 34.0, false, Some((c.quiet, 255)));
    // The tape runs the full width under a fixed head.
    let (ty, th) = (h * 0.36, h.min(w) * 0.2);
    p.rect(0.0, ty, w, th, c.tape, 255);
    p.rect(0.0, ty + 7.0, w, 2.0, c.wave, 50);
    p.rect(0.0, ty + th - 9.0, w, 2.0, c.wave, 50);
    let head = m + w * 0.16;
    let bar = 9.0;
    // 14 pixels a bar, 40 ms each.
    let now = at as f32 / 40.0;
    let first = (now - head / 14.0).floor() as i64;
    for k in first..first + (w / 14.0) as i64 + 3 {
        if k < 0 {
            continue;
        }
        let i = k as usize * 4;
        let Some(s) = clip.levels.get(i..(i + 4).min(clip.levels.len())).filter(|s| !s.is_empty()) else { continue };
        let l = s.iter().copied().fold(0f32, f32::max);
        let x = head + (k as f32 - now) * 14.0;
        let hh = (l * (th - 44.0)).max(5.0);
        p.rect(x, ty + (th - hh) / 2.0, bar, hh, c.wave, if x + bar < head { 120 } else { 255 });
    }
    // The head: a red grease mark across the tape.
    let mut pb = PathBuilder::new();
    pb.move_to(head + 3.0, ty - 16.0);
    pb.line_to(head - 3.0, ty + th + 16.0);
    if let Some(path) = pb.finish() {
        let s = Stroke { width: 7.0, line_cap: tiny_skia::LineCap::Round, ..Stroke::default() };
        p.map.stroke_path(&path, &paint(RED, 255), &s, Transform::identity(), None);
    }
    // Captions
    let t = clip.from + at;
    if let Some(cue) = clip.cues.iter().rev().find(|q| q.s <= t + 60).filter(|q| t < q.e + 700) {
        let px = if matches!(clip.size, Size::Wide) { 76.0 } else { 70.0 };
        let mut y = ty + th + m * 0.9 + px * 0.8;
        if clip.names.len() > 1
            && let Some(name) = clip.names.get(usize::from(cue.voice))
        {
            let name = p.fit(name, 34.0, true, w - m * 2.0);
            p.text(&name, m, y - px * 0.25, 34.0, true, Some((c.quiet, 255)));
            y += px * 0.85;
        }
        let mut k = cue.words.0;
        for line in &cue.lines {
            // Shrink a line that is wider than the picture.
            let wide = p.text(line, 0.0, 0.0, px, true, None);
            let size = px * ((w - m * 2.0) / wide).min(1.0);
            let mut x = m;
            for word in line.split(' ') {
                let said = clip.words.get(k).is_some_and(|s| s.s <= t + 40);
                k += 1;
                x += p.text(word, x, y, size, true, Some((c.ink, if said { 255 } else { 105 })));
                x += size * 0.26;
            }
            y += px * 1.16;
        }
    }
    // How far along
    let done = (at as f32 / (clip.to - clip.from).max(1) as f32).clamp(0.0, 1.0);
    let by = h - m * if matches!(clip.size, Size::Tall) { 3.0 } else { 0.8 };
    p.rect(m, by, w - m * 2.0, 6.0, c.quiet, 80);
    p.rect(m, by, (w - m * 2.0) * done, 6.0, c.ink, 255);
}

#[cfg(test)]
mod tests {
    use super::super::super::script::cues;
    use super::*;

    #[test]
    fn frames_change_with_time_and_long_titles_fit() {
        let words: Vec<Said> = "Start with something that is already broken.".split(' ').enumerate().map(|(i, t)| Said { text: t.into(), s: i as i64 * 400, e: i as i64 * 400 + 350, voice: 0 }).collect();
        let q = cues(&words, caption_width(Size::Square), 3);
        let levels: Vec<f32> = (0..400).map(|i| (i as f32 * 0.3).sin().abs()).collect();
        let long = "An unreasonably long episode title that could never fit on one line of a picture".to_owned();
        let clip = Clip { size: Size::Square, look: Look::Cream, title: &long, show: "Small Machines", levels: &levels, words: &words, cues: &q, names: &[], from: 0, to: 3000 };
        let fonts = Fonts::load(None);
        let (mut a, mut b) = (Pixmap::new(1080, 1080).unwrap(), Pixmap::new(1080, 1080).unwrap());
        draw(&clip, &fonts, 100, &mut a);
        draw(&clip, &fonts, 1500, &mut b);
        assert_ne!(a.data(), b.data());
        // Nothing is drawn in the right margin beside the title.
        let ground = a.pixel(1070, 110).unwrap();
        assert!((40..160).all(|y| a.pixel(1060, y).unwrap() == ground));
        if let Ok(p) = std::env::var("WORDSPLICE_SHOW_FRAMES") {
            b.save_png(p).unwrap();
        }
    }
}
