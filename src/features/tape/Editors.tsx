// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { Popover } from "@base-ui/react/popover";
import { type ReactNode, useState } from "react";
import { Btn, Fader, Input } from "@/components/ui";
import { startOf } from "@/lib/actions";
import { setEdges, setPause, setText } from "@/lib/doc";
import { span } from "@/lib/format";
import { ipc } from "@/lib/ipc";
import { attempt, edit, get, useApp } from "@/lib/store";

function Over({
  k,
  onClose,
  title,
  children,
}: {
  k: number;
  onClose: () => void;
  title: string;
  children: ReactNode;
}) {
  return (
    <Popover.Root open onOpenChange={(o) => !o && onClose()}>
      <Popover.Portal>
        <Popover.Positioner anchor={() => document.getElementById(`w${k}`)} sideOffset={6} className="z-30">
          <Popover.Popup className="rise w-80 rounded-lg bg-tray p-4 text-ink shadow-lift outline-none">
            <Popover.Title className="mb-2 font-[650]">{title}</Popover.Title>
            {children}
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** Corrects the spelling, or where the word begins and ends in the sound. */
export function WordEditor({ k, onClose }: { k: number; onClose: () => void }) {
  const p = useApp((s) => s.project);
  const w = p?.tape.ids[k] ?? -1;
  const word = p?.words[w];
  const [text, setTextNow] = useState(p?.doc.text[w] ?? word?.t ?? "");
  if (!p || !word) return null;
  const [a, b] = p.doc.edges[w] ?? [0, 0];
  const nudge = (s: number, e: number) =>
    edit("Move the word's edges", (d) => setEdges(d, w, s, e), `edge${w}`);
  const hear = () => {
    const s = startOf(k);
    void attempt(ipc.play(Math.max(0, s - 700), s + (word.e - word.s) + 700));
  };
  const keep = () => {
    if (text.trim() !== (p.doc.text[w] ?? word.t))
      edit("Correct a word", (d) => setText(d, w, text.trim() === word.t ? null : text.trim()));
  };
  const ms = (x: number) => (x === 0 ? "0 ms" : `${x > 0 ? "+" : "\u2212"}${Math.abs(x)} ms`);
  return (
    <Over
      k={k}
      title="Correct this word"
      onClose={() => {
        keep();
        onClose();
      }}
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          keep();
          onClose();
        }}
      >
        <Input
          aria-label="Word"
          data-first
          autoFocus
          value={text}
          maxLength={200}
          onChange={(e) => setTextNow(e.target.value)}
          onFocus={(e) => e.target.select()}
        />
        <p className="mt-1.5 mb-3 text-sm text-ink-2">Changes the transcript, not the sound.</p>
        <div className="border-t border-line pt-2">
          <Fader
            label="Starts"
            value={a}
            min={-300}
            max={300}
            step={5}
            zero={0}
            show={ms}
            onChange={(v) => nudge(v, b)}
            onDone={hear}
          />
          <Fader
            label="Ends"
            value={b}
            min={-300}
            max={300}
            step={5}
            zero={0}
            show={ms}
            onChange={(v) => nudge(a, v)}
            onDone={hear}
          />
          <p className="mt-1 text-sm text-ink-2">Move these if a cut leaves some of the word behind.</p>
        </div>
        <div className="mt-3 flex justify-between">
          <Btn
            small
            type="button"
            icon="play"
            onClick={hear}
            disabled={!!p.tape.cut[k] || get().timing.length === 0}
          >
            Hear it
          </Btn>
          <Btn small kind="main" type="submit">
            Done
          </Btn>
        </div>
      </form>
    </Over>
  );
}

export function PauseEditor({ k, onClose }: { k: number; onClose: () => void }) {
  const p = useApp((s) => s.project);
  const timing = useApp((s) => s.timing);
  if (!p) return null;
  const w = p.tape.ids[k] as number;
  let n = k + 1;
  while (n < p.tape.ids.length && p.tape.cut[n]) n++;
  const v = p.tape.ids[n];
  const now = v === undefined ? 0 : Math.max(0, (timing.words[v * 2] ?? 0) - (timing.words[w * 2 + 1] ?? 0));
  const own = p.doc.pauses[w];
  const to = (ms: number | null) => edit("Change a pause", (d) => setPause(d, w, ms), `pause${w}`);
  const hear = () =>
    setTimeout(() => {
      const e = get().timing.words[w * 2 + 1] ?? 0;
      void attempt(ipc.play(Math.max(0, e - 1200), e + (own ?? now) + 1200));
    }, 120);
  if (v === undefined)
    return (
      <Over k={k} title="The last word" onClose={onClose}>
        <p className="text-ink-2">
          There is no word after this one. The space at the end is set in the Music panel.
        </p>
      </Over>
    );
  return (
    <Over k={k} title="Pause after this word" onClose={onClose}>
      <Fader
        label="Length"
        value={Math.min(own ?? now, 4000)}
        min={0}
        max={4000}
        step={50}
        show={span}
        onChange={to}
        onDone={hear}
      />
      <p className="mt-1 text-sm text-ink-2">Longer pauses are filled with the sound of the same room.</p>
      <div className="mt-3 flex justify-between">
        <Btn small icon="play" onClick={hear}>
          Hear it
        </Btn>
        <Btn
          small
          kind="quiet"
          disabled={own === undefined}
          onClick={() => {
            to(null);
            onClose();
          }}
        >
          As recorded
        </Btn>
      </div>
    </Over>
  );
}
