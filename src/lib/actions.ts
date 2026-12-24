// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** Everything somebody can do, once. Buttons, menus, keys and the palette all use this list. */
import type { IconName } from "@/components/icons";
import { another, approve, begin, bringBack, go, hear, needsEar, stop, useCheck } from "./check";
import { mark, move, newId } from "./doc";
import { ipc } from "./ipc";
import {
  attempt,
  edit,
  get,
  head,
  leave,
  madeFor,
  moveHead,
  open,
  redo,
  refresh,
  saveView,
  say,
  set,
  undo,
} from "./store";
import { wordAt } from "./timing";

export type Group = "Edit" | "Play" | "Check" | "View" | "Project" | "App";
export interface Action {
  id: string;
  label: string | (() => string);
  group: Group;
  icon?: IconName;
  /** As shown. The first is also what is pressed. */
  keys?: string[];
  when?: () => boolean;
  run: () => unknown;
  /** Works while typing in a field too. */
  always?: boolean;
  hidden?: boolean;
}

export const range = (): [number, number] | null => {
  const s = get().sel;
  return s ? [Math.min(s.a, s.f), Math.max(s.a, s.f) + 1] : null;
};
const inProject = () => !!get().project;
const picked = () => inProject() && !!range();
const visible = (k: number) => {
  const { project, showCuts } = get();
  return !!project && k >= 0 && k < project.tape.ids.length && (showCuts || !project.tape.cut[k]);
};
/** The next position that can be seen, or -1. */
export function next(from: number, step: 1 | -1): number {
  const n = get().project?.tape.ids.length ?? 0;
  for (let k = from + step; k >= 0 && k < n; k += step) if (visible(k)) return k;
  return -1;
}
export const startOf = (k: number): number => {
  const { project, timing } = get();
  if (!project) return 0;
  // A cut word has no time of its own, so the next kept one speaks for it.
  for (let i = k; i < project.tape.ids.length; i++) {
    const s = timing.words[(project.tape.ids[i] as number) * 2] ?? -1;
    if (s >= 0) return s;
  }
  return timing.length;
};

export function select(a: number, f = a, seek = true) {
  set({ sel: { a, f }, splice: null });
  if (seek && !get().playing) {
    const ms = startOf(Math.min(a, f));
    moveHead(ms);
    void ipc.seek(ms);
  }
}
export function step(dir: 1 | -1, extend: boolean) {
  const { sel, project } = get();
  if (!project) return;
  const k = sel ? next(sel.f, dir) : here();
  if (k < 0) return;
  if (extend && sel) set({ sel: { a: sel.a, f: k } });
  else select(k);
}
/** The position under the playhead. */
export function here(): number {
  const { project, timing } = get();
  if (!project) return -1;
  const i = Math.max(0, wordAt(timing, head.ms));
  const w = timing.order[i];
  return w === undefined ? next(-1, 1) : (project.tape.at[w] ?? -1);
}

const words = (a: number, b: number) => {
  const p = get().project;
  if (!p) return "";
  const t: string[] = [];
  for (let k = a; k < b && t.length < 5; k++) {
    const w = p.tape.ids[k] as number;
    const x = p.doc.text[w] ?? p.words[w]?.t;
    if (x && (get().showCuts || !p.tape.cut[k])) t.push(x);
  }
  return `\u201c${t.join(" ")}${b - a > 5 ? "\u2026" : ""}\u201d`;
};

export function cut(back = false) {
  const p = get().project;
  let r = range();
  if (!p || !r) return;
  if (r[1] - r[0] === 1 && p.tape.cut[r[0]]) return;
  edit(`Cut ${words(r[0], r[1])}`, (d) => mark(d, p.tape, r?.[0] ?? 0, r?.[1] ?? 0, "hand"));
  // The next word is ready to be cut, as in any text editor.
  const k = back ? next(r[0], -1) : next(r[1] - 1, 1);
  const to = k >= 0 ? k : next(r[0], -1);
  r = null;
  set({ sel: to >= 0 ? { a: to, f: to } : null });
  if (!get().playing && to >= 0) moveHead(startOf(to));
}
export function restore() {
  const p = get().project;
  const r = range();
  if (!p || !r) return;
  let [a, b] = r;
  // With cuts out of sight, whatever touches the selection comes back.
  if (!get().showCuts) {
    while (a > 0 && p.tape.cut[a - 1]) a--;
    while (b < p.tape.ids.length && p.tape.cut[b]) b++;
  }
  edit("Restore words", (d) => mark(d, p.tape, a, b, undefined));
}
export function moveTo(from: number, to: number, dest: number) {
  const p = get().project;
  if (!p || (dest >= from && dest <= to)) return;
  edit(`Move ${words(from, to)}`, (d) => move(d, p.tape, from, to, dest));
  const at = dest > from ? dest - (to - from) : dest;
  set({ sel: { a: at, f: at + (to - from) - 1 } });
}
function lift() {
  const p = get().project;
  const r = range();
  if (!p || !r) return;
  const ids = Array.from(p.tape.ids.subarray(r[0], r[1]));
  set({ copied: { ids } });
  say({
    kind: "info",
    text: `${words(r[0], r[1])} is ready to move. Select a word and press Ctrl+V to put it after that word.`,
  });
}
function drop() {
  const { copied, project: p } = get();
  const r = range();
  if (!copied || !p || !r) return;
  const from = p.tape.at[copied.ids[0] as number] ?? -1;
  if (from < 0) return;
  let to = from + 1;
  while (to - from < copied.ids.length && p.tape.ids[to] === copied.ids[to - from]) to++;
  moveTo(from, to, r[1]);
  set({ copied: null });
}
export function togglePlay() {
  const { playing, project } = get();
  if (!project) return;
  if (playing) return void ipc.pause();
  if (!get().timing.length) return;
  if (useCheck.getState().list) useCheck.setState({ auto: false });
  set({ follow: true });
  const ms = head.ms >= get().timing.length - 40 ? 0 : head.ms;
  void attempt(ipc.play(Math.round(ms), null));
}
export function seek(ms: number) {
  const t = Math.round(Math.max(0, Math.min(ms, get().timing.length)));
  moveHead(t);
  void ipc.seek(t);
}
export function addChapter(word: number | null, title = "New chapter") {
  edit("Add a chapter", (d) =>
    d.chapters.some((c) => c.word === word)
      ? d
      : { ...d, chapters: [...d.chapters, { id: newId(), word, title }] },
  );
  set({ panel: "notes" });
}
export const newProject = async (then?: "import" | "record") => {
  const day = new Date().toLocaleDateString([], { day: "numeric", month: "long" });
  const id = await attempt(ipc.createProject(`Recording of ${day}`));
  if (!id) return;
  madeFor(id);
  await open(id);
  void refresh();
  if (then) set({ dialog: then });
};
const dialog = (d: NonNullable<ReturnType<typeof get>["dialog"]>) => () => set({ dialog: d });
const current = () => get().timing.splices.find((s) => s.left === get().splice);

/** What the Tidy panel would do now. It is only there while the panel is open with something ticked. */
export const ticked: { apply: (() => void) | null } = { apply: null };

export const actions: Action[] = [
  {
    id: "applyTidy",
    label: "Apply everything ticked in Tidy",
    group: "Edit",
    keys: ["Ctrl+Enter"],
    when: () => !!ticked.apply,
    run: () => ticked.apply?.(),
  },
  {
    id: "cut",
    label: "Cut the selected words",
    group: "Edit",
    icon: "cut",
    keys: ["Delete"],
    when: picked,
    run: () => cut(),
  },
  {
    id: "cutBack",
    label: "Cut and step back",
    group: "Edit",
    keys: ["Backspace"],
    when: picked,
    run: () => cut(true),
    hidden: true,
  },
  {
    id: "restore",
    label: "Restore cut words",
    group: "Edit",
    icon: "restore",
    keys: ["R"],
    when: picked,
    run: restore,
  },
  {
    id: "undo",
    label: "Undo",
    group: "Edit",
    icon: "undo",
    keys: ["Ctrl+Z"],
    when: () => get().undo.length > 0,
    run: undo,
  },
  {
    id: "redo",
    label: "Redo",
    group: "Edit",
    icon: "redo",
    keys: ["Ctrl+Y", "Ctrl+Shift+Z"],
    when: () => get().redo.length > 0,
    run: redo,
  },
  {
    id: "all",
    label: "Select everything",
    group: "Edit",
    keys: ["Ctrl+A"],
    when: inProject,
    run: () => {
      const n = get().project?.tape.ids.length ?? 0;
      const [a, f] = [next(-1, 1), next(n, -1)];
      if (a >= 0) set({ sel: { a, f } });
    },
  },
  { id: "lift", label: "Pick up words to move", group: "Edit", keys: ["Ctrl+X"], when: picked, run: lift },
  {
    id: "drop",
    label: "Put the words here",
    group: "Edit",
    keys: ["Ctrl+V"],
    when: () => picked() && !!get().copied,
    run: drop,
  },
  {
    id: "copy",
    label: "Copy as text",
    group: "Edit",
    icon: "copy",
    keys: ["Ctrl+C"],
    when: picked,
    run: copyText,
  },
  {
    id: "word",
    label: "Correct the word or its edges",
    group: "Edit",
    icon: "edit",
    keys: ["E", "F2"],
    when: picked,
    run: () => window.dispatchEvent(new CustomEvent("edit-word")),
  },
  {
    id: "pause",
    label: "Change the pause after a word",
    group: "Edit",
    keys: ["P"],
    when: picked,
    run: () => window.dispatchEvent(new CustomEvent("edit-pause")),
  },
  {
    id: "chapter",
    label: "Start a chapter here",
    group: "Edit",
    icon: "chapter",
    keys: ["C"],
    when: inProject,
    run: () => {
      const k = range()?.[0] ?? here();
      const w = get().project?.tape.ids[k];
      addChapter(w ?? null);
    },
  },
  {
    id: "find",
    label: "Find words",
    group: "Edit",
    icon: "search",
    keys: ["Ctrl+F"],
    when: inProject,
    always: true,
    run: () => set({ find: { text: get().find?.text ?? "", at: 0, replace: false } }),
  },
  {
    id: "replace",
    label: "Find and correct spelling",
    group: "Edit",
    keys: ["Ctrl+H"],
    when: inProject,
    always: true,
    run: () => set({ find: { text: get().find?.text ?? "", at: 0, replace: true } }),
  },

  {
    id: "play",
    label: () => (get().playing ? "Pause" : "Play"),
    group: "Play",
    icon: "play",
    keys: ["Space"],
    when: inProject,
    run: togglePlay,
  },
  {
    id: "playSel",
    label: "Play the selection",
    group: "Play",
    keys: ["Shift+Space"],
    when: picked,
    run: () => {
      const r = range();
      const { project, timing } = get();
      if (!r || !project) return;
      let end = 0;
      for (let k = r[0]; k < r[1]; k++)
        end = Math.max(end, timing.words[(project.tape.ids[k] as number) * 2 + 1] ?? 0);
      if (end) void attempt(ipc.play(startOf(r[0]), end + 60));
    },
  },
  {
    id: "start",
    label: "Go to the start",
    group: "Play",
    icon: "back",
    keys: ["Ctrl+Home"],
    when: inProject,
    run: () => {
      seek(0);
      set({ follow: true });
    },
  },
  {
    id: "rew",
    label: "Back 5 seconds",
    group: "Play",
    keys: ["J"],
    when: inProject,
    run: () => seek(head.ms - 5000),
  },
  {
    id: "fwd",
    label: "Forward 5 seconds",
    group: "Play",
    keys: ["L"],
    when: inProject,
    run: () => seek(head.ms + 5000),
  },
  { id: "slower", label: "Play slower", group: "Play", keys: ["["], when: inProject, run: () => speed(-1) },
  { id: "faster", label: "Play faster", group: "Play", keys: ["]"], when: inProject, run: () => speed(1) },

  {
    id: "check",
    label: "Listen to the joins that need an ear",
    group: "Check",
    icon: "ear",
    keys: ["F8"],
    when: () => needsEar(get().timing).length > 0,
    run: () => begin(),
  },
  {
    id: "checkAll",
    label: "Listen to every join",
    group: "Check",
    keys: ["Shift+F8"],
    when: () => get().timing.splices.some((s) => !s.ok),
    run: () => begin(true, true),
  },
  {
    id: "fine",
    label: "Sounds fine",
    group: "Check",
    icon: "check",
    keys: ["Enter"],
    when: () => !!current(),
    run: () => {
      const s = current();
      if (s) approve(s);
    },
  },
  {
    id: "again",
    label: "Hear the join again",
    group: "Check",
    keys: ["H"],
    when: () => !!current(),
    run: () => hear(current()),
  },
  {
    id: "other",
    label: "Try another place for the join",
    group: "Check",
    keys: ["T"],
    when: () => !!current(),
    run: () => {
      const s = current();
      if (s) void another(s);
    },
  },
  {
    id: "back",
    label: "Bring the words back",
    group: "Check",
    keys: ["B"],
    when: () => !!current(),
    run: () => {
      const s = current();
      if (s) void bringBack(s);
    },
  },
  {
    id: "nextJoin",
    label: "Next join",
    group: "Check",
    keys: ["N"],
    when: () => get().timing.splices.length > 0,
    run: () => (useCheck.getState().list ? go(1) : joinFrom(1)),
  },
  {
    id: "prevJoin",
    label: "Previous join",
    group: "Check",
    keys: ["Shift+N"],
    when: () => get().timing.splices.length > 0,
    run: () => (useCheck.getState().list ? go(-1) : joinFrom(-1)),
  },
  {
    id: "stopCheck",
    label: "Stop listening through",
    group: "Check",
    keys: ["Escape"],
    when: () => !!useCheck.getState().list,
    run: stop,
  },

  {
    id: "cuts",
    label: () => (get().showCuts ? "Hide cut words" : "Show cut words"),
    group: "View",
    keys: ["X"],
    when: inProject,
    run: () => {
      set({ showCuts: !get().showCuts, sel: null });
      saveView();
    },
  },
  {
    id: "pCheck",
    label: "Joins panel",
    group: "View",
    icon: "ear",
    keys: ["Ctrl+1"],
    when: inProject,
    run: () => set({ panel: "check" }),
  },
  {
    id: "pTidy",
    label: "Tidy panel",
    group: "View",
    icon: "tidy",
    keys: ["Ctrl+2"],
    when: inProject,
    run: () => set({ panel: "tidy" }),
  },
  {
    id: "pVoices",
    label: "Voices panel",
    group: "View",
    icon: "voice",
    keys: ["Ctrl+3"],
    when: inProject,
    run: () => set({ panel: "voices" }),
  },
  {
    id: "pMusic",
    label: "Music panel",
    group: "View",
    icon: "music",
    keys: ["Ctrl+4"],
    when: inProject,
    run: () => set({ panel: "music" }),
  },
  {
    id: "pNotes",
    label: "Chapters and notes panel",
    group: "View",
    icon: "notes",
    keys: ["Ctrl+5"],
    when: inProject,
    run: () => set({ panel: "notes" }),
  },
  {
    id: "panel",
    label: () => (get().panel ? "Hide the side panel" : "Show the side panel"),
    group: "View",
    icon: "panel",
    keys: ["Ctrl+B"],
    when: inProject,
    run: () => set({ panel: get().panel ? null : "check" }),
  },

  {
    id: "import",
    label: "Import sound",
    group: "Project",
    icon: "import",
    keys: ["Ctrl+I"],
    run: () => (inProject() ? set({ dialog: "import" }) : newProject("import")),
  },
  {
    id: "record",
    label: "Record",
    group: "Project",
    icon: "mic",
    keys: ["Ctrl+R"],
    when: () => !get().recording,
    run: () => (inProject() ? set({ dialog: "record" }) : newProject("record")),
  },
  {
    id: "export",
    label: "Export the episode",
    group: "Project",
    icon: "export",
    keys: ["Ctrl+E"],
    when: inProject,
    run: dialog("export"),
  },
  {
    id: "clip",
    label: "Make an audiogram clip",
    group: "Project",
    icon: "film",
    when: picked,
    run: dialog("clip"),
  },
  {
    id: "next",
    label: "Start the next episode like this one",
    group: "Project",
    icon: "next",
    when: inProject,
    run: dialog("next"),
  },
  {
    id: "history",
    label: "Version history",
    group: "Project",
    icon: "history",
    when: inProject,
    run: dialog("history"),
  },
  {
    id: "pack",
    label: "Save a copy as a project file",
    group: "Project",
    icon: "folder",
    when: inProject,
    run: () => {
      const p = get().project;
      if (p) void attempt(ipc.exportProject(p.row.id));
    },
  },
  { id: "shelf", label: "Back to all projects", group: "Project", icon: "left", when: inProject, run: leave },
  {
    id: "new",
    label: "New project",
    group: "Project",
    icon: "add",
    keys: ["Ctrl+N"],
    run: () => newProject(),
  },
  {
    id: "openFile",
    label: "Open a project file",
    group: "Project",
    icon: "folder",
    keys: ["Ctrl+O"],
    run: () => attempt(ipc.importProject()),
  },

  {
    id: "palette",
    label: "Find a command",
    group: "App",
    icon: "search",
    keys: ["Ctrl+K"],
    always: true,
    hidden: true,
    run: dialog("palette"),
  },
  { id: "models", label: "Speech models", group: "App", run: dialog("models") },
  {
    id: "settings",
    label: "Settings",
    group: "App",
    icon: "settings",
    keys: ["Ctrl+,"],
    always: true,
    run: () => set({ dialog: "settings", settingsTab: "general" }),
  },
  {
    id: "keys",
    label: "Keyboard shortcuts",
    group: "App",
    icon: "keys",
    keys: ["F1", "?"],
    run: dialog("shortcuts"),
  },
];

function joinFrom(dir: 1 | -1) {
  const t = get().timing.splices;
  const s =
    dir > 0
      ? (t.find((x) => x.at > head.ms + BEFORE_NEXT) ?? t[0])
      : (t.findLast((x) => x.at < head.ms - 10) ?? t.at(-1));
  hear(s);
}
const BEFORE_NEXT = 1800;

const SPEEDS = [0.75, 1, 1.25, 1.5, 1.75, 2];
export function speed(dir: 1 | -1) {
  const i = SPEEDS.indexOf(get().speed);
  const v = SPEEDS[Math.max(0, Math.min(SPEEDS.length - 1, i + dir))] as number;
  set({ speed: v });
  void ipc.setSpeed(v);
}
export async function copyText() {
  const p = get().project;
  const r = range();
  if (!p || !r) return;
  const t: string[] = [];
  for (let k = r[0]; k < r[1]; k++) {
    const w = p.tape.ids[k] as number;
    if (!p.tape.cut[k]) t.push(p.doc.text[w] ?? p.words[w]?.t ?? "");
  }
  await navigator.clipboard.writeText(t.filter(Boolean).join(" "));
  say({ kind: "done", text: "Copied as text." });
}

export const action = (id: string) => actions.find((a) => a.id === id) as Action;
export const labelOf = (a: Action) => (typeof a.label === "function" ? a.label() : a.label);
export function run(id: string) {
  const a = action(id);
  if (!a.when || a.when()) return a.run();
}

function pressed(e: KeyboardEvent): string {
  const k = e.key === " " ? "Space" : e.key.length === 1 ? e.key.toUpperCase() : e.key;
  // "?" already needs Shift on most keyboards.
  const shift = e.shiftKey && (e.key.length > 1 || e.key === " " || /[a-z]/i.test(e.key));
  return `${e.ctrlKey ? "Ctrl+" : ""}${e.altKey ? "Alt+" : ""}${shift ? "Shift+" : ""}${k}`;
}
export function onKey(e: KeyboardEvent) {
  if (e.defaultPrevented || e.isComposing) return;
  const el = e.target as HTMLElement;
  const typing = !!el.closest("input:not([type=range]):not([type=checkbox]), textarea, [contenteditable]");
  const open = !!get().dialog || !!get().closing;
  const key = pressed(e);
  const a = actions.find((x) => x.keys?.includes(key));
  if (!a || (open && a.id !== "palette") || (typing && !a.always)) return;
  // Space and Enter belong to whatever button or menu has the focus.
  if (
    (key === "Space" || key === "Enter") &&
    el.closest(
      "button, [role=menu], [role=listbox]:not([data-tape]), a, [role=switch], [role=checkbox], [role=tab]",
    )
  )
    return;
  if (el.closest("[role=menu], [role=slider], input[type=range]") && !e.ctrlKey) return;
  if (a.when && !a.when()) return;
  e.preventDefault();
  void a.run();
}
