// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

/** Drawn for Wordsplice on a 16 px grid, 1.5 px line, square ends like cut tape. */
const P = {
  play: "M4.5 2.8v10.4L13 8z",
  pause: "M5 3v10M11 3v10",
  stop: "M4 4h8v8H4z",
  back: "M12.5 3v10L6 8zM3.8 3v10",
  cut: "M2.5 11.5 9 5l4.5-1.5L12 8l-6.5 6.5M2.5 11.5l3 3M8.5 7.5l1 1",
  restore: "M3 8a5 5 0 1 0 1.6-3.7M3 2.5v3h3",
  undo: "M6 3 2.8 6.2 6 9.4M3 6.2h6.2a3.6 3.6 0 0 1 0 7.2H6",
  redo: "m10 3 3.2 3.2L10 9.4M13 6.2H6.8a3.6 3.6 0 0 0 0 7.2H10",
  mic: "M8 1.8a2 2 0 0 1 2 2v3.4a2 2 0 0 1-4 0V3.8a2 2 0 0 1 2-2zM3.8 7.2a4.2 4.2 0 0 0 8.4 0M8 11.4v2.8",
  add: "M8 3v10M3 8h10",
  import: "M8 2v8M4.8 7 8 10.2 11.2 7M2.5 11v2.5h11V11",
  export: "M8 10V2M4.8 5 8 1.8 11.2 5M2.5 10v3.5h11V10",
  search: "M7 2.5a4.5 4.5 0 1 1 0 9 4.5 4.5 0 0 1 0-9zM10.3 10.3l3.4 3.4",
  settings: "M2 4.5h6M11.5 4.5H14M9.7 2.7v3.6M2 11.5h2.5M8 11.5h6M6.3 9.7v3.6",
  ear: "M4 6.2a4 4 0 0 1 8 0c0 2.6-2.4 3-2.4 5a2.3 2.3 0 0 1-4.3 1M6.2 6.4a1.8 1.8 0 0 1 3.6 0c0 1.2-1 1.4-1.3 2.4",
  tidy: "M3 3h10M3 6.5h4M10.5 6.5H13M3 10h7M3 13.5h3.5M9.5 13.5H13",
  voice: "M8 2.2a2.6 2.6 0 1 1 0 5.2 2.6 2.6 0 0 1 0-5.2zM2.8 13.8c.3-2.7 2.3-4.2 5.2-4.2s4.9 1.5 5.2 4.2",
  music: "M6 12V3.5l7-1.5v8.5M6 12a2 1.7 0 1 1-4 0 2 1.7 0 0 1 4 0zM13 10.5a2 1.7 0 1 1-4 0 2 1.7 0 0 1 4 0z",
  chapter: "M4 2h8v12l-4-3.2L4 14z",
  notes: "M3 2.5h10v11H3zM5.5 6h5M5.5 9h3.5",
  history: "M8 2.5A5.5 5.5 0 1 1 2.5 8M8 4.8V8l2.4 1.6M2.5 3.5v2.8h2.8",
  more: "M3 8h.01M8 8h.01M13 8h.01",
  close: "m3.8 3.8 8.4 8.4M12.2 3.8l-8.4 8.4",
  check: "m3 8.4 3.3 3.3L13 4.8",
  down: "m4 6 4 4 4-4",
  up: "m4 10 4-4 4 4",
  right: "m6 4 4 4-4 4",
  left: "m10 4-4 4 4 4",
  folder: "M2 4h4l1.5 1.8H14v7.2H2z",
  trash: "M2.8 4.2h10.4M6 4V2.5h4V4M4.2 4.2l.6 9.3h6.4l.6-9.3",
  warn: "M8 2 14.2 13H1.8zM8 6.4v3M8 11.2v.2",
  copy: "M5.5 5.5h8v8h-8zM10.5 5.5v-3h-8v8h3",
  film: "M2.5 3h11v10h-11zM5.5 3v10M10.5 3v10M2.5 8h11",
  key: "M5.2 7.2a2.7 2.7 0 1 1 0 5.4 2.7 2.7 0 0 1 0-5.4zM7.2 8l6-6M11 4.2l1.8 1.8",
  edit: "M3 13l.6-3L10.5 3.1l2.4 2.4L6 12.4z",
  split: "M8 2v12M2.5 5.5h3v5h-3zM10.5 5.5h3v5h-3z",
  keys: "M1.8 4h12.4v8H1.8zM4.5 6.8h.01M7 6.8h.01M9.5 6.8h.01M12 6.8h.01M5 9.5h6",
  speaker: "M2.5 6v4h2.6L8.5 13V3L5.1 6zM11 5.8a3 3 0 0 1 0 4.4M12.8 4a5.6 5.6 0 0 1 0 8",
  panel: "M2 3h12v10H2zM9.5 3v10",
  lanes: "M2 3h12v10H2zM2 9h12",
  next: "M3.5 3v10L10 8zM12.2 3v10",
} as const;
export type IconName = keyof typeof P;

export function Icon({ name, size = 16 }: { name: IconName; size?: number }) {
  const solid = name === "play" || name === "stop";
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill={solid ? "currentColor" : "none"}
      stroke="currentColor"
      strokeWidth={name === "more" ? 2.4 : name === "pause" ? 2.6 : 1.5}
      strokeLinecap={name === "more" ? "round" : "square"}
      strokeLinejoin="miter"
      aria-hidden="true"
      className="shrink-0"
    >
      <path d={P[name]} />
    </svg>
  );
}
