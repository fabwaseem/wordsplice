// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useEffect, useRef, useState } from "react";
import { MenuButton } from "@/components/menu";
import { Btn, Fader, IconBtn, Input, Row, Switch } from "@/components/ui";
import { patchVoice, speakers } from "@/lib/doc";
import { db, span } from "@/lib/format";
import { type Clean, ipc, type Voice } from "@/lib/ipc";
import { edit, type Project, useApp } from "@/lib/store";

const BASE: Clean = {
  on: true,
  denoise: 0,
  lowCut: 80,
  body: 0,
  mud: 0,
  presence: 0,
  air: 0,
  compress: 30,
  deEss: 0,
  matchLevel: true,
  ride: 0,
};
const PRESETS: { name: string; about: string; clean: Clean }[] = [
  { name: "Natural", about: "Even, no rumble", clean: BASE },
  {
    name: "Radio",
    about: "Close and warm",
    clean: { ...BASE, body: 2.5, mud: -2.5, presence: 2.5, air: 1.5, compress: 60, deEss: 30 },
  },
  {
    name: "Noisy room",
    about: "Fans, hum and hiss",
    clean: { ...BASE, denoise: 65, lowCut: 100, mud: -2, presence: 1.5, compress: 40, deEss: 20, ride: 40 },
  },
  {
    name: "Phone or video call",
    about: "Thin and uneven",
    clean: {
      ...BASE,
      denoise: 45,
      lowCut: 100,
      body: 3,
      mud: -1,
      presence: 1,
      compress: 55,
      deEss: 35,
      ride: 60,
    },
  },
];

export function VoicesPanel() {
  const p = useApp((s) => s.project) as Project;
  const sel = useApp((s) => s.sel);
  const spoken = sel ? p.doc.voices[p.who[p.tape.ids[sel.f] as number] ?? 0]?.id : undefined;
  const [id, setId] = useState<string | null>(null);
  // Choosing words chooses their speaker.
  useEffect(() => {
    if (spoken) setId(spoken);
  }, [spoken]);
  const v = p.doc.voices.find((x) => x.id === id) ?? p.doc.voices[0];
  if (!v) return <p className="p-4 text-ink-2">Voices appear here when you import or record something.</p>;
  const said = new Map<number, number>();
  for (let k = 0; k < p.tape.ids.length; k++) {
    const w = p.tape.ids[k] as number;
    const x = p.words[w];
    if (x && !p.tape.cut[k]) said.set(p.who[w] ?? 0, (said.get(p.who[w] ?? 0) ?? 0) + x.e - x.s);
  }
  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
      <ul className="grid gap-px p-2" aria-label="Voices">
        {p.doc.voices.map((x, i) => (
          <li
            key={x.id}
            className={`flex items-center gap-1 rounded-md pr-1 ${x.id === v.id ? "bg-bench-2" : ""}`}
          >
            <button
              type="button"
              aria-pressed={x.id === v.id}
              onClick={() => setId(x.id)}
              className="flex h-9 min-w-0 flex-1 items-center gap-2 rounded-md pl-2 text-left"
            >
              <span className="h-5 w-2 shrink-0" style={{ background: `var(--v${x.colour % 6})` }} />
              <span className="min-w-0 flex-1 truncate font-[560]">{x.name}</span>
              <span className="tnum text-sm text-ink-2">{span(said.get(i) ?? 0)}</span>
            </button>
            <Toggle
              on={x.mute}
              label={`Mute ${x.name}`}
              text="Mute"
              onClick={() =>
                edit(x.mute ? `Unmute ${x.name}` : `Mute ${x.name}`, (d) =>
                  patchVoice(d, x.id, { mute: !x.mute }),
                )
              }
            />
            <Toggle
              on={x.solo}
              label={`Solo ${x.name}`}
              text="Solo"
              onClick={() => edit(`Solo ${x.name}`, (d) => patchVoice(d, x.id, { solo: !x.solo }))}
            />
          </li>
        ))}
      </ul>
      <VoiceSound key={v.id} v={v} p={p} />
    </div>
  );
}

const Toggle = ({
  on,
  label,
  text,
  onClick,
}: {
  on: boolean;
  label: string;
  text: string;
  onClick: () => void;
}) => (
  <button
    type="button"
    aria-label={label}
    aria-pressed={on}
    onClick={onClick}
    className={`h-6 rounded-md px-1.5 text-sm ${on ? "bg-steel font-[600] text-steel-ink" : "text-ink-2 hover:bg-line"}`}
  >
    {text}
  </button>
);

function VoiceSound({ v, p }: { v: Voice; p: Project }) {
  const c = v.clean;
  const put = (x: Partial<Clean>) =>
    edit(
      `Change ${v.name}'s sound`,
      (d) => patchVoice(d, v.id, { clean: { ...c, ...x } }),
      `clean${v.id}${Object.keys(x)[0]}`,
    );
  const same = (x: Clean) => (Object.keys(x) as (keyof Clean)[]).every((k) => k === "on" || x[k] === c[k]);
  const hz = (x: number) => (x ? `${x} Hz` : "off");
  const pc = (x: number) => (x ? `${Math.round(x)}%` : "off");
  const used = speakers(p.doc, p.takes, p.words).includes(p.doc.voices.indexOf(v));
  return (
    <div className="grid gap-4 border-t border-line p-4">
      <div className="flex items-center gap-2">
        <Input
          aria-label="Name of this voice"
          value={v.name}
          maxLength={60}
          onChange={(e) =>
            edit("Rename a voice", (d) => patchVoice(d, v.id, { name: e.target.value }), `name${v.id}`)
          }
        />
        <MenuButton
          trigger={<IconBtn icon="more" label="More for this voice" />}
          entries={() => [
            {
              label: "Colour",
              sub: ["Blue", "Green", "Plum", "Ochre", "Teal", "Rose"].map((n, i) => ({
                label: n,
                ticked: v.colour % 6 === i,
                run: () => edit("Change a colour", (d) => patchVoice(d, v.id, { colour: i })),
              })),
            },
            {
              label: "Use this sound for every voice",
              off: p.doc.voices.length < 2,
              run: () =>
                edit("Use one sound for all", (d) => ({
                  ...d,
                  voices: d.voices.map((x) => ({ ...x, clean: c })),
                })),
            },
            "-",
            {
              label: "Add another voice",
              icon: "add",
              run: () =>
                edit("Add a voice", (d) => ({
                  ...d,
                  voices: [
                    ...d.voices,
                    {
                      ...v,
                      id: crypto.randomUUID().replaceAll("-", ""),
                      name: `Speaker ${d.voices.length + 1}`,
                      colour: d.voices.length % 6,
                      mute: false,
                      solo: false,
                    },
                  ],
                })),
            },
            {
              label: "Remove this voice",
              danger: true,
              off: used || p.doc.voices.length < 2,
              run: () =>
                edit("Remove a voice", (d) => ({ ...d, voices: d.voices.filter((x) => x.id !== v.id) })),
            },
          ]}
        />
      </div>
      <div>
        <div className="mb-1.5 flex items-center justify-between">
          <h3 className="font-[650]">Clean-up</h3>
          <Switch label="Clean-up" checked={c.on} onChange={(on) => put({ on })} />
        </div>
        <div className="grid grid-cols-2 gap-1.5">
          {PRESETS.map((x) => (
            <button
              key={x.name}
              type="button"
              disabled={!c.on}
              aria-pressed={same(x.clean)}
              onClick={() => put({ ...x.clean, on: true })}
              className={`rounded-md px-2.5 py-1.5 text-left disabled:opacity-45 ${same(x.clean) ? "bg-steel text-steel-ink" : "bg-bench-2 hover:bg-line"}`}
            >
              <span className="block font-[560]">{x.name}</span>
              <span className={`block text-sm ${same(x.clean) ? "" : "text-ink-2"}`}>{x.about}</span>
            </button>
          ))}
        </div>
      </div>
      <div>
        <Fader
          label="Volume"
          value={v.gain}
          min={-18}
          max={18}
          step={0.5}
          zero={0}
          show={db}
          onChange={(gain) => edit("Change a volume", (d) => patchVoice(d, v.id, { gain }), `gain${v.id}`)}
        />
        <Fader
          label="Less noise"
          value={c.denoise}
          min={0}
          max={100}
          zero={0}
          show={pc}
          disabled={!c.on}
          onChange={(x) => put({ denoise: x })}
        />
        <Fader
          label="Even out"
          value={c.compress}
          min={0}
          max={100}
          zero={30}
          show={pc}
          disabled={!c.on}
          onChange={(x) => put({ compress: x })}
        />
        <Fader
          label="Softer s"
          value={c.deEss}
          min={0}
          max={100}
          zero={0}
          show={pc}
          disabled={!c.on}
          onChange={(x) => put({ deEss: x })}
        />
        <Fader
          label="Follow distance"
          value={c.ride}
          min={0}
          max={100}
          zero={0}
          show={pc}
          disabled={!c.on}
          onChange={(x) => put({ ride: x })}
        />
        <Row label="Same level as the others">
          <Switch
            label="Same level as the others"
            checked={c.matchLevel}
            disabled={!c.on}
            onChange={(x) => put({ matchLevel: x })}
          />
        </Row>
      </div>
      <div>
        <h3 className="mb-1 font-[650]">Equaliser</h3>
        <Curve clean={c} />
        <Fader
          label="Cut rumble"
          value={c.lowCut}
          min={0}
          max={200}
          step={5}
          zero={80}
          show={hz}
          disabled={!c.on}
          onChange={(x) => put({ lowCut: x })}
        />
        <Fader
          label="Body"
          value={c.body}
          min={-12}
          max={12}
          step={0.5}
          zero={0}
          show={db}
          disabled={!c.on}
          onChange={(x) => put({ body: x })}
        />
        <Fader
          label="Mud"
          value={c.mud}
          min={-12}
          max={12}
          step={0.5}
          zero={0}
          show={db}
          disabled={!c.on}
          onChange={(x) => put({ mud: x })}
        />
        <Fader
          label="Presence"
          value={c.presence}
          min={-12}
          max={12}
          step={0.5}
          zero={0}
          show={db}
          disabled={!c.on}
          onChange={(x) => put({ presence: x })}
        />
        <Fader
          label="Air"
          value={c.air}
          min={-12}
          max={12}
          step={0.5}
          zero={0}
          show={db}
          disabled={!c.on}
          onChange={(x) => put({ air: x })}
        />
      </div>
      <Btn small kind="quiet" className="justify-self-start" onClick={() => put({ ...BASE })}>
        Back to the usual settings
      </Btn>
    </div>
  );
}

const HZ = Array.from({ length: 90 }, (_, i) => 40 * (16_000 / 40) ** (i / 89));
/** The real response of the filters, worked out by the sound engine. */
function Curve({ clean }: { clean: Clean }) {
  const [y, setY] = useState<number[]>([]);
  const last = useRef(0);
  useEffect(() => {
    const n = ++last.current;
    ipc.eqCurve(clean, HZ).then(
      (r) => n === last.current && setY(r),
      () => {},
    );
  }, [clean]);
  const [w, h] = [306, 84];
  const yOf = (x: number) => h / 2 - (Math.max(-18, Math.min(14, x)) / 16) * (h / 2 - 4);
  const xOf = (hz: number) => (Math.log(hz / 40) / Math.log(400)) * w;
  return (
    <svg
      viewBox={`0 0 ${w} ${h + 14}`}
      className={`mb-1 w-full ${clean.on ? "" : "opacity-45"}`}
      role="img"
      aria-label="Frequency response of this voice's equaliser"
    >
      <rect width={w} height={h} fill="var(--field)" stroke="var(--line)" />
      {[100, 1000, 10_000].map((f) => (
        <g key={f}>
          <line x1={xOf(f)} x2={xOf(f)} y1={0} y2={h} stroke="var(--line)" />
          <text x={xOf(f)} y={h + 11} fontSize="11" fill="var(--ink-2)" textAnchor="middle">
            {f < 1000 ? f : `${f / 1000}k`}
          </text>
        </g>
      ))}
      <line x1={0} x2={w} y1={h / 2} y2={h / 2} stroke="var(--line)" />
      {y.length > 0 && (
        <polyline
          fill="none"
          stroke="var(--oxide)"
          strokeWidth="2"
          points={y.map((d, i) => `${xOf(HZ[i] as number).toFixed(1)},${yOf(d).toFixed(1)}`).join(" ")}
        />
      )}
    </svg>
  );
}
