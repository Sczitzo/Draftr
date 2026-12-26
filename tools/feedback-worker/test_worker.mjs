import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import worker, * as workerModule from "./worker.mjs";

function makeMockDb() {
  const rows = [];
  return {
    rows,
    prepare(sql) {
      return {
        bind(...args) {
          return {
            async run() {
              if (sql.includes("INSERT INTO feedback")) {
                const [
                  created_unix,
                  created_iso,
                  version,
                  comment,
                  contact,
                  ip_hash,
                  kind,
                  issue_tag,
                  fingerprint,
                  diagnostics,
                  cutoff10m,
                  cutoff24h,
                  cutoffGlobal1h,
                  max10m,
                  max24h,
                  maxGlobal1h,
                ] = args;
                const ip10m = rows.filter(
                  (r) => r.ip_hash === ip_hash && r.created_unix >= cutoff10m,
                ).length;
                const ip24h = rows.filter(
                  (r) => r.ip_hash === ip_hash && r.created_unix >= cutoff24h,
                ).length;
                const global1h = rows.filter((r) => r.created_unix >= cutoffGlobal1h).length;
                if (ip10m < max10m && ip24h < max24h && global1h < maxGlobal1h) {
                  rows.push({
                    id: rows.length + 1,
                    created_unix,
                    created_iso,
                    version,
                    comment,
                    contact,
                    ip_hash,
                    kind,
                    issue_tag,
                    fingerprint,
                    diagnostics,
                    triage_status: "new",
                    triage_ref: "",
                  });
                  return { meta: { changes: 1 } };
                }
                return { meta: { changes: 0 } };
              }
              throw new Error(`Unexpected SQL run: ${sql}`);
            },
            async first() {
              const [ip_hash, cutoff10m, cutoff24h] = args;
              const r10m = rows.filter(
                (r) => r.ip_hash === ip_hash && r.created_unix >= cutoff10m,
              ).length;
              const r24h = rows.filter(
                (r) => r.ip_hash === ip_hash && r.created_unix >= cutoff24h,
              ).length;
              return { r10m, r24h };
            },
          };
        },
      };
    },
  };
}

function makePost(payload, ip = "203.0.113.10") {
  return new Request("https://draftr-feedback.sczitzo.workers.dev/v1/feedback", {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "X-Draftr-Client": "desktop-v1",
      "CF-Connecting-IP": ip,
    },
    body: JSON.stringify(payload),
  });
}

test("accepts legacy v1.24.0 comment payloads with default kind and triage_status", async () => {
  const DB = makeMockDb();
  const env = { DB, RATE_LIMIT_SALT: "test-salt" };

  const resp = await worker.fetch(
    makePost({ comment: "Love the floating pill", version: "1.24.0", contact: "" }),
    env,
  );
  assert.equal(resp.status, 201);
  assert.equal(DB.rows.length, 1);
  assert.equal(DB.rows[0].kind, "comment");
  assert.equal(DB.rows[0].triage_status, "new");
  assert.equal(DB.rows[0].diagnostics, "");
});

test("accepts structured delivery_issue and crash payloads and stores fingerprint + diagnostics", async () => {
  const DB = makeMockDb();
  const env = { DB, RATE_LIMIT_SALT: "test-salt" };

  const resp = await worker.fetch(
    makePost({
      comment: "[Nothing pasted] Slack composer stayed empty",
      version: "1.24.0",
      contact: "@cam",
      kind: "delivery_issue",
      issue_tag: "nothing_pasted",
      fingerprint: "fp-a1b2c3d4e5f60718",
      diagnostics: "Target: Slack\nClasses: Chrome_WidgetWin_1",
    }),
    env,
  );
  assert.equal(resp.status, 201);
  assert.equal(DB.rows[0].kind, "delivery_issue");
  assert.equal(DB.rows[0].issue_tag, "nothing_pasted");
  assert.equal(DB.rows[0].fingerprint, "fp-a1b2c3d4e5f60718");
  assert.match(DB.rows[0].diagnostics, /Chrome_WidgetWin_1/);

  const crashResp = await worker.fetch(
    makePost({
      comment: "[Crash report] User reported previous session crash.",
      version: "1.24.0",
      kind: "crash",
      fingerprint: "fp-crash0001",
      diagnostics: "Source: src/app.rs:123",
    }),
    env,
  );
  assert.equal(crashResp.status, 201);
  assert.equal(DB.rows[1].kind, "crash");
});

test("rejects secret tokens in diagnostics and enforces diagnostics size cap and rate limits", async () => {
  const DB = makeMockDb();
  const env = { DB, RATE_LIMIT_SALT: "test-salt" };

  const secretResp = await worker.fetch(
    makePost({
      comment: "Paste failed",
      version: "1.24.0",
      kind: "delivery_issue",
      diagnostics: "Leaked key sk-proj-1234567890abcdef",
    }),
    env,
  );
  assert.equal(secretResp.status, 400);
  assert.equal(DB.rows.length, 0);

  const hugeResp = await worker.fetch(
    makePost({
      comment: "Paste failed",
      version: "1.24.0",
      kind: "delivery_issue",
      diagnostics: "x".repeat(6_001),
    }),
    env,
  );
  assert.equal(hugeResp.status, 400);
  assert.equal(DB.rows.length, 0);

  for (let i = 0; i < 3; i += 1) {
    const r = await worker.fetch(
      makePost({ comment: `Report ${i}`, version: "1.24.0", kind: "bug" }, "198.51.100.5"),
      env,
    );
    assert.equal(r.status, 201);
  }
  const rateLimited = await worker.fetch(
    makePost({ comment: "Report 4", version: "1.24.0", kind: "bug" }, "198.51.100.5"),
    env,
  );
  assert.equal(rateLimited.status, 429);
});

// Uses a real SQLite database with the live schema, so the SQL itself is tested.
function makeRealDb() {
  const db = new DatabaseSync(":memory:");
  db.exec(readFileSync(new URL("./schema.sql", import.meta.url), "utf8"));
  return {
    db,
    prepare: (sql) => ({
      bind: (...args) => ({
        run: async () => ({ meta: { changes: Number(db.prepare(sql).run(...args).changes) } }),
      }),
    }),
  };
}

test("daily clean-up deletes only comments past the promised time", async () => {
  const DB = makeRealDb();
  const now = Date.UTC(2027, 11, 26);
  const limit = now / 1000 - 364 * 86_400;
  const add = DB.db.prepare(
    "INSERT INTO feedback (created_unix, created_iso, version, comment, contact, ip_hash, triage_status) VALUES (?, '', '1', ?, 'me@example.com', 'h', ?)",
  );
  add.run(limit - 1, "too old", "new");
  add.run(limit - 1, "too old and sorted", "triaged");
  add.run(limit, "just inside", "triaged");
  add.run(now / 1000, "new", "new");

  await worker.scheduled({ scheduledTime: now }, { DB });

  const left = DB.db.prepare("SELECT comment FROM feedback ORDER BY id").all();
  assert.deepEqual(left.map((row) => row.comment), ["just inside", "new"]);
});

test("daily clean-up fails loudly without a database", async () => {
  await assert.rejects(worker.scheduled({ scheduledTime: Date.now() }, {}));
});

test("the module exports only its handler, because Cloudflare refuses a worker that also exports plain values", () => {
  assert.deepEqual(Object.keys(workerModule), ["default"]);
});
