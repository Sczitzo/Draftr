# Draftr Zero-Login Feedback & Problem Report Worker

Minimal `$0` Cloudflare Worker + D1 SQLite inbox backing Draftr's voluntary in-app **Help → Leave a comment** box and 1-click **Report a problem** modal (Tray, History, and Crash Banner).

- **Endpoint:** `https://draftr-feedback.sczitzo.workers.dev/v1/feedback`
- **Health check:** `https://draftr-feedback.sczitzo.workers.dev/health`
- **Database:** Cloudflare D1 `draftr-feedback` (`schema.sql`, migration `migrations/0002_problem_reports.sql`)
- **Privacy & anti-spam:**
  - Zero user sign-up or login required.
  - Accepts legacy `{ comment, version, contact }` and structured `{ comment, version, contact, kind, issue_tag, fingerprint, diagnostics }` payloads; rejects accidental secret/API-key patterns in every text field.
  - Never stores or logs raw IP addresses — only a salted SHA-256 `ip_hash` (using Worker secret `RATE_LIMIT_SALT`) for per-IP rate limits (`3 / 10 min`, `10 / 24 hr`) plus a `200 / hr` global cap.
  - Rejects browser cross-origin `Origin` / `Sec-Fetch-Mode: cors|no-cors` requests.

## Reading & triaging reports

Ask Antigravity `"triage Draftr reports"` (uses `.agents/skills/report-triage/SKILL.md` + `tools/triage_reports.py`) or run SQL on **Cloudflare Dashboard → `Sczitzo` → Workers & Pages → D1 → `draftr-feedback`**:

```sql
SELECT id, created_iso, version, kind, issue_tag, fingerprint, triage_status, comment, diagnostics, contact
FROM feedback
WHERE triage_status = 'new'
ORDER BY created_unix DESC
LIMIT 50;
```
