// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { Popover } from "@base-ui/react/popover";
import { useEffect, useRef } from "react";
import { buttonLook, Fader, IconBtn, Seg, Select } from "@/components/ui";
import { run, togglePlay } from "@/lib/actions";
import { clock, signed } from "@/lib/format";
import { ipc } from "@/lib/ipc";
import { edit, head, set, useApp, watchHead } from "@/lib/store";

function Clock() {
  const el = useRef<HTMLSpanElement>(null);
  useEffect(
    () =>
      watchHead(() => {
        if (el.current) el.current.textContent = clock(head.ms, true);
      }),
    [],
  );
  return (
    <span
      ref={el}
      role="timer"
      aria-label="Position"
      className="tnum w-[122px] text-[28px] leading-8 font-[600]"
    />
  );
}

/** Two steel bars that show what is playing now. */
function Meter() {
  const a = useRef<HTMLDivElement>(null);
  const b = useRef<HTMLDivElement>(null);
  useEffect(
    () =>
      watchHead(() => {
        const w = (x: number) =>
          `${Math.max(0, Math.min(100, ((20 * Math.log10(Math.max(x, 1e-5)) + 48) / 48) * 100))}%`;
        if (a.current) a.current.style.width = w(head.left);
        if (b.current) b.current.style.width = w(head.right);
      }),
    [],
  );
  return (
    <div className="grid w-28 gap-[3px] max-[1100px]:hidden" aria-hidden="true">
      {[a, b].map((r, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: left and right
        <div key={i} className="h-1.5 bg-line">
          <div ref={r} className="h-full bg-oxide" style={{ width: 0 }} />
        </div>
      ))}
    </div>
  );
}

export function Transport() {
  const playing = useApp((s) => s.playing);
  const length = useApp((s) => s.timing.length);
  const speed = useApp((s) => s.speed);
  const follow = useApp((s) => s.follow);
  return (
    <div className="flex h-[52px] shrink-0 items-center gap-3 border-t border-line bg-tray px-3">
      <div className="flex items-center gap-1">
        <IconBtn
          icon="back"
          label="Go to the start"
          keys="Ctrl+Home"
          onClick={() => run("start")}
          disabled={!length}
        />
        <button
          type="button"
          onClick={togglePlay}
          disabled={!length}
          aria-label={playing ? "Pause" : "Play"}
          title={`${playing ? "Pause" : "Play"} (Space)`}
          className={`${buttonLook("steel")} !h-9 w-14`}
        >
          <svg width="18" height="18" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
            {playing ? (
              <path d="M3.5 2.5h3.2v11H3.5zM9.3 2.5h3.2v11H9.3z" />
            ) : (
              <path d="M4 2.2v11.6L13.6 8z" />
            )}
          </svg>
        </button>
      </div>
      <div className="flex items-baseline gap-2">
        <Clock />
        <span className="tnum text-ink-2">of {clock(length)}</span>
      </div>
      <Select
        small
        label="Playing speed"
        className="w-[76px]"
        value={String(speed)}
        onChange={(v) => {
          set({ speed: Number(v) });
          void ipc.setSpeed(Number(v));
        }}
        options={["0.75", "1", "1.25", "1.5", "1.75", "2"].map((v) => ({ value: v, label: `${v}\u00d7` }))}
      />
      <Meter />
      {playing && !follow && (
        <button type="button" className={buttonLook("quiet", true)} onClick={() => set({ follow: true })}>
          Follow the playhead
        </button>
      )}
      <span className="flex-1" />
      <LoudnessView />
    </div>
  );
}

const TARGETS = [
  { value: -16, label: "\u221216 Apple, most hosts" },
  { value: -14, label: "\u221214 Spotify, YouTube" },
];

function LoudnessView() {
  const loud = useApp((s) => s.loud);
  const doc = useApp((s) => s.project?.doc);
  const busy = useApp((s) => s.jobs.some((j) => j.kind === "measure"));
  if (!doc) return null;
  const { target, ceiling } = doc.master;
  const i = loud?.loudness.integrated;
  const ok = i != null && Math.abs(i - target) <= 0.5;
  const set2 = (p: Partial<typeof doc.master>) =>
    edit("Change the loudness target", (d) => ({ ...d, master: { ...d.master, ...p } }), "master");
  return (
    <Popover.Root>
      <Popover.Trigger className={`${buttonLook("quiet")} tnum`}>
        <span className="sr-only">Loudness target and measurement</span>
        <span className={busy ? "text-ink-2" : ""}>
          {i == null ? (busy ? "Measuring\u2026" : "Loudness") : `${signed(i)} LUFS`}
          {i != null && loud?.loudness.truePeak != null && (
            <span className="ml-3 text-ink-2 max-[1100px]:hidden">
              peak {signed(loud.loudness.truePeak)} dBTP
            </span>
          )}
        </span>
        {i != null && !busy && (
          <span className={`text-sm ${ok ? "text-ok" : "text-grease"}`}>
            {ok ? "on target" : "off target"}
          </span>
        )}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner sideOffset={8} align="end" className="z-30">
          <Popover.Popup className="rise w-[360px] rounded-lg bg-tray p-4 shadow-lift outline-none">
            <Popover.Title className="text-lg font-[650]">Loudness</Popover.Title>
            <Popover.Description className="mt-1 mb-3 text-ink-2">
              Playback and every export are set to this level, then measured again.
            </Popover.Description>
            <div className="grid">
              <Seg
                label="Loudness target"
                value={target}
                onChange={(v) => set2({ target: v })}
                options={TARGETS}
              />
            </div>
            <div className="mt-2">
              <Fader
                label="Peak limit"
                value={ceiling}
                min={-3}
                max={-0.5}
                step={0.5}
                zero={-1}
                show={(v) => `${signed(v)} dBTP`}
                onChange={(v) => set2({ ceiling: v })}
              />
            </div>
            {loud && i != null && (
              <dl className="tnum mt-3 grid grid-cols-[1fr_auto] gap-y-1 border-t border-line pt-3">
                <dt>Whole programme</dt>
                <dd className="text-right">{signed(i)} LUFS</dd>
                <dt>Highest true peak</dt>
                <dd className="text-right">{signed(loud.loudness.truePeak ?? 0)} dBTP</dd>
                <dt>Loudness range</dt>
                <dd className="text-right">{signed(loud.loudness.range)} LU</dd>
                <dt>Turned {loud.gain < 0 ? "down" : "up"} by</dt>
                <dd className="text-right">{Math.abs(loud.gain).toFixed(1)} dB</dd>
              </dl>
            )}
            <p className="mt-3 text-sm text-ink-2">Measured to ITU-R BS.1770 and EBU R 128.</p>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
