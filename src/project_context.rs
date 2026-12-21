//! Bounded, privacy-safe pure-Rust project folder scanner and draft-guided context builder
//! for Prompt Lab (0 MB VRAM, no network calls, zero new dependencies).
//!
//! Safety guarantees:
//! - Excludes `.env*`, private keys, keystores, credential files, and databases from both
//!   indexing and disk reads.
//! - Redacts common inline API keys / private key blocks before any text enters `<project_context>`.
//! - Never emits local filesystem absolute paths (e.g. `C:\Users\<name>\...`) in LLM context;
//!   only the folder basename and forward-slash relative paths are included.
//! - Skips symlinks and verifies canonical paths stay inside the attached project root.

use crate::vibe_code;
use regex::Regex;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;

pub const MAX_SCAN_FILES: usize = 5_000;
const MAX_WALK_DEPTH: usize = 12;
const MAX_MANIFEST_BYTES: u64 = 16 * 1024;
const MAX_EXCERPT_FILE_BYTES: u64 = 4 * 1024;
const MAX_SYMBOLS_PER_FILE: usize = 30;
const MAX_DOCS_RAW_CHARS: usize = 1_800;

const EXTRA_SKIP_DIRS: &[&str] = &["build", "_refs", "coverage", ".hg", ".svn"];

const CODE_EXTENSIONS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "pyi", "go", "cs", "java", "kt", "kts",
    "c", "cpp", "cc", "cxx", "h", "hpp", "rb", "php", "swift", "sh", "ps1", "sql",
];

const QUERY_STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "but", "by", "can", "do", "does", "for", "from",
    "get", "have", "how", "i", "if", "in", "into", "is", "it", "its", "make", "me", "my", "new",
    "not", "of", "on", "or", "our", "out", "please", "should", "so", "that", "the", "their",
    "them", "then", "there", "these", "this", "to", "up", "use", "using", "want", "we", "what",
    "when", "where", "which", "with", "work", "would", "you", "your", "prompt", "add", "update",
    "fix", "change", "build", "create", "check", "test", "need", "help",
];

static PRIVATE_KEY_BLOCK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?s)-----BEGIN (?:[A-Z0-9 ]*PRIVATE KEY|PGP PRIVATE KEY BLOCK)-----(?:.*?-----END (?:[A-Z0-9 ]*PRIVATE KEY|PGP PRIVATE KEY BLOCK)-----|.*)",
    )
    .unwrap()
});

static INLINE_SECRET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\bBearer\s+[A-Za-z0-9._~+/-]{20,}=*|\b(?:sk-ant-[A-Za-z0-9_-]{12,}|sk-proj-[A-Za-z0-9_-]{16,}|sk-svcacct-[A-Za-z0-9_-]{12,}|sk-admin-[A-Za-z0-9_-]{12,}|sk-or-v1-[A-Za-z0-9_-]{16,}|(?:sk|rk)_live_[A-Za-z0-9]{16,}|sk-[A-Za-z0-9]{20,}|AIza[0-9A-Za-z_-]{20,}|gh[pousr]_[A-Za-z0-9]{16,}|github_pat_[A-Za-z0-9_]{20,}|glpat-[A-Za-z0-9_-]{16,}|xox[baprs]-[A-Za-z0-9-]{10,}|(?:AKIA|ASIA)[0-9A-Z]{16}|hf_[A-Za-z0-9]{20,}|eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}|MC4CAQAwBQYDK2VwBCIEI[A-Za-z0-9+/=]{20,}|MIIEv[A-Za-z0-9+/=]{40,})\b|(?:postgres|postgresql|mysql|mongodb(?:\+srv)?|redis|amqp)://[^/\s:@]+:[^/\s@]+@",
    )
    .unwrap()
});

static HOME_DIR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b[A-Z]:[/\\]Users[/\\][^/\\\s"'<>|]+|/Users/[^/\s"'<>|]+|/home/[^/\s"'<>|]+"#)
        .unwrap()
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexedFile {
    pub rel_path: String,
    pub ext: String,
    pub is_code: bool,
    pub symbols: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ProjectFolderIndex {
    pub root_path: String,
    pub requested_path: String,
    canonical_root: PathBuf,
    pub project_name: String,
    pub stack_tags: Vec<String>,
    pub commands: Vec<String>,
    pub manifest_summary: String,
    pub docs_summary: String,
    pub is_code_project: bool,
    pub files: Vec<IndexedFile>,
    pub truncated: bool,
    pub structure_summary: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectContextRender {
    pub body: String,
    pub matched_files: Vec<String>,
    pub estimated_tokens: usize,
    pub is_code_project: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectContextPreview {
    pub project_name: String,
    pub stack_tags: Vec<String>,
    pub commands: Vec<String>,
    pub files_count: usize,
    pub truncated: bool,
    pub is_code_project: bool,
    pub matched_files: Vec<String>,
    pub preview_body: String,
    pub estimated_tokens: usize,
    pub budget_label: String,
}

/// Strips Windows `\\?\` extended-length prefix for clean UI display and path comparison.
pub fn normalize_display_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        raw.into_owned()
    }
}

/// Returns `true` for UNC network shares (`\\server\share`, `//server/share`, `\/...`, `/\...`,
/// `\\?\UNC\...`) and raw device paths (`\\.\...`) so local-only scanners never trigger SMB probes.
pub fn is_disallowed_network_or_device_path(raw: &str) -> bool {
    crate::storage::is_disallowed_network_or_device_path(raw)
}

/// Returns `true` for symlinks and Windows reparse points (e.g. NTFS directory junctions).
pub(crate) fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

/// Returns `true` for reserved Windows DOS device names (`CON`, `NUL`, `AUX`, `PRN`, `COM1..9`,
/// `LPT1..9`, `CONIN$`, `CONOUT$`, `CLOCK$`), including colon/stream and space-before-dot forms.
pub(crate) fn is_reserved_windows_device_name(name: &str) -> bool {
    let stem = name
        .trim()
        .split(['.', ':'])
        .next()
        .unwrap_or("")
        .trim_end_matches([' ', '.']);
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CONIN$"
            | "CONOUT$"
            | "CLOCK$"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

pub(crate) fn path_has_reserved_device_segment(raw: &str) -> bool {
    raw.split(['\\', '/'])
        .filter(|seg| !seg.is_empty())
        .any(is_reserved_windows_device_name)
}

/// Returns `true` when `rel_path` or `file_name` matches a sensitive credential, env, key, or DB file
/// that must NEVER be indexed or read into Prompt Lab context.
pub fn is_sensitive_path(rel_path: &str, file_name: &str) -> bool {
    let name = file_name.trim().to_ascii_lowercase();
    let rel = rel_path.trim().replace('\\', "/").to_ascii_lowercase();
    if name.is_empty() {
        return false;
    }
    if name == ".env"
        || name.starts_with(".env.")
        || name.contains(".env.")
        || name == ".envrc"
        || name.ends_with(".env")
    {
        return true;
    }
    if matches!(
        name.as_str(),
        ".npmrc"
            | ".netrc"
            | ".pypirc"
            | ".htpasswd"
            | ".dev.vars"
            | ".pgpass"
            | ".git-credentials"
            | "kubeconfig"
            | "credentials.json"
            | "secrets.json"
            | "auth.json"
            | "cookies.txt"
            | "cookies.sqlite"
            | "token.json"
            | "tokens.json"
    ) {
        return true;
    }
    if name.contains("release-key") || name.contains("signing-key") {
        return true;
    }
    if rel == ".kube/config"
        || rel.ends_with("/.kube/config")
        || rel == ".docker/config.json"
        || rel.ends_with("/.docker/config.json")
    {
        return true;
    }
    if name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name.starts_with("id_dsa")
        || name.starts_with("id_ecdsa")
    {
        return true;
    }
    if let Some((_, ext)) = name.rsplit_once('.') {
        if matches!(
            ext,
            "pem"
                | "key"
                | "p12"
                | "pfx"
                | "p8"
                | "ovpn"
                | "asc"
                | "gpg"
                | "keystore"
                | "b64"
                | "jks"
                | "kdbx"
                | "ppk"
                | "tfvars"
                | "tfstate"
                | "sqlite"
                | "sqlite3"
                | "db"
        ) {
            return true;
        }
    }
    for component in rel.split('/') {
        if component.contains("secret")
            || component.contains("credential")
            || component.contains("private_key")
            || component.contains("private-key")
            || component.contains("service-account")
            || component.contains("service_account")
        {
            return true;
        }
    }
    false
}

/// Redacts common private-key blocks and inline API tokens before text enters `<project_context>`.
pub fn scrub_inline_secrets(text: &str) -> String {
    let without_keys = PRIVATE_KEY_BLOCK_RE.replace_all(text, "[REDACTED_PRIVATE_KEY]");
    INLINE_SECRET_RE
        .replace_all(&without_keys, "[REDACTED]")
        .into_owned()
}

fn is_skipped_dir(name: &str) -> bool {
    if vibe_code::is_skipped_dir_name(name) {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    EXTRA_SKIP_DIRS.iter().any(|&skip| lower == skip)
}

fn is_code_extension(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    CODE_EXTENSIONS.contains(&lower.as_str())
}

fn read_text_bounded(path: &Path, canonical_root: &Path, max_bytes: u64) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if is_reparse_or_symlink(&meta) || !meta.is_file() {
        return None;
    }
    let canon_file = fs::canonicalize(path).ok()?;
    if !canon_file.starts_with(canonical_root) {
        return None;
    }
    vibe_code::read_source_bounded(&canon_file, max_bytes)
}

pub(crate) fn load_gitignore_rules_confined(dir: &Path, canonical_root: &Path) -> Vec<vibe_code::IgnoreRule> {
    let gitignore_path = dir.join(".gitignore");
    let Ok(meta) = fs::symlink_metadata(&gitignore_path) else {
        return Vec::new();
    };
    if is_reparse_or_symlink(&meta)
        || !meta.is_file()
        || meta.len() > vibe_code::MAX_SOURCE_FILE_BYTES
    {
        return Vec::new();
    }
    let Some(raw) = read_text_bounded(&gitignore_path, canonical_root, vibe_code::MAX_SOURCE_FILE_BYTES) else {
        return Vec::new();
    };
    raw.lines().filter_map(vibe_code::IgnoreRule::parse).collect()
}

pub(crate) fn matches_scoped_gitignore(
    groups: &[Rc<(String, Vec<vibe_code::IgnoreRule>)>],
    rel_path: &str,
    name: &str,
    is_dir: bool,
) -> bool {
    let mut ignored = false;
    for group in groups {
        let (prefix, rules) = group.as_ref();
        let sub_rel = if prefix.is_empty() {
            Some(rel_path)
        } else {
            rel_path
                .strip_prefix(prefix.as_str())
                .and_then(|rest| rest.strip_prefix('/'))
        };
        if let Some(sub) = sub_rel {
            for r in rules {
                if r.matches(sub, name, is_dir) {
                    ignored = !r.negated;
                }
            }
        }
    }
    ignored
}

pub(crate) fn truncate_chars_clean(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    if max_chars <= 3 {
        return text.chars().take(max_chars).collect();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    if let Some(last_nl) = out.rfind('\n') {
        if last_nl >= (out.len() / 2) {
            out.truncate(last_nl);
        }
    }
    out = out.trim_end().to_owned();
    out.push('…');
    out
}

fn replace_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_owned();
    }
    let pattern = format!("(?i){}", regex::escape(needle));
    Regex::new(&pattern)
        .map(|re| re.replace_all(haystack, regex::NoExpand(replacement)).into_owned())
        .unwrap_or_else(|_| haystack.replace(needle, replacement))
}

pub(crate) fn scrub_root_paths(text: &str, root_display: &str, project_name: &str) -> String {
    let mut out = scrub_inline_secrets(text);
    let scrub_path = |s: String, raw: &str, replacement: &str| {
        let s = replace_case_insensitive(&s, &raw.replace('/', "\\"), replacement);
        replace_case_insensitive(&s, &raw.replace('\\', "/"), replacement)
    };
    if !root_display.trim().is_empty() && root_display != project_name {
        out = scrub_path(out, root_display, project_name);
    }
    for env_key in ["USERPROFILE", "HOME"] {
        if let Ok(home) = std::env::var(env_key) {
            let trimmed = home.trim();
            if trimmed.len() >= 3 {
                out = scrub_path(out, trimmed, "[HOME]");
            }
        }
    }
    HOME_DIR_RE.replace_all(&out, "[HOME]").into_owned()
}

fn join_rel_path(root: &Path, rel_path: &str) -> Option<PathBuf> {
    let mut full = root.to_path_buf();
    for seg in rel_path.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return None;
        }
        full.push(seg);
    }
    Some(full)
}

fn trim_trailing_seps(path: &str) -> &str {
    let trimmed = path.trim();
    if trimmed.len() <= 3 && trimmed.as_bytes().get(1) == Some(&b':') {
        trimmed
    } else {
        let out = trimmed.trim_end_matches(['\\', '/']);
        if out.is_empty() && !trimmed.is_empty() {
            trimmed
        } else {
            out
        }
    }
}

fn push_unique(list: &mut Vec<String>, item: impl Into<String>) {
    let val = item.into();
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return;
    }
    if !list.iter().any(|existing| existing.eq_ignore_ascii_case(trimmed)) {
        list.push(trimmed.to_owned());
    }
}

fn extract_doc_verification_commands(
    canonical_root: &Path,
    root_display: &str,
    project_name: &str,
    files: &[IndexedFile],
) -> Vec<String> {
    const DOC_NAMES: [&str; 2] = ["agents.md", "claude.md"];
    const CMD_PREFIXES: [&str; 8] = [
        "cargo test",
        "cargo clippy",
        "cargo build",
        "python tools/",
        "python -i",
        "npm test",
        "npm run ",
        "pytest",
    ];
    let has_abs_drive = |s: &str| {
        let bytes = s.as_bytes();
        bytes.windows(3).any(|w| {
            w[0].is_ascii_alphabetic() && w[1] == b':' && (w[2] == b'\\' || w[2] == b'/')
        })
    };
    let mut found = Vec::new();
    for doc_name in DOC_NAMES {
        let Some(rel) = files.iter().find_map(|f| {
            (!f.rel_path.contains('/') && f.rel_path.eq_ignore_ascii_case(doc_name))
                .then_some(f.rel_path.as_str())
        }) else {
            continue;
        };
        let Some(raw) = read_text_bounded(&canonical_root.join(rel), canonical_root, MAX_MANIFEST_BYTES) else {
            continue;
        };
        for seg in raw.split('`').skip(1).step_by(2) {
            let trimmed = seg.trim().trim_end_matches(['.', ',', ';']);
            if trimmed.is_empty()
                || trimmed.len() > 120
                || trimmed.contains('\n')
                || trimmed.contains('\r')
                || trimmed.chars().any(char::is_control)
            {
                continue;
            }
            let lower = trimmed.to_ascii_lowercase();
            if CMD_PREFIXES.iter().any(|p| lower.starts_with(p)) {
                let scrubbed = scrub_root_paths(trimmed, root_display, project_name);
                if scrubbed.contains("[REDACTED]")
                    || scrubbed.contains("[HOME]")
                    || has_abs_drive(&scrubbed)
                {
                    continue;
                }
                push_unique(&mut found, scrubbed);
                if found.len() >= 10 {
                    return found;
                }
            }
        }
    }
    found
}

fn detect_manifests_and_commands(
    canonical_root: &Path,
    root_display: &str,
    project_name: &str,
    files: &[IndexedFile],
) -> (Vec<String>, Vec<String>, String, bool) {
    let mut stack = Vec::new();
    let mut commands =
        extract_doc_verification_commands(canonical_root, root_display, project_name, files);
    let mut summary_parts = Vec::new();
    let mut has_manifest = false;

    let top_level_file = |target_lower: &str| -> Option<&str> {
        files.iter().find_map(|f| {
            (!f.rel_path.contains('/') && f.rel_path.eq_ignore_ascii_case(target_lower))
                .then_some(f.rel_path.as_str())
        })
    };

    if let Some(cargo_rel) = top_level_file("cargo.toml") {
        has_manifest = true;
        push_unique(&mut stack, "Rust");
        if let Some(raw) = read_text_bounded(
            &canonical_root.join(cargo_rel),
            canonical_root,
            MAX_MANIFEST_BYTES,
        ) {
            let lower = raw.to_ascii_lowercase();
            let mut pkg_name = None;
            let mut pkg_desc = None;
            for line in raw.lines().take(60) {
                let t = line.trim();
                if pkg_name.is_none() && t.starts_with("name") {
                    if let Some((_, val)) = t.split_once('=') {
                        pkg_name = Some(val.trim().trim_matches('"').to_owned());
                    }
                } else if pkg_desc.is_none() && t.starts_with("description") {
                    if let Some((_, val)) = t.split_once('=') {
                        pkg_desc = Some(val.trim().trim_matches('"').to_owned());
                    }
                }
            }
            for (dep, label) in [
                ("eframe", "egui"),
                ("egui", "egui"),
                ("tokio", "Tokio"),
                ("axum", "Axum"),
                ("actix-web", "Actix"),
                ("tauri", "Tauri"),
                ("serde", "Serde"),
            ] {
                if lower.contains(dep) {
                    push_unique(&mut stack, label);
                }
            }
            let mut line = String::from("Cargo.toml");
            if let Some(name) = pkg_name.filter(|n| !n.is_empty()) {
                line.push_str(&format!(" ({name})"));
            }
            if let Some(desc) = pkg_desc.filter(|d| !d.is_empty()) {
                line.push_str(&format!(": {}", truncate_chars_clean(&desc, 140)));
            }
            summary_parts.push(line);
        }
        let has_lock = top_level_file("cargo.lock").is_some();
        let has_prefix = |cmds: &[String], prefix: &str| {
            cmds.iter()
                .any(|c| c.to_ascii_lowercase().starts_with(prefix))
        };
        if !has_prefix(&commands, "cargo test") {
            push_unique(&mut commands, if has_lock { "cargo test --locked" } else { "cargo test" });
        }
        if !has_prefix(&commands, "cargo clippy") {
            push_unique(
                &mut commands,
                if has_lock { "cargo clippy --locked --all-targets" } else { "cargo clippy" },
            );
        }
        if !has_prefix(&commands, "cargo build") {
            push_unique(&mut commands, if has_lock { "cargo build --locked" } else { "cargo build" });
        }
    }

    if let Some(pkg_rel) = top_level_file("package.json") {
        has_manifest = true;
        if let Some(raw) = read_text_bounded(
            &canonical_root.join(pkg_rel),
            canonical_root,
            MAX_MANIFEST_BYTES,
        ) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                let deps_has = |name: &str| {
                    val.get("dependencies").and_then(|d| d.get(name)).is_some()
                        || val.get("devDependencies").and_then(|d| d.get(name)).is_some()
                };
                if deps_has("typescript") || top_level_file("tsconfig.json").is_some() {
                    push_unique(&mut stack, "TypeScript");
                } else {
                    push_unique(&mut stack, "JavaScript");
                }
                for (pkg, label) in [
                    ("react", "React"),
                    ("next", "Next.js"),
                    ("vue", "Vue"),
                    ("svelte", "Svelte"),
                    ("tailwindcss", "Tailwind"),
                    ("vite", "Vite"),
                    ("express", "Express"),
                    ("vitest", "Vitest"),
                    ("jest", "Jest"),
                ] {
                    if deps_has(pkg) {
                        push_unique(&mut stack, label);
                    }
                }
                if let Some(scripts) = val.get("scripts").and_then(|s| s.as_object()) {
                    for key in ["test", "build", "lint", "typecheck", "dev"] {
                        if scripts.contains_key(key) {
                            let cmd = if key == "test" {
                                "npm test".to_owned()
                            } else {
                                format!("npm run {key}")
                            };
                            push_unique(&mut commands, cmd);
                        }
                    }
                }
                let name = val.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
                let desc = val
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let mut line = String::from("package.json");
                if !name.is_empty() {
                    line.push_str(&format!(" ({name})"));
                }
                if !desc.is_empty() {
                    line.push_str(&format!(": {}", truncate_chars_clean(desc, 140)));
                }
                summary_parts.push(line);
            }
        } else {
            push_unique(&mut stack, "JavaScript");
        }
    }

    if let Some(py_rel) = top_level_file("pyproject.toml").or_else(|| top_level_file("requirements.txt")) {
        has_manifest = true;
        push_unique(&mut stack, "Python");
        if let Some(raw) = read_text_bounded(
            &canonical_root.join(py_rel),
            canonical_root,
            MAX_MANIFEST_BYTES,
        ) {
            let lower = raw.to_ascii_lowercase();
            for (pkg, label) in [
                ("fastapi", "FastAPI"),
                ("django", "Django"),
                ("flask", "Flask"),
                ("pytest", "pytest"),
                ("ruff", "Ruff"),
            ] {
                if lower.contains(pkg) {
                    push_unique(&mut stack, label);
                }
            }
            if lower.contains("pytest") {
                push_unique(&mut commands, "pytest");
            }
            if lower.contains("ruff") {
                push_unique(&mut commands, "ruff check");
            }
        }
        if !commands.iter().any(|c| c.contains("pytest")) {
            push_unique(&mut commands, "pytest");
        }
        summary_parts.push(py_rel.to_owned());
    }

    if let Some(go_rel) = top_level_file("go.mod") {
        has_manifest = true;
        push_unique(&mut stack, "Go");
        push_unique(&mut commands, "go test ./...");
        summary_parts.push(go_rel.to_owned());
    }

    if files.iter().any(|f| {
        !f.rel_path.contains('/') && (f.ext.eq_ignore_ascii_case("csproj") || f.ext.eq_ignore_ascii_case("sln"))
    }) {
        has_manifest = true;
        push_unique(&mut stack, "C# / .NET");
        push_unique(&mut commands, "dotnet test");
        push_unique(&mut commands, "dotnet build");
    }

    if top_level_file("pom.xml").is_some() {
        has_manifest = true;
        push_unique(&mut stack, "Java");
        push_unique(&mut commands, "mvn test");
    } else if top_level_file("build.gradle").is_some() || top_level_file("build.gradle.kts").is_some() {
        has_manifest = true;
        push_unique(&mut stack, "Java / Kotlin");
        push_unique(&mut commands, "gradle test");
    }

    if top_level_file("dockerfile").is_some() || top_level_file("docker-compose.yml").is_some() {
        push_unique(&mut stack, "Docker");
    }

    // Backfill stack tags from observed source extensions if manifests didn't cover them.
    for f in files {
        match f.ext.as_str() {
            "rs" => push_unique(&mut stack, "Rust"),
            "ts" | "tsx" => push_unique(&mut stack, "TypeScript"),
            "js" | "jsx" | "mjs" | "cjs" if !stack.iter().any(|s| s == "TypeScript") => {
                push_unique(&mut stack, "JavaScript");
            }
            "py" | "pyi" => push_unique(&mut stack, "Python"),
            "go" => push_unique(&mut stack, "Go"),
            "cs" => push_unique(&mut stack, "C#"),
            _ => {}
        }
        if stack.len() >= 8 {
            break;
        }
    }

    let is_code_project = has_manifest || files.iter().any(|f| f.is_code);
    stack.truncate(6);
    commands.truncate(6);
    (stack, commands, summary_parts.join("; "), is_code_project)
}

fn build_docs_summary(
    canonical_root: &Path,
    files: &[IndexedFile],
    root_display: &str,
    project_name: &str,
) -> String {
    const PRIORITY_DOCS: &[&str] = &[
        "agents.md",
        "claude.md",
        "gemini.md",
        "readme.md",
        "architecture.md",
    ];
    let mut chosen = Vec::new();
    for doc_name in PRIORITY_DOCS {
        if let Some(f) = files
            .iter()
            .find(|f| !f.rel_path.contains('/') && f.rel_path.eq_ignore_ascii_case(doc_name))
        {
            chosen.push(f.rel_path.as_str());
            if chosen.len() >= 2 {
                break;
            }
        }
    }
    if chosen.is_empty() {
        return String::new();
    }
    let mut parts = Vec::new();
    let per_doc_cap = (MAX_DOCS_RAW_CHARS / chosen.len()).max(500);
    for rel in chosen {
        let Some(raw) = read_text_bounded(&canonical_root.join(rel), canonical_root, MAX_MANIFEST_BYTES) else {
            continue;
        };
        let scrubbed_raw = scrub_inline_secrets(&raw);
        let mut lines = Vec::new();
        for line in scrubbed_raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty()
                || trimmed.starts_with("[![")
                || trimmed.starts_with("<img")
                || trimmed.starts_with("<!--")
            {
                continue;
            }
            lines.push(trimmed);
            if lines.len() >= 18 {
                break;
            }
        }
        if !lines.is_empty() {
            let cleaned = scrub_root_paths(&lines.join("\n"), root_display, project_name);
            parts.push(format!("[{rel}]\n{}", truncate_chars_clean(&cleaned, per_doc_cap)));
        }
    }
    truncate_chars_clean(&parts.join("\n\n"), MAX_DOCS_RAW_CHARS)
}

fn build_structure_summary(files: &[IndexedFile]) -> String {
    if files.is_empty() {
        return String::new();
    }
    let mut groups: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for f in files {
        let dir = match f.rel_path.split_once('/') {
            Some((top, _)) => format!("{top}/"),
            None => "(root)".to_owned(),
        };
        groups.entry(dir).or_default().push(&f.rel_path);
    }

    let priority_rank = |dir: &str| -> u8 {
        match dir {
            "(root)" => 0,
            "src/" | "app/" | "lib/" => 1,
            "packages/" | "crates/" | "cmd/" | "internal/" => 2,
            "tests/" | "test/" | "docs/" => 3,
            _ => 4,
        }
    };
    let mut sorted_groups: Vec<(String, Vec<&str>)> = groups.into_iter().collect();
    sorted_groups.sort_by(|(da, la), (db, lb)| {
        priority_rank(da)
            .cmp(&priority_rank(db))
            .then_with(|| lb.len().cmp(&la.len()))
            .then_with(|| da.cmp(db))
    });

    let mut lines = Vec::new();
    for (dir, list) in sorted_groups.into_iter().take(12) {
        let sample: Vec<&str> = list.iter().copied().take(6).collect();
        let extra = list.len().saturating_sub(sample.len());
        let suffix = if extra > 0 {
            format!(" (+{extra} more)")
        } else {
            String::new()
        };
        lines.push(format!("- {dir} ({} files): {}{suffix}", list.len(), sample.join(", ")));
    }
    lines.join("\n")
}

impl ProjectFolderIndex {
    /// Scans `root` within strict bounds (`5,000` files, depth `12`, skipping secrets/binaries/symlinks).
    pub fn scan_folder(root: &Path) -> Result<Self, String> {
        let raw_str = root.to_string_lossy();
        if is_disallowed_network_or_device_path(&raw_str)
            || path_has_reserved_device_segment(&raw_str)
        {
            return Err("Network and device paths are not supported for project folders.".to_owned());
        }
        let root_meta = fs::symlink_metadata(root)
            .map_err(|_| "That folder could not be found.".to_owned())?;
        if is_reparse_or_symlink(&root_meta) {
            return Err("Symlinked or junctioned folders cannot be attached as project folders.".to_owned());
        }
        if !root_meta.is_dir() {
            return Err("Select a folder, not a single file.".to_owned());
        }
        let canonical_root = fs::canonicalize(root)
            .map_err(|e| format!("Could not open that folder ({e})."))?;
        let canon_str = canonical_root.to_string_lossy();
        if is_disallowed_network_or_device_path(&canon_str)
            || path_has_reserved_device_segment(&canon_str)
        {
            return Err("Network and device paths are not supported for project folders.".to_owned());
        }
        let root_path = normalize_display_path(&canonical_root);
        let requested_path = normalize_display_path(root);
        let project_name = canonical_root
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .unwrap_or("project")
            .to_owned();

        type RuleGroup = Rc<(String, Vec<vibe_code::IgnoreRule>)>;
        let mut files = Vec::new();
        let mut seen_rel = HashSet::new();
        let mut visited_dirs = HashSet::from([canonical_root.clone()]);
        let mut truncated = false;
        let mut stack: Vec<(PathBuf, String, usize, Vec<RuleGroup>)> =
            vec![(canonical_root.clone(), String::new(), 0, Vec::new())];

        while let Some((dir, rel_prefix, depth, mut active_rules)) = stack.pop() {
            if files.len() >= MAX_SCAN_FILES {
                truncated = true;
                break;
            }
            if depth > MAX_WALK_DEPTH {
                continue;
            }
            let dir_rules = load_gitignore_rules_confined(&dir, &canonical_root);
            if !dir_rules.is_empty() {
                active_rules.push(Rc::new((rel_prefix.clone(), dir_rules)));
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            let mut raw_iter = entries.flatten();
            let mut children: Vec<fs::DirEntry> =
                raw_iter.by_ref().take(MAX_SCAN_FILES.saturating_add(512)).collect();
            if raw_iter.next().is_some() {
                truncated = true;
            }
            children.sort_by_key(|e| e.file_name());

            for entry in children {
                if files.len() >= MAX_SCAN_FILES {
                    truncated = true;
                    break;
                }
                let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                    continue;
                };
                if is_reparse_or_symlink(&meta) {
                    continue;
                }
                let name_os = entry.file_name();
                let name = name_os.to_string_lossy();
                if is_reserved_windows_device_name(&name) {
                    continue;
                }
                let rel_path = if rel_prefix.is_empty() {
                    name.to_string()
                } else {
                    format!("{rel_prefix}/{name}")
                };

                if is_sensitive_path(&rel_path, &name) {
                    continue;
                }

                if meta.is_dir() {
                    if is_skipped_dir(&name)
                        || matches_scoped_gitignore(&active_rules, &rel_path, &name, true)
                    {
                        continue;
                    }
                    if let Ok(canon) = fs::canonicalize(entry.path()) {
                        if canon.starts_with(&canonical_root) && visited_dirs.insert(canon.clone()) {
                            stack.push((canon, rel_path, depth + 1, active_rules.clone()));
                        }
                    }
                } else if meta.is_file() {
                    if matches_scoped_gitignore(&active_rules, &rel_path, &name, false) {
                        continue;
                    }
                    let ext = entry
                        .path()
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_ascii_lowercase())
                        .unwrap_or_default();
                    if !ext.is_empty() && vibe_code::is_binary_extension(&ext) {
                        continue;
                    }
                    let is_code = is_code_extension(&ext);
                    let mut symbols = Vec::new();
                    if matches!(
                        ext.as_str(),
                        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "pyi" | "go" | "cs"
                    ) {
                        if let Some(content) = read_text_bounded(
                            &entry.path(),
                            &canonical_root,
                            vibe_code::MAX_SOURCE_FILE_BYTES,
                        ) {
                            let mut set = HashSet::new();
                            vibe_code::extract_symbols_for_extension(&ext, &content, &mut set);
                            symbols = set.into_iter().collect();
                            symbols.sort();
                            symbols.truncate(MAX_SYMBOLS_PER_FILE);
                        }
                    }
                    if seen_rel.insert(rel_path.clone()) {
                        files.push(IndexedFile {
                            rel_path,
                            ext,
                            is_code,
                            symbols,
                        });
                    }
                }
            }
        }

        files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        let (stack_tags, commands, manifest_summary, is_code_project) =
            detect_manifests_and_commands(&canonical_root, &root_path, &project_name, &files);
        let docs_summary =
            build_docs_summary(&canonical_root, &files, &root_path, &project_name);
        let structure_summary = build_structure_summary(&files);

        Ok(Self {
            root_path,
            requested_path,
            canonical_root,
            project_name,
            stack_tags,
            commands,
            manifest_summary,
            docs_summary,
            is_code_project,
            files,
            truncated,
            structure_summary,
        })
    }

    pub fn matches_folder_path(&self, candidate: &str) -> bool {
        let cand = trim_trailing_seps(candidate);
        if cand.is_empty() {
            return false;
        }
        let root_norm = trim_trailing_seps(&self.root_path);
        let req_norm = trim_trailing_seps(&self.requested_path);
        #[cfg(any(windows, target_os = "macos"))]
        {
            cand.eq_ignore_ascii_case(root_norm) || cand.eq_ignore_ascii_case(req_norm)
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            cand == root_norm || cand == req_norm
        }
    }

    /// Selects and formats project context tailored to `draft`, `gaps`, and `note` within `max_chars`.
    pub fn build_for_draft(
        &self,
        draft: &str,
        gaps: &[String],
        note: &str,
        max_chars: usize,
        read_fresh_excerpts: bool,
    ) -> ProjectContextRender {
        if max_chars < 180 {
            return ProjectContextRender {
                body: String::new(),
                matched_files: Vec::new(),
                estimated_tokens: 0,
                is_code_project: self.is_code_project,
            };
        }

        let mut query_raw = String::new();
        query_raw.push_str(draft);
        if !gaps.is_empty() {
            query_raw.push('\n');
            query_raw.push_str(&gaps.join("\n"));
        }
        if !note.trim().is_empty() {
            query_raw.push('\n');
            query_raw.push_str(note);
        }
        let query_lower = query_raw.replace('\\', "/").to_ascii_lowercase();
        let query_tokens = extract_query_tokens(&query_raw);

        let mut scored: Vec<(usize, u32)> = Vec::new();
        for (idx, file) in self.files.iter().enumerate() {
            let score = score_indexed_file(file, &query_lower, &query_tokens);
            if score > 0 {
                scored.push((idx, score));
            }
        }
        scored.sort_by(|(ia, sa), (ib, sb)| {
            sb.cmp(sa)
                .then_with(|| self.files[*ia].rel_path.cmp(&self.files[*ib].rel_path))
        });

        let max_matched = if max_chars > 5_000 { 6 } else { 3 };
        let top_indices: Vec<usize> = scored.into_iter().take(max_matched).map(|(i, _)| i).collect();
        let matched_files: Vec<String> = top_indices
            .iter()
            .map(|&i| self.files[i].rel_path.clone())
            .collect();

        let mut header_lines = vec![format!("Project: {}", self.project_name)];
        if !self.stack_tags.is_empty() {
            header_lines.push(format!("Stack: {}", self.stack_tags.join(", ")));
        }
        if !self.commands.is_empty() {
            header_lines.push(format!("Detected commands: {}", self.commands.join(" | ")));
        }
        if !self.manifest_summary.is_empty() {
            header_lines.push(format!(
                "Manifests: {}",
                scrub_root_paths(&self.manifest_summary, &self.root_path, &self.project_name)
            ));
        }

        let mut sections = vec![header_lines.join("\n")];

        if !top_indices.is_empty() {
            let mut index_lines = Vec::with_capacity(top_indices.len());
            for &idx in &top_indices {
                let file = &self.files[idx];
                if file.symbols.is_empty() {
                    index_lines.push(format!("- {}", file.rel_path));
                } else {
                    let syms: Vec<&str> = file.symbols.iter().map(String::as_str).take(12).collect();
                    index_lines.push(format!("- {} ({})", file.rel_path, syms.join(", ")));
                }
            }
            sections.push(format!(
                "Matched files & symbols:\n{}",
                index_lines.join("\n")
            ));
        }

        if !self.docs_summary.is_empty() && max_chars >= 900 {
            let docs_cap = (max_chars / 4).clamp(320, 1_500);
            sections.push(format!(
                "Project overview:\n{}",
                truncate_chars_clean(&self.docs_summary, docs_cap)
            ));
        }

        if !self.structure_summary.is_empty() {
            let layout_cap = (max_chars / 3).clamp(240, 2_000);
            let truncated_note = if self.truncated {
                format!("\n(Index capped at {MAX_SCAN_FILES} files)")
            } else {
                String::new()
            };
            let layout_body = format!("{}{truncated_note}", self.structure_summary);
            sections.push(format!(
                "Repository layout:\n{}",
                truncate_chars_clean(&layout_body, layout_cap)
            ));
        }

        if read_fresh_excerpts && !top_indices.is_empty() {
            let used_chars: usize = sections.iter().map(|s| s.chars().count()).sum::<usize>()
                + sections.len() * 2
                + 28;
            let remaining = max_chars.saturating_sub(used_chars);
            if remaining >= 180 {
                let excerpt_budget_each = (remaining / top_indices.len().max(1)).clamp(160, 1_100);
                let mut excerpt_blocks = Vec::new();
                for &idx in &top_indices {
                    let file = &self.files[idx];
                    let fname = file.rel_path.rsplit('/').next().unwrap_or(&file.rel_path);
                    if !is_sensitive_path(&file.rel_path, fname) {
                        if let Some(snippet) = self.read_relevant_excerpt(
                            &file.rel_path,
                            &query_tokens,
                            excerpt_budget_each,
                        ) {
                            if !snippet.is_empty() {
                                excerpt_blocks.push(format!(
                                    "- {}\n  Excerpt:\n{}",
                                    file.rel_path,
                                    indent_lines(&snippet, "    ")
                                ));
                            }
                        }
                    }
                }
                if !excerpt_blocks.is_empty() {
                    sections.push(format!(
                        "Relevant file excerpts:\n{}",
                        excerpt_blocks.join("\n")
                    ));
                }
            }
        }

        let assembled = sections.join("\n\n");
        let body = truncate_chars_clean(&assembled, max_chars);
        let estimated_tokens = body.chars().count().div_ceil(3);
        ProjectContextRender {
            body,
            matched_files,
            estimated_tokens,
            is_code_project: self.is_code_project,
        }
    }

    fn read_relevant_excerpt(
        &self,
        rel_path: &str,
        query_tokens: &[String],
        max_chars: usize,
    ) -> Option<String> {
        let full_path = join_rel_path(&self.canonical_root, rel_path)?;
        // Read a 512-byte lookahead beyond MAX_EXCERPT_FILE_BYTES and redact secrets BEFORE slicing
        // so tokens straddling the 4 KiB boundary are scrubbed instead of split in half.
        let raw = read_text_bounded(&full_path, &self.canonical_root, MAX_EXCERPT_FILE_BYTES + 512)?;
        let scrubbed_full = scrub_inline_secrets(&raw);
        let scrubbed_raw = if scrubbed_full.len() > MAX_EXCERPT_FILE_BYTES as usize {
            let mut end = MAX_EXCERPT_FILE_BYTES as usize;
            while end > 0 && !scrubbed_full.is_char_boundary(end) {
                end -= 1;
            }
            &scrubbed_full[..end]
        } else {
            scrubbed_full.as_str()
        };
        let lines: Vec<&str> = scrubbed_raw.lines().collect();
        if lines.is_empty() {
            return None;
        }
        let best_line = lines
            .iter()
            .enumerate()
            .filter_map(|(idx, line)| {
                let lower = line.to_ascii_lowercase();
                let hits = query_tokens
                    .iter()
                    .filter(|tok| tok.len() >= 3 && lower.contains(tok.as_str()))
                    .count();
                (hits > 0).then_some((idx, hits))
            })
            .max_by_key(|&(_, hits)| hits)
            .map(|(idx, _)| idx);

        let (start, end) = match best_line {
            Some(hit) => (hit.saturating_sub(4), (hit + 12).min(lines.len())),
            None => (0, lines.len().min(20)),
        };
        let joined = lines[start..end].join("\n");
        let scrubbed = scrub_root_paths(&joined, &self.root_path, &self.project_name);
        let trimmed = scrubbed.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(truncate_chars_clean(trimmed, max_chars))
        }
    }
}

fn indent_lines(text: &str, prefix: &str) -> String {
    text.lines()
        .map(|l| format!("{prefix}{l}"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn extract_query_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut seen = HashSet::new();
    for raw in text.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-' && c != '.' && c != '/') {
        let trimmed = raw.trim_matches(|c: char| c == '.' || c == '/');
        if trimmed.len() < 2 {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if !QUERY_STOPWORDS.contains(&lower.as_str()) && seen.insert(lower.clone()) {
            tokens.push(lower);
        }
        for sub in vibe_code::split_identifier_words(trimmed) {
            if sub.len() >= 3
                && !QUERY_STOPWORDS.contains(&sub.as_str())
                && seen.insert(sub.clone())
            {
                tokens.push(sub);
            }
        }
    }
    tokens.truncate(48);
    tokens
}

fn score_indexed_file(file: &IndexedFile, query_lower: &str, query_tokens: &[String]) -> u32 {
    let rel_lower = file.rel_path.to_ascii_lowercase();
    let basename = rel_lower.rsplit('/').next().unwrap_or(&rel_lower);
    let stem = basename.rsplit_once('.').map_or(basename, |(s, _)| s);

    let mut score = 0u32;
    if query_lower.contains(&rel_lower)
        || (basename.contains('.') && basename.len() >= 5 && query_lower.contains(basename))
    {
        score = score.saturating_add(100);
    }

    let path_parts: Vec<&str> = rel_lower
        .split(['/', '_', '-', '.'])
        .filter(|s| s.len() >= 3)
        .collect();
    let mut matched_path_tokens = 0u32;
    for tok in query_tokens {
        if tok == stem || path_parts.iter().any(|&part| part == tok) {
            matched_path_tokens += 1;
        }
    }
    score = score.saturating_add(matched_path_tokens.saturating_mul(30));

    let mut matched_sym_tokens = 0u32;
    for sym in &file.symbols {
        let sym_lower = sym.to_ascii_lowercase();
        let sym_words = vibe_code::split_identifier_words(sym);
        if query_tokens.iter().any(|tok| {
            tok == &sym_lower || (tok.len() >= 3 && sym_words.iter().any(|w| w == tok))
        }) {
            matched_sym_tokens += 1;
            if matched_sym_tokens >= 4 {
                break;
            }
        }
    }
    score = score.saturating_add(matched_sym_tokens.saturating_mul(25));

    if score > 0
        && matches!(
            basename,
            "main.rs" | "lib.rs" | "mod.rs" | "app.rs" | "index.ts" | "index.tsx" | "index.js"
        )
    {
        score = score.saturating_add(5);
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_project_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "draftr_proj_ctx_{}_{}_{}",
            std::process::id(),
            nanos,
            name
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sensitive_paths_and_inline_secrets_are_excluded_and_redacted() {
        for sensitive in [
            ".env",
            ".env.local",
            ".env.example",
            "certs/server.pem",
            "keys/dev.key",
            "id_rsa",
            "id_ed25519.pub",
            "config/service-account.json",
            "config/my_secrets.txt",
            "data/app.sqlite",
        ] {
            let fname = sensitive.rsplit('/').next().unwrap();
            assert!(
                is_sensitive_path(sensitive, fname),
                "expected {sensitive} to be blocked"
            );
        }
        assert!(!is_sensitive_path("src/cleanup.rs", "cleanup.rs"));
        assert!(!is_sensitive_path("README.md", "README.md"));

        let dirty = "API_KEY=sk-ant-api03-1234567890abcdef\nGITHUB=ghp_1234567890abcdefghij\n-----BEGIN RSA PRIVATE KEY-----\nSECRET\n-----END RSA PRIVATE KEY-----";
        let scrubbed = scrub_inline_secrets(dirty);
        assert!(!scrubbed.contains("sk-ant-"));
        assert!(!scrubbed.contains("ghp_1234"));
        assert!(!scrubbed.contains("SECRET"));
        assert!(scrubbed.contains("[REDACTED]"));
        assert!(scrubbed.contains("[REDACTED_PRIVATE_KEY]"));
    }

    #[test]
    fn scan_folder_detects_stack_commands_skips_secrets_and_respects_gitignore() {
        let dir = temp_project_dir("rust_node");
        fs::write(dir.join(".gitignore"), "ignored_dir/\n*.log\n").unwrap();
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"sample-app\"\ndescription = \"Local voice tool\"\n[dependencies]\neframe = \"0.31\"\n",
        )
        .unwrap();
        fs::write(
            dir.join("README.md"),
            "# Sample App\nAPI test token sk-1234567890abcdefghijklmno\nExternal path: C:\\Users\\alice\\private-notes.txt\n",
        )
        .unwrap();
        fs::write(dir.join(".env"), "OPENAI_API_KEY=sk-secret9999999999999999\n").unwrap();
        fs::write(dir.join("debug.log"), "noisy").unwrap();

        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("target/debug")).unwrap();
        fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();
        fs::create_dir_all(dir.join("ignored_dir")).unwrap();

        fs::write(
            dir.join("src/prompt_router.rs"),
            "pub fn route_prompt_request() {}\npub struct PromptContextBox {}\n",
        )
        .unwrap();
        fs::write(dir.join("target/debug/out.rs"), "fn ignored() {}").unwrap();
        fs::write(dir.join("node_modules/pkg/index.js"), "function ignored() {}").unwrap();
        fs::write(dir.join("ignored_dir/hidden.rs"), "fn ignored_git() {}").unwrap();

        let idx = ProjectFolderIndex::scan_folder(&dir).expect("scan succeeds");
        assert!(idx.is_code_project);
        assert!(idx.stack_tags.iter().any(|s| s == "Rust"));
        assert!(idx.stack_tags.iter().any(|s| s == "egui"));
        assert!(idx.commands.iter().any(|c| c == "cargo test"));
        assert!(idx.files.iter().any(|f| f.rel_path == "src/prompt_router.rs"));
        assert!(!idx.files.iter().any(|f| f.rel_path.contains(".env")));
        assert!(!idx.files.iter().any(|f| f.rel_path.contains("target/")));
        assert!(!idx.files.iter().any(|f| f.rel_path.contains("node_modules/")));
        assert!(!idx.files.iter().any(|f| f.rel_path.contains("ignored_dir/")));
        assert!(!idx.files.iter().any(|f| f.rel_path == "debug.log"));

        let render = idx.build_for_draft(
            "Update route_prompt_request in prompt_router.rs to validate input",
            &[],
            "",
            3_500,
            true,
        );
        assert!(render.matched_files.contains(&"src/prompt_router.rs".to_owned()));
        assert!(render.body.contains("src/prompt_router.rs"));
        assert!(
            render.body.contains("Excerpt:") && render.body.contains("pub fn route_prompt_request"),
            "expected nested file excerpt in context body, got:\n{}",
            render.body
        );
        assert!(!render.body.contains("sk-1234567890"));
        assert!(!render.body.contains("sk-secret9999"));
        assert!(
            !render.body.contains("alice") && render.body.contains("[HOME]"),
            "external home path leaked into context: {}",
            render.body
        );
        assert!(
            !render.body.to_ascii_lowercase().contains(&idx.root_path.to_ascii_lowercase()),
            "absolute path leaked into context: {}",
            render.body
        );
        assert!(render.body.chars().count() <= 3_500);

        // Trailing slash and case variants still match index.
        assert!(idx.matches_folder_path(&format!("{}\\", idx.root_path)));
        #[cfg(any(windows, target_os = "macos"))]
        assert!(idx.matches_folder_path(&idx.root_path.to_ascii_lowercase()));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_handles_non_code_notes_folder_and_strict_budget() {
        let dir = temp_project_dir("notes");
        fs::write(dir.join("outline.md"), "# Q4 Launch Plan\nFocus on onboarding clarity.\n").unwrap();
        fs::write(dir.join("faq.txt"), "Customer FAQ draft\n").unwrap();

        let idx = ProjectFolderIndex::scan_folder(&dir).expect("scan notes folder");
        assert!(!idx.is_code_project);
        assert!(idx.stack_tags.is_empty());

        let tight = idx.build_for_draft("Improve onboarding clarity in outline.md", &[], "", 260, true);
        assert!(tight.body.chars().count() <= 260);
        assert!(tight.matched_files.contains(&"outline.md".to_owned()));

        let too_small = idx.build_for_draft("Anything", &[], "", 100, true);
        assert!(too_small.body.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nested_gitignore_scopes_subtree_and_evidence_precedes_excerpts() {
        let dir = temp_project_dir("nested_git_and_order");
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::create_dir_all(dir.join("sub2")).unwrap();
        fs::write(dir.join("sub/.gitignore"), "ignored_notes.txt\n").unwrap();
        fs::write(dir.join("sub/ignored_notes.txt"), "do not index me").unwrap();
        fs::write(dir.join("sub/public_mod.rs"), "pub fn sub_public_fn() {}\n").unwrap();
        fs::write(dir.join("sub2/ignored_notes.txt"), "sibling stays visible").unwrap();

        let idx = ProjectFolderIndex::scan_folder(&dir).expect("scan nested gitignore");
        assert!(!idx.files.iter().any(|f| f.rel_path == "sub/ignored_notes.txt"));
        assert!(idx.files.iter().any(|f| f.rel_path == "sub2/ignored_notes.txt"));
        assert!(idx.files.iter().any(|f| f.rel_path == "sub/public_mod.rs"));

        let render = idx.build_for_draft("Inspect sub_public_fn in sub/public_mod.rs", &[], "", 2_400, true);
        let matched_pos = render
            .body
            .find("Matched files & symbols:")
            .expect("expected Matched files & symbols section");
        let excerpt_pos = render
            .body
            .find("Relevant file excerpts:")
            .expect("expected Relevant file excerpts section");
        assert!(
            matched_pos < excerpt_pos,
            "matched files index must precede verbose excerpts so tail truncation keeps paths:\n{}",
            render.body
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_rejects_missing_or_file_path() {
        let missing = PathBuf::from(r"Z:\definitely_does_not_exist_draftr_12345");
        assert!(ProjectFolderIndex::scan_folder(&missing).is_err());

        let dir = temp_project_dir("file_not_dir");
        let file = dir.join("single.txt");
        fs::write(&file, "hi").unwrap();
        assert!(ProjectFolderIndex::scan_folder(&file).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn truncated_pem_private_key_in_docs_and_excerpts_is_redacted() {
        let dir = temp_project_dir("pem_truncated");
        let key_lines: String = (1..=26)
            .map(|i| format!("SECRET_KEY_LINE_{i:02}_MIIEowIBAAKCAQEA\n"))
            .collect();
        let pem = format!(
            "-----BEGIN RSA PRIVATE KEY-----\n{key_lines}-----END RSA PRIVATE KEY-----\n"
        );
        fs::write(
            dir.join("README.md"),
            format!("# Key Docs\nIntro line\n{pem}After key docs\n"),
        )
        .unwrap();
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(
            dir.join("src/auth.rs"),
            format!("// {pem}pub fn verify_pem_fixture() {{}}\n"),
        )
        .unwrap();

        let idx = ProjectFolderIndex::scan_folder(&dir).expect("scan succeeds");
        assert!(
            !idx.docs_summary.contains("SECRET_KEY_LINE_"),
            "docs_summary leaked truncated PEM key:\n{}",
            idx.docs_summary
        );
        assert!(idx.docs_summary.contains("[REDACTED_PRIVATE_KEY]"));

        let render = idx.build_for_draft("Update verify_pem_fixture in src/auth.rs", &[], "", 3_500, true);
        assert!(
            !render.body.contains("SECRET_KEY_LINE_"),
            "excerpt leaked truncated PEM key:\n{}",
            render.body
        );
        assert!(render.body.contains("[REDACTED_PRIVATE_KEY]"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_folder_rejects_unc_and_device_paths() {
        for bad in [
            r"\\server\share\repo",
            "//server/share/repo",
            r"\\.\pipe\draftr_test",
            r"\\?\UNC\server\share\repo",
        ] {
            assert!(
                is_disallowed_network_or_device_path(bad),
                "expected {bad} to be rejected"
            );
            assert!(
                ProjectFolderIndex::scan_folder(Path::new(bad)).is_err(),
                "expected scan_folder({bad}) to error"
            );
        }
        assert!(!is_disallowed_network_or_device_path(r"G:\Apps\Listen"));
        assert!(is_disallowed_network_or_device_path(r"\/server\share"));
        assert!(is_disallowed_network_or_device_path(r"/\server/share"));
        assert!(is_disallowed_network_or_device_path(r"//?\UNC\server\share"));
    }

    #[test]
    fn expanded_sensitive_paths_and_inline_secrets_are_blocked() {
        for sensitive in [
            ".envrc",
            "prod.env",
            ".dev.vars",
            "keys/id_ecdsa",
            "keys/deploy.ppk",
            "infra/prod.tfvars",
            "infra/terraform.tfstate",
            "kubeconfig",
            ".kube/config",
            ".docker/config.json",
            ".pgpass",
        ] {
            let fname = sensitive.rsplit('/').next().unwrap();
            assert!(
                is_sensitive_path(sensitive, fname),
                "expected {sensitive} to be blocked"
            );
        }

        let cases: [(&str, String, String); 9] = [
            ("openai_svc", format!("SVC={}{}", "sk-svcacct-", "1".repeat(16)), "sk-svcacct-".into()),
            ("openai_adm", format!("ADM={}{}", "sk-admin-", "2".repeat(16)), "sk-admin-".into()),
            ("openrouter", format!("OR={}{}", "sk-or-v1-", "3".repeat(16)), "sk-or-v1-".into()),
            ("stripe_sk", format!("SL={}{}", "sk_live_", "4".repeat(16)), "sk_live_".into()),
            ("stripe_rk", format!("RL={}{}", "rk_live_", "5".repeat(16)), "rk_live_".into()),
            ("github_oauth", format!("GHO={}{}", "gho_", "6".repeat(20)), "gho_".into()),
            ("gitlab_pat", format!("GL={}{}", "glpat-", "7".repeat(20)), "glpat-".into()),
            (
                "aws_sts",
                format!("AWS={}{}", "ASIA", "0".repeat(16)),
                format!("{}{}", "ASIA", "0".repeat(16)),
            ),
            (
                "postgres_uri",
                format!("DB=postgres://alice:{}@db.internal:5432/prod", "x".repeat(12)),
                "x".repeat(12),
            ),
        ];
        let dirty = cases
            .iter()
            .map(|(_, line, _)| line.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let scrubbed = scrub_inline_secrets(&dirty);
        for (idx, (case_label, _, needle)) in cases.iter().enumerate() {
            assert!(
                !scrubbed.contains(needle.as_str()),
                "expected inline secret fixture case #{idx} ({case_label}) to be redacted"
            );
        }
    }

    #[test]
    fn f13_slice1_blocks_dos_devices_expanded_secrets_and_boundary_tokens() {
        for bad in ["CON", r"C:\repo\NUL", r"C:\repo\COM1.txt", r"C:\repo\LPT9"] {
            assert!(
                ProjectFolderIndex::scan_folder(Path::new(bad)).is_err(),
                "expected scan_folder to reject DOS device path {bad:?}"
            );
        }
        for sens in [
            ".draftr-release-key.b64",
            "keys/signing.b64",
            "app.env.local",
            "cert.p8",
            "vpn/office.ovpn",
            "keys/pub.asc",
            "keys/sec.gpg",
            "android/app.keystore",
            "auth.json",
            "cookies.txt",
        ] {
            let fname = sens.rsplit('/').next().unwrap();
            assert!(
                is_sensitive_path(sens, fname),
                "expected sensitive path {sens:?} to be blocked"
            );
        }

        let jwt = format!(
            "eyJ{}.eyJ{}.{}",
            "a".repeat(16),
            "b".repeat(16),
            "c".repeat(16)
        );
        let hf = format!("{}{}", "hf_", "9".repeat(24));
        let bearer = format!("Bearer {}", "Z".repeat(28));
        let pgp = format!(
            "-----BEGIN {}-----\n{}\n-----END {}-----",
            "PGP PRIVATE KEY BLOCK",
            "mQENBFtestkeybody",
            "PGP PRIVATE KEY BLOCK"
        );
        let pkcs8 = format!("{}{}", "MC4CAQAwBQYDK2VwBCIEI", "A".repeat(24));
        let combined = format!("{jwt}\n{hf}\n{bearer}\n{pgp}\n{pkcs8}\n");
        let scrubbed = scrub_inline_secrets(&combined);
        assert!(!scrubbed.contains(&jwt), "JWT must be redacted");
        assert!(!scrubbed.contains(&hf), "HF token must be redacted");
        assert!(!scrubbed.contains(&"Z".repeat(28)), "Bearer token must be redacted");
        assert!(!scrubbed.contains("mQENBFtestkeybody"), "PGP key must be redacted");
        assert!(!scrubbed.contains(&pkcs8), "PKCS#8 base64 blob must be redacted");

        // Secret straddling MAX_EXCERPT_FILE_BYTES (4096) boundary must be scrubbed BEFORE truncation.
        let dir = std::env::temp_dir().join(format!("draftr-f13-pc-bound-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        let mut src = String::from("pub fn boundary_check() {}\n");
        while src.len() < 4088 {
            src.push_str("// filler comment line for boundary check\n");
        }
        src.truncate(4088);
        let boundary_tok = format!("{}{}", "sk-proj-", "Q".repeat(24));
        src.push_str(&boundary_tok);
        src.push('\n');
        fs::write(dir.join("src/boundary.rs"), &src).unwrap();
        let idx = ProjectFolderIndex::scan_folder(&dir).unwrap();
        let render = idx.build_for_draft("Check boundary_check in src/boundary.rs", &[], "", 4_000, true);
        assert!(
            !render.body.contains("sk-proj-"),
            "boundary-straddling token must not leak into project_context excerpt"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn f13_review_dos_device_edge_cases_rejected() {
        for bad in [
            "CON:",
            "NUL:stream",
            "CON .txt",
            "CONIN$",
            "CONOUT$",
            "CLOCK$",
            r"C:\repo\CON:",
            r"C:\repo\CON .txt",
            r"C:\repo\NUL:ads",
        ] {
            assert!(
                path_has_reserved_device_segment(bad),
                "expected reserved device rejection for {bad}"
            );
        }
        assert!(!path_has_reserved_device_segment(r"C:\repo\src\console.rs"));
    }

    #[test]
    fn detect_manifests_and_commands_preserves_agents_md_locked_commands() {
        let dir = std::env::temp_dir().join(format!("draftr-plf-pc-locked-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(dir.join("Cargo.lock"), "# lockfile\nversion = 4\n").unwrap();
        fs::write(
            dir.join("AGENTS.md"),
            "# Repo\nRequired: `cargo test --locked`, `cargo clippy --locked --all-targets`, `cargo build --release --locked`, and `python tools/check_mechanics.py`.\nUnsafe examples to ignore: `python -I \"C:\\Users\\alice\\secret.py\"`, `cargo test --token sk-ant-api03-ABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890`.\n",
        )
        .unwrap();
        fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();

        let idx = ProjectFolderIndex::scan_folder(&dir).unwrap();
        assert!(
            idx.commands.iter().any(|c| c == "cargo test --locked"),
            "expected AGENTS.md cargo test --locked, got: {:?}",
            idx.commands
        );
        assert!(
            idx.commands.iter().any(|c| c == "python tools/check_mechanics.py"),
            "expected AGENTS.md check_mechanics.py, got: {:?}",
            idx.commands
        );
        assert!(
            !idx.commands.iter().any(|c| c == "cargo test"),
            "must not emit bare `cargo test` when AGENTS.md specifies `cargo test --locked`: {:?}",
            idx.commands
        );
        assert!(
            !idx.commands.iter().any(|c| c.contains("alice") || c.contains("sk-ant-")),
            "must scrub/drop local home paths and inline secrets from AGENTS.md commands: {:?}",
            idx.commands
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
