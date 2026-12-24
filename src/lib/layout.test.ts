// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { describe, expect, it } from "vitest";
import { flatten } from "./doc";
import type { Doc, Take, Word } from "./ipc";
import { type Input, type Item, type Line, layout, wordNear } from "./layout";

const input = (text: string, over: Partial<Doc> = {}, more: Partial<Input> = {}): Input => {
  let at = 0;
  const words: Word[] = text.split(" ").map((t) => {
    if (t.startsWith("|")) at += 2000;
    const s = at;
    at += 300;
    return { t: t.replace("|", ""), s, e: at, p: 1, v: 0 };
  });
  const doc = {
    tape: [{ a: 0, b: words.length }],
    pauses: {},
    text: {},
    chapters: [],
    ...over,
  } as unknown as Doc;
  return {
    doc,
    tape: flatten(doc.tape, words.length),
    words,
    takes: [{ base: 0, count: words.length }] as Take[],
    who: new Uint8Array(words.length),
    showCuts: false,
    width: 400,
    size: 17,
    measure: (t) => t.length * 9,
    ...more,
  };
};
const lines = (i: Input) => layout(i).rows.filter((r): r is Line => r.type === "line");
const read = (l: Line) =>
  l.items.map((i: Item) => (i.type === "word" ? i.text : i.type === "gap" ? `(${i.text})` : "/")).join(" ");

describe("layout", () => {
  it("wraps, and marks the start and the end of a strip", () => {
    const l = lines(input("one two three four five six seven eight nine ten eleven twelve"));
    expect(l.length).toBe(2);
    expect(l.map((x) => [x.first, x.last])).toEqual([
      [true, false],
      [false, true],
    ]);
    for (const x of l) for (const i of x.items) expect(i.x + i.w).toBeLessThanOrEqual(400);
  });
  it("never lets a pause or a joint run over the edge", () => {
    for (let width = 150; width < 420; width += 7) {
      const i = input(
        "one two three |four five six |seven eight nine |ten",
        { pauses: { 2: 600, 5: 600, 8: 600 } },
        { width },
      );
      const r = layout(i);
      for (const [n, l] of r.rows.entries())
        if (l.type === "line")
          for (const x of l.items) {
            expect(x.x + x.w).toBeLessThanOrEqual(width);
            if (x.type === "word") expect(r.rowOf[x.k]).toBe(n);
          }
    }
  });
  it("hides cut words behind a splice, or shows them before it", () => {
    const tape = [
      { a: 0, b: 1 },
      { a: 1, b: 3, cut: "hand" as const },
      { a: 3, b: 4 },
    ];
    expect(lines(input("a um uh b", { tape })).map(read)).toEqual(["a / b"]);
    const shown = lines(input("a um uh b", { tape }, { showCuts: true }));
    expect(shown.map(read)).toEqual(["a um uh / b"]);
    expect(shown[0]?.items.find((i) => i.type === "joint")?.n).toBe(2);
  });
  it("shows long pauses and the ones set by hand", () => {
    expect(lines(input("a |b", {})).map(read)).toEqual(["a (2.0 s) b"]);
    expect(lines(input("a |b", { pauses: { 0: 300 } })).map(read)).toEqual(["a (0.3 s) / b"]);
  });
  it("starts a new strip for a new voice and a chapter", () => {
    expect(lines(input("a b c", {}, { who: Uint8Array.from([0, 1, 1]) })).map(read)).toEqual(["a", "b c"]);
    const l = layout(input("a b c", { chapters: [{ id: "x", word: 1, title: "" }] }));
    expect(l.rows.map((r) => r.type)).toEqual(["line", "chapter", "line"]);
    // Rows never overlap.
    for (let i = 1; i < l.rows.length; i++) {
      const [p, q] = [l.rows[i - 1], l.rows[i]];
      expect((q?.y ?? 0) - (p?.y ?? 0)).toBeGreaterThanOrEqual(p?.h ?? 0);
    }
  });
  it("keeps a chapter whose first word was cut", () => {
    const tape = [
      { a: 0, b: 1 },
      { a: 1, b: 2, cut: "hand" as const },
      { a: 2, b: 3 },
    ];
    const l = layout(input("a b c", { tape, chapters: [{ id: "x", word: 1, title: "" }] }));
    expect(l.rows.map((r) => r.type)).toEqual(["line", "chapter", "line"]);
  });
  it("finds the word under a point", () => {
    const l = layout(input("one two three"));
    expect(wordNear(l, 0, 15)).toEqual({ k: 0, after: false });
    expect(wordNear(l, 60, 15)?.k).toBe(1);
    expect(wordNear(l, 999, 999)).toEqual({ k: 2, after: true });
  });
  it("is quick on a two hour talk", () => {
    const i = input(Array.from({ length: 20_000 }, (_, k) => (k % 12 ? "word" : "end.")).join(" "));
    const t = performance.now();
    layout(i);
    expect(performance.now() - t).toBeLessThan(250);
  });
});
