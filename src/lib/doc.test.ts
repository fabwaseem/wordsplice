// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { describe, expect, it } from "vitest";
import { flatten, mark, move, say, setPause, speakers, tidy, toRuns } from "./doc";
import { clock, signed, span } from "./format";
import type { Doc, Take, Word } from "./ipc";
import { decode, judge, pieceAt, type Splice, wordAt } from "./timing";

const voice = (id: string) => ({ id, name: id, colour: 0, gain: 0, mute: false, solo: false }) as never;
const doc = (over: Partial<Doc> = {}): Doc => ({
  tape: [{ a: 0, b: 10 }],
  pauses: {},
  edges: {},
  seams: {},
  text: {},
  said: [],
  voices: [voice("x"), voice("y")],
  music: [],
  chapters: [],
  leadMs: 0,
  tailMs: 0,
  master: { target: -16, ceiling: -1 },
  notes: { title: "", show: "", summary: "", links: "" },
  ...over,
});

describe("tape", () => {
  it("cuts and restores without losing a word", () => {
    const d = doc();
    const cut = mark(d, flatten(d.tape, 10), 3, 5, "hand");
    expect(cut.tape).toEqual([
      { a: 0, b: 3 },
      { a: 3, b: 5, cut: "hand" },
      { a: 5, b: 10 },
    ]);
    expect(mark(cut, flatten(cut.tape, 10), 0, 10, undefined).tape).toEqual([{ a: 0, b: 10 }]);
  });
  it("keeps the first reason when a wider cut is made", () => {
    const d = doc({
      tape: [
        { a: 0, b: 2 },
        { a: 2, b: 3, cut: "filler" },
        { a: 3, b: 5 },
      ],
    });
    expect(mark(d, flatten(d.tape, 5), 1, 4, "hand").tape.map((r) => r.cut)).toEqual([
      undefined,
      "hand",
      "filler",
      "hand",
      undefined,
    ]);
  });
  it("moves words both ways and back again", () => {
    const d = doc();
    const there = move(d, flatten(d.tape, 10), 2, 4, 8);
    expect(there.tape).toEqual([
      { a: 0, b: 2 },
      { a: 4, b: 8 },
      { a: 2, b: 4 },
      { a: 8, b: 10 },
    ]);
    const t = flatten(there.tape, 10);
    expect(move(there, t, 6, 8, 2).tape).toEqual([{ a: 0, b: 10 }]);
    expect(move(d, flatten(d.tape, 10), 2, 4, 3)).toBe(d);
  });
  it("round-trips runs", () => {
    const runs = [
      { a: 5, b: 8 },
      { a: 0, b: 2, cut: "hand" as const },
      { a: 2, b: 5 },
    ];
    const t = flatten(runs, 8);
    expect(toRuns(t.ids, t.cut)).toEqual(runs);
    expect(t.at[0]).toBe(3);
  });
  it("limits pauses and forgets them", () => {
    expect(setPause(doc(), 3, 99_999).pauses[3]).toBe(30_000);
    expect(setPause(doc({ pauses: { 3: 5 } }), 3, null).pauses).toEqual({});
  });
  it("applies only the finds that were agreed to", () => {
    const d = doc();
    const out = tidy(
      d,
      flatten(d.tape, 10),
      [
        { kind: "filler", a: 2, b: 3, text: "um", ms: 1, sure: true },
        { kind: "pause", a: 6, b: 7, text: "", ms: 1, sure: true },
      ],
      500,
    );
    expect(out.tape[1]).toEqual({ a: 2, b: 3, cut: "filler" });
    expect(out.pauses).toEqual({ 6: 500 });
  });
});

describe("voices", () => {
  const words = Array.from({ length: 10 }, (_, i) => ({ t: "w", s: i, e: i, p: 1, v: i % 2 })) as Word[];
  const takes = [{ base: 0, count: 10, tracks: [{ voice: "x" }, { voice: "y" }] }] as unknown as Take[];
  it("gives words to another voice and back", () => {
    const d = say(doc(), takes, words, [2, 3, 4], "y");
    expect(d.said).toEqual([
      { a: 2, b: 3, voice: "y" },
      { a: 4, b: 5, voice: "y" },
    ]);
    expect(Array.from(speakers(d, takes, words)).join("")).toBe("0111110101");
    expect(say(d, takes, words, [2, 4], "x").said).toEqual([]);
  });
});

describe("timing", () => {
  const t = decode(
    Int32Array.from([
      3000, 1, 3, 2, 0, 1, 900, 0, 400, -1, -1, 1000, 1500, 0, 0, 900, 0, 0, 1200, 2100, 900, 900, 0, 2, 61,
      257, 1,
    ]).buffer,
  );
  it("finds the word and the piece at a moment", () => {
    expect([...t.order]).toEqual([0, 2]);
    expect(judge({ ...t, splices: [{ ...t.splices[0], risk: 30 }] as Splice[] }, true).splices[0]?.ask).toBe(
      true,
    );
    expect(judge({ ...t, splices: [{ ...t.splices[0], risk: 30 }] as Splice[] }, false).splices[0]?.ask).toBe(
      false,
    );
    expect([wordAt(t, -1), wordAt(t, 500), wordAt(t, 1000)]).toEqual([-1, 0, 1]);
    expect(t.splices).toEqual([
      { at: 900, left: 0, right: 2, risk: 61, ask: true, why: ["tight", "unsure"], ok: true },
    ]);
    expect([pieceAt(t, 100), pieceAt(t, 950)]).toEqual([0, 1]);
  });
});

describe("format", () => {
  it("writes times and levels plainly", () => {
    expect([clock(3_723_000), clock(62_340, true), clock(-5)]).toEqual(["1:02:03", "1:02.3", "0:00"]);
    expect([span(420), span(75_000), span(120_000)]).toEqual(["0.4 s", "1 min 15 s", "2 min"]);
    expect([signed(-16), signed(-0.01), signed(2)]).toEqual(["\u221216.0", "0.0", "2.0"]);
  });
});
