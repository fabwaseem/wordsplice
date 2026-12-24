// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useEffect, useMemo, useRef, useState } from "react";
import { Icon } from "@/components/icons";
import { Btn, Field, IconBtn, Input, Modal } from "@/components/ui";
import { actions, type Group, labelOf } from "@/lib/actions";
import { clock, when } from "@/lib/format";
import { ipc, type VersionRow } from "@/lib/ipc";
import { attempt, open, type Project, refresh, say, set, useApp } from "@/lib/store";

const close = () => set({ dialog: null });

export function HistoryDialog() {
  const p = useApp((s) => s.project) as Project;
  const [list, setList] = useState<VersionRow[] | null>(null);
  const [name, setName] = useState("");
  const id = p.row.id;
  const load = async () => setList((await attempt(ipc.listVersions(id))) ?? []);
  // biome-ignore lint/correctness/useExhaustiveDependencies: once
  useEffect(() => void load(), []);
  return (
    <Modal
      open
      onClose={close}
      width={520}
      title="Version history"
      about="Everything is saved as you work. A version is kept every five minutes, and before anything large."
    >
      <form
        className="mb-3 flex gap-2"
        onSubmit={async (e) => {
          e.preventDefault();
          await attempt(ipc.saveVersion(id, name));
          setName("");
          void load();
        }}
      >
        <Input
          aria-label="Name for this version"
          placeholder="Name the version you have now"
          value={name}
          maxLength={100}
          onChange={(e) => setName(e.target.value)}
        />
        <Btn type="submit" disabled={!name.trim()}>
          Keep it
        </Btn>
      </form>
      {list && !list.length && <p className="text-ink-2">No versions yet.</p>}
      <ul className="grid gap-px">
        {list?.map((v) => (
          <li key={v.id} className="flex items-center gap-3 rounded-md px-2 py-1.5 hover:bg-bench-2">
            <div className="min-w-0 flex-1">
              <div className={`truncate ${v.auto ? "" : "font-[600]"}`}>{v.label}</div>
              <div className="tnum text-sm text-ink-2">
                {when(v.at)}, {clock(v.lengthMs)} long
              </div>
            </div>
            <Btn
              small
              onClick={async () => {
                if (await attempt(ipc.restoreVersion(id, v.id).then(() => true))) {
                  say({
                    kind: "done",
                    text: `Back at \u201c${v.label}\u201d.`,
                    hint: "What you had before is in the history too.",
                  });
                  close();
                }
              }}
            >
              Go back to this
            </Btn>
            <IconBtn
              small
              icon="trash"
              label="Delete this version"
              onClick={async () => {
                await attempt(ipc.deleteVersion(id, v.id));
                void load();
              }}
            />
          </li>
        ))}
      </ul>
    </Modal>
  );
}

const today = () => new Date().toLocaleDateString([], { day: "numeric", month: "long" });

export function NextDialog() {
  const p = useApp((s) => s.project) as Project;
  const n = p.row.name.match(/^(.*?)(\d+)(\D*)$/);
  const [name, setName] = useState(
    n ? `${n[1]}${Number(n[2]) + 1}` : `${p.doc.notes?.show || "Episode"}, ${today()}`,
  );
  const [busy, setBusy] = useState(false);
  const go = async () => {
    setBusy(true);
    const id = await attempt(ipc.nextEpisode(p.row.id, name));
    setBusy(false);
    if (!id) return;
    await open(id);
    void refresh();
    set({ dialog: "import" });
  };
  return (
    <Modal
      open
      onClose={close}
      width={460}
      title="Start the next episode"
      about="Keeps the voices and their sound, the opening and closing music, the loudness, the show name and the links. You only bring the new recording."
      foot={
        <>
          <Btn kind="quiet" onClick={close}>
            Cancel
          </Btn>
          <Btn kind="main" busy={busy} disabled={!name.trim()} onClick={go}>
            Start it
          </Btn>
        </>
      }
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (name.trim()) void go();
        }}
      >
        <Field label="Name of the new episode">
          {(id) => (
            <Input
              id={id}
              data-first
              value={name}
              maxLength={200}
              onChange={(e) => setName(e.target.value)}
            />
          )}
        </Field>
      </form>
    </Modal>
  );
}

export function ShortcutsDialog() {
  const groups: Group[] = ["Edit", "Play", "Check", "View", "Project", "App"];
  return (
    <Modal
      open
      onClose={close}
      width={760}
      reads
      title="Keyboard shortcuts"
      about="Click the tape or press Tab until it has the focus, then use the arrow keys. Hold Shift to select."
    >
      <div className="columns-2 gap-8">
        {groups.map((g) => (
          <section key={g} className="mb-4 break-inside-avoid">
            <h3 className="mb-1 font-[650]">{g === "Check" ? "Joins" : g}</h3>
            <dl>
              {actions
                .filter((a) => a.group === g && a.keys)
                .map((a) => (
                  <div key={a.id} className="flex justify-between gap-3 border-b border-line py-1">
                    <dt>{labelOf(a)}</dt>
                    <dd className="shrink-0 text-ink-2">{a.keys?.join(" or ")}</dd>
                  </div>
                ))}
            </dl>
          </section>
        ))}
      </div>
    </Modal>
  );
}

/** Letters may be left out: "exp aud" finds "Export the audio". */
export function score(text: string, q: string): number {
  const t = text.toLowerCase();
  let total = 0;
  for (const part of q.toLowerCase().split(/\s+/).filter(Boolean)) {
    const i = t.indexOf(part);
    if (i < 0) return 0;
    total += i === 0 ? 3 : t[i - 1] === " " ? 2 : 1;
  }
  return total || 1;
}

export function Palette() {
  const projects = useApp((s) => s.projects);
  const [q, setQ] = useState("");
  const [at, setAt] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const items = useMemo(() => {
    const a = actions
      .filter((x) => !x.hidden && (!x.when || x.when()))
      .map((x) => ({ id: x.id, label: labelOf(x), icon: x.icon, side: x.keys?.[0] ?? "", run: x.run }));
    const b = (projects ?? [])
      .filter((x) => x.trashed === null)
      .map((x) => ({
        id: x.id,
        label: x.name,
        icon: "folder" as const,
        side: "Project",
        run: () => open(x.id),
      }));
    return [...a, ...b]
      .map((x) => ({ ...x, s: score(x.label, q) }))
      .filter((x) => x.s > 0)
      .sort((x, y) => (q ? y.s - x.s : 0))
      .slice(0, 60);
  }, [q, projects]);
  useEffect(() => {
    list.current?.children[at]?.scrollIntoView({ block: "nearest" });
  }, [at]);
  const go = (i: number) => {
    const x = items[i];
    if (!x) return;
    close();
    // The dialog gives the focus back first.
    setTimeout(() => void x.run(), 30);
  };
  return (
    <Modal open onClose={close} width={560} title="Find a command" flush>
      <div className="border-b border-line px-4 pt-1 pb-3">
        <Input
          data-first
          role="combobox"
          aria-expanded="true"
          aria-controls="palette"
          aria-activedescendant={items[at] ? `p-${items[at].id}` : undefined}
          aria-label="Command or project"
          placeholder="Type a command or a project"
          value={q}
          onChange={(e) => {
            setQ(e.target.value);
            setAt(0);
          }}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") {
              e.preventDefault();
              setAt((i) => Math.min(items.length - 1, i + 1));
            }
            if (e.key === "ArrowUp") {
              e.preventDefault();
              setAt((i) => Math.max(0, i - 1));
            }
            if (e.key === "Enter") {
              e.preventDefault();
              go(at);
            }
          }}
        />
      </div>
      <div
        ref={list}
        id="palette"
        role="listbox"
        aria-label="Commands"
        className="h-[340px] overflow-y-auto p-2"
      >
        {items.map((x, i) => (
          // biome-ignore lint/a11y/useKeyWithClickEvents: keys are handled in the field
          <div
            key={x.id}
            id={`p-${x.id}`}
            role="option"
            aria-selected={i === at}
            onMouseMove={() => setAt(i)}
            onClick={() => go(i)}
            className={`flex h-8 items-center gap-2.5 rounded-md px-2.5 ${i === at ? "bg-steel text-steel-ink" : ""}`}
          >
            <span className="w-4">{x.icon && <Icon name={x.icon} />}</span>
            <span className="min-w-0 flex-1 truncate">{x.label}</span>
            <span className="text-sm opacity-75">{x.side}</span>
          </div>
        ))}
        {!items.length && <p className="p-2 text-ink-2">Nothing matches. Try another word.</p>}
      </div>
    </Modal>
  );
}
