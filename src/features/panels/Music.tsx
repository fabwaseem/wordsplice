// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useEffect, useRef } from "react";
import { Btn, Fader, IconBtn, Input, Row, Select, Switch } from "@/components/ui";
import { range, seek } from "@/lib/actions";
import { newId, patchClip } from "@/lib/doc";
import { clock, db, span } from "@/lib/format";
import type { Clip } from "@/lib/ipc";
import { edit, get, head, type Project, set, useApp } from "@/lib/store";
import { Empty } from "./Check";

export function MusicPanel() {
  const p = useApp((s) => s.project) as Project;
  const timing = useApp((s) => s.timing);
  const chosen = useApp((s) => s.clip);
  const add = (
    <Btn
      icon="add"
      onClick={() => {
        set({ dialog: "import", dropped: null, importMusic: true });
      }}
    >
      Add music or a sound
    </Btn>
  );
  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
      {!p.doc.music.length ? (
        <Empty title="No music yet" action={add}>
          Add an opening, a bed or a jingle. It turns itself down whenever somebody speaks, and moves along
          when you cut words.
        </Empty>
      ) : (
        <>
          <div className="grid gap-px p-2">
            {p.doc.music.map((c, i) => (
              <Piece key={c.id} c={c} at={timing.clips[i] ?? 0} open={c.id === chosen} p={p} />
            ))}
          </div>
          <div className="px-4">{add}</div>
        </>
      )}
      <div className="mt-4 border-t border-line p-4">
        <h3 className="mb-1 font-[650]">Before and after the talk</h3>
        <Fader
          label="Space before"
          value={p.doc.leadMs}
          min={0}
          max={30_000}
          step={100}
          zero={0}
          show={span}
          onChange={(v) => edit("Change the opening", (d) => ({ ...d, leadMs: v }), "lead")}
        />
        <Fader
          label="Space after"
          value={p.doc.tailMs}
          min={0}
          max={30_000}
          step={100}
          zero={0}
          show={span}
          onChange={(v) => edit("Change the ending", (d) => ({ ...d, tailMs: v }), "tail")}
        />
        <p className="mt-1 text-sm text-ink-2">Room for music to play alone.</p>
      </div>
    </div>
  );
}

function Piece({ c, at, open, p }: { c: Clip; at: number; open: boolean; p: Project }) {
  const el = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (open) el.current?.scrollIntoView({ block: "nearest" });
  }, [open]);
  const put = (x: Partial<Clip>, what = "Change the music") =>
    edit(what, (d) => patchClip(d, c.id, x), `m${c.id}${Object.keys(x)[0]}`);
  const whole = Math.floor((p.sources.find((s) => s.id === c.source)?.frames ?? 0) / 48);
  const tie = c.atEnd ? "end" : c.word === null ? "time" : "word";
  const retie = (v: "end" | "time" | "word") => {
    const t = get().timing;
    if (v === "time") return put({ word: null, atEnd: false, shiftMs: at }, "Tie the music");
    if (v === "end") {
      let end = 0;
      for (const w of t.order) end = Math.max(end, t.words[w * 2 + 1] ?? 0);
      return put({ word: null, atEnd: true, shiftMs: at - end }, "Tie the music");
    }
    // The first word that starts at or after the clip.
    const w = Array.from(t.order).find((x) => (t.words[x * 2] ?? 0) >= at) ?? t.order.at(-1);
    if (w !== undefined) put({ word: w, atEnd: false, shiftMs: at - (t.words[w * 2] ?? 0) }, "Tie the music");
  };
  const word = c.word === null ? "" : (p.doc.text[c.word] ?? p.words[c.word]?.t ?? "");
  return (
    <div ref={el} className={`rounded-md ${open ? "bg-bench-2" : ""}`}>
      <div className="flex items-center gap-1 pr-1">
        <button
          type="button"
          aria-expanded={open}
          onClick={() => {
            set({ clip: open ? null : c.id });
            if (!open) seek(at);
          }}
          className="flex h-9 min-w-0 flex-1 items-center gap-2 rounded-md pl-2 text-left hover:bg-bench-2"
        >
          <span className="tnum w-11 text-right text-ink-2">{clock(at)}</span>
          <span className={`min-w-0 flex-1 truncate font-[560] ${c.mute ? "line-through opacity-60" : ""}`}>
            {c.name}
          </span>
          <span className="tnum text-sm text-ink-2">{span(c.lenMs)}</span>
        </button>
        <IconBtn
          small
          icon="trash"
          label="Remove from the episode"
          onClick={() => {
            edit("Remove the music", (d) => ({ ...d, music: d.music.filter((x) => x.id !== c.id) }));
            set({ clip: null });
          }}
        />
      </div>
      {open && (
        <div className="px-3 pb-3">
          <Input
            aria-label="Name"
            value={c.name}
            maxLength={100}
            onChange={(e) => put({ name: e.target.value })}
            className="mb-1"
          />
          <Row label="Stays with">
            <Select
              small
              label="Stays with"
              className="w-48"
              value={tie}
              onChange={retie}
              options={[
                { value: "time", label: "Its time in the episode" },
                {
                  value: "word",
                  label: tie === "word" && word ? `The word \u201c${word}\u201d` : "The words it lies on",
                },
                { value: "end", label: "The end of the talk" },
              ]}
            />
          </Row>
          <Fader
            label="Volume"
            value={c.gain}
            min={-40}
            max={12}
            step={0.5}
            zero={-8}
            show={db}
            onChange={(v) => put({ gain: v })}
          />
          <Fader
            label="Under speech"
            value={c.duck}
            min={0}
            max={36}
            step={1}
            zero={14}
            show={(v) => (v ? `\u2212${v} dB` : "no change")}
            onChange={(v) => put({ duck: v })}
          />
          <Fader
            label="Fade in"
            value={c.fadeIn}
            min={0}
            max={Math.min(15_000, Math.max(100, c.lenMs - c.fadeOut))}
            step={100}
            show={span}
            onChange={(v) => put({ fadeIn: v })}
          />
          <Fader
            label="Fade out"
            value={c.fadeOut}
            min={0}
            max={Math.min(15_000, Math.max(100, c.lenMs - c.fadeIn))}
            step={100}
            show={span}
            onChange={(v) => put({ fadeOut: v })}
          />
          <Fader
            label="Length"
            value={c.lenMs}
            min={200}
            max={Math.max(300, whole - c.offsetMs)}
            step={100}
            show={span}
            onChange={(v) =>
              put({
                lenMs: v,
                fadeIn: Math.min(c.fadeIn, Math.floor(v / 2)),
                fadeOut: Math.min(c.fadeOut, Math.floor(v / 2)),
              })
            }
          />
          <Fader
            label="Starts at"
            value={at}
            min={0}
            max={Math.max(get().timing.length, at + 1000)}
            step={100}
            show={(v) => clock(v, true)}
            onChange={(v) => put({ shiftMs: c.shiftMs + v - at })}
          />
          <Row label="Play this piece">
            <Switch label="Play this piece" checked={!c.mute} onChange={(v) => put({ mute: !v })} />
          </Row>
          <div className="mt-1 flex flex-wrap gap-2">
            <Btn
              small
              icon="chapter"
              onClick={() => {
                const r = range();
                const w = r ? p.tape.ids[r[0]] : undefined;
                if (w !== undefined) put({ word: w, atEnd: false, shiftMs: 0 }, "Move the music");
                else put({ word: null, atEnd: false, shiftMs: Math.round(head.ms) }, "Move the music");
              }}
            >
              Move to the playhead
            </Btn>
            <Btn
              small
              icon="copy"
              onClick={() =>
                edit("Copy the music", (d) => ({
                  ...d,
                  music: [...d.music, { ...c, id: newId(), word: null, atEnd: false, shiftMs: at + c.lenMs }],
                }))
              }
            >
              Copy
            </Btn>
            {c.curve.length > 0 && (
              <Btn small kind="quiet" onClick={() => put({ curve: [] }, "Flatten the volume")}>
                Flatten the volume curve
              </Btn>
            )}
          </div>
          <p className="mt-2 text-sm text-ink-2">
            On the timeline, drag to move, drag the ends to trim, and double-click to shape the volume.
          </p>
        </div>
      )}
    </div>
  );
}
