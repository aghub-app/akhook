-- What each config loaded, by the config's path: the akhook that loaded it,
-- the files it was loaded from as they were then (JSON: path, time of
-- change, size), and what they gave (JSON: rules, matchers, modules).
CREATE TABLE IF NOT EXISTS config (
  path TEXT PRIMARY KEY NOT NULL,
  akhook TEXT NOT NULL,
  files TEXT NOT NULL,
  loaded TEXT NOT NULL
);
