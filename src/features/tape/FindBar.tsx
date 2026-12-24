// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { useMemo, useState } from "react";
import { Btn, IconBtn, Input } from "@/components/ui";
import { select } from "@/lib/actions";
import { setText } from "@/lib/doc";
import { edit, get, type Project, set, useApp } from "@/lib/store";

const plain = (t: string) =>
  t
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[^\p{L}\p{N}]/gu, "");

/** Places where the words of `text` follow each other. The last one may be unfinished. */
export function matches(p: Project, showCuts: boolean, text: string): number[][] {
  const want = text.split(/\s+/).map(plain).filter(Boolean);
  if (!want.length) return [];
  const seen: number[] = [];
  const has: string[] = [];
  for (let k = 0; k < p.tape.ids.length; k++) {
    if (p.tape.cut[k] && !showCuts) continue;
    const w = p.tape.ids[k] as number;
    const t = plain(p.doc.text[w] ?? p.words[w]?.t ?? "");
    if (!t) continue;
    seen.push(k);
    has.push(t);
  }
  const out: number[][] = [];
  for (let i = 0; i + want.length <= has.length; i++) {
    const ok = want.every((q, j) => (j === want.length - 1 ? has[i + j]?.startsWith(q) : has[i + j] === q));
    if (ok) out.push(seen.slice(i, i + want.length));
  }
  return out;
}

export function FindBar() {
  const find = useApp((s) => s.find);
  const project = useApp((s) => s.project);
  const showCuts = useApp((s) => s.showCuts);
  const [other, setOther] = useState("");
  const all = useMemo(
    () => (project && find ? matches(project, showCuts, find.text) : []),
    [project, showCuts, find],
  );
  if (!find || !project) return null;
  const at = Math.min(find.at, Math.max(0, all.length - 1));
  const go = (d: number) => {
    if (!all.length) return;
    const n = (at + d + all.length) % all.length;
    const m = all[n] as number[];
    set({ find: { ...find, at: n } });
    select(m[0] as number, m.at(-1));
  };
  const close = () => {
    set({ find: null });
    document.querySelector<HTMLElement>("[data-tape]")?.focus();
  };
  const correct = (list: number[][]) => {
    edit(list.length > 1 ? `Correct ${list.length} places` : "Correct a word", (d) => {
      let x = d;
      for (const m of list)
        m.forEach((k, i) => {
          const w = project.tape.ids[k] as number;
          const old = d.text[w] ?? project.words[w]?.t ?? "";
          // Commas and full stops stay where they were.
          const tail = i === m.length - 1 ? (old.match(/[.,;:!?\u2026]+$/)?.[0] ?? "") : "";
          const last =
            project.words[project.tape.ids[m.at(-1) as number] as number]?.t.match(/[.,;:!?\u2026]+$/)?.[0] ??
            "";
          x = setText(x, w, i === 0 ? other.trim() + (m.length > 1 ? last : tail) : "");
        });
      return x;
    });
  };
  return (
    <search className="flex flex-wrap items-center gap-2 border-b border-line bg-tray px-3 py-2">
      <Input
        aria-label="Find words"
        autoFocus
        placeholder="Find words"
        value={find.text}
        className="!w-60"
        onChange={(e) => set({ find: { ...find, text: e.target.value, at: 0 } })}
        onKeyDown={(e) => {
          if (e.key === "Enter") go(get().sel ? (e.shiftKey ? -1 : 1) : 0);
          if (e.key === "Escape") close();
        }}
      />
      <span className="tnum w-20 text-ink-2" aria-live="polite">
        {find.text.trim() ? (all.length ? `${at + 1} of ${all.length}` : "Not found") : ""}
      </span>
      <IconBtn
        icon="up"
        label="Previous"
        keys="Shift+Enter"
        small
        onClick={() => go(-1)}
        disabled={!all.length}
      />
      <IconBtn icon="down" label="Next" keys="Enter" small onClick={() => go(1)} disabled={!all.length} />
      {find.replace ? (
        <>
          <Input
            aria-label="Correct spelling"
            placeholder="Correct spelling"
            value={other}
            className="!w-52"
            onChange={(e) => setOther(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && close()}
          />
          <Btn small disabled={!other.trim() || !all.length} onClick={() => correct([all[at] as number[]])}>
            Correct this one
          </Btn>
          <Btn
            small
            disabled={!other.trim() || !all.length}
            onClick={() => correct(all)}
          >{`Correct all ${all.length || ""}`}</Btn>
        </>
      ) : (
        <Btn small kind="quiet" onClick={() => set({ find: { ...find, replace: true } })}>
          Correct spelling
        </Btn>
      )}
      <span className="flex-1" />
      <IconBtn icon="close" label="Close" keys="Esc" small onClick={close} />
    </search>
  );
}
