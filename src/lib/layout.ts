// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** Lays the words out as strips of tape. Pure, so it can be tested and is quick on long talks. */
import type { Tape } from "./doc";
import { span } from "./format";
import type { Doc, Take, Word } from "./ipc";

export interface Item {
  type: "word" | "gap" | "joint";
  /** Position on the tape. For a gap or a joint: of the word before it. */
  k: number;
  x: number;
  w: number;
  text: string;
  cut?: boolean;
  /** A gap that was set by hand. */
  set?: boolean;
  /** Pause in ms, or words removed. */
  n?: number;
}
export interface Line {
  type: "line";
  y: number;
  h: number;
  items: Item[];
  voice: number;
  first: boolean;
  last: boolean;
  /** Where the tape ends. */
  width: number;
}
export interface Heading {
  type: "chapter";
  y: number;
  h: number;
  id: string;
}
export type Row = Line | Heading;
export interface Layout {
  rows: Row[];
  height: number;
  /** Row of each position, -1 when it is out of sight. */
  rowOf: Int32Array;
}

export const LEADER = 116;
export const JOINT = 18;
export const SHORTEST_GAP = 700;

export interface Input {
  doc: Doc;
  tape: Tape;
  words: Word[];
  takes: Take[];
  who: Uint8Array;
  showCuts: boolean;
  width: number;
  size: number;
  measure: (text: string) => number;
}

export const lineHeight = (size: number) => Math.round(size * 1.95);
const ends = (t: string) => /[.?!\u2026]["'\u201d\u2019)]*$/.test(t);

export function wordText(doc: Doc, words: Word[], w: number): string {
  const own = doc.text[w];
  if (own !== undefined) return own || "\u2013";
  const x = words[w];
  return x ? x.t || `[${span(x.e - x.s)}]` : "";
}

export function layout(i: Input): Layout {
  const { doc, tape, words, takes, who, showCuts, measure } = i;
  const h = lineHeight(i.size);
  const n = tape.ids.length;
  const rowOf = new Int32Array(n).fill(-1);
  const rows: Row[] = [];
  const chapters = new Map(doc.chapters.filter((c) => c.word !== null).map((c) => [c.word as number, c.id]));
  // A chapter whose word was cut starts at the next word that is still there.
  const heads = new Map<number, string>();
  let carried: string | null = null;
  for (let k = 0; k < n; k++) {
    const id: string | null = chapters.get(tape.ids[k] as number) ?? carried;
    carried = null;
    if (!id) continue;
    if (tape.cut[k] && !showCuts) carried = id;
    else heads.set(k, id);
  }
  const takeOf = (w: number) => takes.findIndex((t) => w >= t.base && w < t.base + t.count);

  let y = 12;
  const opening = doc.chapters.find((c) => c.word === null);
  const heading = (id: string) => {
    if (rows.length) y += 10;
    rows.push({ type: "chapter", y, h: 34, id });
    y += 34;
  };
  if (opening) heading(opening.id);
  let line: Line | null = null;
  let x = 0;
  const wrap = (first: boolean, voice: number) => {
    if (line) {
      line.width = x;
      line.last = first;
      y += h + (first ? 14 : 5);
    }
    line = { type: "line", y, h, items: [], voice, first, last: false, width: 0 };
    rows.push(line);
    x = 10;
  };
  const put = (item: Omit<Item, "x">, voice: number) => {
    // A pause keeps room for the joint that may follow it.
    const need = item.w + (item.type === "gap" ? JOINT : 0);
    if (!line || x + need > i.width) {
      const l = line as Line | null;
      const before = l?.items.at(-1);
      if (item.type !== "word" && l && before) {
        // It never starts a line: the word before it comes along.
        if (l.items.length < 2 || before.type !== "word") return add(item);
        l.items.pop();
        x = before.x;
        wrap(false, l.voice);
        add(before);
        rowOf[before.k] = rows.length - 1;
        return add(item);
      }
      wrap(false, voice);
    }
    add(item);
  };
  const add = (item: Omit<Item, "x">) => {
    line?.items.push({ ...item, x });
    x += item.w;
  };

  let kept = -1; // position of the last kept word
  let seen = -1; // position of the last word in sight
  let count = 0;
  for (let k = 0; k < n; k++) {
    const w = tape.ids[k] as number;
    const cut = !!tape.cut[k];
    if (cut && !showCuts) continue;
    const voice = who[w] ?? 0;
    const last = kept >= 0 ? (tape.ids[kept] as number) : -1;
    if (!cut && kept >= 0) {
      const a = words[last] as Word;
      const b = words[w] as Word;
      const near = w === last + 1 && takeOf(w) === takeOf(last);
      const own = doc.pauses[last];
      const joint = kept !== k - 1 || !near || own !== undefined;
      const pause = own ?? (near ? b.s - a.e : 0);
      if (own !== undefined || pause >= SHORTEST_GAP)
        put(
          {
            type: "gap",
            k: kept,
            w: 44 + (pause >= 9950 ? 6 : 0),
            text: span(pause),
            set: own !== undefined,
            n: pause,
          },
          voice,
        );
      if (joint) {
        const gone = kept === k - 1 ? 0 : k - kept - 1;
        put({ type: "joint", k: kept, w: JOINT, text: "", n: gone }, voice);
      }
    }
    const head = heads.get(k);
    const prev = seen >= 0 ? (tape.ids[seen] as number) : -1;
    const rest = prev >= 0 ? ends(wordText(doc, words, prev)) : false;
    // Only a pause that is still there separates two strips.
    const pause = prev >= 0 && w === prev + 1 ? (words[w] as Word).s - (words[prev] as Word).e : 0;
    const fresh =
      !line ||
      head !== undefined ||
      (line as Line).voice !== voice ||
      takeOf(prev) !== takeOf(w) ||
      (rest && (pause > 1200 || count > 90));
    const text = wordText(doc, words, w);
    if (fresh) {
      if (line) wrap(true, voice);
      if (head !== undefined) {
        // The strip that was just begun makes room for the heading.
        if (line) rows.pop();
        line = null;
        heading(head);
      }
      if (!line) wrap(true, voice);
      count = 0;
    }
    put({ type: "word", k, w: Math.ceil(measure(text)) + 9, text, cut }, voice);
    rowOf[k] = rows.length - 1;
    count++;
    seen = k;
    if (!cut) kept = k;
  }
  if (line) {
    (line as Line).width = x;
    (line as Line).last = true;
    y += h;
  }
  return { rows, height: y + 40, rowOf };
}

/** Index of the row at a height, or the nearest one above. */
export function rowAt(rows: Row[], y: number): number {
  let lo = 0;
  let hi = rows.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if ((rows[mid] as Row).y <= y) lo = mid + 1;
    else hi = mid;
  }
  return Math.max(0, lo - 1);
}

/** The word nearest to a point, and whether the point is past its middle. */
export function wordNear(l: Layout, x: number, y: number): { k: number; after: boolean } | null {
  let r = rowAt(l.rows, y);
  while (r >= 0 && l.rows[r]?.type !== "line") r--;
  if (r < 0) r = l.rows.findIndex((q) => q.type === "line");
  const line = l.rows[r];
  if (line?.type !== "line") return null;
  let best: Item | null = null;
  for (const i of line.items) if (i.type === "word" && (i.x <= x || !best)) best = i;
  return best && { k: best.k, after: x > best.x + best.w / 2 };
}
