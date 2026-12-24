// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useState } from "react";
import { Btn, Check, Modal, Seg, Select } from "@/components/ui";
import { begin, needsEar } from "@/lib/check";
import { clock, count, signed, size } from "@/lib/format";
import { type Format, ipc, type TextKind } from "@/lib/ipc";
import { attempt, changeSettings, type Project, set, useApp } from "@/lib/store";

const FORMATS: { value: Format; label: string; hint: string; kbps: number | null }[] = [
  { value: "mp3", label: "MP3", hint: "Plays everywhere. The usual choice for podcasts.", kbps: null },
  { value: "m4a", label: "M4A (AAC)", hint: "Smaller than MP3 at the same quality.", kbps: null },
  { value: "wav16", label: "WAV, 16-bit", hint: "Uncompressed, for hosts that ask for it.", kbps: 1536 },
  { value: "wav24", label: "WAV, 24-bit", hint: "For more work in another program.", kbps: 2304 },
  { value: "flac", label: "FLAC", hint: "Lossless and smaller than WAV.", kbps: 900 },
];
const TEXTS: { kind: TextKind; label: string }[] = [
  { kind: "notes", label: "Show notes" },
  { kind: "text", label: "Transcript" },
  { kind: "markdown", label: "Transcript, Markdown" },
  { kind: "srt", label: "Subtitles, SRT" },
  { kind: "vtt", label: "Subtitles, WebVTT" },
  { kind: "chapters", label: "Chapter list" },
  { kind: "chaptersJson", label: "Chapters for podcast apps, JSON" },
];

export function ExportDialog() {
  const p = useApp((s) => s.project) as Project;
  const s = useApp((s) => s.settings);
  const timing = useApp((s) => s.timing);
  const loud = useApp((s) => s.loud);
  const [what, setWhat] = useState<"folder" | "audio" | "text">("folder");
  const [texts, setTexts] = useState<Set<TextKind>>(new Set(["notes", "text", "srt", "chapters"]));
  const [marks, setMarks] = useState(true);
  const [busy, setBusy] = useState(false);
  if (!s) return null;
  const close = () => set({ dialog: null });
  const f = FORMATS.find((x) => x.value === s.exportFormat) ?? (FORMATS[0] as (typeof FORMATS)[number]);
  const lossy = f.kbps === null;
  const rate = (f.kbps ?? s.exportKbps) * (s.exportMono && !lossy ? 0.5 : 1);
  const bytes = (rate * 1000 * timing.length) / 8000;
  const ask = needsEar(timing);
  const run = async (work: Promise<boolean>) => {
    setBusy(true);
    const ok = await attempt(work);
    setBusy(false);
    if (ok) close();
  };
  const audio = { format: f.value, kbps: s.exportKbps, mono: s.exportMono, chapters: marks };
  const words = p.takes.some((t) => t.transcribed);
  return (
    <Modal
      open
      onClose={close}
      width={580}
      title="Export"
      about={`${p.row.name}, ${clock(timing.length)}`}
      foot={
        what !== "text" && (
          <>
            <span className="tnum mr-auto text-ink-2">about {size(bytes)}</span>
            <Btn kind="quiet" onClick={close}>
              Cancel
            </Btn>
            <Btn
              kind="main"
              icon="export"
              busy={busy}
              disabled={!timing.length}
              onClick={() =>
                run(
                  what === "folder"
                    ? ipc.exportFolder(p.row.id, audio, words ? [...texts] : [])
                    : ipc.exportAudio(p.row.id, audio),
                )
              }
            >
              {what === "folder" ? "Export the folder" : "Export the audio"}
            </Btn>
          </>
        )
      }
    >
      <div className="grid gap-4">
        {ask.length > 0 && (
          <div className="flex items-center gap-3 rounded-md bg-pick px-3 py-2 text-pick-ink">
            <span className="flex-1">
              {count(ask.length, "join")} may be audible. Hear {ask.length === 1 ? "it" : "them"} before you
              publish.
            </span>
            <Btn
              small
              icon="ear"
              onClick={() => {
                close();
                begin();
              }}
            >
              Listen
            </Btn>
          </div>
        )}
        <Seg
          label="What to export"
          value={what}
          onChange={setWhat}
          options={[
            { value: "folder", label: "Everything, in a folder" },
            { value: "audio", label: "Audio only" },
            { value: "text", label: "Text files" },
          ]}
        />
        {what !== "text" ? (
          <>
            <div className={`grid gap-3 ${lossy ? "grid-cols-2" : ""}`}>
              <div className="grid gap-1">
                <span className="font-[560]">Format</span>
                <Select
                  label="Format"
                  value={f.value}
                  onChange={(v) => changeSettings({ exportFormat: v })}
                  options={FORMATS}
                />
              </div>
              {lossy && (
                <div className="grid gap-1">
                  <span className="font-[560]">Quality</span>
                  <Select
                    label="Quality"
                    value={String(s.exportKbps)}
                    onChange={(v) => changeSettings({ exportKbps: Number(v) })}
                    options={[
                      { value: "96", label: "96 kbps, small" },
                      { value: "128", label: "128 kbps, usual for talk" },
                      { value: "192", label: "192 kbps, with music" },
                      { value: "256", label: "256 kbps" },
                    ]}
                  />
                </div>
              )}
            </div>
            <div className="grid gap-2">
              <Check checked={s.exportMono} onChange={(v) => changeSettings({ exportMono: v })}>
                Mono, for talk without music
              </Check>
              <Check
                checked={marks && p.doc.chapters.length > 0}
                disabled={!p.doc.chapters.length}
                onChange={setMarks}
              >
                {p.doc.chapters.length
                  ? `Put ${count(p.doc.chapters.length, "chapter")} into the file`
                  : "No chapters yet"}
              </Check>
            </div>
            {what === "folder" && (
              <fieldset disabled={!words} className="border-t border-line pt-3 disabled:opacity-50">
                <legend className="sr-only">Text files</legend>
                <div className="mb-2 font-[560]">
                  {words ? "With these files next to it" : "Text files need a transcript"}
                </div>
                <div className="grid grid-cols-2 gap-2">
                  {TEXTS.map((t) => (
                    <Check
                      key={t.kind}
                      checked={texts.has(t.kind)}
                      disabled={!words}
                      onChange={(v) =>
                        setTexts((x) => {
                          const n = new Set(x);
                          v ? n.add(t.kind) : n.delete(t.kind);
                          return n;
                        })
                      }
                    >
                      {t.label}
                    </Check>
                  ))}
                </div>
              </fieldset>
            )}
            <p className="border-t border-line pt-3 text-ink-2">
              Set to {signed(p.doc.master.target, 0)} LUFS with peaks under {signed(p.doc.master.ceiling)}{" "}
              dBTP
              {loud?.loudness.integrated != null &&
              Math.abs(loud.loudness.integrated - p.doc.master.target) > 0.5
                ? `. The last measurement was ${signed(loud.loudness.integrated)} LUFS`
                : ""}
              . The finished file is measured again.
            </p>
          </>
        ) : (
          <ul className="grid gap-px">
            {TEXTS.map((t) => (
              <li
                key={t.kind}
                className="flex h-9 items-center justify-between rounded-md px-2 hover:bg-bench-2"
              >
                {t.label}
                <Btn
                  small
                  disabled={!words && t.kind !== "notes"}
                  onClick={() => void attempt(ipc.exportText(p.row.id, t.kind))}
                >
                  Save<span className="sr-only"> {t.label}</span>
                </Btn>
              </li>
            ))}
          </ul>
        )}
      </div>
    </Modal>
  );
}
