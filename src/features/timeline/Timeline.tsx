// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { IconBtn } from "@/components/ui";
import { seek } from "@/lib/actions";
import { patchClip } from "@/lib/doc";
import { clock } from "@/lib/format";
import { type Clip, ipc } from "@/lib/ipc";
import { edit, get, head, type Project, saveView, set, useApp, watchHead } from "@/lib/store";
import type { Timing } from "@/lib/timing";

const RULER = 26;
// Lanes grow where the window is tall enough to spare the room.
const tall = matchMedia("(min-height: 1100px)");
let VOICE = 34;
let LANE = 42;
const size = () => {
  VOICE = tall.matches ? 56 : 34;
  LANE = tall.matches ? 64 : 42;
};
size();
tall.addEventListener("change", size);
const onTall = (f: () => void) => {
  tall.addEventListener("change", f);
  return () => tall.removeEventListener("change", f);
};
const PAD = 12;
const NAMES = 116;

const peaks = new Map<string, Uint8Array | "loading">();
function peaksOf(project: string, source: string, ready: () => void): Uint8Array | null {
  const p = peaks.get(source);
  if (p instanceof Uint8Array) return p;
  if (!p) {
    peaks.set(source, "loading");
    ipc.getPeaks(project, source).then(
      (b) => {
        peaks.set(source, new Uint8Array(b));
        ready();
      },
      () => peaks.delete(source),
    );
  }
  return null;
}

const lanesOf = (p: Project) => Math.max(0, ...p.doc.music.map((c) => c.lane + 1));
export const timelineHeight = (p: Project) => RULER + p.doc.voices.length * VOICE + lanesOf(p) * LANE + 10;

type Part = "body" | "start" | "end" | "fadeIn" | "fadeOut" | "point";
interface Hit {
  clip: Clip;
  i: number;
  part: Part;
  point?: number;
}
const dbY = (db: number, h: number) => ((12 - db) / 36) * (h - 8) + 4;
const yDb = (y: number, h: number) => Math.max(-24, Math.min(12, 12 - ((y - 4) / (h - 8)) * 36));

export function Timeline() {
  const project = useApp((s) => s.project) as Project;
  const timing = useApp((s) => s.timing);
  const sel = useApp((s) => s.sel);
  const zoom = useApp((s) => s.zoom);
  const chosen = useApp((s) => s.clip);
  const theme = useApp((s) => s.settings?.theme);
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const line = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(800);
  const [left, setLeft] = useState(0);
  const [tick, setTick] = useState(0);
  const [cursor, setCursor] = useState("default");
  const drag = useRef<{ hit: Hit; x: number; start: Clip; at: number } | "seek" | null>(null);

  const total = Math.max(timing.length, 1000);
  const whole = (width - PAD * 2) / total;
  const scale = zoom > 0 ? Math.max(whole, zoom) : whole; // px per ms
  useSyncExternalStore(onTall, () => tall.matches);
  const height = timelineHeight(project);
  const widest = Math.max(0, total * scale + PAD * 2 - width);
  const from = Math.min(left, widest);
  const X = useCallback((ms: number) => ms * scale - from + PAD, [scale, from]);
  const T = useCallback((x: number) => (x + from - PAD) / scale, [scale, from]);

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const o = new ResizeObserver(() => setWidth(el.clientWidth));
    o.observe(el);
    setWidth(el.clientWidth);
    return () => o.disconnect();
  }, []);
  useEffect(() => {
    const m = matchMedia("(prefers-color-scheme: dark)");
    const f = () => setTimeout(() => setTick((t) => t + 1), 30);
    m.addEventListener("change", f);
    return () => m.removeEventListener("change", f);
  }, []);

  // ---- The playhead
  useEffect(
    () =>
      watchHead(() => {
        const x = X(head.ms);
        if (line.current) line.current.style.transform = `translateX(${Math.round(x)}px)`;
        if (get().playing && get().follow && widest > 0 && (x < 0 || x > width - 40))
          setLeft(Math.max(0, Math.min(widest, head.ms * scale - width * 0.2)));
      }),
    [X, scale, widest, width],
  );

  // biome-ignore lint/correctness/useExhaustiveDependencies: tick redraws when waveforms arrive or the theme changes
  useEffect(() => {
    const c = canvas.current;
    const g = c?.getContext("2d");
    if (!c || !g) return;
    const r = window.devicePixelRatio || 1;
    c.width = Math.round(width * r);
    c.height = Math.round(height * r);
    g.setTransform(r, 0, 0, r, 0, 0);
    const css = getComputedStyle(document.documentElement);
    const v = (n: string) => css.getPropertyValue(n).trim();
    draw(g, {
      project,
      timing,
      sel,
      chosen,
      width,
      height,
      X,
      T,
      scale,
      v,
      redraw: () => setTick((t) => t + 1),
    });
  }, [project, timing, sel, chosen, width, height, X, T, scale, tick, theme]);

  const top = RULER + project.doc.voices.length * VOICE;
  const hitAt = (x: number, y: number): Hit | null => {
    const list = project.doc.music;
    for (let i = list.length - 1; i >= 0; i--) {
      const clip = list[i] as Clip;
      const s = timing.clips[i] ?? 0;
      const [a, b] = [X(s), X(s + clip.lenMs)];
      const y0 = top + clip.lane * LANE + 2;
      const h = LANE - 4;
      if (y < y0 || y > y0 + h || x < a - 5 || x > b + 5) continue;
      if (clip.id === chosen) {
        const k = clip.curve.findIndex((p) => Math.hypot(X(s + p.at) - x, y0 + dbY(p.db, h) - y) < 7);
        if (k >= 0) return { clip, i, part: "point", point: k };
        if (y < y0 + 12 && Math.abs(x - X(s + clip.fadeIn)) < 7) return { clip, i, part: "fadeIn" };
        if (y < y0 + 12 && Math.abs(x - X(s + clip.lenMs - clip.fadeOut)) < 7)
          return { clip, i, part: "fadeOut" };
      }
      if (Math.abs(x - a) < 6) return { clip, i, part: "start" };
      if (Math.abs(x - b) < 6) return { clip, i, part: "end" };
      return { clip, i, part: "body" };
    }
    return null;
  };
  const point = (e: { clientX: number; clientY: number }) => {
    const r = canvas.current?.getBoundingClientRect();
    return [e.clientX - (r?.left ?? 0), e.clientY - (r?.top ?? 0)] as const;
  };
  const source = (c: Clip) => project.sources.find((s) => s.id === c.source);

  const moved = (hit: Hit, start: Clip, dx: number, x: number, y: number, at: number) => {
    const d = Math.round(dx / scale);
    const whole = Math.floor((source(start)?.frames ?? 0) / 48);
    const p: Partial<Clip> = {};
    switch (hit.part) {
      case "body":
        // It may not begin before the programme does.
        p.shiftMs = start.shiftMs + Math.max(d, -at);
        p.lane = Math.max(0, Math.min(3, Math.floor((y - top) / LANE)));
        break;
      case "start": {
        const by = Math.max(-start.offsetMs, -at, Math.min(d, start.lenMs - 200));
        p.shiftMs = start.shiftMs + by;
        p.offsetMs = start.offsetMs + by;
        p.lenMs = start.lenMs - by;
        break;
      }
      case "end":
        p.lenMs = Math.max(200, Math.min(start.lenMs + d, whole - start.offsetMs));
        break;
      case "fadeIn":
        p.fadeIn = Math.max(0, Math.min(start.fadeIn + d, start.lenMs - start.fadeOut));
        break;
      case "fadeOut":
        p.fadeOut = Math.max(0, Math.min(start.fadeOut - d, start.lenMs - start.fadeIn));
        break;
      case "point": {
        const k = hit.point ?? 0;
        const low = start.curve[k - 1]?.at ?? -10;
        const high = start.curve[k + 1]?.at ?? start.lenMs + 10;
        const y0 = top + start.lane * LANE + 2;
        const moved = {
          at: Math.max(0, low + 10, Math.min(Math.round(T(x) - at), high - 10, start.lenMs)),
          db: Math.round(yDb(y - y0, LANE - 4) * 2) / 2,
        };
        p.curve = start.curve.map((q, i) => (i === k ? moved : q));
      }
    }
    // Whatever is shorter than its fades has shorter fades.
    if (p.lenMs !== undefined) {
      p.fadeIn = Math.min(start.fadeIn, Math.floor(p.lenMs / 2));
      p.fadeOut = Math.min(start.fadeOut, Math.floor(p.lenMs / 2));
    }
    const what = {
      body: "Move the music",
      start: "Trim the music",
      end: "Trim the music",
      fadeIn: "Change the fade",
      fadeOut: "Change the fade",
      point: "Change the volume",
    }[hit.part];
    edit(what, (doc) => patchClip(doc, start.id, p), `clip${start.id}${hit.part}`);
  };

  const zoomBy = (f: number, x = width / 2) => {
    const t = T(x);
    const z = Math.min(0.4, Math.max(whole, scale * f));
    set({ zoom: z <= whole * 1.02 ? 0 : z });
    setLeft(Math.max(0, t * z - x + PAD));
    saveView();
  };
  const chapters = useMemo(() => project.doc.chapters.length, [project]);

  return (
    <section aria-label="Timeline" className="flex border-t border-line bg-bench-2">
      <div className="shrink-0 border-r border-line" style={{ width: NAMES }}>
        <div className="flex h-[26px] items-center justify-end pr-1">
          <IconBtn
            icon="lanes"
            label="See everything"
            small
            onClick={() => {
              set({ zoom: 0 });
              setLeft(0);
            }}
            disabled={zoom === 0}
          />
          <button
            type="button"
            aria-label="Zoom out"
            className="h-7 w-7 rounded-md text-lg hover:bg-line disabled:opacity-45"
            disabled={zoom === 0}
            onClick={() => zoomBy(1 / 1.5)}
          >
            {"\u2212"}
          </button>
          <button
            type="button"
            aria-label="Zoom in"
            className="h-7 w-7 rounded-md text-lg hover:bg-line"
            onClick={() => zoomBy(1.5)}
          >
            +
          </button>
        </div>
        {project.doc.voices.map((v) => (
          <div key={v.id} className="flex items-center gap-1.5 pr-1 pl-2" style={{ height: VOICE }}>
            <span className="h-4 w-1.5 shrink-0" style={{ background: `var(--v${v.colour % 6})` }} />
            <span
              className={`min-w-0 flex-1 truncate ${v.mute ? "line-through opacity-60" : ""}`}
              title={v.name}
            >
              {v.name}
            </span>
          </div>
        ))}
        {Array.from({ length: lanesOf(project) }, (_, i) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: lanes are numbered
          <div key={i} className="flex items-center px-2 text-ink-2" style={{ height: LANE }}>
            Music {i ? i + 1 : ""}
          </div>
        ))}
      </div>
      <div
        ref={box}
        role="application"
        aria-label={`Waveforms, ${clock(total)} long, ${chapters} chapters. Left and right move by one second, plus and minus zoom.`}
        tabIndex={0}
        className="relative min-w-0 flex-1 touch-none overflow-hidden outline-none focus-visible:shadow-[inset_0_0_0_2px_var(--focus)]"
        style={{ height, cursor }}
        onKeyDown={(e) => {
          if (e.ctrlKey) return;
          const f = {
            ArrowLeft: () => seek(head.ms - (e.shiftKey ? 10_000 : 1000)),
            ArrowRight: () => seek(head.ms + (e.shiftKey ? 10_000 : 1000)),
            "+": () => zoomBy(1.4),
            "=": () => zoomBy(1.4),
            "-": () => zoomBy(1 / 1.4),
            Home: () => seek(0),
            End: () => seek(total),
            Escape: () => set({ clip: null }),
            Delete: () => {
              if (!chosen) return;
              edit("Remove the music", (d) => ({ ...d, music: d.music.filter((c) => c.id !== chosen) }));
              set({ clip: null });
            },
          }[e.key];
          if (f) {
            e.preventDefault();
            e.stopPropagation();
            f();
          }
        }}
        onWheel={(e) => {
          if (e.ctrlKey) zoomBy(e.deltaY < 0 ? 1.2 : 1 / 1.2, point(e)[0]);
          else setLeft((l) => Math.max(0, Math.min(widest, Math.min(l, widest) + (e.deltaX || e.deltaY))));
          if (get().playing && !e.ctrlKey) set({ follow: false });
        }}
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          const [x, y] = point(e);
          e.currentTarget.setPointerCapture(e.pointerId);
          const hit = y > RULER ? hitAt(x, y) : null;
          if (hit) {
            set({ clip: hit.clip.id, panel: get().panel ? "music" : null });
            if (e.altKey && hit.part === "point") {
              edit("Remove a volume point", (d) =>
                patchClip(d, hit.clip.id, { curve: hit.clip.curve.filter((_, i) => i !== hit.point) }),
              );
              return;
            }
            drag.current = { hit, x, start: hit.clip, at: timing.clips[hit.i] ?? 0 };
          } else {
            drag.current = "seek";
            set({ clip: null, sel: null });
            seek(T(x));
          }
        }}
        onPointerMove={(e) => {
          const [x, y] = point(e);
          const d = drag.current;
          if (d === "seek") seek(T(x));
          else if (d) {
            if (Math.abs(x - d.x) > 2 || d.hit.part === "point") moved(d.hit, d.start, x - d.x, x, y, d.at);
          } else {
            const part = y > RULER ? hitAt(x, y)?.part : undefined;
            setCursor(part === "body" ? "grab" : part === "point" ? "move" : part ? "ew-resize" : "default");
          }
        }}
        onPointerUp={() => {
          drag.current = null;
        }}
        onDoubleClick={(e) => {
          const [x, y] = point(e);
          const hit = hitAt(x, y);
          if (!hit || hit.part === "point") return;
          const at = Math.round(T(x) - (timing.clips[hit.i] ?? 0));
          const db = Math.round(yDb(y - top - hit.clip.lane * LANE - 2, LANE - 4) * 2) / 2;
          edit("Add a volume point", (d) =>
            patchClip(d, hit.clip.id, { curve: [...hit.clip.curve, { at, db }].sort((a, b) => a.at - b.at) }),
          );
        }}
      >
        <canvas ref={canvas} className="absolute inset-0 h-full w-full" aria-hidden="true" />
        <div ref={line} className="pointer-events-none absolute top-0 left-0 h-full w-0" aria-hidden="true">
          <div className="absolute -left-[5px] top-0 h-3 w-[11px] bg-steel-ink [clip-path:polygon(0_0,100%_0,100%_60%,50%_100%,0_60%)]" />
          <div className="absolute left-0 h-full w-px bg-steel-ink" />
        </div>
      </div>
    </section>
  );
}

interface Scene {
  project: Project;
  timing: Timing;
  sel: { a: number; f: number } | null;
  chosen: string | null;
  width: number;
  height: number;
  X: (ms: number) => number;
  T: (x: number) => number;
  scale: number;
  v: (name: string) => string;
  redraw: () => void;
}

function draw(g: CanvasRenderingContext2D, s: Scene) {
  const { project: p, timing: t, X, width, v } = s;
  const top = RULER + p.doc.voices.length * VOICE;
  g.clearRect(0, 0, width, s.height);
  g.font = '500 11px "Bricolage Grotesque Variable"';
  g.textBaseline = "middle";
  const [ink, ink2, lineC, tape, bright] = [
    v("--ink"),
    v("--ink-2"),
    v("--line"),
    v("--oxide"),
    v("--tape-ink"),
  ];

  // Selection
  if (s.sel) {
    const [a, b] = [Math.min(s.sel.a, s.sel.f), Math.max(s.sel.a, s.sel.f)];
    let from = Number.POSITIVE_INFINITY;
    let to = -1;
    for (let k = a; k <= b; k++) {
      const w = p.tape.ids[k] as number;
      const x = t.words[w * 2] ?? -1;
      if (x < 0) continue;
      from = Math.min(from, x);
      to = Math.max(to, t.words[w * 2 + 1] as number);
    }
    if (to >= 0) {
      g.fillStyle = v("--pick");
      g.globalAlpha = 0.5;
      g.fillRect(X(from), RULER, Math.max(2, X(to) - X(from)), top - RULER);
      g.globalAlpha = 1;
    }
  }

  // Chapters stand on the ruler, and the times keep out of their way.
  const marks: { x: number; label: string; wide: number }[] = [];
  for (const c of p.doc.chapters) {
    const ms = c.word === null ? 0 : (t.words[c.word * 2] ?? -1);
    if (ms < 0) continue;
    const x = Math.round(X(ms));
    if (x < -160 || x > width) continue;
    const label = c.title.length > 22 ? `${c.title.slice(0, 21)}\u2026` : c.title;
    marks.push({ x, label, wide: g.measureText(label).width + 10 });
  }
  const flags = marks.map((m) => [m.x, m.x + m.wide + 8] as const);

  // Ruler
  const steps = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600];
  const step = (steps.find((q) => q * 1000 * s.scale > 64) ?? 3600) * 1000;
  g.strokeStyle = lineC;
  g.fillStyle = ink2;
  for (let ms = Math.max(0, Math.floor(s.T(0) / step) * step); X(ms) < width && ms <= t.length; ms += step) {
    const x = Math.round(X(ms)) + 0.5;
    g.beginPath();
    g.moveTo(x, 17);
    g.lineTo(x, s.height);
    g.stroke();
    if (x < width - 34 && !flags.some(([a, b]) => x + 36 > a && x < b)) g.fillText(clock(ms), x + 4, 9);
  }

  // Speech, word by word, so each voice shows only what it says.
  for (let i = 0; i < p.doc.voices.length; i++) {
    g.fillStyle = tape;
    g.globalAlpha = 0.16;
    g.fillRect(X(0), RULER + i * VOICE + 3, X(t.length) - X(0), VOICE - 6);
    g.globalAlpha = 1;
  }
  let take = p.takes[0];
  for (const w of t.order) {
    const [a, b] = [t.words[w * 2] as number, t.words[w * 2 + 1] as number];
    const x0 = X(a);
    const x1 = Math.max(x0 + 1, X(b));
    if (x1 < 0) continue;
    if (x0 > width) break;
    if (!take || w < take.base || w >= take.base + take.count)
      take = p.takes.find((q) => w >= q.base && w < q.base + q.count);
    const word = p.words[w];
    const track = take?.tracks[word?.v ?? 0];
    if (!take || !word || !track) continue;
    const voice = p.who[w] ?? 0;
    const off = p.doc.voices[voice]?.mute;
    const y = RULER + voice * VOICE + VOICE / 2;
    g.fillStyle = v(`--v${(p.doc.voices[voice]?.colour ?? 0) % 6}`);
    g.globalAlpha = off ? 0.3 : 1;
    const wave = peaksOf(p.row.id, track.source, s.redraw);
    bars(g, wave, x0, x1, y, VOICE / 2 - 4, (word.s - track.offsetMs) / 10, 1 / s.scale / 10);
  }
  g.globalAlpha = 1;

  // Joins, in the red of a grease pencil
  let lastX = -9;
  for (const j of t.splices) {
    const x = Math.round(X(j.at));
    if (x < -4 || x > width + 4) continue;
    const ask = j.ask && !j.ok;
    if (x - lastX < 2 && !ask) continue;
    lastX = x;
    g.fillStyle = v("--grease");
    g.globalAlpha = ask ? 1 : 0.55;
    g.fillRect(x, RULER + 1, ask ? 2 : 1, top - RULER - 2);
    if (ask) {
      g.beginPath();
      g.arc(x + 1, RULER - 1, 3.5, 0, 7);
      g.fill();
    }
    g.globalAlpha = 1;
  }

  // Music
  p.doc.music.forEach((c, i) => {
    const at = t.clips[i] ?? 0;
    const [a, b] = [X(at), X(at + c.lenMs)];
    if (b < 0 || a > width) return;
    const y = top + c.lane * LANE + 2;
    const h = LANE - 4;
    const on = c.id === s.chosen;
    g.globalAlpha = c.mute ? 0.4 : 1;
    g.fillStyle = tape;
    g.beginPath();
    // The fades are cut into the ends of the strip.
    g.moveTo(a, y + h);
    g.lineTo(X(at + c.fadeIn), y);
    g.lineTo(X(at + c.lenMs - c.fadeOut), y);
    g.lineTo(b, y + h);
    g.closePath();
    g.fill();
    g.save();
    g.clip();
    g.fillStyle = v("--tape-dim");
    const wave = peaksOf(p.row.id, c.source, s.redraw);
    bars(
      g,
      wave,
      Math.max(a, 0),
      Math.min(b, width),
      y + h / 2 + 3,
      h / 2 - 6,
      (c.offsetMs + Math.max(0, -a / s.scale)) / 10,
      1 / s.scale / 10,
    );
    g.restore();
    const text = c.name;
    g.save();
    g.beginPath();
    g.rect(Math.max(a, 0), y, b - Math.max(a, 0), h);
    g.clip();
    const tx = Math.max(X(at + c.fadeIn), a + 6, 4) + 4;
    g.fillStyle = tape;
    g.fillRect(tx - 3, y + 3, g.measureText(text).width + 6, 14);
    g.fillStyle = bright;
    g.fillText(text, tx, y + 10);
    g.restore();
    if (c.curve.length || on) {
      g.strokeStyle = v("--pick");
      g.lineWidth = 1.5;
      g.beginPath();
      const pts = c.curve.length ? c.curve : [{ at: 0, db: 0 }];
      g.moveTo(a, y + dbY((pts[0] as { db: number }).db, h));
      for (const q of pts) g.lineTo(X(at + q.at), y + dbY(q.db, h));
      g.lineTo(b, y + dbY((pts.at(-1) as { db: number }).db, h));
      g.stroke();
      if (on)
        for (const q of c.curve) {
          g.fillStyle = v("--pick");
          g.fillRect(X(at + q.at) - 3.5, y + dbY(q.db, h) - 3.5, 7, 7);
        }
    }
    if (on) {
      g.strokeStyle = ink;
      g.lineWidth = 1.5;
      g.strokeRect(a + 0.5, y + 0.5, b - a - 1, h - 1);
      g.fillStyle = v("--steel");
      for (const x of [X(at + c.fadeIn), X(at + c.lenMs - c.fadeOut)]) {
        g.fillRect(x - 4, y - 1, 8, 9);
        g.lineWidth = 1;
        g.strokeRect(x - 4 + 0.5, y - 1 + 0.5, 7, 8);
      }
    }
    g.lineWidth = 1;
    g.globalAlpha = 1;
  });

  for (const { x, label, wide } of marks) {
    g.fillStyle = v("--steel");
    g.beginPath();
    g.moveTo(x, 1);
    g.lineTo(x + wide + 6, 1);
    g.lineTo(x + wide, 17);
    g.lineTo(x, 17);
    g.fill();
    g.fillStyle = v("--steel-ink");
    g.fillText(label, x + 5, 9.5);
    g.fillRect(x, 1, 1.5, RULER);
  }
}

/** One bar for every other pixel: the loudest moment under it. */
function bars(
  g: CanvasRenderingContext2D,
  wave: Uint8Array | null,
  x0: number,
  x1: number,
  y: number,
  h: number,
  from: number,
  per: number,
) {
  if (!wave) {
    g.fillRect(x0, y - 1, x1 - x0, 2);
    return;
  }
  const start = Math.max(0, Math.floor(x0));
  for (let x = start; x < x1; x += 2) {
    const a = Math.floor(from + (x - x0) * per);
    const b = Math.max(a + 1, Math.floor(from + (x + 2 - x0) * per));
    let m = 0;
    const jump = Math.max(1, Math.floor((b - a) / 24));
    for (let k = Math.max(0, a); k < b && k < wave.length; k += jump) m = Math.max(m, wave[k] as number);
    // The stored peaks are flattened, so quiet sounds can be seen. This gives words their shape back.
    const q = Math.max(0.5, (m / 255) ** 2.2 * h);
    g.fillRect(x, y - q, 1.4, q * 2);
  }
}
