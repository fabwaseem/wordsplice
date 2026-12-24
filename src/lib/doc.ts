// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** Pure edits of the document. Positions count every word along the tape, cut or not. */
import type { Chapter, Clip, Cut, Doc, Find, Run, Take, Voice, Word } from "./ipc";

export interface Tape {
  /** Word number at each position. */
  ids: Int32Array;
  cut: (Cut | undefined)[];
  /** Position of each word, -1 when it is not on the tape. */
  at: Int32Array;
}

export function flatten(runs: Run[], words: number): Tape {
  const n = runs.reduce((s, r) => s + r.b - r.a, 0);
  const ids = new Int32Array(n);
  const cut: (Cut | undefined)[] = new Array(n);
  const at = new Int32Array(words).fill(-1);
  let k = 0;
  for (const r of runs)
    for (let w = r.a; w < r.b; w++) {
      ids[k] = w;
      cut[k] = r.cut;
      at[w] = k++;
    }
  return { ids, cut, at };
}

export function toRuns(ids: ArrayLike<number>, cut: (Cut | undefined)[]): Run[] {
  const out: Run[] = [];
  for (let k = 0; k < ids.length; k++) {
    const w = ids[k] as number;
    const last = out.at(-1);
    if (last && last.b === w && last.cut === cut[k]) last.b++;
    else out.push(cut[k] ? { a: w, b: w + 1, cut: cut[k] } : { a: w, b: w + 1 });
  }
  return out;
}

/** Marks positions as cut. `why` undefined brings them back. */
export function mark(doc: Doc, tape: Tape, from: number, to: number, why: Cut | undefined): Doc {
  const cut = tape.cut.slice();
  for (let k = from; k < to; k++) if (!why || !cut[k]) cut[k] = why;
  return { ...doc, tape: toRuns(tape.ids, cut) };
}

/** Moves positions `from..to` so that they come before position `dest`. */
export function move(doc: Doc, tape: Tape, from: number, to: number, dest: number): Doc {
  if (dest >= from && dest <= to) return doc;
  const order = Array.from({ length: tape.ids.length }, (_, k) => k);
  const part = order.splice(from, to - from);
  order.splice(dest > from ? dest - part.length : dest, 0, ...part);
  // A pause that was set by hand belongs to its old neighbours.
  const pauses = { ...doc.pauses };
  for (const k of [from - 1, to - 1, dest - 1]) {
    const w = tape.ids[k];
    if (w !== undefined) delete pauses[w];
  }
  return {
    ...doc,
    pauses,
    tape: toRuns(
      order.map((k) => tape.ids[k] as number),
      order.map((k) => tape.cut[k]),
    ),
  };
}

export function setPause(doc: Doc, word: number, ms: number | null): Doc {
  const pauses = { ...doc.pauses };
  if (ms === null) delete pauses[word];
  else pauses[word] = Math.round(Math.min(Math.max(ms, 0), 30_000));
  return { ...doc, pauses };
}

export function setText(doc: Doc, word: number, text: string | null): Doc {
  const t = { ...doc.text };
  if (text === null) delete t[word];
  else t[word] = text.slice(0, 200);
  return { ...doc, text: t };
}

export function setEdges(doc: Doc, word: number, start: number, end: number): Doc {
  const edges = { ...doc.edges };
  if (!start && !end) delete edges[word];
  else edges[word] = [Math.round(start), Math.round(end)];
  return { ...doc, edges };
}

/** Which voice says each word, as an index into `doc.voices`. */
export function speakers(doc: Doc, takes: Take[], words: Word[]): Uint8Array {
  const index = new Map(doc.voices.map((v, i) => [v.id, i]));
  const out = new Uint8Array(words.length);
  for (const t of takes) {
    const at = t.tracks.map((k) => index.get(k.voice) ?? 0);
    for (let w = t.base; w < t.base + t.count; w++) out[w] = at[words[w]?.v ?? 0] ?? 0;
  }
  for (const s of doc.said) {
    const v = index.get(s.voice);
    if (v !== undefined) out.fill(v, s.a, s.b);
  }
  return out;
}

/** Gives words to a voice. The words may lie anywhere, so they come as a list. */
export function say(doc: Doc, takes: Take[], words: Word[], list: number[], voice: string): Doc {
  const who = speakers(doc, takes, words);
  const target = doc.voices.findIndex((v) => v.id === voice);
  if (target < 0) return doc;
  for (const w of list) who[w] = target;
  const plain = speakers({ ...doc, said: [] }, takes, words);
  const said: Doc["said"] = [];
  for (let w = 0; w < who.length; w++) {
    if (who[w] === plain[w]) continue;
    const id = (doc.voices[who[w] as number] as Voice).id;
    const last = said.at(-1);
    if (last && last.b === w && last.voice === id) last.b++;
    else said.push({ a: w, b: w + 1, voice: id });
  }
  return { ...doc, said };
}

/** Applies the finds somebody agreed to. */
export function tidy(doc: Doc, tape: Tape, finds: Find[], pauseTo: number): Doc {
  const cut = tape.cut.slice();
  const pauses = { ...doc.pauses };
  for (const f of finds) {
    if (f.kind === "pause") {
      pauses[f.a] = pauseTo;
      continue;
    }
    for (let w = f.a; w < f.b; w++) {
      const k = tape.at[w];
      if (k !== undefined && k >= 0 && !cut[k])
        cut[k] = f.kind === "repeat" || f.kind === "retake" ? "repeat" : "filler";
    }
  }
  return { ...doc, pauses, tape: toRuns(tape.ids, cut) };
}

export const patchVoice = (doc: Doc, id: string, p: Partial<Voice>): Doc => ({
  ...doc,
  voices: doc.voices.map((v) => (v.id === id ? { ...v, ...p } : v)),
});
export const patchClip = (doc: Doc, id: string, p: Partial<Clip>): Doc => ({
  ...doc,
  music: doc.music.map((c) => (c.id === id ? { ...c, ...p } : c)),
});
export const patchChapter = (doc: Doc, id: string, p: Partial<Chapter>): Doc => ({
  ...doc,
  chapters: doc.chapters.map((c) => (c.id === id ? { ...c, ...p } : c)),
});

export const newId = () => crypto.randomUUID().replaceAll("-", "");
