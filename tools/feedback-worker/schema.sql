CREATE TABLE IF NOT EXISTS feedback (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  created_unix INTEGER NOT NULL,
  created_iso TEXT NOT NULL,
  version TEXT NOT NULL,
  comment TEXT NOT NULL,
  contact TEXT NOT NULL DEFAULT '',
  ip_hash TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_feedback_ip_time ON feedback(ip_hash, created_unix);
CREATE INDEX IF NOT EXISTS idx_feedback_created ON feedback(created_unix DESC);
