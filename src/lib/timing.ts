// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** The plan the Rust side made: when each word plays, and where the joins are. */
export type Why =
  "tight" | "leftover" | "clipped" | "pitch" | "level" | "room" | "breath" | "rushed" | "unsure";
/** In the order of `Why` in core/edit/seam.rs. */
const WHY: Why[] = ["tight", "leftover", "clipped", "pitch", "level", "room", "breath", "rushed", "unsure"];
/** Joins at or above this are worth a person's ear. Same as ASK in seam.rs. */
const ASK = 50;
/** For people who would rather hear too many than miss one. See docs/PERFORMANCE.md. */
const STRICT = 20;
let line = ASK;
/** Judges the joins again after the setting changed. */
export function judge(t: Timing, strict: boolean): Timing {
  line = strict ? STRICT : ASK;
  return { ...t, splices: t.splices.map((s) => ({ ...s, ask: s.risk >= line })) };
}
export interface Splice {
  at: number;
  left: number;
  right: number;
  risk: number;
  /** Worth a person's ear. */
  ask: boolean;
  why: Why[];
  ok: boolean;
}

export interface Timing {
  length: number;
  joins: Int32Array;
  /** Start and end of every word in the programme, -1 when it is cut. */
  words: Int32Array;
  /** Take (-1 is room tone), from, length, out: four numbers a piece, ms. */
  pieces: Int32Array;
  clips: Int32Array;
  splices: Splice[];
  /** Kept words in the order they play, with their starts. */
  order: Int32Array;
}

export const EMPTY: Timing = {
  length: 0,
  joins: new Int32Array(),
  words: new Int32Array(),
  pieces: new Int32Array(),
  clips: new Int32Array(),
  splices: [],
  order: new Int32Array(),
};

export function decode(buffer: ArrayBuffer): Timing {
  const v = new Int32Array(buffer);
  const [length = 0, j = 0, w = 0, p = 0, c = 0, s = 0] = v;
  let at = 6;
  const take = (n: number) => {
    at += n;
    return v.subarray(at - n, at);
  };
  const joins = take(j);
  const words = take(w * 2);
  const pieces = take(p * 4);
  const clips = take(c);
  const splices: Splice[] = [];
  for (let k = 0; k < s; k++) {
    const [when = 0, left = 0, right = 0, risk = 0, why = 0, ok = 0] = take(6);
    splices.push({
      at: when,
      left,
      right,
      risk,
      ask: risk >= line,
      why: WHY.filter((_, i) => (why >> i) & 1),
      ok: ok > 0,
    });
  }
  const order = [];
  for (let k = 0; k < w; k++) if ((words[k * 2] as number) >= 0) order.push(k);
  order.sort((a, b) => (words[a * 2] as number) - (words[b * 2] as number));
  return { length, joins, words, pieces, clips, splices, order: Int32Array.from(order) };
}

/** Index in `order` of the last word that has started at `ms`, or -1. */
export function wordAt(t: Timing, ms: number): number {
  let lo = 0;
  let hi = t.order.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if ((t.words[(t.order[mid] as number) * 2] as number) <= ms) lo = mid + 1;
    else hi = mid;
  }
  return lo - 1;
}

export function pieceAt(t: Timing, ms: number): number {
  let lo = 0;
  let hi = t.pieces.length / 4;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if ((t.pieces[mid * 4 + 3] as number) <= ms) lo = mid + 1;
    else hi = mid;
  }
  return lo - 1;
}
