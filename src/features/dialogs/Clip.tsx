// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useEffect, useMemo, useRef, useState } from "react";
import { Btn, Check, Field, Input, Modal, Seg } from "@/components/ui";
import { range, startOf } from "@/lib/actions";
import { span } from "@/lib/format";
import { asError, type ClipOptions, ipc } from "@/lib/ipc";
import { attempt, get, head, type Project, set, useApp, watchHead } from "@/lib/store";

const RATIO = { square: "1 / 1", tall: "9 / 16", wide: "16 / 9" } as const;

export function ClipDialog() {
  const p = useApp((s) => s.project) as Project;
  const [from, to] = useMemo(() => {
    const r = range();
    const t = get().timing;
    if (!r) return [0, 0];
    let end = 0;
    for (let k = r[0]; k < r[1]; k++) end = Math.max(end, t.words[(p.tape.ids[k] as number) * 2 + 1] ?? 0);
    return [Math.max(0, startOf(r[0]) - 120), Math.min(t.length, end + 250)];
  }, [p]);
  const [o, setO] = useState<ClipOptions>({
    fromMs: from,
    toMs: to,
    size: "square",
    look: "cream",
    title: p.doc.notes.title || p.row.name,
    show: p.doc.notes.show,
    captions: true,
  });
  const [url, setUrl] = useState("");
  const [bad, setBad] = useState("");
  const [busy, setBusy] = useState(false);
  const playing = useApp((s) => s.playing);
  const drawing = useRef(false);
  const latest = useRef({ o, at: Math.min(1500, (to - from) / 2) });
  latest.current.o = o;
  const draw = async () => {
    if (drawing.current) return;
    drawing.current = true;
    try {
      const { o, at } = latest.current;
      const b = await ipc.previewClip(p.row.id, o, Math.round(at));
      const u = URL.createObjectURL(new Blob([b], { type: "image/png" }));
      setUrl((old) => {
        if (old) URL.revokeObjectURL(old);
        return u;
      });
      setBad("");
      drawing.current = false;
      if (latest.current.o !== o || Math.abs(latest.current.at - at) > 60) void draw();
    } catch (e) {
      const x = asError(e);
      setBad(`${x.message} ${x.hint}`);
      drawing.current = false;
    }
  };
  // biome-ignore lint/correctness/useExhaustiveDependencies: redraw on every change
  useEffect(() => void draw(), [o]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: follows the sound
  useEffect(
    () =>
      watchHead(() => {
        if (!get().playing || head.ms < from || head.ms > to) return;
        latest.current.at = head.ms - from;
        void draw();
      }),
    [from, to],
  );
  const put = (x: Partial<ClipOptions>) => setO((q) => ({ ...q, ...x }));
  const close = () => {
    void ipc.pause();
    set({ dialog: null });
  };
  return (
    <Modal
      open
      onClose={close}
      width={720}
      title="Audiogram clip"
      about={`A video of the selected words, ${span(to - from)} long.`}
      foot={
        <>
          <Btn
            icon={playing ? "pause" : "play"}
            className="mr-auto"
            disabled={!!bad}
            onClick={() => (playing ? ipc.pause() : attempt(ipc.play(from, to)))}
          >
            {playing ? "Pause" : "Play it here"}
          </Btn>
          <Btn kind="quiet" onClick={close}>
            Cancel
          </Btn>
          <Btn
            kind="main"
            icon="film"
            busy={busy}
            disabled={!!bad}
            onClick={async () => {
              setBusy(true);
              const ok = await attempt(ipc.exportClip(p.row.id, o));
              setBusy(false);
              if (ok) close();
            }}
          >
            Export the video
          </Btn>
        </>
      }
    >
      <div className="grid grid-cols-[320px_1fr] gap-5">
        <div className="grid h-[340px] place-items-center bg-bench-2">
          {bad ? (
            <p role="alert" className="p-5 text-center">
              {bad}
            </p>
          ) : (
            url && (
              <img
                src={url}
                alt="Preview of the clip"
                className="max-h-[320px] max-w-[300px]"
                style={{ aspectRatio: RATIO[o.size] }}
              />
            )
          )}
        </div>
        <div className="grid content-start gap-4">
          <Seg
            label="Shape"
            value={o.size}
            onChange={(v) => put({ size: v })}
            options={[
              { value: "square", label: "Square" },
              { value: "tall", label: "Tall" },
              { value: "wide", label: "Wide" },
            ]}
          />
          <Seg
            label="Look"
            value={o.look}
            onChange={(v) => put({ look: v })}
            options={[
              { value: "cream", label: "Cream" },
              { value: "oxide", label: "Oxide" },
              { value: "steel", label: "Steel" },
            ]}
          />
          <Field label="Title">
            {(id) => (
              <Input
                id={id}
                value={o.title}
                maxLength={120}
                onChange={(e) => put({ title: e.target.value })}
              />
            )}
          </Field>
          <Field label="Show">
            {(id) => (
              <Input id={id} value={o.show} maxLength={80} onChange={(e) => put({ show: e.target.value })} />
            )}
          </Field>
          <Check checked={o.captions} onChange={(v) => put({ captions: v })}>
            Captions, lit word by word
          </Check>
          <p className="text-ink-2">Up to 3 minutes. Saved as MP4 at 30 frames a second.</p>
        </div>
      </div>
    </Modal>
  );
}
