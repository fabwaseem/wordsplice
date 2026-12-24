// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useEffect, useState } from "react";
import { Btn, Check, IconBtn, Input, Modal, Seg } from "@/components/ui";
import { range, startOf } from "@/lib/actions";
import { size } from "@/lib/format";
import { type ImportPlan, ipc, type Picked } from "@/lib/ipc";
import { attempt, get, head, open, refresh, set, useApp } from "@/lib/store";

/** File names say little: "Zoom_track-2_ANNA" becomes "ANNA". */
const guess = (name: string) =>
  name
    .replace(/[_-]+/g, " ")
    .replace(/\b(track|audio|channel|zoom|rec(ording)?|mic|final|raw|\d+)\b/gi, " ")
    .replace(/\s+/g, " ")
    .trim() || name;

interface Row extends Picked {
  label: string;
  other: string;
  split: boolean;
}

export function ImportDialog() {
  const dropped = useApp((s) => s.dropped);
  const project = useApp((s) => s.project);
  const wantsMusic = useApp((s) => s.importMusic);
  const voices = project?.doc.voices ?? [];
  const [rows, setRows] = useState<Row[]>([]);
  const [kind, setKind] = useState<"voice" | "music">(wantsMusic ? "music" : "voice");
  const [together, setTogether] = useState(true);
  const [place, setPlace] = useState<"end" | "here">("end");
  const [busy, setBusy] = useState(false);

  const add = (files: Picked[]) =>
    setRows((r) => [
      ...r,
      ...files.map((f, i) => {
        const free = voices.filter((v) => !r.some((x) => x.label === v.name));
        return {
          ...f,
          // A next episode already knows who speaks.
          label: kind === "music" ? f.name : (free[i]?.name ?? guess(f.name)),
          other: free[i + 1]?.name ?? "Guest",
          split: f.twoSided,
        };
      }),
    ]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: only new files matter
  useEffect(() => {
    if (dropped?.length) {
      add(dropped);
      set({ dropped: null });
    }
  }, [dropped]);
  const [reading, setReading] = useState(false);
  const pick = async () => {
    setReading(true);
    const f = await attempt(ipc.pickMedia());
    setReading(false);
    if (f) add(f);
  };
  const close = () => set({ dialog: null, dropped: null, importMusic: false });
  const change = (i: number, x: Partial<Row>) =>
    setRows((r) => r.map((q, k) => (k === i ? { ...q, ...x } : q)));
  const music = kind === "music";
  const go = async () => {
    setBusy(true);
    let id = get().project?.row.id;
    if (!id) {
      id = await attempt(ipc.createProject(rows[0]?.name || "New recording"));
      if (id) await open(id);
    }
    if (!id) return setBusy(false);
    const items: ImportPlan["items"] = rows.flatMap((r): ImportPlan["items"] =>
      r.split && !music
        ? [
            { token: r.token, name: r.label, side: 0 },
            { token: r.token, name: r.other, side: 1 },
          ]
        : [{ token: r.token, name: r.label, side: null }],
    );
    const r = range();
    const p = get().project;
    const after = place === "here" && r && p ? (p.tape.ids[r[1] - 1] ?? null) : null;
    const atMs = Math.round(r && music ? startOf(r[0]) : head.ms);
    const ok = await attempt(
      ipc
        .importMedia(id, {
          items,
          together: together || rows.length < 2,
          music,
          after: music ? null : after,
          atMs,
        })
        .then(() => true),
    );
    setBusy(false);
    if (ok) {
      close();
      void refresh();
    }
  };
  const many = rows.length > 1 || rows.some((r) => r.split);
  return (
    <Modal
      open
      onClose={close}
      width={560}
      title={music ? "Add music" : "Import recordings"}
      about={
        music
          ? "It goes under the speech, on its own lane."
          : "Audio or video. Your files are copied and never changed."
      }
      foot={
        <>
          <Btn kind="quiet" onClick={close}>
            Cancel
          </Btn>
          <Btn
            kind="main"
            busy={busy}
            disabled={!rows.length || rows.some((r) => !r.label.trim())}
            onClick={go}
          >
            {music ? "Add to the timeline" : "Import"}
          </Btn>
        </>
      }
    >
      <div className="grid gap-4">
        <Seg
          label="What is it?"
          value={kind}
          onChange={setKind}
          options={[
            { value: "voice", label: "People talking" },
            { value: "music", label: "Music or sounds" },
          ]}
        />
        {rows.length ? (
          <ul className="grid gap-1.5">
            {rows.map((r, i) => (
              <li key={r.token} className="rounded-md bg-bench-2 p-2.5">
                <div className="flex items-center gap-2">
                  <span className="min-w-0 flex-1 truncate" title={r.name}>
                    {r.name}
                  </span>
                  <span className="tnum text-sm text-ink-2">{size(r.bytes)}</span>
                  <IconBtn
                    small
                    icon="close"
                    label={`Leave out ${r.name}`}
                    onClick={() => setRows((x) => x.filter((_, k) => k !== i))}
                  />
                </div>
                <div className={`mt-1.5 grid gap-2 ${r.split && !music ? "grid-cols-2" : ""}`}>
                  <Input
                    aria-label={
                      music ? "Name of this piece" : r.split ? "Who is on the left?" : "Who is speaking?"
                    }
                    placeholder="Who is speaking?"
                    maxLength={60}
                    value={r.label}
                    onChange={(e) => change(i, { label: e.target.value })}
                    list="voices"
                  />
                  {r.split && !music && (
                    <Input
                      aria-label="Who is on the right?"
                      maxLength={60}
                      value={r.other}
                      onChange={(e) => change(i, { other: e.target.value })}
                      list="voices"
                    />
                  )}
                </div>
                {r.twoSided && !music && (
                  <div className="mt-2">
                    <Check checked={r.split} onChange={(split) => change(i, { split })}>
                      One person on the left, another on the right
                    </Check>
                  </div>
                )}
              </li>
            ))}
          </ul>
        ) : (
          <button
            type="button"
            data-first
            disabled={reading}
            onClick={pick}
            className="grid h-28 place-items-center content-center rounded-md border-2 border-dashed border-steel-3 text-ink-2 hover:bg-bench-2 hover:text-ink"
          >
            <span className="font-[560] text-ink">
              {reading ? "Reading the files\u2026" : "Choose files"}
            </span>
            <span>or drop them anywhere on this window</span>
          </button>
        )}
        <datalist id="voices">
          {voices.map((v) => (
            <option key={v.id} value={v.name} />
          ))}
        </datalist>
        {rows.length > 0 && (
          <Btn small kind="quiet" icon="add" className="justify-self-start" onClick={pick}>
            Add more files
          </Btn>
        )}
        {!music && rows.length > 1 && many && (
          <div className="grid gap-1">
            <span className="font-[560]">How do the files belong together?</span>
            <Seg
              label="How do the files belong together?"
              value={together ? "a" : "b"}
              onChange={(v) => setTogether(v === "a")}
              options={[
                { value: "a", label: "Recorded at the same time" },
                { value: "b", label: "One after the other" },
              ]}
            />
          </div>
        )}
        {!music && !!project?.tape.ids.length && (
          <div className="grid gap-1">
            <span className="font-[560]">Where should it go?</span>
            <Seg
              label="Where should it go?"
              value={place}
              onChange={setPlace}
              options={[
                { value: "end", label: "At the end" },
                { value: "here", label: "After the selected word" },
              ]}
            />
          </div>
        )}
      </div>
    </Modal>
  );
}
