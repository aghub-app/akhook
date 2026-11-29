-- What rules keep, by key: a JSON value, and when it expires (Unix
-- milliseconds), if it does.
CREATE TABLE IF NOT EXISTS state (
  key TEXT PRIMARY KEY NOT NULL,
  value TEXT NOT NULL,
  expires_at BIGINT
);
