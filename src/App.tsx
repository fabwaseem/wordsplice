// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { Tooltip } from "@base-ui/react/tooltip";
import { MotionConfig } from "motion/react";
import { useEffect, useRef, useState } from "react";
import type { IconName } from "./components/icons";
import { MenuButton } from "./components/menu";
import { Btn, IconBtn } from "./components/ui";
import { ClipDialog } from "./features/dialogs/Clip";
import { ExportDialog } from "./features/dialogs/Export";
import { ImportDialog } from "./features/dialogs/Import";
import { ModelNudge, ModelsDialog } from "./features/dialogs/Models";
import { RecordDialog, RecordingBar } from "./features/dialogs/Record";
import { SettingsDialog } from "./features/dialogs/Settings";
import { HistoryDialog, NextDialog, Palette, ShortcutsDialog } from "./features/dialogs/Small";
import { Shelf } from "./features/home/Shelf";
import { CheckPanel } from "./features/panels/Check";
import { MusicPanel } from "./features/panels/Music";
import { NotesPanel } from "./features/panels/Notes";
import { TidyPanel } from "./features/panels/Tidy";
import { VoicesPanel } from "./features/panels/Voices";
import { CloseWarning, Notices } from "./features/shell/Notices";
import { Jobs, TitleBar } from "./features/shell/TitleBar";
import { FindBar } from "./features/tape/FindBar";
import { TapeView } from "./features/tape/TapeView";
import { Timeline } from "./features/timeline/Timeline";
import { Transport } from "./features/transport/Transport";
import { action, labelOf, onKey, run } from "./lib/actions";
import { needsEar } from "./lib/check";
import { type PanelName, saveView, set, useApp } from "./lib/store";

function useTheme() {
  const theme = useApp((s) => s.settings?.theme ?? "system");
  useEffect(() => {
    const m = matchMedia("(prefers-color-scheme: dark)");
    const put = () => {
      document.documentElement.dataset.theme = theme === "system" ? (m.matches ? "dark" : "light") : theme;
    };
    put();
    m.addEventListener("change", put);
    return () => m.removeEventListener("change", put);
  }, [theme]);
}

export function App() {
  const ready = useApp((s) => s.ready);
  const project = useApp((s) => s.project);
  const over = useApp((s) => s.dragOver);
  useTheme();
  useEffect(() => {
    window.addEventListener("keydown", onKey);
    const menu = (e: MouseEvent) => {
      if (!(e.target as HTMLElement).closest("input, textarea")) e.preventDefault();
    };
    window.addEventListener("contextmenu", menu);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("contextmenu", menu);
    };
  }, []);
  return (
    <MotionConfig reducedMotion="user">
      <Tooltip.Provider delay={450}>
        <div className="flex h-full flex-col" data-ready={ready || undefined}>
          <TitleBar />
          {project && <Toolbar />}
          <Notices />
          <Jobs />
          <RecordingBar />
          {project ? <Bench /> : <Shelf />}
        </div>
        {over && (
          <div className="pointer-events-none fixed inset-3 z-50 grid place-items-center rounded-lg border-4 border-dashed border-oxide bg-bench/90 text-xl font-[650]">
            Drop recordings or music here
          </div>
        )}
        <Dialogs />
        <CloseWarning />
      </Tooltip.Provider>
    </MotionConfig>
  );
}

function Dialogs() {
  const d = useApp((s) => s.dialog);
  const project = useApp((s) => s.project);
  if (d === "import") return <ImportDialog />;
  if (d === "models") return <ModelsDialog />;
  if (d === "settings") return <SettingsDialog />;
  if (d === "shortcuts") return <ShortcutsDialog />;
  if (d === "palette") return <Palette />;
  if (!project) return null;
  if (d === "record") return <RecordDialog />;
  if (d === "export") return <ExportDialog />;
  if (d === "clip") return <ClipDialog />;
  if (d === "history") return <HistoryDialog />;
  if (d === "next") return <NextDialog />;
  return null;
}

/** A button for something on the list of actions. */
function Tool({ id, text }: { id: string; text?: boolean }) {
  // Reads the parts of the state that decide whether it can be used.
  useApp((s) => `${!!s.sel}${s.undo.length}${s.redo.length}${s.showCuts}${!!s.recording}${!!s.project}`);
  const a = action(id);
  const off = a.when ? !a.when() : false;
  if (text)
    return (
      <Btn
        icon={a.icon}
        disabled={off}
        onClick={() => run(id)}
        title={`${labelOf(a)}${a.keys ? ` (${a.keys[0]})` : ""}`}
      >
        {text === true ? labelOf(a) : text}
      </Btn>
    );
  return (
    <IconBtn
      icon={a.icon as IconName}
      label={labelOf(a)}
      keys={a.keys?.[0]}
      disabled={off}
      onClick={() => run(id)}
    />
  );
}

function Toolbar() {
  const showCuts = useApp((s) => s.showCuts);
  const sel = useApp((s) => s.sel);
  const cuts = useApp((s) => s.project?.doc.tape.some((r) => r.cut));
  const panel = useApp((s) => s.panel);
  return (
    <div
      role="toolbar"
      aria-label="Edit"
      className="flex h-11 shrink-0 items-center gap-1 border-b border-line bg-bench px-2"
    >
      <IconBtn icon="left" label="All projects" onClick={() => run("shelf")} />
      <MenuButton
        trigger={
          <Btn icon="add" kind="quiet">
            Add
          </Btn>
        }
        entries={() => [
          "import",
          {
            label: "Add music or a sound",
            icon: "music",
            run: () => set({ dialog: "import", importMusic: true }),
          },
          "record",
        ]}
      />
      <Line />
      <Btn icon="cut" disabled={!sel} onClick={() => run("cut")} title="Cut the selected words (Delete)">
        Cut
      </Btn>
      <Tool id="restore" />
      <Tool id="undo" />
      <Tool id="redo" />
      <Line />
      <Tool id="chapter" />
      <Tool id="find" />
      <Btn
        kind="quiet"
        aria-pressed={showCuts}
        disabled={!cuts}
        className={showCuts ? "!bg-steel !text-steel-ink" : ""}
        onClick={() => run("cuts")}
        title="Show or hide the words that were cut (X)"
      >
        {showCuts ? "Hide" : "Show"}{" "}
        <span className="line-through decoration-grease decoration-2">cut words</span>
      </Btn>
      <span className="flex-1" />
      <Tool id="settings" />
      <IconBtn
        icon="panel"
        label={panel ? "Hide the side panel" : "Show the side panel"}
        keys="Ctrl+B"
        on={!!panel}
        onClick={() => run("panel")}
      />
      <Btn kind="main" icon="export" className="ml-1" onClick={() => run("export")}>
        Export
      </Btn>
    </div>
  );
}
const Line = () => <span className="mx-1 h-5 w-px bg-line" aria-hidden="true" />;

const PANELS: { id: PanelName; label: string; icon: IconName }[] = [
  { id: "check", label: "Joins", icon: "ear" },
  { id: "tidy", label: "Tidy", icon: "tidy" },
  { id: "voices", label: "Voices", icon: "voice" },
  { id: "music", label: "Music", icon: "music" },
  { id: "notes", label: "Notes", icon: "notes" },
];

function Bench() {
  const project = useApp((s) => s.project);
  const panel = useApp((s) => s.panel);
  const ask = useApp((s) => needsEar(s.timing).length);
  const jobs = useApp((s) => s.jobs);
  const recording = useApp((s) => s.recording);
  const [wide, setWide] = useState(() => Number(localStorage.getItem("panel")) || 352);
  const drag = useRef(0);
  if (!project) return null;
  const empty = !project.takes.length;
  return (
    <>
      <div className="flex min-h-0 flex-1">
        <main className="flex min-w-0 flex-1 flex-col">
          <FindBar />
          <ModelNudge />
          {empty ? (
            <div className="grid flex-1 place-content-center justify-items-start gap-3 p-8">
              {jobs.some((j) => j.kind === "import") || recording ? (
                <p className="text-lg text-ink-2">
                  {recording
                    ? "The recording appears here when you stop."
                    : "The recording appears here in a moment."}
                </p>
              ) : (
                <>
                  <h1 className="text-xl font-[650]">An empty tape</h1>
                  <p className="max-w-[44ch] text-ink-2">
                    Bring in what you recorded. One file for each person works best, but a single file is
                    fine.
                  </p>
                  <div className="flex gap-2">
                    <Btn kind="main" icon="import" onClick={() => run("import")}>
                      Import recordings
                    </Btn>
                    <Btn icon="mic" onClick={() => run("record")}>
                      Record
                    </Btn>
                  </div>
                </>
              )}
            </div>
          ) : (
            <TapeView />
          )}
        </main>
        {panel && (
          <aside
            aria-label="Panel"
            className="relative flex shrink-0 flex-col border-l border-line bg-tray"
            style={{ width: Math.min(wide, window.innerWidth * 0.45) }}
          >
            <div
              role="separator"
              tabIndex={0}
              aria-label="Width of the panel"
              aria-orientation="vertical"
              aria-valuenow={wide}
              aria-valuemin={320}
              aria-valuemax={560}
              className="absolute inset-y-0 -left-1 z-10 w-2 cursor-col-resize hover:bg-steel-3"
              onKeyDown={(e) => {
                const d = e.key === "ArrowLeft" ? 16 : e.key === "ArrowRight" ? -16 : 0;
                if (!d) return;
                e.stopPropagation();
                setWide((w) => Math.max(320, Math.min(560, w + d)));
              }}
              onPointerDown={(e) => {
                e.currentTarget.setPointerCapture(e.pointerId);
                drag.current = e.clientX + wide;
              }}
              onPointerMove={(e) =>
                drag.current && setWide(Math.max(320, Math.min(560, drag.current - e.clientX)))
              }
              onPointerUp={() => {
                drag.current = 0;
                localStorage.setItem("panel", String(wide));
              }}
            />
            <div
              role="tablist"
              aria-label="Panels"
              className="flex shrink-0 border-b border-line px-1.5 pt-1.5"
            >
              {PANELS.map((x) => (
                <button
                  key={x.id}
                  type="button"
                  role="tab"
                  id={`t-${x.id}`}
                  aria-selected={panel === x.id}
                  aria-controls="panel"
                  onClick={() => {
                    set({ panel: x.id });
                    saveView();
                  }}
                  className={`relative flex h-9 flex-1 items-center justify-center gap-1 rounded-t-md px-1 font-[560] ${panel === x.id ? "bg-bench text-ink after:absolute after:inset-x-0 after:-bottom-px after:h-[3px] after:bg-oxide" : "text-ink-2 hover:text-ink"}`}
                >
                  {x.label}
                  {x.id === "check" && ask > 0 && (
                    <span className="tnum rounded-sm bg-pick px-1 text-sm leading-4 font-[650] text-pick-ink">
                      {ask}
                    </span>
                  )}
                </button>
              ))}
            </div>
            <div
              role="tabpanel"
              id="panel"
              aria-labelledby={`t-${panel}`}
              className="flex min-h-0 flex-1 flex-col overflow-y-auto"
            >
              {panel === "check" && <CheckPanel />}
              {panel === "tidy" && <TidyPanel />}
              {panel === "voices" && <VoicesPanel />}
              {panel === "music" && <MusicPanel />}
              {panel === "notes" && <NotesPanel />}
            </div>
          </aside>
        )}
      </div>
      {!empty && <Transport />}
      {!empty && <Timeline />}
    </>
  );
}
