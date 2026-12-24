CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;

CREATE TABLE projects (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  created INTEGER NOT NULL,
  modified INTEGER NOT NULL,
  opened INTEGER NOT NULL,
  length_ms INTEGER NOT NULL DEFAULT 0,
  sample INTEGER NOT NULL DEFAULT 0,
  trashed INTEGER,
  -- The edit. Autosaved after every change.
  doc TEXT NOT NULL,
  -- Where the user was: scroll, selection, zoom.
  view TEXT NOT NULL DEFAULT '{}'
);

CREATE TABLE sources (
  id TEXT PRIMARY KEY,
  project TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  -- voice or music
  kind TEXT NOT NULL,
  channels INTEGER NOT NULL,
  frames INTEGER NOT NULL,
  tone_from INTEGER NOT NULL DEFAULT 0,
  tone_len INTEGER NOT NULL DEFAULT 0,
  profile TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX sources_project ON sources(project);

CREATE TABLE takes (
  id TEXT PRIMARY KEY,
  project TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  -- First word number. Later takes always have higher ones.
  base INTEGER NOT NULL,
  info TEXT NOT NULL,
  words TEXT NOT NULL
);
CREATE INDEX takes_project ON takes(project, base);

CREATE TABLE versions (
  id INTEGER PRIMARY KEY,
  project TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  at INTEGER NOT NULL,
  label TEXT NOT NULL,
  -- 1 when made by the app, which may thin these out
  auto INTEGER NOT NULL,
  length_ms INTEGER NOT NULL,
  doc TEXT NOT NULL
);
CREATE INDEX versions_project ON versions(project, at);
