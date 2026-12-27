const MAX_BODY_BYTES = 32_768;
const MAX_COMMENT_CHARS = 2_000;
const MAX_CONTACT_CHARS = 160;
const MAX_VERSION_CHARS = 32;
const MAX_ISSUE_TAG_CHARS = 48;
const MAX_FINGERPRINT_CHARS = 40;
const MAX_DIAGNOSTICS_CHARS = 6_000;
const ALLOWED_KINDS = new Set(["comment", "delivery_issue", "bug", "crash"]);

const RATE_LIMIT_10M_WINDOW_SECS = 600;
const RATE_LIMIT_10M_MAX = 3;
const RATE_LIMIT_24H_WINDOW_SECS = 86_400;
const RATE_LIMIT_24H_MAX = 10;
const GLOBAL_1H_WINDOW_SECS = 3_600;
const GLOBAL_1H_MAX = 200;

// PRIVACY.md promises that comments and reports go after 12 months, so change both together.
// One day short of a year, because the clean-up runs only once a day.
const KEEP_DAYS = 364;

const SECRET_PATTERNS = [
  /-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----/i,
  /\bBearer\s+[A-Za-z0-9._~+/=-]{8,}/i,
  /\bsk-(?:proj-|ant-|svcacct-|admin-|or-v1-)?[A-Za-z0-9_-]{8,}/,
  /\bsk_[A-Za-z0-9_-]{16,}/,
  /\bAIza[A-Za-z0-9_-]{12,}/,
  /\b(?:gh[pousr]|github_pat|glpat)_[A-Za-z0-9_-]{10,}/,
  /\b(?:xox[baprs]-[A-Za-z0-9-]{10,}|(?:AKIA|ASIA)[0-9A-Z]{16})\b/,
  /\b(?:postgres|postgresql|mysql|mongodb(?:\+srv)?|redis|amqp):\/\/[^/\s:@]+:[^/\s@]+@/i,
  /[?&](?:api[_-]?key|key|token|access_token)=[^&\s"']+/i,
  /\b(?:xi-api-key|x-api-key|x-goog-api-key)\s*[:=]\s*[^\s,;]+/i,
];

function jsonResponse(body, status, extraHeaders = {}) {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
      "X-Content-Type-Options": "nosniff",
      ...extraHeaders,
    },
  });
}

function stripControlChars(raw, allowNewlines) {
  let out = raw.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
  if (allowNewlines) {
    out = out.replace(/[\x00-\x08\x0B\x0C\x0E-\x1F\x7F]/g, "");
  } else {
    out = out.replace(/[\x00-\x1F\x7F]/g, " ");
  }
  return out.trim();
}

function sanitizeVersion(raw) {
  if (typeof raw !== "string") return "unknown";
  const cleaned = raw.replace(/[^A-Za-z0-9._+-]/g, "").slice(0, MAX_VERSION_CHARS);
  return cleaned || "unknown";
}

function sanitizeKind(raw) {
  if (typeof raw !== "string") return "comment";
  const cleaned = raw.trim().toLowerCase();
  return ALLOWED_KINDS.has(cleaned) ? cleaned : "comment";
}

function sanitizeTokenField(raw, maxChars) {
  if (typeof raw !== "string") return "";
  return raw.trim().replace(/[^A-Za-z0-9_-]/g, "").slice(0, maxChars);
}

function containsSecretToken(text) {
  return SECRET_PATTERNS.some((re) => re.test(text));
}

function normalizeIpForRateLimit(rawIp) {
  const ip = (rawIp || "").trim().toLowerCase();
  if (!ip) return "unknown";
  if (!ip.includes(":")) return ip;
  const clean = ip.split("%")[0];
  const halves = clean.split("::");
  if (halves.length > 2) return clean;
  const left = halves[0] ? halves[0].split(":").filter(Boolean) : [];
  const right = halves.length === 2 && halves[1] ? halves[1].split(":").filter(Boolean) : [];
  const missing = Math.max(0, 8 - (left.length + right.length));
  const full = [
    ...left,
    ...Array(missing).fill("0"),
    ...right,
  ].slice(0, 8);
  if (full.length < 4) return clean;
  return `${full.slice(0, 4).map((h) => h.padStart(4, "0")).join(":")}::/64`;
}

async function readBoundedBodyText(request) {
  const clHeader = request.headers.get("Content-Length");
  if (clHeader !== null) {
    const parsed = Number.parseInt(clHeader, 10);
    if (Number.isFinite(parsed) && parsed > MAX_BODY_BYTES) {
      return { error: "too_large" };
    }
  }
  if (!request.body) {
    return { text: "" };
  }
  const reader = request.body.getReader();
  const chunks = [];
  let total = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      if (!value) continue;
      total += value.byteLength;
      if (total > MAX_BODY_BYTES) {
        await reader.cancel().catch(() => {});
        return { error: "too_large" };
      }
      chunks.push(value);
    }
  } catch {
    return { error: "read_failed" };
  } finally {
    reader.releaseLock();
  }
  const combined = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    combined.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return { text: new TextDecoder("utf-8", { fatal: false }).decode(combined) };
}

async function hashIp(salt, ip) {
  const normalized = normalizeIpForRateLimit(ip);
  const digest = await crypto.subtle.digest(
    "SHA-256",
    new TextEncoder().encode(`${salt}:${normalized}`),
  );
  const bytes = new Uint8Array(digest);
  let hex = "";
  for (let i = 0; i < 16; i += 1) {
    hex += bytes[i].toString(16).padStart(2, "0");
  }
  return hex;
}

// Deletes everything older than KEEP_DAYS, contact details included.
async function deleteOldFeedback(env, nowMs) {
  if (!env.DB) throw new Error("Feedback clean-up has no database.");
  const cutoff = Math.floor(nowMs / 1000) - KEEP_DAYS * 86_400;
  const result = await env.DB.prepare("DELETE FROM feedback WHERE created_unix < ?1")
    .bind(cutoff)
    .run();
  const deleted = Number(result?.meta?.changes || 0);
  console.log(JSON.stringify({ event: "feedback_cleanup", deleted }));
  return deleted;
}

export default {
  // Runs once a day (see "triggers" in wrangler.jsonc). An error is left to fail the run so it shows in Cloudflare.
  async scheduled(controller, env) {
    await deleteOldFeedback(env, controller.scheduledTime);
  },

  async fetch(request, env) {
    const url = new URL(request.url);

    if (url.pathname === "/health") {
      if (request.method !== "GET" && request.method !== "HEAD") {
        return jsonResponse({ ok: false, error: "Method not allowed." }, 405, {
          Allow: "GET, HEAD",
        });
      }
      return jsonResponse({ ok: true }, 200);
    }

    if (url.pathname !== "/v1/feedback") {
      return jsonResponse({ ok: false, error: "Not found." }, 404);
    }

    if (request.method !== "POST") {
      return jsonResponse({ ok: false, error: "Method not allowed." }, 405, {
        Allow: "POST",
      });
    }

    const origin = request.headers.get("Origin");
    const fetchMode = (request.headers.get("Sec-Fetch-Mode") || "").toLowerCase();
    const clientHeader = request.headers.get("X-Draftr-Client");
    if (
      origin !== null ||
      fetchMode === "cors" ||
      fetchMode === "no-cors" ||
      clientHeader !== "desktop-v1"
    ) {
      return jsonResponse({ ok: false, error: "Direct Draftr desktop client required." }, 403);
    }

    const mediaType = (request.headers.get("Content-Type") || "")
      .split(";")[0]
      .trim()
      .toLowerCase();
    if (mediaType !== "application/json") {
      return jsonResponse({ ok: false, error: "Content-Type must be application/json." }, 415);
    }

    const bodyRead = await readBoundedBodyText(request);
    if (bodyRead.error === "too_large") {
      return jsonResponse({ ok: false, error: "Comment payload is too large." }, 413);
    }
    if (bodyRead.error === "read_failed") {
      return jsonResponse({ ok: false, error: "Request body could not be read." }, 400);
    }

    let parsed;
    try {
      parsed = JSON.parse(bodyRead.text || "");
    } catch {
      return jsonResponse({ ok: false, error: "Invalid JSON payload." }, 400);
    }
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return jsonResponse({ ok: false, error: "JSON object expected." }, 400);
    }
    if (typeof parsed.comment !== "string") {
      return jsonResponse({ ok: false, error: "Please write a note before sending." }, 400);
    }
    if (parsed.contact !== undefined && typeof parsed.contact !== "string") {
      return jsonResponse({ ok: false, error: "Optional contact must be text." }, 400);
    }
    if (parsed.kind !== undefined && typeof parsed.kind !== "string") {
      return jsonResponse({ ok: false, error: "Report kind must be text." }, 400);
    }
    if (parsed.issue_tag !== undefined && typeof parsed.issue_tag !== "string") {
      return jsonResponse({ ok: false, error: "Issue tag must be text." }, 400);
    }
    if (parsed.fingerprint !== undefined && typeof parsed.fingerprint !== "string") {
      return jsonResponse({ ok: false, error: "Fingerprint must be text." }, 400);
    }
    if (parsed.diagnostics !== undefined && typeof parsed.diagnostics !== "string") {
      return jsonResponse({ ok: false, error: "Diagnostics must be text." }, 400);
    }

    const comment = stripControlChars(parsed.comment, true);
    const commentChars = [...comment].length;
    if (commentChars === 0) {
      return jsonResponse({ ok: false, error: "Please write a note before sending." }, 400);
    }
    if (commentChars > MAX_COMMENT_CHARS) {
      return jsonResponse(
        { ok: false, error: `Comment must be ${MAX_COMMENT_CHARS} characters or fewer.` },
        400,
      );
    }

    const contact =
      typeof parsed.contact === "string" ? stripControlChars(parsed.contact, false) : "";
    if ([...contact].length > MAX_CONTACT_CHARS) {
      return jsonResponse(
        { ok: false, error: `Optional contact must be ${MAX_CONTACT_CHARS} characters or fewer.` },
        400,
      );
    }

    const diagnostics =
      typeof parsed.diagnostics === "string" ? stripControlChars(parsed.diagnostics, true) : "";
    if ([...diagnostics].length > MAX_DIAGNOSTICS_CHARS) {
      return jsonResponse(
        {
          ok: false,
          error: `Technical diagnostics must be ${MAX_DIAGNOSTICS_CHARS} characters or fewer.`,
        },
        400,
      );
    }

    if (
      containsSecretToken(comment) ||
      containsSecretToken(contact) ||
      containsSecretToken(diagnostics)
    ) {
      return jsonResponse(
        { ok: false, error: "Please remove API keys or secret tokens before sending feedback." },
        400,
      );
    }

    const version = sanitizeVersion(parsed.version);
    const kind = sanitizeKind(parsed.kind);
    const issueTag = sanitizeTokenField(parsed.issue_tag, MAX_ISSUE_TAG_CHARS);
    const fingerprint = sanitizeTokenField(parsed.fingerprint, MAX_FINGERPRINT_CHARS);

    if (!env.DB || !env.RATE_LIMIT_SALT) {
      console.error(JSON.stringify({ event: "feedback_misconfigured" }));
      return jsonResponse({ ok: false, error: "Feedback service is temporarily unavailable." }, 500);
    }

    const ip = request.headers.get("CF-Connecting-IP") || "unknown";
    const ipHash = await hashIp(env.RATE_LIMIT_SALT, ip);
    const nowUnix = Math.floor(Date.now() / 1000);
    const nowIso = new Date(nowUnix * 1000).toISOString();
    const cutoff10m = nowUnix - RATE_LIMIT_10M_WINDOW_SECS;
    const cutoff24h = nowUnix - RATE_LIMIT_24H_WINDOW_SECS;
    const cutoffGlobal1h = nowUnix - GLOBAL_1H_WINDOW_SECS;

    try {
      // Single atomic SQLite conditional INSERT prevents concurrent TOCTOU rate-limit bypasses.
      const insertRes = await env.DB.prepare(
        `INSERT INTO feedback (
           created_unix, created_iso, version, comment, contact, ip_hash,
           kind, issue_tag, fingerprint, diagnostics, triage_status, triage_ref
         )
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'new', ''
         WHERE (SELECT COUNT(*) FROM feedback WHERE ip_hash = ?6 AND created_unix >= ?11) < ?14
           AND (SELECT COUNT(*) FROM feedback WHERE ip_hash = ?6 AND created_unix >= ?12) < ?15
           AND (SELECT COUNT(*) FROM feedback WHERE created_unix >= ?13) < ?16`,
      )
        .bind(
          nowUnix,
          nowIso,
          version,
          comment,
          contact,
          ipHash,
          kind,
          issueTag,
          fingerprint,
          diagnostics,
          cutoff10m,
          cutoff24h,
          cutoffGlobal1h,
          RATE_LIMIT_10M_MAX,
          RATE_LIMIT_24H_MAX,
          GLOBAL_1H_MAX,
        )
        .run();

      if (Number(insertRes?.meta?.changes || 0) === 0) {
        const counts = await env.DB.prepare(
          `SELECT
             SUM(CASE WHEN created_unix >= ?2 THEN 1 ELSE 0 END) AS r10m,
             COUNT(*) AS r24h
           FROM feedback
           WHERE ip_hash = ?1 AND created_unix >= ?3`,
        )
          .bind(ipHash, cutoff10m, cutoff24h)
          .first();

        if (Number(counts?.r10m || 0) >= RATE_LIMIT_10M_MAX) {
          return jsonResponse(
            {
              ok: false,
              error: "You sent several comments recently. Please wait a few minutes and try again.",
            },
            429,
            { "Retry-After": String(RATE_LIMIT_10M_WINDOW_SECS) },
          );
        }
        if (Number(counts?.r24h || 0) >= RATE_LIMIT_24H_MAX) {
          return jsonResponse(
            {
              ok: false,
              error: "Daily comment limit reached for now. Please try again tomorrow.",
            },
            429,
            { "Retry-After": "3600" },
          );
        }
        return jsonResponse(
          {
            ok: false,
            error: "Feedback inbox is busy right now. Please try again in a few minutes.",
          },
          429,
          { "Retry-After": String(RATE_LIMIT_10M_WINDOW_SECS) },
        );
      }

      console.log(
        JSON.stringify({
          event: "feedback_saved",
          version,
          kind,
          issue_tag: issueTag,
          fingerprint,
          chars: commentChars,
          diag_chars: [...diagnostics].length,
          has_contact: contact.length > 0,
        }),
      );

      return jsonResponse({ ok: true }, 201);
    } catch (err) {
      console.error(
        JSON.stringify({
          event: "feedback_db_error",
          message: err instanceof Error ? err.message : "unknown",
        }),
      );
      return jsonResponse(
        { ok: false, error: "Could not save your comment right now. Please try again." },
        500,
      );
    }
  },
};
