// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useEffect, useState } from "react";
import { Area, Btn, Fader, Modal, Row, Seg, Select } from "@/components/ui";
import { size } from "@/lib/format";
import { ipc } from "@/lib/ipc";
import { attempt, changeSettings, set, useApp } from "@/lib/store";
import { ModelList } from "./Models";

const TABS = [
  ["general", "General"],
  ["words", "Transcription"],
  ["data", "Your data"],
  ["about", "About"],
] as const;
const LANGUAGES: [string, string][] = [
  ["auto", "Find out by itself"],
  ["en", "English"],
  ["de", "German"],
  ["fr", "French"],
  ["es", "Spanish"],
  ["it", "Italian"],
  ["nl", "Dutch"],
  ["pt", "Portuguese"],
  ["pl", "Polish"],
  ["sv", "Swedish"],
  ["da", "Danish"],
  ["no", "Norwegian"],
  ["fi", "Finnish"],
  ["cs", "Czech"],
  ["tr", "Turkish"],
  ["uk", "Ukrainian"],
  ["hi", "Hindi"],
  ["ur", "Urdu"],
  ["ar", "Arabic"],
  ["ja", "Japanese"],
  ["ko", "Korean"],
  ["zh", "Chinese"],
];

export function SettingsDialog() {
  const s = useApp((x) => x.settings);
  const info = useApp((x) => x.info);
  const tab = useApp((x) => x.settingsTab);
  const [moved, setMoved] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    ipc.getInfo().then(
      (info) => set({ info }),
      () => {},
    );
  }, []);
  if (!s || !info) return null;
  return (
    <Modal open onClose={() => set({ dialog: null })} width={720} title="Settings" flush>
      <div className="grid h-[440px] grid-cols-[160px_1fr] border-t border-line">
        <div
          role="tablist"
          aria-label="Settings"
          aria-orientation="vertical"
          className="grid content-start gap-px border-r border-line p-2"
        >
          {TABS.map(([id, label]) => (
            <button
              key={id}
              type="button"
              role="tab"
              id={`tab-${id}`}
              aria-selected={tab === id}
              aria-controls="settings-page"
              onClick={() => set({ settingsTab: id })}
              className={`h-8 rounded-md px-3 text-left ${tab === id ? "bg-steel font-[600] text-steel-ink" : "hover:bg-bench-2"}`}
            >
              {label}
            </button>
          ))}
        </div>
        <div
          role="tabpanel"
          id="settings-page"
          aria-labelledby={`tab-${tab}`}
          className="overflow-y-auto px-5 py-3"
        >
          {tab === "general" && (
            <>
              <Row label="Appearance">
                <Seg
                  label="Appearance"
                  value={s.theme}
                  onChange={(theme) => changeSettings({ theme })}
                  options={[
                    { value: "light", label: "Light" },
                    { value: "dark", label: "Dark" },
                    { value: "system", label: "As Windows" },
                  ]}
                />
              </Row>
              <Row label="Script" stack>
                <Fader
                  label="Size of the script"
                  value={s.textSize}
                  min={14}
                  max={24}
                  zero={17}
                  show={(v) => `${v} px`}
                  onChange={(textSize) => changeSettings({ textSize })}
                />
              </Row>
              <Row label="Keyboard shortcuts">
                <Btn small onClick={() => set({ dialog: "shortcuts" })}>
                  Show them
                </Btn>
              </Row>
            </>
          )}
          {tab === "words" && (
            <>
              <Row
                label="Language of the recordings"
                hint="Languages other than English need a multilingual model."
              >
                <Select
                  label="Language"
                  className="w-48"
                  value={s.language}
                  onChange={(language) => changeSettings({ language })}
                  options={LANGUAGES.map(([value, label]) => ({ value, label }))}
                />
              </Row>
              <Row
                label="Names and special words"
                hint="Spelled the way you want to read them. Used for the next transcription."
                stack
              >
                <Area
                  aria-label="Names and special words"
                  rows={2}
                  maxLength={600}
                  value={s.names}
                  placeholder="Nora Bell, Wordsplice, Reykjavik"
                  onChange={(e) => changeSettings({ names: e.target.value })}
                />
              </Row>
              <h3 className="mt-3 mb-1 border-t border-line pt-3 font-[650]">Speech models</h3>
              <div className="-mx-3">
                <ModelList />
              </div>
            </>
          )}
          {tab === "data" && (
            <>
              <Row label="Library folder" stack>
                <p className="text-ink-2 [overflow-wrap:anywhere] select-text">{info.dataDir}</p>
                <p className="tnum mt-1 text-ink-2">
                  {size(info.dataBytes)} used
                  {info.freeBytes !== null && `, ${size(info.freeBytes)} free on this disk`}
                </p>
                <div className="mt-2 flex gap-2">
                  <Btn small onClick={() => void attempt(ipc.openPlace("dataFolder"))}>
                    Open the folder
                  </Btn>
                  <Btn
                    small
                    busy={busy}
                    onClick={async () => {
                      setBusy(true);
                      const p = await attempt(ipc.moveLibrary());
                      setBusy(false);
                      if (p) setMoved(p);
                    }}
                  >
                    {busy ? "Copying\u2026" : "Move it"}
                  </Btn>
                </div>
                {moved && (
                  <div className="mt-3 rounded-md bg-pick p-3 text-pick-ink">
                    <p>
                      The library was copied to {moved}. Restart to use it. The old folder stays until you
                      delete it.
                    </p>
                    <Btn small className="mt-2" onClick={() => void ipc.restart()}>
                      Restart now
                    </Btn>
                  </div>
                )}
              </Row>
              <Row
                label="Export all your data"
                hint="Every project with its recordings, as files another copy of Wordsplice can open."
              >
                <Btn
                  small
                  onClick={async () => {
                    if (await attempt(ipc.exportAll())) set({ dialog: null });
                  }}
                >
                  Export all
                </Btn>
              </Row>
              <p className="mt-3 border-t border-line pt-3 text-ink-2">
                Wordsplice works offline. It goes online only when you download a speech model or look for an
                update. It collects nothing about you.
              </p>
            </>
          )}
          {tab === "about" && (
            <>
              <h3 className="text-xl font-[650]">Wordsplice</h3>
              <p className="tnum text-ink-2">
                Version {info.version}
                {info.development && ", development build"}
              </p>
              <p className="mt-2">
                Made by Waseem Anjum,{" "}
                <button
                  type="button"
                  className="underline"
                  onClick={() => void attempt(ipc.openPlace("website"))}
                >
                  fabwaseem.com
                </button>
              </p>
              <p className="text-ink-2">
                Copyright © 2026 Waseem Anjum. Free software under the AGPL-3.0 licence, without any warranty.
                The{" "}
                <button
                  type="button"
                  className="underline"
                  onClick={() => void attempt(ipc.openPlace("source"))}
                >
                  source code
                </button>{" "}
                is on GitHub.
              </p>
              <div className="mt-3">
                <Row label="Updates" hint="Wordsplice never checks by itself. New versions are on GitHub.">
                  <Btn small onClick={() => void attempt(ipc.openPlace("releases"))}>
                    See releases
                  </Btn>
                </Row>
              </div>
              <p className="mt-2 border-t border-line pt-3 text-ink-2">
                Speech recognition by whisper.cpp and OpenAI's Whisper models (MIT). Typeface Bricolage
                Grotesque by Mathieu Triay (OFL). MP3, AAC and H.264 are made by Windows itself. All licences
                are in the files LICENSE.txt and THIRD-PARTY.txt next to the program.
              </p>
              <p className="mt-2 text-ink-2">The people in the sample episode are generated voices.</p>
            </>
          )}
        </div>
      </div>
    </Modal>
  );
}
