-- Migration 0002: add structured problem-report fields + triage state to D1 `feedback`.
-- Safe to apply once on an existing `draftr-feedback` database after explicit owner approval.
ALTER TABLE feedback ADD COLUMN kind TEXT NOT NULL DEFAULT 'comment';
ALTER TABLE feedback ADD COLUMN issue_tag TEXT NOT NULL DEFAULT '';
ALTER TABLE feedback ADD COLUMN fingerprint TEXT NOT NULL DEFAULT '';
ALTER TABLE feedback ADD COLUMN diagnostics TEXT NOT NULL DEFAULT '';
ALTER TABLE feedback ADD COLUMN triage_status TEXT NOT NULL DEFAULT 'new';
ALTER TABLE feedback ADD COLUMN triage_ref TEXT NOT NULL DEFAULT '';

CREATE INDEX IF NOT EXISTS idx_feedback_triage
  ON feedback(triage_status, fingerprint, created_unix DESC);
