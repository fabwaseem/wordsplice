// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useState } from "react";
import { Bar, Btn, IconBtn, Modal } from "@/components/ui";
import { size } from "@/lib/format";
import { ipc, type ModelRow } from "@/lib/ipc";
import { attempt, changeSettings, refreshModels, set, useApp } from "@/lib/store";

export function ModelList() {
  const models = useApp((s) => s.models);
  const down = useApp((s) => s.download);
  const [sure, setSure] = useState<ModelRow | null>(null);
  return (
    <div className="grid gap-1">
      {(models ?? []).map((m) => {
        const busy = down?.model === m.id;
        return (
          <div key={m.id} className={`rounded-md px-3 py-2.5 ${m.active ? "bg-bench-2" : ""}`}>
            <div className="flex items-center gap-3">
              <div className="min-w-0 flex-1">
                <div className="font-[600]">
                  {m.name}
                  {m.active && <span className="ml-2 text-sm font-[450] text-ok">in use</span>}
                </div>
                <div className="text-ink-2">{m.about}</div>
              </div>
              <span className="tnum text-ink-2">{size(m.bytes)}</span>
              {busy ? (
                <Btn small onClick={() => void attempt(ipc.cancelDownload())}>
                  Stop
                </Btn>
              ) : m.installed ? (
                <>
                  {!m.active && (
                    <Btn
                      small
                      onClick={() => {
                        changeSettings({ model: m.id });
                        setTimeout(refreshModels, 150);
                      }}
                    >
                      Use this
                    </Btn>
                  )}
                  <IconBtn small icon="trash" label={`Delete ${m.name}`} onClick={() => setSure(m)} />
                </>
              ) : (
                <Btn small disabled={!!down} onClick={() => void attempt(ipc.downloadModel(m.id))}>
                  {m.partial > 0 ? "Go on" : "Download"}
                </Btn>
              )}
            </div>
            {busy && down && (
              <div className="mt-2 flex items-center gap-3">
                <Bar label={`Downloading ${m.name}`} value={down.total ? down.done / down.total : null} />
                <span className="tnum shrink-0 text-sm text-ink-2">
                  {size(down.done)} of {size(down.total)}
                </span>
              </div>
            )}
          </div>
        );
      })}
      <div className="mt-2 flex items-center justify-between gap-3 px-3">
        <p className="text-sm text-ink-2">
          Downloads come from huggingface.co and are checked. Your recordings never leave this computer.
        </p>
        <Btn
          small
          kind="quiet"
          icon="folder"
          onClick={async () => {
            if (await attempt(ipc.addModelFile())) void refreshModels();
          }}
        >
          Add a file
        </Btn>
      </div>
      <Modal
        open={!!sure}
        onClose={() => setSure(null)}
        width={400}
        title={`Delete ${sure?.name}?`}
        about="Transcripts you already have stay. You can download it again at any time."
        foot={
          <>
            <Btn kind="quiet" onClick={() => setSure(null)}>
              Keep it
            </Btn>
            <Btn
              kind="danger"
              onClick={async () => {
                if (sure) await attempt(ipc.deleteModel(sure.id));
                setSure(null);
                void refreshModels();
              }}
            >
              Delete
            </Btn>
          </>
        }
      />
    </div>
  );
}

export const ModelsDialog = () => (
  <Modal
    open
    onClose={() => set({ dialog: null })}
    width={620}
    title="Speech models"
    about="A model turns speech into words, on this computer. Larger ones make fewer mistakes and take longer."
  >
    <ModelList />
  </Modal>
);

/** Shown on the tape while words are missing, with the one thing to do about it. */
export function ModelNudge() {
  const p = useApp((s) => s.project);
  const models = useApp((s) => s.models);
  const down = useApp((s) => s.download);
  const jobs = useApp((s) => s.jobs);
  const info = useApp((s) => s.info);
  // After transcription the old take stays for undo, but nothing on the tape comes from it.
  const waiting =
    p?.takes.filter(
      (t) => !t.transcribed && p.doc.tape.some((r) => r.a < t.base + t.count && r.b > t.base),
    ) ?? [];
  if (!p || !waiting.length || jobs.some((j) => j.project === p.row.id && j.kind === "transcribe"))
    return null;
  const have = models?.some((m) => m.installed);
  const first = models?.find((m) => m.id.startsWith("base")) ?? models?.[0];
  if (info && !info.transcription)
    return (
      <Strip>
        <span className="flex-1">
          This computer's processor is too old for transcription (it lacks AVX2). You can still cut, mix and
          export the stretches of sound.
        </span>
      </Strip>
    );
  if (have)
    return (
      <Strip>
        <span className="flex-1">
          {waiting.length === 1 ? "One recording has" : `${waiting.length} recordings have`} no words yet.
        </span>
        <Btn
          small
          onClick={() => {
            for (const t of waiting) void attempt(ipc.transcribe(p.row.id, t.id));
          }}
        >
          Transcribe now
        </Btn>
      </Strip>
    );
  return (
    <Strip>
      {down ? (
        <div className="grid flex-1 grid-cols-[auto_1fr_auto] items-center gap-3">
          <span>Getting the speech model. The words appear by themselves afterwards.</span>
          <Bar label="Download" value={down.total ? down.done / down.total : null} />
          <span className="tnum text-sm">
            {size(down.done)} of {size(down.total)}
          </span>
        </div>
      ) : (
        <>
          <span className="min-w-0 flex-1">
            Your recording is safe and plays. To see its words, Wordsplice needs a speech model once.
          </span>
          <Btn small kind="quiet" onClick={() => set({ dialog: "models" })}>
            Other models
          </Btn>
          {first && (
            <Btn small kind="main" onClick={() => void attempt(ipc.downloadModel(first.id))}>
              Download {size(first.bytes)}
            </Btn>
          )}
        </>
      )}
    </Strip>
  );
}
const Strip = ({ children }: { children: React.ReactNode }) => (
  <div className="flex min-h-11 items-center gap-3 border-b border-line bg-tray px-4 py-2">{children}</div>
);
