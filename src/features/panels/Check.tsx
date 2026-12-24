// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import type { ReactNode } from "react";
import { Btn, Switch } from "@/components/ui";
import { run } from "@/lib/actions";
import {
  another,
  approve,
  begin,
  bringBack,
  go,
  hear,
  needsEar,
  removed,
  stop,
  useCheck,
  WHY,
  wayBack,
} from "@/lib/check";
import { clock, count, span } from "@/lib/format";
import { wordText } from "@/lib/layout";
import { changeSettings, get, type Project, useApp } from "@/lib/store";
import type { Splice } from "@/lib/timing";

const EACH = 3700;

/** The words around a join, with what was taken out struck in red. */
function Around({ s, p }: { s: Splice; p: Project }) {
  const text = (k: number) => wordText(p.doc, p.words, p.tape.ids[k] as number);
  const l = p.tape.at[s.left] ?? -1;
  const r = p.tape.at[s.right] ?? -1;
  const side = (from: number, dir: 1 | -1): string => {
    const t: string[] = [];
    for (let k = from; k >= 0 && k < p.tape.ids.length && t.length < 5; k += dir)
      if (!p.tape.cut[k]) t.push(text(k));
    return (dir < 0 ? t.reverse() : t).join(" ");
  };
  const gone = removed(s);
  const out: string[] = [];
  if (gone) for (let k = gone[0]; k < gone[1]; k++) out.push(text(k));
  const long = out.length > 8;
  return (
    <p className="text-[15px] leading-[23px] [overflow-wrap:anywhere]">
      {side(l, -1)}{" "}
      {out.length > 0 ? (
        <del className="text-ink-2 decoration-grease decoration-[2.5px]">
          {long ? `${out.slice(0, 4).join(" ")} \u2026 ${out.slice(-2).join(" ")}` : out.join(" ")}
        </del>
      ) : (
        <span
          role="img"
          aria-label="join"
          className="mx-0.5 inline-block h-3.5 w-1 -skew-x-[24deg] bg-steel-3"
        />
      )}{" "}
      {side(r, 1)}
    </p>
  );
}

/** The key that does the same. Screen readers have the shortcuts sheet. */
const Key = ({ k }: { k: string }) => (
  <span aria-hidden="true" className="text-sm font-[450] opacity-75">
    {k}
  </span>
);

export function CheckPanel() {
  const p = useApp((s) => s.project) as Project;
  const timing = useApp((s) => s.timing);
  const splice = useApp((s) => s.splice);
  const strict = useApp((s) => s.settings?.strict ?? false);
  const playing = useApp((s) => s.playing);
  const { list, at, auto, passed } = useCheck();
  const all = timing.splices;
  const ask = needsEar(timing);
  const left = all.filter((s) => !s.ok).length;
  const s = all.find((x) => x.left === splice);

  if (!all.length)
    return (
      <Empty title="No joins yet">
        Select words on the tape and press Delete. The sound follows, and every join appears here so you can
        hear it before anyone else does.
      </Empty>
    );
  return (
    <div className={list ? "grid gap-3 px-4 pt-3 pb-2" : "grid gap-4 p-4"}>
      {!list && (
        <section>
          {ask.length ? (
            <>
              <h3 className="text-lg font-[650]">{count(ask.length, "join needs", "joins need")} your ear</h3>
              <p className="mt-1 text-ink-2">
                {count(all.length, "join")} in {clock(timing.length)}. Listening to{" "}
                {ask.length === 1 ? "this one takes" : "these takes"} about{" "}
                {span(Math.max(4000, ask.length * EACH))}, instead of the whole episode.
              </p>
              <div className="mt-3 flex flex-wrap gap-2">
                <Btn kind="main" icon="ear" onClick={() => begin()}>
                  Listen to {ask.length === 1 ? "it" : `these ${ask.length}`}
                </Btn>
                {left > ask.length && (
                  <Btn kind="quiet" onClick={() => begin(true, true)}>
                    Play all {left}
                  </Btn>
                )}
              </div>
            </>
          ) : (
            <>
              <h3 className="text-lg font-[650]">No join stands out</h3>
              <p className="mt-1 text-ink-2">
                {all.length === 1 ? "The one join" : `All ${all.length} joins`} either measured well or{" "}
                {all.length === 1 ? "was" : "were"} approved by you. Wordsplice can miss one, so a quick
                listen is still worth it before you publish.
              </p>
              {left > 0 && (
                <Btn className="mt-3" icon="ear" onClick={() => begin(true, true)}>
                  {left === 1 ? "Play it" : `Play all ${left} in a row, ${span(left * EACH)}`}
                </Btn>
              )}
            </>
          )}
          <div className="mt-3 flex items-center justify-between gap-3">
            <span>
              Strict
              <span className="block text-sm text-ink-2">Asks about more joins and misses fewer.</span>
            </span>
            <Switch label="Strict" checked={strict} onChange={(strict) => changeSettings({ strict })} />
          </div>
        </section>
      )}
      {list && (
        <section>
          <div className="flex items-center justify-between gap-2">
            <h3 className="tnum text-lg font-[650]">
              Join {at + 1} of {list.length}
            </h3>
            <Btn small kind="quiet" onClick={stop}>
              Stop
            </Btn>
          </div>
          <div className="mt-2 flex h-2 gap-[3px]" aria-hidden="true">
            {list.length <= 60 &&
              list.map((k, i) => (
                <span
                  key={k}
                  className={`flex-1 -skew-x-[24deg] ${i < at ? "bg-oxide" : i === at ? "bg-grease" : "bg-line"}`}
                />
              ))}
          </div>
          {passed > 0 && <p className="text-sm text-ink-2">{count(passed, "join")} approved so far</p>}
        </section>
      )}
      {s ? (
        <section aria-label="This join" className="border-t border-line pt-3">
          <Around s={s} p={p} />
          <Verdict s={s} />
          <div className="mt-3 grid grid-cols-1 gap-1.5 [&>button]:justify-start [&>button>span:last-child]:ml-auto">
            <Btn small icon="play" onClick={() => hear(s)}>
              Hear it again <Key k="H" />
            </Btn>
            <Btn small kind="main" icon="check" onClick={() => approve(s)} disabled={s.ok && !list}>
              {s.ok ? "Approved" : "Sounds fine"} <Key k="Enter" />
            </Btn>
            <Btn small icon="split" onClick={() => void another(s)}>
              Try another place <Key k="T" />
            </Btn>
            <Btn small icon="restore" onClick={() => void bringBack(s)}>
              {wayBack(s)} <Key k="B" />
            </Btn>
          </div>
          {(p.doc.seams[s.left]?.alt ?? 0) > 0 && (
            <p className="mt-2 text-sm text-ink-2">{`Place ${(p.doc.seams[s.left]?.alt ?? 0) + 1} of 5.`}</p>
          )}
          <span className="sr-only" aria-live="polite">
            {playing ? "Playing the join" : ""}
          </span>
        </section>
      ) : (
        !list && (
          <section className="border-t border-line pt-3">
            <ul className="grid" aria-label="Joins that need an ear">
              {ask.slice(0, 40).map((x) => (
                <li key={x.left}>
                  <button
                    type="button"
                    onClick={() => hear(x)}
                    className="flex w-full gap-3 rounded-md px-1.5 py-1.5 text-left hover:bg-bench-2"
                  >
                    <span className="tnum w-11 shrink-0 text-right text-ink-2">{clock(x.at)}</span>
                    <span className="min-w-0 flex-1 truncate">
                      {wordText(p.doc, p.words, x.left)} <span className="text-grease">/</span>{" "}
                      {wordText(p.doc, p.words, x.right)}
                    </span>
                  </button>
                </li>
              ))}
              {ask.length > 40 && <li className="px-1.5 pt-1 text-ink-2">and {ask.length - 40} more</li>}
            </ul>
            <button
              type="button"
              className="mt-1 px-1.5 text-ink-2 underline hover:text-ink"
              onClick={() => run("nextJoin")}
            >
              Go through the joins one by one
            </button>
          </section>
        )
      )}
      {s && list && (
        <div className="grid gap-1">
          <div className="flex justify-between">
            <Btn small kind="quiet" icon="left" disabled={at === 0} onClick={() => go(-1)}>
              Previous
            </Btn>
            <Btn small kind="quiet" onClick={() => go(1)}>
              {at + 1 < list.length ? "Next" : "Finish"} <Key k="N" />
            </Btn>
          </div>
          <span className="flex items-center justify-between gap-2">
            Go on by itself
            <Switch label="Go on by itself" checked={auto} onChange={(v) => useCheck.setState({ auto: v })} />
          </span>
        </div>
      )}
    </div>
  );
}

function Verdict({ s }: { s: Splice }) {
  if (s.ok) return <p className="mt-2 text-ok">You approved this join.</p>;
  const doc = get().project?.doc;
  if (doc && (s.risk < 20 || !s.why.length))
    return <p className="mt-2 text-ink-2">Nothing here should be audible.</p>;
  return (
    <ul className="mt-2 grid gap-0.5 text-ink-2">
      {s.why.slice(0, 3).map((w) => (
        <li key={w} className="flex gap-2">
          <span className={`mt-[7px] h-1.5 w-1.5 shrink-0 ${s.ask ? "bg-grease" : "bg-steel-3"}`} />
          {WHY[w]}
        </li>
      ))}
    </ul>
  );
}

export function Empty({
  title,
  children,
  action,
}: {
  title: string;
  children: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="grid justify-items-start gap-2 p-4">
      <h3 className="text-lg font-[650]">{title}</h3>
      <p className="text-ink-2">{children}</p>
      {action}
    </div>
  );
}
