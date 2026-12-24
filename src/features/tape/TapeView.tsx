// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Context, type Entry } from "@/components/menu";
import { Btn, IconBtn } from "@/components/ui";
import { moveTo, next, range, run, select, startOf, step } from "@/lib/actions";
import { hear } from "@/lib/check";
import { say as give, patchChapter } from "@/lib/doc";
import { clock, count, span } from "@/lib/format";
import {
  type Item,
  type Layout,
  LEADER,
  type Line,
  layout,
  type Row,
  rowAt,
  wordNear,
  wordText,
} from "@/lib/layout";
import { edit, get, head, type Project, set, useApp, watchHead } from "@/lib/store";
import type { Splice } from "@/lib/timing";
import { PauseEditor, WordEditor } from "./Editors";
import { matches } from "./FindBar";

const ctx = document.createElement("canvas").getContext("2d");
const widths = new Map<string, number>();
let fontOf = "";
function measurer(size: number) {
  const font = `480 ${size}px "Bricolage Grotesque Variable"`;
  if (font !== fontOf) {
    widths.clear();
    fontOf = font;
    if (ctx) ctx.font = font;
  }
  return (t: string) => {
    let w = widths.get(t);
    if (w === undefined) {
      w = ctx?.measureText(t).width ?? t.length * size * 0.5;
      widths.set(t, w);
    }
    return w;
  };
}

export function TapeView() {
  const project = useApp((s) => s.project) as Project;
  const timing = useApp((s) => s.timing);
  const showCuts = useApp((s) => s.showCuts);
  const sel = useApp((s) => s.sel);
  const splice = useApp((s) => s.splice);
  const follow = useApp((s) => s.follow);
  const playing = useApp((s) => s.playing);
  const find = useApp((s) => s.find);
  const size = useApp((s) => s.settings?.textSize ?? 17);
  const box = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(800);
  const [view, setView] = useState({ top: 0, height: 800 });
  const [fonts, setFonts] = useState(false);
  const [editing, setEditing] = useState<{ kind: "word" | "pause"; k: number } | null>(null);
  const [caret, setCaret] = useState<{ k: number; after: boolean } | null>(null);

  useEffect(() => {
    document.fonts.load(`480 ${size}px "Bricolage Grotesque Variable"`).then(() => {
      widths.clear();
      setFonts(true);
    });
  }, [size]);

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const look = () => {
      setWidth(el.clientWidth);
      setView({ top: el.scrollTop, height: el.clientHeight });
    };
    look();
    const o = new ResizeObserver(look);
    o.observe(el);
    return () => o.disconnect();
  }, []);

  const { doc, tape, words, takes, who } = project;
  const l: Layout = useMemo(
    () =>
      layout({
        doc,
        tape,
        words,
        takes,
        who,
        showCuts,
        width: Math.max(260, Math.min(width - LEADER - 76, 900)),
        size,
        measure: measurer(fonts ? size : size),
      }),
    [doc, tape, words, takes, who, showCuts, width, size, fonts],
  );
  const current = useRef(l);
  current.current = l;
  const splices = useMemo(() => new Map(timing.splices.map((s) => [s.left, s])), [timing]);
  const hits = useMemo(
    () => new Set(find ? matches(project, showCuts, find.text).flat() : []),
    [find, project, showCuts],
  );

  // ---- The head runs along the tape without React.
  const now = useRef<HTMLElement | null>(null);
  const paint = useCallback(() => {
    const p = get().project;
    const k = head.word >= 0 ? (p?.tape.at[head.word] ?? -1) : -1;
    const el = k >= 0 ? document.getElementById(`w${k}`) : null;
    if (el !== now.current) {
      now.current?.removeAttribute("data-now");
      el?.setAttribute("data-now", "");
      now.current = el;
    }
    const row = k >= 0 ? current.current.rows[current.current.rowOf[k] ?? -1] : undefined;
    const b = box.current;
    if (row && b && get().follow && (get().playing || get().splice !== null)) {
      if (row.y < b.scrollTop + 30 || row.y + row.h > b.scrollTop + b.clientHeight - 60)
        b.scrollTo({
          top: row.y - b.clientHeight * 0.3,
          behavior: Math.abs(row.y - b.scrollTop) > 2500 ? "auto" : "smooth",
        });
    }
  }, []);
  useEffect(() => watchHead(paint), [paint]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: new rows need the mark too
  useEffect(paint, [l, view, paint]);

  // Keeps the moving end of the selection in sight.
  useEffect(() => {
    const row = sel && current.current.rows[current.current.rowOf[sel.f] ?? -1];
    const b = box.current;
    if (!row || !b || drag.current) return;
    if (row.y < b.scrollTop + 10) b.scrollTop = row.y - 20;
    else if (row.y + row.h > b.scrollTop + b.clientHeight - 10)
      b.scrollTop = row.y + row.h - b.clientHeight + 24;
  }, [sel]);

  useEffect(() => {
    const word = () => {
      const r = range();
      if (r) setEditing({ kind: "word", k: r[0] });
    };
    const pause = () => {
      const r = range();
      if (r) setEditing({ kind: "pause", k: r[1] - 1 });
    };
    window.addEventListener("edit-word", word);
    window.addEventListener("edit-pause", pause);
    return () => {
      window.removeEventListener("edit-word", word);
      window.removeEventListener("edit-pause", pause);
    };
  }, []);

  // ---- Pointer
  const drag = useRef<{ mode: "select" | "move" | "maybe"; x: number; y: number; k: number } | null>(null);
  const spot = (e: { clientX: number; clientY: number }) => {
    const r = inner.current?.getBoundingClientRect();
    return r ? wordNear(current.current, e.clientX - r.left - LEADER - 60, e.clientY - r.top) : null;
  };
  const down = (e: React.PointerEvent) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button, input, .gap, .joint")) return;
    // Chapter titles lie beside the list of words, so the list is given the focus by hand.
    list.current?.focus({ preventScroll: true });
    const at = spot(e);
    if (!at) return;
    box.current?.setPointerCapture(e.pointerId);
    const r = range();
    const held = r && at.k >= r[0] && at.k < r[1] && !e.shiftKey && !!(e.target as HTMLElement).closest(".w");
    drag.current = { mode: held ? "maybe" : "select", x: e.clientX, y: e.clientY, k: at.k };
    if (e.shiftKey && get().sel) set({ sel: { a: get().sel?.a ?? at.k, f: at.k } });
    else if (!held) select(at.k);
  };
  const shift = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    if (d.mode === "maybe" && Math.hypot(e.clientX - d.x, e.clientY - d.y) > 5) d.mode = "move";
    const at = spot(e);
    if (!at || d.mode === "maybe") return;
    if (d.mode === "move") setCaret(at);
    else if (at.k !== get().sel?.f) set({ sel: { a: get().sel?.a ?? d.k, f: at.k } });
    const b = box.current;
    const r = b?.getBoundingClientRect();
    if (b && r) {
      if (e.clientY < r.top + 24) b.scrollTop -= 14;
      if (e.clientY > r.bottom - 24) b.scrollTop += 14;
    }
  };
  const up = () => {
    const d = drag.current;
    drag.current = null;
    if (d?.mode === "maybe") select(d.k);
    const r = range();
    if (d?.mode === "move" && caret && r)
      moveTo(r[0], r[1], caret.after ? (next(caret.k, 1) < 0 ? tape.ids.length : caret.k + 1) : caret.k);
    setCaret(null);
  };

  const key = (e: React.KeyboardEvent) => {
    if (e.target !== e.currentTarget) return;
    const go = (f: () => void) => {
      e.preventDefault();
      e.stopPropagation();
      f();
    };
    const lineStep = (dir: 1 | -1) => {
      const s = get().sel;
      if (!s) return step(1, false);
      const rows = current.current.rows;
      let r = (current.current.rowOf[s.f] ?? 0) + dir;
      while (rows[r] && rows[r]?.type !== "line") r += dir;
      const row = rows[r] as Line | undefined;
      const from = (rows[current.current.rowOf[s.f] ?? 0] as Line).items.find(
        (i) => i.type === "word" && i.k === s.f,
      );
      if (!row || !from) return;
      const at = wordNear(current.current, from.x + from.w / 2, row.y + 4);
      if (at) e.shiftKey ? set({ sel: { a: s.a, f: at.k } }) : select(at.k);
    };
    const edge = (dir: 1 | -1) => {
      const s = get().sel;
      const row = s && (current.current.rows[current.current.rowOf[s.f] ?? 0] as Line);
      const w = row?.items.filter((i) => i.type === "word");
      const to = dir > 0 ? w?.at(-1) : w?.[0];
      if (s && to) e.shiftKey ? set({ sel: { a: s.a, f: to.k } }) : select(to.k);
    };
    if (e.ctrlKey || e.altKey) return;
    if (e.key === "ArrowRight") go(() => step(1, e.shiftKey));
    else if (e.key === "ArrowLeft") go(() => step(-1, e.shiftKey));
    else if (e.key === "ArrowDown") go(() => lineStep(1));
    else if (e.key === "ArrowUp") go(() => lineStep(-1));
    else if (e.key === "Home") go(() => edge(-1));
    else if (e.key === "End") go(() => edge(1));
    else if (e.key === "Escape" && get().sel) go(() => set({ sel: null }));
  };

  const [a, b] = sel ? [Math.min(sel.a, sel.f), Math.max(sel.a, sel.f)] : [-1, -2];
  const first = rowAt(l.rows, view.top - 200);
  const shown: { r: Row; i: number }[] = [];
  for (let i = first; i < l.rows.length && (l.rows[i] as Row).y < view.top + view.height + 200; i++)
    shown.push({ r: l.rows[i] as Row, i });

  const menu = (): Entry[] => {
    const r = range();
    const gone = r && Array.from({ length: r[1] - r[0] }, (_, i) => i + r[0]).some((k) => tape.cut[k]);
    return [
      "cut",
      ...(gone || !showCuts ? (["restore"] as Entry[]) : []),
      "playSel",
      "-",
      "word",
      "pause",
      "chapter",
      {
        label: "Give to voice",
        icon: "voice",
        sub: doc.voices.map((v) => ({
          label: v.name,
          run: () => {
            if (!r) return;
            const list = Array.from(tape.ids.subarray(r[0], r[1]));
            edit(`Give words to ${v.name}`, (d) => give(d, takes, words, list, v.id));
          },
        })),
      },
      "-",
      "lift",
      "drop",
      "copy",
      "clip",
    ];
  };
  const kept = project.doc.tape.filter((r) => !r.cut).length;
  const onGap = (k: number) => setEditing({ kind: "pause", k });
  const sayWhat = sel ? tape.ids[sel.f] : undefined;

  return (
    <Context
      entries={menu}
      render={
        <div
          ref={box}
          className="relative min-h-0 flex-1 overflow-y-auto overflow-x-hidden has-[[data-tape]:focus-visible]:shadow-[inset_0_0_0_2px_var(--focus)]"
          onScroll={(e) => setView({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight })}
          onWheel={() => playing && follow && set({ follow: false })}
          onPointerDown={down}
          onPointerMove={shift}
          onPointerUp={up}
          onPointerCancel={() => {
            drag.current = null;
            setCaret(null);
          }}
          onDoubleClick={(e) => {
            const at = spot(e);
            // The tape holds the pointer while dragging, so the event names the tape and not the word.
            if (at && document.elementFromPoint(e.clientX, e.clientY)?.closest(".w"))
              setEditing({ kind: "word", k: at.k });
          }}
          onContextMenu={(e) => {
            const at = spot(e);
            const r = range();
            if (at && !(r && at.k >= r[0] && at.k < r[1])) select(at.k);
          }}
        />
      }
    >
      <div ref={inner} className="relative" style={{ height: l.height }}>
        <div
          ref={list}
          data-tape
          role="listbox"
          aria-label="Transcript"
          aria-multiselectable="true"
          aria-activedescendant={sel && (l.rowOf[sel.f] ?? -1) >= 0 ? `w${sel.f}` : undefined}
          tabIndex={0}
          onKeyDown={key}
          className="absolute inset-0 outline-none"
        >
          {shown.map(
            ({ r, i }) =>
              r.type === "line" && (
                <Strip
                  // The first word names a strip, so scrolling and editing keep what they can.
                  key={`l${r.items[0]?.k ?? i}`}
                  row={r}
                  size={size}
                  p={project}
                  a={a}
                  b={b}
                  splices={splices}
                  open={splice}
                  hits={hits}
                  caret={caret && l.rowOf[caret.k] === i ? caret : null}
                  onGap={onGap}
                />
              ),
          )}
        </div>
        {kept === 0 && !showCuts && (
          <div className="absolute top-16 left-[60px] grid max-w-[44ch] justify-items-start gap-3">
            <p className="text-lg font-[650]">Everything is cut</p>
            <p className="text-ink-2">Nothing is lost. The words are still in the project.</p>
            <div className="flex gap-2">
              <Btn onClick={() => run("cuts")}>Show the cut words</Btn>
              <Btn kind="quiet" icon="undo" onClick={() => run("undo")}>
                Undo
              </Btn>
            </div>
          </div>
        )}
        {shown.map(({ r }) => r.type === "chapter" && <ChapterRow key={r.id} id={r.id} y={r.y} />)}
      </div>
      {editing?.kind === "word" && (
        <WordEditor
          k={editing.k}
          onClose={() => {
            setEditing(null);
            list.current?.focus({ preventScroll: true });
          }}
        />
      )}
      {editing?.kind === "pause" && (
        <PauseEditor
          k={editing.k}
          onClose={() => {
            setEditing(null);
            list.current?.focus({ preventScroll: true });
          }}
        />
      )}
      <span className="sr-only" aria-live="polite">
        {sel && b > a
          ? `${count(b - a + 1, "word")} selected`
          : sayWhat !== undefined
            ? wordText(doc, words, sayWhat)
            : ""}
      </span>
    </Context>
  );
}

interface StripProps {
  row: Line;
  size: number;
  p: Project;
  a: number;
  b: number;
  splices: Map<number, Splice>;
  open: number | null;
  hits: Set<number>;
  caret: { k: number; after: boolean } | null;
  onGap: (k: number) => void;
}
const Strip = memo(
  function Strip({ row, size, p, a, b, splices, open, hits, caret, onGap }: StripProps) {
    const voice = p.doc.voices[row.voice];
    const colour = `var(--v${(voice?.colour ?? row.voice) % 6})`;
    const lead = row.items.find((i) => i.type === "word");
    return (
      <div
        role="group"
        aria-label={row.first ? voice?.name : undefined}
        className="absolute left-0"
        style={{ top: row.y, height: row.h, width: "100%" }}
      >
        {row.first && lead && (
          <>
            <span
              className="tnum absolute left-0 w-[52px] text-right text-sm text-ink-2"
              style={{ lineHeight: `${row.h}px` }}
            >
              {clock(startOf(lead.k))}
            </span>
            <span
              className="leader pr-2 pl-2.5 text-base font-[600]"
              title={voice?.name}
              style={{ left: 60, width: LEADER, height: row.h, lineHeight: `${row.h}px`, background: colour }}
            >
              {voice?.name}
            </span>
          </>
        )}
        {!row.first && (
          <span
            className="absolute w-1.5"
            style={{ left: 60 + LEADER - 6, height: row.h, background: colour }}
          />
        )}
        <div
          className="strip"
          data-end={row.last || undefined}
          style={{
            left: 60 + LEADER,
            width: row.width + (row.last ? 18 : 8),
            height: row.h,
            fontSize: size,
            fontWeight: 480,
          }}
        >
          {row.items.map((i) => (
            <Piece
              key={`${i.type}${i.k}`}
              i={i}
              p={p}
              a={a}
              b={b}
              splices={splices}
              open={open}
              hit={hits.has(i.k)}
              joint={i.type === "word" ? row.items.find((q) => q.type === "joint" && q.k === i.k) : undefined}
              onGap={onGap}
            />
          ))}
          {caret && <Caret row={row} at={caret} />}
        </div>
      </div>
    );
  },
  (x, y) => {
    if (
      x.row !== y.row ||
      x.size !== y.size ||
      x.p !== y.p ||
      x.splices !== y.splices ||
      x.hits !== y.hits ||
      x.caret !== y.caret ||
      x.open !== y.open
    )
      return false;
    const [from, to] = [x.row.items[0]?.k ?? 0, x.row.items.at(-1)?.k ?? 0];
    const part = (p: StripProps) => `${Math.max(p.a, from)}-${Math.min(p.b, to)}`;
    const out = (p: StripProps) => p.b < from || p.a > to;
    return (out(x) && out(y)) || part(x) === part(y);
  },
);

function Caret({ row, at }: { row: Line; at: { k: number; after: boolean } }) {
  const i = row.items.find((q) => q.type === "word" && q.k === at.k);
  return i ? (
    <span className="absolute inset-y-0 w-[3px] bg-pick" style={{ left: i.x + (at.after ? i.w : 0) - 1 }} />
  ) : null;
}

function Piece({
  i,
  p,
  a,
  b,
  splices,
  open,
  hit,
  joint,
  onGap,
}: {
  i: Item;
  p: Project;
  a: number;
  b: number;
  splices: Map<number, Splice>;
  open: number | null;
  hit: boolean;
  /** The join behind this word, said with it. */
  joint: Item | undefined;
  onGap: (k: number) => void;
}) {
  const w = p.tape.ids[i.k] as number;
  if (i.type === "word") {
    const sel = i.k >= a && i.k <= b;
    return (
      <span
        id={`w${i.k}`}
        role="option"
        aria-selected={sel}
        aria-label={
          i.cut
            ? `${i.text}, cut`
            : joint
              ? `${i.text}, ${joint.n ? `${count(joint.n, "word")} cut after it` : "joined after it"}`
              : undefined
        }
        className="w"
        data-sel={sel || undefined}
        data-cut={i.cut || undefined}
        data-hit={hit || undefined}
        style={{ left: i.x, width: i.w, paddingLeft: 4.5 }}
      >
        {i.text}
      </span>
    );
  }
  if (i.type === "gap")
    return (
      // For the mouse. From the keyboard, P changes the pause after a word.
      <span
        aria-hidden="true"
        className="gap"
        data-set={i.set || undefined}
        style={{ left: i.x, width: i.w }}
        title={i.set ? `Pause set to ${span(i.n ?? 0)}` : `Pause of ${span(i.n ?? 0)}. Click to change it.`}
        onClick={() => onGap(i.k)}
      >
        <span className="tnum">{i.text}</span>
      </span>
    );
  const s = splices.get(w);
  const ask = !!s && s.ask && !s.ok;
  const what = i.n ? `${count(i.n, "word")} cut here` : "Joined here";
  return (
    // For the mouse. From the keyboard, N goes from join to join.
    <span
      aria-hidden="true"
      className="joint"
      data-ask={ask || undefined}
      data-open={open === w || undefined}
      style={{ left: i.x, width: i.w }}
      title={`${what}. ${ask ? "Worth a listen. " : ""}Click to hear it.`}
      onClick={() => {
        set({ panel: "check" });
        hear(s);
      }}
    >
      <i />
    </span>
  );
}

function ChapterRow({ id, y }: { id: string; y: number }) {
  const c = useApp((s) => s.project?.doc.chapters.find((x) => x.id === id));
  if (!c) return null;
  return (
    <div
      className="group absolute flex items-center gap-1"
      style={{ top: y, left: 60, height: 34, right: 16 }}
    >
      <input
        aria-label="Chapter title"
        value={c.title}
        maxLength={200}
        placeholder="Chapter title"
        onChange={(e) =>
          edit("Rename the chapter", (d) => patchChapter(d, id, { title: e.target.value }), `ch${id}`)
        }
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        className="h-7 min-w-40 max-w-xl [field-sizing:content] rounded-sm bg-transparent px-1.5 text-lg font-[650] placeholder:text-ink-2 hover:bg-bench-2 focus:bg-field"
      />
      <IconBtn
        icon="close"
        label="Remove this chapter"
        className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
        small
        onClick={() =>
          edit("Remove the chapter", (d) => ({ ...d, chapters: d.chapters.filter((x) => x.id !== id) }))
        }
      />
    </div>
  );
}
