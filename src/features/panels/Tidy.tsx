// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useVirtualizer } from "@tanstack/react-virtual";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Btn, Check, Fader, Field, Icon2, IconBtn, Input, Seg } from "@/components/ui";
import { startOf, ticked } from "@/lib/actions";
import { tidy } from "@/lib/doc";
import { clock, count, span } from "@/lib/format";
import { type Find, type FindKind, ipc } from "@/lib/ipc";
import { attempt, changeSettings, edit, get, moveHead, type Project, say, set, useApp } from "@/lib/store";
import { Empty } from "./Check";

const GROUPS: { kind: FindKind; title: string; about: string }[] = [
  { kind: "retake", title: "Sentences said again", about: "The first try goes, the last one stays." },
  { kind: "repeat", title: "Repeated words", about: "The first of the two goes." },
  { kind: "filler", title: "Filler words", about: "" },
  { kind: "pause", title: "Long pauses", about: "Shortened, never removed." },
  { kind: "maybe", title: "Maybe filler", about: "Real words that are sometimes filler." },
  { kind: "sound", title: "Sounds without words", about: "Often a breath, a cough or an \u201cum\u201d." },
];

export function TidyPanel() {
  const p = useApp((s) => s.project) as Project;
  const finds = useApp((s) => s.finds);
  const settings = useApp((s) => s.settings);
  const saving = useApp((s) => s.saving);
  const [on, setOn] = useState<Set<number>>(new Set());
  const [shut, setShut] = useState<Set<FindKind>>(new Set(["sound"]));
  const [show, setShow] = useState<"list" | "rules">("list");
  const opt = settings?.tidy;
  const wait = useRef(0);

  const look = useCallback(async () => {
    const { project, settings } = get();
    if (!project || !settings) return;
    const list = await attempt(ipc.findTidy(project.row.id, settings.tidy));
    const now = get();
    if (!list || now.project?.row.id !== project.row.id) return;
    // The words or the rules changed while it was looking, so this answer is old.
    if (now.project.doc !== project.doc || now.settings?.tidy !== settings.tidy) {
      if (now.saving === "saved") wait.current = window.setTimeout(look, 60);
      return;
    }
    set({ finds: list });
    setOn(new Set(list.flatMap((f, i) => (f.sure ? [i] : []))));
  }, []);
  useEffect(() => {
    if (finds || saving !== "saved") return;
    clearTimeout(wait.current);
    wait.current = window.setTimeout(look, 60);
    return () => clearTimeout(wait.current);
  }, [finds, saving, look]);

  const rows = useMemo(() => {
    const out: ({ head: (typeof GROUPS)[number]; list: number[] } | { f: Find; i: number })[] = [];
    for (const g of GROUPS) {
      const list = (finds ?? []).flatMap((f, i) => (f.kind === g.kind ? [i] : []));
      if (!list.length) continue;
      out.push({ head: g, list });
      if (!shut.has(g.kind)) for (const i of list) out.push({ f: (finds as Find[])[i] as Find, i });
    }
    return out;
  }, [finds, shut]);
  const box = useRef<HTMLDivElement>(null);
  const v = useVirtualizer({
    count: rows.length,
    getScrollElement: () => box.current,
    estimateSize: (i) => {
      const r = rows[i];
      return r && "head" in r ? (r.head.about ? 56 : 40) : 32;
    },
    overscan: 12,
  });
  const latest = useRef<(() => void) | null>(null);
  useEffect(() => {
    ticked.apply = latest.current;
    return () => {
      ticked.apply = null;
    };
  });
  if (!opt) return null;
  const saved = (finds ?? []).reduce((s, f, i) => s + (on.has(i) ? f.ms : 0), 0);
  const flip = (list: number[], yes: boolean) =>
    setOn((o) => {
      const n = new Set(o);
      for (const i of list) yes ? n.add(i) : n.delete(i);
      return n;
    });
  const listenTo = (f: Find) => {
    const k = p.tape.at[f.a] ?? -1;
    if (k < 0) return;
    const e = p.tape.at[f.b - 1] ?? k;
    set({ sel: { a: k, f: e }, splice: null, follow: true });
    const s = startOf(k);
    moveHead(s);
    void attempt(ipc.play(Math.max(0, s - 900), s + f.ms + 1200 + (f.kind === "pause" ? 600 : 0)));
  };
  const apply = () => {
    const list = (finds ?? []).filter((_, i) => on.has(i));
    edit(`Tidy ${count(list.length, "place")}`, (d) => tidy(d, p.tape, list, opt.pauseTo));
    say({
      kind: "done",
      text: `${count(list.length, "place")} tidied, ${span(saved)} shorter.`,
      hint: "Ctrl+Z brings everything back.",
    });
    set({ sel: null, panel: "check" });
  };
  latest.current = on.size ? apply : null;
  const rule = (x: Partial<typeof opt>) => {
    changeSettings({ tidy: { ...opt, ...x } });
    set({ finds: null });
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="px-4 pt-4 pb-2">
        <Seg
          label="Tidy"
          value={show}
          onChange={setShow}
          options={[
            { value: "list", label: `Found${finds ? ` ${finds.length}` : ""}` },
            { value: "rules", label: "What to look for" },
          ]}
        />
      </div>
      {show === "rules" ? (
        <div className="grid gap-4 overflow-y-auto px-4 pb-4">
          <div>
            <Fader
              label="Pauses over"
              value={opt.pauseOver}
              min={500}
              max={4000}
              step={100}
              zero={1200}
              show={span}
              onChange={(v) => rule({ pauseOver: v })}
            />
            <Fader
              label="Shorten to"
              value={opt.pauseTo}
              min={100}
              max={1500}
              step={50}
              zero={600}
              show={span}
              onChange={(v) => rule({ pauseTo: v })}
            />
          </div>
          <Field label="Your own filler words">
            {(id) => (
              <Input
                id={id}
                value={opt.extra}
                placeholder="at the end of the day, honestly"
                onChange={(e) => rule({ extra: e.target.value })}
                maxLength={500}
              />
            )}
          </Field>
          <p className="text-ink-2">
            Separate them with commas. Um, uh and er are always found, in the way the language of the
            recording writes them.
          </p>
        </div>
      ) : finds && !finds.length ? (
        <Empty title="Nothing left to tidy">
          {p.takes.some((t) => t.transcribed)
            ? "No filler words, repeats or long pauses were found. You can change what counts under \u201cWhat to look for\u201d."
            : "Filler words can be found once the recording has been transcribed."}
        </Empty>
      ) : (
        <>
          <div ref={box} className="min-h-0 flex-1 overflow-y-auto px-2">
            <div className="relative" style={{ height: v.getTotalSize() }}>
              {v.getVirtualItems().map((row) => {
                const r = rows[row.index];
                if (!r) return null;
                return (
                  <div
                    key={row.key}
                    className="absolute inset-x-0"
                    style={{ top: row.start, height: row.size }}
                  >
                    {"head" in r ? (
                      <div className="flex h-full items-end gap-1 px-2 pb-1.5">
                        <div className="min-w-0 flex-1">
                          <Check
                            checked={r.list.every((i) => on.has(i))}
                            mixed={r.list.some((i) => on.has(i)) && !r.list.every((i) => on.has(i))}
                            onChange={(yes) => flip(r.list, yes)}
                          >
                            <span className="font-[650]">{r.head.title}</span>{" "}
                            <span className="tnum text-ink-2">{r.list.length}</span>
                          </Check>
                          {r.head.about && (
                            <div className="truncate pl-[26px] text-sm text-ink-2">{r.head.about}</div>
                          )}
                        </div>
                        <IconBtn
                          small
                          icon={shut.has(r.head.kind) ? "right" : "down"}
                          label={shut.has(r.head.kind) ? "Show" : "Hide"}
                          onClick={() =>
                            setShut((s) => {
                              const n = new Set(s);
                              n.has(r.head.kind) ? n.delete(r.head.kind) : n.add(r.head.kind);
                              return n;
                            })
                          }
                        />
                      </div>
                    ) : (
                      <Line
                        f={r.f}
                        on={on.has(r.i)}
                        at={startOf(p.tape.at[r.f.a] ?? 0)}
                        flip={(yes) => flip([r.i], yes)}
                        hear={() => listenTo(r.f)}
                      />
                    )}
                  </div>
                );
              })}
            </div>
          </div>
          <div className="flex items-center justify-between gap-3 border-t border-line p-3">
            <span className="tnum text-ink-2">
              {on.size ? `${span(saved)} shorter` : finds ? "Nothing ticked" : "Looking\u2026"}
            </span>
            <Btn kind="main" icon="cut" disabled={!on.size} onClick={apply}>
              Apply {on.size || ""}
              {on.size > 0 && (
                <span aria-hidden="true" className="text-sm font-[450] opacity-75">
                  Ctrl+Enter
                </span>
              )}
            </Btn>
          </div>
        </>
      )}
    </div>
  );
}

function Line({
  f,
  on,
  at,
  flip,
  hear,
}: {
  f: Find;
  on: boolean;
  at: number;
  flip: (v: boolean) => void;
  hear: () => void;
}) {
  const text = f.kind === "sound" ? `sound, ${span(f.ms)}` : f.text;
  return (
    <div className="flex h-8 items-center gap-2 rounded-md px-2 hover:bg-bench-2">
      <Check label={`Apply: ${text}`} checked={on} onChange={flip} />
      <button
        type="button"
        onClick={hear}
        title="Hear it in place"
        className="flex h-full min-w-0 flex-1 items-center gap-2 text-left"
      >
        <span className="tnum w-11 shrink-0 text-right text-ink-2">{clock(at)}</span>
        <span className="min-w-0 flex-1 truncate" title={text}>
          {text}
        </span>
        {f.kind === "pause" && (
          <span className="tnum shrink-0 text-sm text-ink-2">
            {"\u2212"}
            {span(f.ms)}
          </span>
        )}
        <Icon2 name="play" />
      </button>
    </div>
  );
}
