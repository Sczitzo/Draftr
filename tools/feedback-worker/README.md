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
  - Deletes comments and reports, contact details included, before they are 12 months old. The clean-up runs once a day at 04:17 UTC (`triggers` in `wrangler.jsonc`, `KEEP_DAYS` in `worker.mjs`). [`PRIVACY.md`](../../PRIVACY.md) promises this, so change them together.

## Putting a change live

Merging does not update the live service. From this folder, signed in to the `Sczitzo` Cloudflare account, run `npx wrangler deploy`. Then open **Workers & Pages → `draftr-feedback` → Settings** in the Cloudflare dashboard and check that the daily trigger is listed. After its first run, the logs show a `feedback_cleanup` line with the number deleted.

Run the tests with `node --test test_worker.mjs` (Node 22.13 or newer).

## Reading & triaging reports

Ask Antigravity `"triage Draftr reports"` (uses `.agents/skills/report-triage/SKILL.md` + `tools/triage_reports.py`) or run SQL on **Cloudflare Dashboard → `Sczitzo` → Workers & Pages → D1 → `draftr-feedback`**:

```sql
SELECT id, created_unix, created_iso, version, kind, issue_tag, fingerprint, triage_status, comment, diagnostics
FROM feedback
WHERE triage_status = 'new'
ORDER BY created_unix DESC
LIMIT 50;
```

Cards on the private board hold the words of a report, and the daily clean-up can't reach them. Each new card starts with the date to delete it by. Older cards have no date, so go by the reports they name. Delete any exported report files when you finish with them.
