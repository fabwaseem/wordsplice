// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { Area, Btn, Field, IconBtn, Input } from "@/components/ui";
import { run, seek } from "@/lib/actions";
import { patchChapter } from "@/lib/doc";
import { clock } from "@/lib/format";
import { ipc, type Notes, type TextKind } from "@/lib/ipc";
import { attempt, edit, type Project, say, useApp } from "@/lib/store";

export function NotesPanel() {
  const p = useApp((s) => s.project) as Project;
  const t = useApp((s) => s.timing);
  const n = p.doc.notes;
  const put = (x: Partial<Notes>) =>
    edit("Change the show notes", (d) => ({ ...d, notes: { ...d.notes, ...x } }), `n${Object.keys(x)[0]}`);
  const list = p.doc.chapters
    .map((c) => {
      let k = c.word === null ? -1 : (p.tape.at[c.word] ?? -1);
      while (k >= 0 && p.tape.cut[k] && k < p.tape.ids.length - 1) k++;
      const gone = c.word !== null && (k < 0 || !!p.tape.cut[k]);
      return { c, gone, at: c.word === null ? 0 : Math.max(0, t.words[(p.tape.ids[k] ?? 0) * 2] ?? 0) };
    })
    .sort((a, b) => a.at - b.at);
  const copy = async (kind: TextKind) => {
    const text = await attempt(ipc.getText(p.row.id, kind));
    if (text === undefined) return;
    await navigator.clipboard.writeText(text);
    say({
      kind: "done",
      text: kind === "notes" ? "Show notes copied." : "Chapters copied, ready for YouTube or Spotify.",
    });
  };
  return (
    <div className="grid gap-5 overflow-y-auto p-4">
      <section>
        <div className="mb-1 flex items-center justify-between">
          <h3 className="font-[650]">Chapters</h3>
          <Btn small icon="add" onClick={() => run("chapter")}>
            Start one here
          </Btn>
        </div>
        {list.length ? (
          <ul className="grid gap-1">
            {list.map(({ c, at, gone }) => (
              <li key={c.id} className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => seek(at)}
                  className="tnum h-7 w-14 shrink-0 rounded-md text-right text-ink-2 hover:text-ink hover:underline"
                  aria-label={gone ? `cut, ${c.title}` : `${clock(at)}, go to ${c.title}`}
                  disabled={gone}
                >
                  {gone ? "cut" : clock(at)}
                </button>
                <Input
                  aria-label={`Chapter at ${clock(at)}`}
                  value={c.title}
                  maxLength={200}
                  onChange={(e) =>
                    edit(
                      "Rename the chapter",
                      (d) => patchChapter(d, c.id, { title: e.target.value }),
                      `ch${c.id}`,
                    )
                  }
                  className="!h-7"
                />
                <IconBtn
                  small
                  icon="close"
                  label="Remove this chapter"
                  onClick={() =>
                    edit("Remove the chapter", (d) => ({
                      ...d,
                      chapters: d.chapters.filter((x) => x.id !== c.id),
                    }))
                  }
                />
              </li>
            ))}
          </ul>
        ) : (
          <p className="text-ink-2">
            Select a word where a new part begins and press C. Chapters stay with their words when you cut.
          </p>
        )}
        {list.length > 0 && (
          <Btn small kind="quiet" icon="copy" className="mt-1.5" onClick={() => void copy("chapters")}>
            Copy the list
          </Btn>
        )}
      </section>
      <section className="grid gap-3 border-t border-line pt-4">
        <h3 className="font-[650]">Show notes</h3>
        <Field label="Episode title">
          {(id) => (
            <Input
              id={id}
              value={n.title}
              placeholder={p.row.name}
              maxLength={300}
              onChange={(e) => put({ title: e.target.value })}
            />
          )}
        </Field>
        <Field label="Show">
          {(id) => (
            <Input id={id} value={n.show} maxLength={300} onChange={(e) => put({ show: e.target.value })} />
          )}
        </Field>
        <Field label="Summary">
          {(id) => (
            <Area
              id={id}
              rows={6}
              value={n.summary}
              placeholder="What will listeners learn?"
              onChange={(e) => put({ summary: e.target.value })}
            />
          )}
        </Field>
        <Field label="Links">
          {(id) => (
            <Area
              id={id}
              rows={3}
              value={n.links}
              placeholder="One on each line"
              onChange={(e) => put({ links: e.target.value })}
            />
          )}
        </Field>
        <Btn small icon="copy" className="justify-self-start" onClick={() => void copy("notes")}>
          Copy show notes
        </Btn>
      </section>
    </div>
  );
}
