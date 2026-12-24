// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { MenuButton } from "@/components/menu";
import { Tip } from "@/components/ui";
import { ipc } from "@/lib/ipc";
import { attempt, refresh, useApp } from "@/lib/store";

const win = getCurrentWindow();
const GLYPH = "h-full w-[46px] grid place-items-center text-ink hover:bg-bench-2";

export const Mark = ({ size = 20 }: { size?: number }) => (
  <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden="true">
    <path d="M1 9h17.5l-7 14H1z" fill="var(--oxide)" />
    <path d="M20.5 9H31v14H13.5z" fill="var(--oxide)" />
    <path d="M22.5 4h-4L9.5 28h4z" fill="var(--grease)" />
  </svg>
);

export function TitleBar() {
  const project = useApp((s) => s.project);
  const saving = useApp((s) => s.saving);
  const [max, setMax] = useState(false);
  const [hover, setHover] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const look = () => void win.isMaximized().then(setMax);
    look();
    window.addEventListener("resize", look);
    const off = listen<boolean>("max-hover", (e) => setHover(e.payload));
    return () => {
      window.removeEventListener("resize", look);
      void off.then((f) => f());
    };
  }, []);
  // Windows shows its snap layouts over this button.
  useLayoutEffect(() => {
    const tell = () => {
      const r = button.current?.getBoundingClientRect();
      if (r) void ipc.placeMaxButton({ x: r.x, y: r.y, width: r.width, height: r.height });
    };
    tell();
    window.addEventListener("resize", tell);
    return () => window.removeEventListener("resize", tell);
  }, []);
  return (
    <header data-tauri-drag-region className="flex h-9 shrink-0 items-center bg-bench pl-3">
      <MenuButton
        trigger={
          <button
            type="button"
            aria-label="Wordsplice menu"
            className="-ml-1 flex h-7 items-center gap-2 rounded-md px-1.5 font-[650] hover:bg-bench-2 data-[popup-open]:bg-bench-2"
          >
            <Mark />
            Wordsplice
          </button>
        }
        entries={() => [
          ...(project ? (["shelf", "-"] as const) : []),
          "new",
          "import",
          "record",
          "openFile",
          "-",
          ...(project ? (["next", "history", "pack", "-"] as const) : []),
          "models",
          "settings",
          "keys",
        ]}
      />
      {project ? (
        <Name key={project.row.id} />
      ) : (
        <span data-tauri-drag-region className="flex-1 self-stretch" />
      )}
      {project && (
        <span
          aria-live="polite"
          className={`mr-3 text-sm ${saving === "failed" ? "font-[650] text-grease" : "text-ink-2"}`}
        >
          {saving === "failed" ? "Not saved" : saving === "saving" ? "Saving\u2026" : "Saved"}
        </span>
      )}
      <div className="flex h-full">
        <button
          type="button"
          tabIndex={-1}
          aria-label="Minimise"
          className={GLYPH}
          onClick={() => void win.minimize()}
        >
          <svg width="10" height="10" aria-hidden="true">
            <path d="M0 5.5h10" stroke="currentColor" />
          </svg>
        </button>
        <button
          ref={button}
          type="button"
          tabIndex={-1}
          aria-label={max ? "Restore" : "Maximise"}
          className={`${GLYPH} ${hover ? "!bg-bench-2" : ""}`}
          onClick={() => void win.toggleMaximize()}
        >
          <svg width="10" height="10" fill="none" stroke="currentColor" aria-hidden="true">
            {max ? <path d="M.5 2.5h7v7h-7zM2.5 2.5v-2h7v7h-2" /> : <path d="M.5.5h9v9h-9z" />}
          </svg>
        </button>
        <button
          type="button"
          tabIndex={-1}
          aria-label="Close"
          className="grid h-full w-[46px] place-items-center hover:bg-[#c42b1c] hover:text-white"
          onClick={() => void win.close()}
        >
          <svg width="10" height="10" stroke="currentColor" aria-hidden="true">
            <path d="m0 0 10 10M10 0 0 10" />
          </svg>
        </button>
      </div>
    </header>
  );
}

function Name() {
  const row = useApp((s) => s.project?.row);
  const [text, setText] = useState(row?.name ?? "");
  const old = row?.name ?? "";
  useEffect(() => setText(old), [old]);
  if (!row) return null;
  const keep = async () => {
    const name = text.trim();
    if (!name || name === old) return setText(old);
    await attempt(ipc.renameProject(row.id, name));
    void refresh();
  };
  return (
    <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center gap-1 self-stretch pl-2">
      <span className="text-line" aria-hidden="true">
        /
      </span>
      <Tip text="Click to rename">
        <input
          aria-label="Project name"
          value={text}
          maxLength={200}
          spellCheck={false}
          onChange={(e) => setText(e.target.value)}
          onBlur={() => void keep()}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") {
              setText(old);
            }
          }}
          className="h-7 min-w-16 truncate rounded-md bg-transparent px-1.5 [field-sizing:content] max-w-full hover:bg-bench-2 focus:bg-field"
        />
      </Tip>
      {row.sample && (
        <span className="shrink-0 rounded-sm bg-steel px-1.5 text-sm text-steel-ink">
          Sample, generated voices
        </span>
      )}
    </div>
  );
}

/** What is being worked on, in its own space so it never covers anything. */
export function Jobs({ children }: { children?: ReactNode }) {
  const jobs = useApp((s) => s.jobs);
  const project = useApp((s) => s.project);
  const shown = jobs.filter((j) => j.kind !== "measure");
  if (!shown.length) return children ?? null;
  const word = { import: "Importing", transcribe: "Finding the words in", export: "Exporting", measure: "" };
  return (
    <div role="status" className="grid shrink-0 gap-px border-b border-line bg-tray">
      {shown.map((j) => (
        <div key={j.id} className="flex h-10 items-center gap-3 px-4">
          <span className="max-w-[45%] truncate">
            {word[j.kind]} {j.label}
            {j.project !== project?.row.id && project ? " (another project)" : ""}
          </span>
          <div
            className="h-1.5 min-w-20 flex-1 bg-line"
            role="progressbar"
            aria-label={`${word[j.kind]} ${j.label}`}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={j.progress === null ? undefined : Math.round(j.progress * 100)}
          >
            <div className="h-full bg-oxide" style={{ width: `${(j.progress ?? 0) * 100}%` }} />
          </div>
          <span className="tnum w-16 text-right text-ink-2">
            {j.progress === null ? "waiting" : `${Math.round(j.progress * 100)}%`}
          </span>
          <button
            type="button"
            className="h-7 rounded-md px-2.5 font-[560] hover:bg-bench-2"
            onClick={() => void attempt(ipc.cancelJob(j.id))}
          >
            Cancel
          </button>
        </div>
      ))}
    </div>
  );
}
