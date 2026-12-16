CREATE TABLE IF NOT EXISTS feedback (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  created_unix INTEGER NOT NULL,
  created_iso TEXT NOT NULL,
  version TEXT NOT NULL,
  comment TEXT NOT NULL,
  contact TEXT NOT NULL DEFAULT '',
  ip_hash TEXT NOT NULL,
  kind TEXT NOT NULL DEFAULT 'comment',
  issue_tag TEXT NOT NULL DEFAULT '',
  fingerprint TEXT NOT NULL DEFAULT '',
  diagnostics TEXT NOT NULL DEFAULT '',
  triage_status TEXT NOT NULL DEFAULT 'new',
  triage_ref TEXT NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_feedback_ip_time ON feedback(ip_hash, created_unix);
CREATE INDEX IF NOT EXISTS idx_feedback_created ON feedback(created_unix DESC);
CREATE INDEX IF NOT EXISTS idx_feedback_triage ON feedback(triage_status, fingerprint, created_unix DESC);
