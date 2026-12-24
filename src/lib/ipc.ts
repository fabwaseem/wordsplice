// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** Typed access to the Rust side. Types mirror the structs in src-tauri/src. */
import { Channel, invoke } from "@tauri-apps/api/core";

export interface AppError {
  code: string;
  message: string;
  hint: string;
}
export interface Word {
  t: string;
  s: number;
  e: number;
  p: number;
  v: number;
}
export type Cut = "hand" | "filler" | "repeat";
export interface Run {
  a: number;
  b: number;
  cut?: Cut;
}
export interface Clean {
  on: boolean;
  denoise: number;
  lowCut: number;
  body: number;
  mud: number;
  presence: number;
  air: number;
  compress: number;
  deEss: number;
  matchLevel: boolean;
  ride: number;
}
export interface Voice {
  id: string;
  name: string;
  colour: number;
  gain: number;
  mute: boolean;
  solo: boolean;
  clean: Clean;
}
export interface Clip {
  id: string;
  source: string;
  name: string;
  lane: number;
  word: number | null;
  /** Counts from the end of the speech instead. */
  atEnd: boolean;
  shiftMs: number;
  offsetMs: number;
  lenMs: number;
  gain: number;
  fadeIn: number;
  fadeOut: number;
  duck: number;
  curve: { at: number; db: number }[];
  mute: boolean;
}
export interface Chapter {
  id: string;
  word: number | null;
  title: string;
}
export interface Notes {
  title: string;
  show: string;
  summary: string;
  links: string;
}
export interface Doc {
  tape: Run[];
  pauses: Record<number, number>;
  edges: Record<number, [number, number]>;
  seams: Record<number, { to: number; alt: number; ok: boolean }>;
  text: Record<number, string>;
  said: { a: number; b: number; voice: string }[];
  voices: Voice[];
  music: Clip[];
  chapters: Chapter[];
  leadMs: number;
  tailMs: number;
  master: { target: number; ceiling: number };
  notes: Notes;
}
export interface Take {
  id: string;
  name: string;
  base: number;
  count: number;
  lenMs: number;
  tracks: { source: string; voice: string; offsetMs: number }[];
  transcribed: boolean;
}
export interface Source {
  id: string;
  name: string;
  kind: "voice" | "music";
  channels: number;
  frames: number;
}
export interface ProjectRow {
  id: string;
  name: string;
  created: number;
  modified: number;
  lengthMs: number;
  sample: boolean;
  trashed: number | null;
}
export interface ProjectData {
  row: ProjectRow;
  rev: number;
  doc: Doc;
  takes: Take[];
  words: Word[];
  sources: Source[];
  view: View;
}
export interface View {
  scroll?: number;
  playhead?: number;
  zoom?: number;
  panel?: string;
  showCuts?: boolean;
}
export interface VersionRow {
  id: number;
  at: number;
  label: string;
  auto: boolean;
  lengthMs: number;
}
export type FindKind = "filler" | "maybe" | "repeat" | "retake" | "pause" | "sound";
export interface Find {
  kind: FindKind;
  a: number;
  b: number;
  text: string;
  ms: number;
  sure: boolean;
}
export interface TidyOptions {
  pauseOver: number;
  pauseTo: number;
  extra: string;
  language: string;
}
export interface Settings {
  theme: "light" | "dark" | "system";
  language: string;
  model: string;
  names: string;
  textSize: number;
  tidy: TidyOptions;
  exportFormat: Format;
  exportKbps: number;
  exportMono: boolean;
  mic: string | null;
  skipWelcome: boolean;
  /** Ask about more joins. */
  strict: boolean;
}
export type Format = "wav16" | "wav24" | "flac" | "mp3" | "m4a";
export type TextKind = "text" | "markdown" | "srt" | "vtt" | "notes" | "chapters" | "chaptersJson";
export interface ClipOptions {
  fromMs: number;
  toMs: number;
  size: "square" | "tall" | "wide";
  look: "cream" | "oxide" | "steel";
  title: string;
  show: string;
  captions: boolean;
}
export interface Picked {
  token: string;
  name: string;
  bytes: number;
  twoSided: boolean;
}
export interface ImportPlan {
  items: { token: string; name: string; side: number | null }[];
  together: boolean;
  music: boolean;
  after: number | null;
  atMs: number;
}
export type JobKind = "import" | "transcribe" | "export" | "measure";
export interface Job {
  id: string;
  project: string;
  kind: JobKind;
  label: string;
  progress: number | null;
}
export interface Loudness {
  integrated: number | null;
  range: number;
  truePeak: number | null;
}
export interface RecordingStatus {
  project: string;
  elapsedMs: number;
  paused: boolean;
  tracks: string[];
}
export interface ModelRow {
  id: string;
  name: string;
  bytes: number;
  englishOnly: boolean;
  about: string;
  installed: boolean;
  partial: number;
  active: boolean;
}
export interface Info {
  version: string;
  dataDir: string;
  dataBytes: number;
  freeBytes: number | null;
  transcription: boolean;
  development: boolean;
}
export type PlayEvent =
  | { type: "at"; ms: number; playing: boolean; left: number; right: number }
  | { type: "failed"; error: AppError };
export type AppEvent =
  | { type: "jobs"; jobs: Job[] }
  | { type: "play"; event: PlayEvent }
  | { type: "reload"; project: string; message: string | null }
  | { type: "projects" }
  | { type: "loudness"; project: string; loudness: Loudness; gain: number }
  | {
      type: "download";
      model: string;
      done: number;
      total: number;
      state: "running" | "done" | "failed";
      error: AppError | null;
    }
  | { type: "dropped"; files: Picked[] }
  | { type: "dragOver"; over: boolean }
  | { type: "recording"; status: RecordingStatus | null }
  | { type: "level"; track: number; peak: number }
  | {
      type: "track";
      track: number;
      state: "connecting" | "live" | "reconnecting" | "off";
      message: string | null;
    }
  | { type: "exported"; path: string; loudness: Loudness | null; note: string | null }
  | { type: "notice"; message: string }
  | { type: "problem"; error: AppError }
  | { type: "confirmClose"; reason: "recording" | "export" | "import" };

export interface TrackChoice {
  name: string;
  system: boolean;
  device: string | null;
  side: number | null;
}

export function asError(e: unknown): AppError {
  if (e && typeof e === "object" && "message" in e) {
    const x = e as Partial<AppError>;
    return { code: x.code ?? "unknown", message: String(x.message), hint: x.hint ?? "" };
  }
  return { code: "unknown", message: "Something went wrong.", hint: String(e) };
}

const bytes = (cmd: string, args: Record<string, unknown>) => invoke<ArrayBuffer>(cmd, args);

export const ipc = {
  connect: (on: (e: AppEvent) => void) => {
    const events = new Channel<AppEvent>();
    events.onmessage = on;
    return invoke<{ jobs: Job[]; recording: RecordingStatus | null; download: string | null }>("connect", {
      events,
    });
  },
  listProjects: () => invoke<ProjectRow[]>("list_projects"),
  createProject: (title: string) => invoke<string>("create_project", { title }),
  addSample: () => invoke<string>("add_sample"),
  openProject: (id: string) => invoke<ProjectData>("open_project", { id }),
  closeProject: () => invoke<void>("close_project"),
  renameProject: (id: string, title: string) => invoke<void>("rename_project", { id, title }),
  trashProject: (id: string, trashed: boolean) => invoke<void>("trash_project", { id, trashed }),
  deleteProject: (id: string) => invoke<void>("delete_project", { id }),
  duplicateProject: (id: string) => invoke<string>("duplicate_project", { id }),
  nextEpisode: (id: string, title: string) => invoke<string>("next_episode", { id, title }),
  saveDoc: (id: string, rev: number, doc: Doc) => bytes("save_doc", { id, rev, doc }),
  getTiming: (id: string) => bytes("get_timing", { id }),
  saveView: (id: string, view: View) => invoke<void>("save_view", { id, view }),
  getPeaks: (project: string, source: string) => bytes("get_peaks", { project, source }),
  findTidy: (project: string, options: TidyOptions) => invoke<Find[]>("find_tidy", { project, options }),
  listVersions: (project: string) => invoke<VersionRow[]>("list_versions", { project }),
  saveVersion: (project: string, label: string) => invoke<void>("save_version", { project, label }),
  restoreVersion: (project: string, version: number) => invoke<void>("restore_version", { project, version }),
  deleteVersion: (project: string, version: number) => invoke<void>("delete_version", { project, version }),
  cancelJob: (id: string) => invoke<void>("cancel_job", { id }),
  transcribe: (project: string, take: string) => invoke<void>("transcribe", { project, take }),
  shiftTrack: (project: string, take: string, track: number, offsetMs: number) =>
    invoke<void>("shift_track", { project, take, track, offsetMs }),
  play: (fromMs: number, toMs: number | null) => invoke<void>("play", { fromMs, toMs }),
  pause: () => invoke<void>("pause"),
  seek: (ms: number) => invoke<void>("seek", { ms }),
  setSpeed: (speed: number) => invoke<void>("set_speed", { speed }),
  measure: (project: string) => invoke<void>("measure", { project }),
  eqCurve: (clean: Clean, hz: number[]) => invoke<number[]>("eq_curve", { clean, hz }),
  listMicrophones: () => invoke<{ id: string; name: string; default: boolean }[]>("list_microphones"),
  startRecording: (options: { project: string; tracks: TrackChoice[]; after: number | null }) =>
    invoke<void>("start_recording", { options }),
  setPaused: (paused: boolean) => invoke<void>("set_paused", { paused }),
  stopRecording: () => invoke<void>("stop_recording"),
  discardRecording: () => invoke<void>("discard_recording"),
  listModels: () => invoke<ModelRow[]>("list_models"),
  downloadModel: (id: string) => invoke<void>("download_model", { id }),
  cancelDownload: () => invoke<void>("cancel_download"),
  deleteModel: (id: string) => invoke<void>("delete_model", { id }),
  addModelFile: () => invoke<string | null>("add_model_file"),
  pickMedia: () => invoke<Picked[]>("pick_media"),
  importMedia: (project: string, plan: ImportPlan) => invoke<void>("import_media", { project, plan }),
  exportAudio: (
    project: string,
    options: { format: Format; kbps: number; mono: boolean; chapters: boolean },
  ) => invoke<boolean>("export_audio", { project, options }),
  exportFolder: (
    project: string,
    options: { format: Format; kbps: number; mono: boolean; chapters: boolean },
    texts: TextKind[],
  ) => invoke<boolean>("export_folder", { project, options, texts }),
  exportText: (project: string, kind: TextKind) => invoke<boolean>("export_text", { project, kind }),
  getText: (project: string, kind: TextKind) => invoke<string>("get_text", { project, kind }),
  exportClip: (project: string, options: ClipOptions) => invoke<boolean>("export_clip", { project, options }),
  previewClip: (project: string, options: ClipOptions, atMs: number) =>
    bytes("preview_clip", { project, options, atMs }),
  exportProject: (project: string) => invoke<boolean>("export_project", { project }),
  importProject: () => invoke<boolean>("import_project"),
  exportAll: () => invoke<boolean>("export_all"),
  moveLibrary: () => invoke<string | null>("move_library"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  getInfo: () => invoke<Info>("get_info"),
  restart: () => invoke<void>("restart"),
  openPlace: (place: "micPrivacy" | "dataFolder" | "website" | "source" | "releases") =>
    invoke<void>("open_place", { place }),
  showFile: (path: string) => invoke<void>("show_file", { path }),

  finishAndClose: () => invoke<void>("finish_and_close"),
  placeMaxButton: (rect: { x: number; y: number; width: number; height: number }) =>
    invoke<void>("place_max_button", { rect }),
};
