// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useMemo, useState } from "react";
import { Context, type Entry, MenuButton } from "@/components/menu";
import { Btn, IconBtn, Input, Modal } from "@/components/ui";
import { newProject } from "@/lib/actions";
import { clock, count, size, when } from "@/lib/format";
import { ipc, type ProjectRow } from "@/lib/ipc";
import { attempt, open, refresh, say, set, useApp } from "@/lib/store";

const sample = async () => {
  const id = await attempt(ipc.addSample());
  if (id) await open(id);
};

/** A strip you can cut at once, to show the idea before there is any sound. */
function TryIt() {
  const words = [
    "So,",
    "um,",
    "you",
    "just",
    "cut",
    "the",
    "words",
    "you,",
    "uh,",
    "you",
    "don\u2019t",
    "want.",
  ];
  const [gone, setGone] = useState<Set<number>>(new Set([1]));
  return (
    <div className="flex flex-wrap gap-y-1.5" role="group" aria-label="Try it: click words to cut them">
      {words.map((w, i) => (
        <button
          // biome-ignore lint/suspicious/noArrayIndexKey: fixed words
          key={i}
          type="button"
          aria-pressed={gone.has(i)}
          aria-label={gone.has(i) ? `${w} cut` : w}
          onClick={() =>
            setGone((g) => {
              const n = new Set(g);
              n.has(i) ? n.delete(i) : n.add(i);
              return n;
            })
          }
          className={`relative -ml-px h-16 bg-oxide px-2.5 text-[28px] font-[480] hover:bg-oxide-2 ${gone.has(i) ? "text-tape-dim" : "text-tape-ink"} ${i === words.length - 1 ? "pr-6 [clip-path:polygon(0_0,100%_0,calc(100%-14px)_100%,0_100%)]" : ""} ${i === 0 ? "pl-4" : ""}`}
        >
          {w}
          {gone.has(i) && (
            <span className="absolute inset-x-0.5 top-1/2 h-[5px] -rotate-[1.5deg] rounded-[3px_1px_4px_1px] bg-[var(--grease-tape)]" />
          )}
        </button>
      ))}
    </div>
  );
}

export function Shelf() {
  const projects = useApp((s) => s.projects);
  const opening = useApp((s) => s.opening);
  const models = useApp((s) => s.models) ?? [];
  const [q, setQ] = useState("");
  const [bin, setBin] = useState(false);
  const [gone, setGone] = useState<ProjectRow | null>(null);
  const [name, setName] = useState<{ row: ProjectRow; text: string } | null>(null);
  const kept = projects?.filter((p) => p.trashed === null) ?? [];
  const trash = projects?.filter((p) => p.trashed !== null) ?? [];
  const list = useMemo(
    () => (bin ? trash : kept).filter((p) => p.name.toLowerCase().includes(q.trim().toLowerCase())),
    [bin, trash, kept, q],
  );
  const needsModel = models.length > 0 && !models.some((m) => m.installed);
  const smallest = Math.min(...models.map((m) => m.bytes));
  if (!projects) return <div className="flex-1" />;
  const own = kept.some((p) => !p.sample);
  const first = !own && !bin && !q;
  const longest = Math.max(60_000, ...kept.map((p) => p.lengthMs));

  const entries = (p: ProjectRow): Entry[] =>
    p.trashed !== null
      ? [
          {
            label: "Put back",
            icon: "restore",
            run: async () => {
              await attempt(ipc.trashProject(p.id, false));
              void refresh();
            },
          },
          { label: "Delete for good", icon: "trash", danger: true, run: () => setGone(p) },
        ]
      : [
          { label: "Open", icon: "folder", run: () => void open(p.id) },
          { label: "Rename", icon: "edit", run: () => setName({ row: p, text: p.name }) },
          {
            label: "Make a copy",
            icon: "copy",
            run: async () => {
              await attempt(ipc.duplicateProject(p.id));
              void refresh();
            },
          },
          {
            label: "Save as a project file",
            icon: "export",
            run: () => void attempt(ipc.exportProject(p.id)),
          },
          "-",
          {
            label: "Move to the bin",
            icon: "trash",
            run: async () => {
              if ((await attempt(ipc.trashProject(p.id, true).then(() => true))) === undefined) return;
              void refresh();
              say({
                kind: "info",
                text: `${p.name} is in the bin.`,
                action: {
                  label: "Put it back",
                  run: async () => {
                    await attempt(ipc.trashProject(p.id, false));
                    void refresh();
                  },
                },
              });
            },
          },
        ];

  return (
    <main className="min-h-0 flex-1 overflow-y-auto">
      <div className="mx-auto max-w-[980px] px-8 pt-10 pb-16">
        {first ? (
          <section className="mb-12 pt-[12vh]">
            <TryIt />
            <p className="mt-4 mb-6 max-w-[60ch] text-lg leading-7">
              Your recording becomes words on tape. Cut a word and its sound goes with it, with the join
              hidden in the room around it. Everything happens on this computer.
            </p>
            <div className="flex flex-wrap items-center gap-2">
              <Btn kind="main" onClick={sample} icon="play">
                Open the sample episode
              </Btn>
              <Btn icon="import" onClick={() => void newProject("import")}>
                Import a recording
              </Btn>
              <Btn icon="mic" onClick={() => void newProject("record")}>
                Record
              </Btn>
            </div>
            {needsModel && (
              <p className="mt-5 max-w-[60ch] text-ink-2">
                To turn your own recording into words, Wordsplice needs a speech model once, {size(smallest)}{" "}
                or more. The sample works without it.{" "}
                <button
                  type="button"
                  className="text-ink underline"
                  onClick={() => set({ dialog: "models" })}
                >
                  Choose a model
                </button>
              </p>
            )}
          </section>
        ) : (
          <div className="mb-6 flex flex-wrap items-center gap-2">
            <h1 className="mr-auto text-xl font-[650]">{bin ? "Bin" : "Projects"}</h1>
            {(kept.length > 6 || q) && (
              <Input
                aria-label="Find a project"
                placeholder="Find a project"
                value={q}
                onChange={(e) => setQ(e.target.value)}
                className="!w-52"
              />
            )}
            {!bin && (
              <>
                <Btn icon="mic" onClick={() => void newProject("record")}>
                  Record
                </Btn>
                <Btn kind="main" icon="import" onClick={() => void newProject("import")}>
                  Import a recording
                </Btn>
              </>
            )}
            {bin && <Btn onClick={() => setBin(false)}>Back to projects</Btn>}
          </div>
        )}
        {list.length > 0 && (
          <ul aria-label={bin ? "Bin" : "Projects"} className="grid">
            {list.map((p) => (
              <Context
                key={p.id}
                entries={() => entries(p)}
                render={
                  <li className="group flex items-center gap-2 border-t border-line hover:bg-bench-2" />
                }
              >
                <button
                  type="button"
                  disabled={p.trashed !== null || opening !== null}
                  onClick={() => void open(p.id)}
                  className="grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)_minmax(80px,220px)_64px_140px] items-center gap-4 py-3 pl-2 text-left"
                >
                  <span className="min-w-0">
                    <span className="block truncate text-[15px] font-[600]" title={p.name}>
                      {p.name}
                    </span>
                    {p.sample && <span className="text-sm text-ink-2">Sample, generated voices</span>}
                  </span>
                  {/* As long as the programme is, beside the others. */}
                  <span className="h-4" aria-hidden="true">
                    <span
                      className="block h-full min-w-2.5 bg-oxide [clip-path:polygon(0_0,100%_0,calc(100%-6px)_100%,0_100%)]"
                      style={{ width: `${Math.max(4, Math.sqrt(p.lengthMs / longest) * 100)}%` }}
                    />
                  </span>
                  <span className="tnum text-right">{p.lengthMs ? clock(p.lengthMs) : "empty"}</span>
                  <span className="tnum truncate text-ink-2">
                    {opening === p.id ? "Opening\u2026" : when(p.modified)}
                  </span>
                </button>
                <MenuButton
                  trigger={<IconBtn icon="more" label={`More for ${p.name}`} />}
                  entries={() => entries(p)}
                />
              </Context>
            ))}
          </ul>
        )}
        {!list.length && (q || bin) && (
          <p className="text-ink-2">{q ? "No project has that name." : "The bin is empty."}</p>
        )}
        {!bin && trash.length > 0 && (
          <Btn small kind="quiet" icon="trash" className="mt-4" onClick={() => setBin(true)}>
            {count(trash.length, "project")} in the bin
          </Btn>
        )}
      </div>
      <Modal
        open={!!gone}
        onClose={() => setGone(null)}
        width={420}
        title="Delete for good?"
        about={`${gone?.name}, with the recordings inside it. This cannot be undone. The files you imported it from are not touched.`}
        foot={
          <>
            <Btn kind="quiet" onClick={() => setGone(null)}>
              Keep it
            </Btn>
            <Btn
              kind="danger"
              onClick={async () => {
                if (gone) await attempt(ipc.deleteProject(gone.id));
                setGone(null);
                void refresh();
              }}
            >
              Delete
            </Btn>
          </>
        }
      />
      <Modal
        open={!!name}
        onClose={() => setName(null)}
        width={420}
        title="Rename"
        foot={
          <>
            <Btn kind="quiet" onClick={() => setName(null)}>
              Cancel
            </Btn>
            <Btn
              kind="main"
              disabled={!name?.text.trim()}
              onClick={async () => {
                if (name) await attempt(ipc.renameProject(name.row.id, name.text));
                setName(null);
                void refresh();
              }}
            >
              Rename
            </Btn>
          </>
        }
      >
        <Input
          data-first
          aria-label="Name"
          value={name?.text ?? ""}
          maxLength={200}
          onChange={(e) => name && setName({ ...name, text: e.target.value })}
        />
      </Modal>
    </main>
  );
}
