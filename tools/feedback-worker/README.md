# Draftr Zero-Login Feedback Worker

Minimal `$0` Cloudflare Worker + D1 SQLite inbox backing Draftr's voluntary in-app **Help → Leave a comment** box.

- **Endpoint:** `https://draftr-feedback.sczitzo.workers.dev/v1/feedback`
- **Health check:** `https://draftr-feedback.sczitzo.workers.dev/health`
- **Database:** Cloudflare D1 `draftr-feedback` (`schema.sql`)
- **Privacy & anti-spam:**
  - Zero user sign-up or login required.
  - Receives only `{ comment, version, contact }`; rejects accidental secret/API-key patterns.
  - Never stores or logs raw IP addresses — only a salted SHA-256 `ip_hash` (using Worker secret `RATE_LIMIT_SALT`) for per-IP rate limits (`3 / 10 min`, `10 / 24 hr`) plus a `200 / hr` global cap.
  - Rejects browser cross-origin `Origin` / `Sec-Fetch-Mode: cors|no-cors` requests.

## Reading comments

Ask Antigravity `"show Draftr feedback"` (uses Cloudflare `d1_studio` read-only SQL on the `Sczitzo` workspace `c270e8e7e3c3f0f72c1532bd6dbc51a4`) or open **Cloudflare Dashboard → `Sczitzo` → Workers & Pages → D1 → `draftr-feedback`** and run:

```sql
SELECT id, created_iso, version, comment, contact
FROM feedback
ORDER BY created_unix DESC
LIMIT 50;
```
