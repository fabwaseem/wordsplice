// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { create } from "zustand";
import { flatten, speakers, type Tape } from "./doc";
import {
  type AppError,
  type AppEvent,
  asError,
  type Doc,
  type Find,
  type Info,
  ipc,
  type Job,
  type Loudness,
  type ModelRow,
  type Picked,
  type ProjectRow,
  type RecordingStatus,
  type Settings,
  type Source,
  type Take,
  type Word,
} from "./ipc";
import { decode, EMPTY, judge, type Timing, wordAt } from "./timing";

export type PanelName = "check" | "tidy" | "voices" | "music" | "notes";
export type DialogName =
  | "import"
  | "record"
  | "export"
  | "clip"
  | "models"
  | "settings"
  | "history"
  | "shortcuts"
  | "palette"
  | "next"
  | null;

export interface Notice {
  id: number;
  kind: "info" | "error" | "done";
  text: string;
  hint?: string;
  action?: { label: string; run: () => void };
  /** Stays until it is closed. */
  stay?: boolean;
}

interface Step {
  doc: Doc;
  label: string;
}

export interface Project {
  row: ProjectRow;
  rev: number;
  doc: Doc;
  takes: Take[];
  words: Word[];
  sources: Source[];
  tape: Tape;
  who: Uint8Array;
}

export interface Sel {
  /** Positions on the tape. The one that stays, and the one that moves. */
  a: number;
  f: number;
}

interface State {
  ready: boolean;
  projects: ProjectRow[] | null;
  opening: string | null;
  project: Project | null;
  timing: Timing;
  undo: Step[];
  redo: Step[];
  saving: "saved" | "saving" | "failed";
  sel: Sel | null;
  /** The join that is being looked at, by the word before it. */
  splice: number | null;
  showCuts: boolean;
  follow: boolean;
  panel: PanelName | null;
  zoom: number;
  loud: { loudness: Loudness; gain: number } | null;
  playing: boolean;
  speed: number;
  jobs: Job[];
  recording: RecordingStatus | null;
  tracks: Record<number, { state: string; message: string | null }>;
  download: { model: string; done: number; total: number } | null;
  models: ModelRow[] | null;
  settings: Settings | null;
  info: Info | null;
  notices: Notice[];
  dialog: DialogName;
  settingsTab: string;
  dropped: Picked[] | null;
  dragOver: boolean;
  closing: "recording" | "export" | "import" | null;
  finds: Find[] | null;
  find: { text: string; at: number; replace: boolean } | null;
  copied: { ids: number[] } | null;
  /** The import dialog was opened to add music. */
  importMusic: boolean;
  /** The piece of music that is chosen. */
  clip: string | null;
}

export const useApp = create<State>(() => ({
  ready: false,
  projects: null,
  opening: null,
  project: null,
  timing: EMPTY,
  undo: [],
  redo: [],
  saving: "saved",
  sel: null,
  splice: null,
  showCuts: false,
  follow: true,
  panel: "check",
  zoom: 0,
  loud: null,
  playing: false,
  speed: 1,
  jobs: [],
  recording: null,
  tracks: {},
  download: null,
  models: null,
  settings: null,
  info: null,
  notices: [],
  dialog: null,
  settingsTab: "general",
  dropped: null,
  dragOver: false,
  closing: null,
  finds: null,
  find: null,
  copied: null,
  clip: null,
  importMusic: false,
}));
export const set = useApp.setState;
export const get = useApp.getState;

// ---- The playhead moves up to fifty times a second, so it lives outside React.
export const head = { ms: 0, left: 0, right: 0, word: -1 };
const watchers = new Set<() => void>();
export const watchHead = (f: () => void) => {
  watchers.add(f);
  f();
  return () => {
    watchers.delete(f);
  };
};
export function moveHead(ms: number, left = 0, right = 0) {
  head.ms = ms;
  head.left = left;
  head.right = right;
  const t = get().timing;
  const k = wordAt(t, ms);
  head.word = k < 0 ? -1 : (t.order[k] as number);
  for (const f of watchers) f();
}
export const levels: number[] = [];

// ---- Notices
let nextId = 1;
export function say(n: Omit<Notice, "id">) {
  const id = nextId++;
  set((s) => ({ notices: [...s.notices.filter((x) => x.text !== n.text), { ...n, id }].slice(-4) }));
  if (!n.stay && n.kind !== "error") setTimeout(() => hush(id), n.action ? 9000 : 5000);
}
export const hush = (id: number) => set((s) => ({ notices: s.notices.filter((n) => n.id !== id) }));
export function trouble(e: unknown) {
  const x: AppError = asError(e);
  if (x.code === "cancelled") return;
  say({ kind: "error", text: x.message, hint: x.hint });
}
/** Runs something and shows what went wrong, if anything did. */
export async function attempt<T>(work: Promise<T> | (() => Promise<T>)): Promise<T | undefined> {
  try {
    return await (typeof work === "function" ? work() : work);
  } catch (e) {
    trouble(e);
    return undefined;
  }
}

// ---- Edits
const derive = (p: Omit<Project, "tape" | "who">): Project => ({
  ...p,
  tape: flatten(p.doc.tape, p.words.length),
  who: speakers(p.doc, p.takes, p.words),
});

let lastKey = "";
let lastAt = 0;
/** Every change goes through here. Changes with the same key join into one step to undo. */
export function edit(label: string, f: (d: Doc) => Doc, key = "") {
  const { project, undo } = get();
  if (!project) return;
  const doc = f(project.doc);
  if (doc === project.doc) return;
  const joined = key !== "" && key === lastKey && Date.now() - lastAt < 1500;
  lastKey = key;
  lastAt = Date.now();
  set({
    project: derive({ ...project, doc }),
    undo: joined ? undo : [...undo.slice(-199), { doc: project.doc, label }],
    redo: [],
    finds: null,
  });
  save();
}
function swap(from: "undo" | "redo", to: "undo" | "redo") {
  const s = get();
  const step = s[from].at(-1);
  if (!step || !s.project) return;
  lastKey = "";
  set({
    project: derive({ ...s.project, doc: step.doc }),
    [from]: s[from].slice(0, -1),
    [to]: [...s[to], { doc: s.project.doc, label: step.label }],
    finds: null,
    splice: null,
  } as Partial<State>);
  save();
}
export const undo = () => swap("undo", "redo");
export const redo = () => swap("redo", "undo");

let running: Promise<void> | null = null;
let again = false;
let measureTimer = 0;
/** One save at a time; the newest document wins. */
export function save(): Promise<void> {
  set({ saving: "saving" });
  if (running) {
    again = true;
    return running;
  }
  running = (async () => {
    do {
      again = false;
      const p = get().project;
      if (!p) break;
      try {
        const timing = decode(await ipc.saveDoc(p.row.id, p.rev, p.doc));
        if (get().project?.row.id === p.row.id) {
          set({ timing });
          moveHead(Math.min(head.ms, timing.length));
        }
      } catch (e) {
        const x = asError(e);
        if (x.code === "stale") {
          await open(p.row.id, x.message);
        } else {
          set({ saving: "failed" });
          say({
            kind: "error",
            text: x.message,
            hint: x.hint,
            stay: true,
            action: { label: "Save again", run: () => void save() },
          });
          running = null;
          return;
        }
      }
    } while (again);
    running = null;
    set({ saving: "saved" });
    measureSoon();
  })();
  return running;
}
export function measureSoon(ms = 1800) {
  clearTimeout(measureTimer);
  measureTimer = window.setTimeout(() => {
    const p = get().project;
    if (!p?.takes.length) return;
    if (get().playing) return measureSoon(3000);
    ipc.measure(p.row.id).catch(() => {});
  }, ms);
}

// ---- Projects
export async function open(id: string, why?: string | null) {
  const same = get().project?.row.id === id;
  if (!same) set({ opening: id });
  try {
    const d = await ipc.openProject(id);
    const timing = decode(await ipc.getTiming(id));
    const old = get().project;
    // Undo still makes sense after a reload only if the words are the same.
    const keep = same && old?.words.length === d.words.length;
    set({
      project: derive(d),
      timing,
      opening: null,
      saving: "saved",
      undo: keep && old ? [...get().undo, { doc: old.doc, label: "that change" }] : [],
      redo: [],
      finds: null,
      sel: null,
      splice: null,
      ...(same
        ? {}
        : {
            loud: null,
            playing: false,
            find: null,
            showCuts: d.view.showCuts ?? false,
            panel: (d.view.panel as PanelName | undefined) ?? "check",
            zoom: d.view.zoom ?? 0,
          }),
    });
    if (!same) moveHead(Math.min(d.view.playhead ?? 0, timing.length));
    if (why) say({ kind: "info", text: why });
    measureSoon(600);
  } catch (e) {
    set({ opening: null });
    if (same) set({ project: null });
    trouble(e);
  }
}
export function saveView() {
  const { project, showCuts, panel, zoom } = get();
  if (project)
    ipc
      .saveView(project.row.id, { playhead: Math.round(head.ms), showCuts, panel: panel ?? "", zoom })
      .catch(() => {});
}
/** A project that was only made to import or record into. */
let untouched: string | null = null;
export const madeFor = (id: string) => {
  untouched = id;
};

export async function leave() {
  await running;
  const { project: p, undo, jobs, recording } = get();
  const empty =
    !!p &&
    p.row.id === untouched &&
    !p.takes.length &&
    !p.doc.music.length &&
    !undo.length &&
    !recording &&
    !jobs.some((j) => j.project === p.row.id);
  if (!empty) saveView();
  await attempt(ipc.closeProject());
  // Changing one's mind leaves nothing behind.
  if (empty) await attempt(ipc.deleteProject(p.row.id));
  set({ project: null, timing: EMPTY, undo: [], redo: [], sel: null, loud: null, playing: false });
  moveHead(0);
  await refresh();
}
export async function refresh() {
  const projects = await attempt(ipc.listProjects());
  if (projects) {
    const p = get().project;
    const row = projects.find((r) => r.id === p?.row.id);
    set({ projects, ...(p && row ? { project: { ...p, row } } : {}) });
  }
}
export const refreshModels = async () => set({ models: (await attempt(ipc.listModels())) ?? get().models });
export function changeSettings(p: Partial<Settings>) {
  const s = get().settings;
  if (!s) return;
  const settings = { ...s, ...p };
  set({ settings });
  if (p.strict !== undefined) set({ timing: judge(get().timing, p.strict) });
  void attempt(ipc.saveSettings(settings));
}

// ---- What the Rust side tells us
type Listener = (e: AppEvent) => void;
const listeners = new Set<Listener>();
export const listen = (f: Listener) => {
  listeners.add(f);
  return () => {
    listeners.delete(f);
  };
};

function on(e: AppEvent) {
  switch (e.type) {
    case "jobs":
      set({ jobs: e.jobs });
      break;
    case "play":
      if (e.event.type === "at") {
        if (get().playing !== e.event.playing) set({ playing: e.event.playing });
        moveHead(e.event.ms, e.event.left, e.event.right);
      } else {
        set({ playing: false });
        trouble(e.event.error);
      }
      break;
    case "reload":
      if (get().project?.row.id === e.project) void open(e.project, e.message);
      void refresh();
      break;
    case "projects":
      void refresh();
      break;
    case "loudness":
      if (get().project?.row.id === e.project) set({ loud: { loudness: e.loudness, gain: e.gain } });
      break;
    case "download":
      if (e.state === "running") set({ download: { model: e.model, done: e.done, total: e.total } });
      else {
        set({ download: null });
        void refreshModels();
        if (e.error) trouble(e.error);
        else if (e.state === "done") say({ kind: "done", text: "The speech model is ready." });
      }
      break;
    case "dropped":
      set({ dropped: e.files, dragOver: false, dialog: e.files.length ? "import" : get().dialog });
      break;
    case "dragOver":
      set({ dragOver: e.over });
      break;
    case "recording":
      set({ recording: e.status, ...(e.status ? {} : { tracks: {} }) });
      break;
    case "level":
      levels[e.track] = e.peak;
      break;
    case "track":
      set((s) => ({ tracks: { ...s.tracks, [e.track]: { state: e.state, message: e.message } } }));
      break;
    case "exported": {
      const name = e.path.split(/[\\/]/).at(-1) ?? e.path;
      const l = e.loudness;
      const measured =
        l?.integrated != null
          ? `Measured ${l.integrated.toFixed(1).replace("-", "\u2212")} LUFS, peak ${(l.truePeak ?? 0).toFixed(1).replace("-", "\u2212")} dBTP.`
          : undefined;
      say({
        kind: "done",
        text: `Saved ${name}`,
        hint: [measured, e.note].filter(Boolean).join(" ") || undefined,
        stay: !!measured,
        action: { label: "Show in folder", run: () => void attempt(ipc.showFile(e.path)) },
      });
      break;
    }
    case "notice":
      say({ kind: "info", text: e.message });
      break;
    case "problem":
      trouble(e.error);
      break;
    case "confirmClose":
      set({ closing: e.reason });
      break;
  }
  for (const f of listeners) f(e);
}

export async function start() {
  try {
    const hello = await ipc.connect(on);
    const [projects, settings, info, models] = await Promise.all([
      ipc.listProjects(),
      ipc.getSettings(),
      ipc.getInfo(),
      ipc.listModels(),
    ]);
    judge(EMPTY, settings?.strict ?? false);
    set({ projects, settings, info, models, jobs: hello.jobs, recording: hello.recording });
  } catch (e) {
    trouble(e);
  }
  set({ ready: true });
}
