// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** Listening through the joins: only the edits, and first the doubtful ones. */
import { create } from "zustand";
import { mark, move, setPause } from "./doc";
import { ipc } from "./ipc";
import { attempt, edit, get, head, listen, moveHead, set } from "./store";
import type { Splice, Timing, Why } from "./timing";

const BEFORE = 1700;
const AFTER = 1500;

export const WHY: Record<Why, string> = {
  tight: "The cut is inside flowing speech.",
  leftover: "Part of a removed word may still be there.",
  clipped: "A kept word may start or stop too suddenly.",
  pitch: "The voice jumps in pitch.",
  level: "One side is louder than the other.",
  room: "The sound of the room changes.",
  breath: "A breath may be cut short.",
  rushed: "The next sentence comes very quickly.",
  unsure: "The edges of these words are unclear.",
};

export const needsEar = (t: Timing) => t.splices.filter((s) => s.ask && !s.ok);

interface Run {
  /** Joins to hear, by the word before them. Null when not listening through. */
  list: number[] | null;
  at: number;
  /** Goes on by itself after each join. */
  auto: boolean;
  /** Said "sounds fine" to in this run. */
  passed: number;
}
export const useCheck = create<Run>(() => ({ list: null, at: 0, auto: false, passed: 0 }));

const find = (left: number | null | undefined): Splice | undefined =>
  get().timing.splices.find((s) => s.left === left);

export function hear(s: Splice | undefined) {
  if (!s) return;
  set({ splice: s.left, sel: null, follow: true });
  const from = Math.max(0, s.at - BEFORE);
  const to = Math.min(get().timing.length, s.at + AFTER);
  moveHead(from);
  void attempt(ipc.play(from, to));
}

export function begin(all = false, auto = false) {
  const t = get().timing;
  const list = (all ? t.splices.filter((s) => !s.ok) : needsEar(t)).map((s) => s.left);
  if (!list.length) return;
  set({ panel: "check" });
  useCheck.setState({ list, at: 0, auto, passed: 0 });
  // The button that was pressed is gone, and Enter must reach the join.
  document.querySelector<HTMLElement>("[data-tape]")?.focus();
  hear(find(list[0]));
}
export function stop() {
  useCheck.setState({ list: null });
  void ipc.pause();
}
export function go(step: number) {
  const { list, at } = useCheck.getState();
  if (!list) return;
  let k = at + step;
  // Joins that an edit took away are skipped.
  while (k >= 0 && k < list.length && !find(list[k])) k += step;
  if (k >= list.length) {
    useCheck.setState({ list: null });
    set({ splice: null });
    void ipc.pause();
    return;
  }
  if (k < 0) return;
  useCheck.setState({ at: k });
  hear(find(list[k]));
}

export function approve(s: Splice) {
  edit("Approve the join", (d) => ({
    ...d,
    seams: { ...d.seams, [s.left]: { to: s.right, alt: d.seams[s.left]?.alt ?? 0, ok: true } },
  }));
  if (useCheck.getState().list) {
    useCheck.setState((r) => ({ passed: r.passed + 1 }));
    go(1);
  }
}

/** Puts the join in the next best place and plays it. */
export async function another(s: Splice) {
  const p = get().project;
  if (!p) return;
  const old = p.doc.seams[s.left];
  const alt = ((old?.to === s.right ? old.alt : 0) + 1) % 5;
  edit("Move the join", (d) => ({ ...d, seams: { ...d.seams, [s.left]: { to: s.right, alt, ok: false } } }));
  await saved();
  // By now the person may be at another join, and must not be pulled back.
  if (get().splice === s.left) hear(find(s.left));
}

/** What was taken out between the two sides, as positions on the tape. */
export function removed(s: Splice): [number, number] | null {
  const t = get().project?.tape;
  if (!t) return null;
  const a = (t.at[s.left] ?? -1) + 1;
  const b = t.at[s.right] ?? -1;
  return a > 0 && b > a ? [a, b] : null;
}
/** What going back means for this join. */
export const wayBack = (s: Splice) =>
  removed(s)
    ? "Bring words back"
    : get().project?.doc.pauses[s.left] !== undefined && s.right === s.left + 1
      ? "Put pause back"
      : "Move words back";
export async function bringBack(s: Splice) {
  const r = removed(s);
  const p = get().project;
  if (!p) return;
  if (r)
    edit("Bring the words back", (d) => {
      // The pause that was set for this join goes as well, or it would stay a join.
      let n = setPause(mark(d, p.tape, r[0], r[1], undefined), s.left, null);
      for (let k = r[0]; k < r[1]; k++) n = setPause(n, p.tape.ids[k] as number, null);
      return n;
    });
  else if (p.doc.pauses[s.left] !== undefined && s.right === s.left + 1)
    edit("Put the pause back", (d) => setPause(d, s.left, null));
  else {
    // The words were moved here: put this one back behind the word it followed.
    const from = p.tape.at[s.right] ?? -1;
    let to = from + 1;
    while (to < p.tape.ids.length && p.tape.ids[to] === (p.tape.ids[to - 1] as number) + 1) to++;
    const home = p.tape.at[s.right - 1] ?? -1;
    if (from >= 0 && home >= 0) edit("Move the words back", (d) => move(d, p.tape, from, to, home + 1));
  }
  await saved();
  if (get().splice !== s.left) return;
  if (useCheck.getState().list) go(1);
  else {
    set({ splice: null });
    void attempt(ipc.play(Math.max(0, s.at - BEFORE), s.at + AFTER + 800));
  }
}

const saved = () =>
  new Promise<void>((done) => {
    const look = () => (get().saving === "saving" ? setTimeout(look, 15) : done());
    look();
  });

/** Goes on by itself when a join has been played. */
let was = false;
listen((e) => {
  if (e.type !== "play" || e.event.type !== "at") return;
  const { list, auto, at } = useCheck.getState();
  if (was && !e.event.playing && list && auto) {
    const s = find(list[at]);
    if (s && head.ms >= s.at + AFTER - 250) setTimeout(() => useCheck.getState().auto && go(1), 350);
  }
  was = e.event.playing;
});
