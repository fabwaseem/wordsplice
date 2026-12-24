// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useEffect, useRef, useState } from "react";
import { Btn, Check, Field, Input, Modal, Select } from "@/components/ui";
import { range } from "@/lib/actions";
import { clock } from "@/lib/format";
import { ipc, type RecordingStatus, type TrackChoice } from "@/lib/ipc";
import { attempt, changeSettings, levels, set, useApp } from "@/lib/store";

export function RecordDialog() {
  const [mics, setMics] = useState<{ id: string; name: string; default: boolean }[] | null>(null);
  const settings = useApp((s) => s.settings);
  const project = useApp((s) => s.project);
  const voices = project?.doc.voices ?? [];
  const [mic, setMic] = useState<string>("");
  const [name, setName] = useState(voices[0]?.name ?? "Me");
  const [far, setFar] = useState(false);
  const [guest, setGuest] = useState(voices[1]?.name ?? "Guest");
  const [here, setHere] = useState(false);
  const [busy, setBusy] = useState(false);
  // biome-ignore lint/correctness/useExhaustiveDependencies: asked once
  useEffect(() => {
    attempt(ipc.listMicrophones()).then((m) => {
      setMics(m ?? []);
      setMic(m?.find((x) => x.id === settings?.mic)?.id ?? m?.find((x) => x.default)?.id ?? m?.[0]?.id ?? "");
    });
  }, []);
  const close = () => set({ dialog: null });
  const go = async () => {
    if (!project) return;
    setBusy(true);
    changeSettings({ mic });
    const tracks: TrackChoice[] = [{ name, system: false, device: mic || null, side: null }];
    if (far) tracks.push({ name: guest, system: true, device: null, side: null });
    const r = range();
    const after = here && r ? (project.tape.ids[r[1] - 1] ?? null) : null;
    const ok = await attempt(ipc.startRecording({ project: project.row.id, tracks, after }).then(() => true));
    setBusy(false);
    if (ok) close();
  };
  return (
    <Modal
      open
      onClose={close}
      title="Record"
      about="Each person gets a track. The recording is saved as you speak, so a crash cannot take it."
      foot={
        <>
          <Btn kind="quiet" onClick={close}>
            Cancel
          </Btn>
          <Btn kind="main" icon="mic" busy={busy} disabled={!mics?.length || !name.trim()} onClick={go}>
            Start recording
          </Btn>
        </>
      }
    >
      {mics && !mics.length ? (
        <div className="grid justify-items-start gap-2">
          <p>No microphone was found. Connect one, or check that Windows lets desktop apps use it.</p>
          <Btn small onClick={() => void attempt(ipc.openPlace("micPrivacy"))}>
            Open microphone settings
          </Btn>
        </div>
      ) : (
        <div className="grid gap-4">
          <div className="grid grid-cols-[1fr_180px] gap-3">
            <div className="grid content-start gap-1">
              <span className="font-[560]">Microphone</span>
              <Select
                label="Microphone"
                className="w-full"
                value={mic}
                onChange={setMic}
                options={(mics ?? []).map((m) => ({ value: m.id, label: m.name }))}
              />
            </div>
            <Field label="Who is speaking?">
              {(id) => (
                <Input id={id} value={name} maxLength={60} onChange={(e) => setName(e.target.value)} />
              )}
            </Field>
          </div>
          <div className="rounded-md bg-bench-2 p-3">
            <Check checked={far} onChange={setFar}>
              Also record the sound of this computer
            </Check>
            <p className="mt-1 pl-[26px] text-sm text-ink-2">
              For a guest on a call. Tell them first: many places require it.
            </p>
            {far && (
              <div className="mt-2 pl-[26px]">
                <Input
                  aria-label="Who is on the call?"
                  value={guest}
                  maxLength={60}
                  onChange={(e) => setGuest(e.target.value)}
                />
              </div>
            )}
          </div>
          {!!project?.tape.ids.length && !!range() && (
            <Check checked={here} onChange={setHere}>
              Put it after the selected word, not at the end
            </Check>
          )}
        </div>
      )}
    </Modal>
  );
}

function Level({ track }: { track: number }) {
  const el = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let id = 0;
    let shown = 0;
    const tick = () => {
      const x = Math.max(0, (20 * Math.log10(Math.max(levels[track] ?? 0, 1e-5)) + 54) / 54);
      shown = Math.max(x, shown - 0.03);
      if (el.current) el.current.style.width = `${Math.min(100, shown * 100)}%`;
      id = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(id);
  }, [track]);
  return (
    <span className="inline-block h-2 w-24 bg-oxide-2">
      <span ref={el} className="block h-full bg-tape-ink" />
    </span>
  );
}

/** The recorder tells the time when something changes. In between, this counts on. */
function useElapsed(r: RecordingStatus | null) {
  const [ms, setMs] = useState(0);
  useEffect(() => {
    if (!r) return;
    const from = performance.now();
    const tick = () => setMs(r.elapsedMs + (r.paused ? 0 : performance.now() - from));
    tick();
    const id = setInterval(tick, 200);
    return () => clearInterval(id);
  }, [r]);
  return ms;
}

/** Stays in sight on every screen while something is being recorded. */
export function RecordingBar() {
  const r = useApp((s) => s.recording);
  const tracks = useApp((s) => s.tracks);
  const [sure, setSure] = useState(false);
  const [busy, setBusy] = useState(false);
  const elapsed = useElapsed(r);
  if (!r) return null;
  const trouble = Object.values(tracks).find((t) => t.message)?.message;
  return (
    <section
      aria-label="Recording"
      className="flex min-h-12 shrink-0 flex-wrap items-center gap-x-4 gap-y-1 bg-oxide px-4 py-1.5 text-tape-ink"
    >
      <span className="flex items-center gap-2 font-[650]">
        <span className={`h-3 w-3 rounded-full ${r.paused ? "border-2 border-tape-ink" : "bg-[#ff5a45]"}`} />
        {r.paused ? "Paused" : "Recording"}
      </span>
      <span className="tnum text-xl font-[600]" role="timer">
        {clock(elapsed)}
      </span>
      {r.tracks.map((t, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: tracks do not move
        <span key={i} className="flex items-center gap-2">
          <span className="max-w-32 truncate">{t}</span>
          <Level track={i} />
        </span>
      ))}
      {trouble && (
        <span role="alert" className="min-w-0 truncate">
          {trouble}
        </span>
      )}
      <span className="flex-1" />
      <Btn small kind="main" className="!bg-oxide-2" onClick={() => setSure(true)}>
        Discard
      </Btn>
      <Btn small icon={r.paused ? "mic" : "pause"} onClick={() => void attempt(ipc.setPaused(!r.paused))}>
        {r.paused ? "Go on" : "Pause"}
      </Btn>
      <Btn
        small
        icon="stop"
        busy={busy}
        onClick={async () => {
          setBusy(true);
          await attempt(ipc.stopRecording());
          setBusy(false);
        }}
      >
        Stop and keep
      </Btn>
      <Modal
        open={sure}
        onClose={() => setSure(false)}
        width={420}
        title="Discard this recording?"
        about={`${clock(elapsed)} will be deleted. This cannot be undone.`}
        foot={
          <>
            <Btn kind="quiet" onClick={() => setSure(false)}>
              Keep recording
            </Btn>
            <Btn
              kind="danger"
              onClick={() => {
                setSure(false);
                void attempt(ipc.discardRecording());
              }}
            >
              Discard it
            </Btn>
          </>
        }
      />
    </section>
  );
}
