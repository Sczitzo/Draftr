//! Bounded pure-Rust local workspace file & symbol indexer (`WorkspaceCodeIndex`, 0 MB VRAM)
//! and deterministic coding-app postpass (`apply_vibe_coding`).
//!
//! - Scans configured workspace root directories (bounded to `MAX_INDEXED_FILES = 10_000` files,
//!   `MAX_SOURCE_FILE_BYTES = 64 KiB` per source file read).
//! - Skips build/dependency/VCS directories (`target/`, `node_modules/`, `.git/`, `dist/`,
//!   `.venv/`, `__pycache__/`, etc.), binary files, and respects simple `.gitignore` rules.
//! - Extracts relative paths and top-level identifiers for Rust, TypeScript/JavaScript, Python,
//!   Go, and C# using lightweight regexes.
//! - Deterministically rewrites spoken file mentions (`"at main dot rs"`, `"file storage dot rs"`)
//!   into `@src/main.rs` / `@src/storage.rs` and spoken symbol names (`"draftr app"`,
//!   `"clean dictation"`, `"fix counts"`) into exact `DraftrApp` / `clean_dictation` / `FixCounts`
//!   casing when uniquely matched in the index.


use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;

/// Hard cap on indexed files per workspace index build (0 MB VRAM, bounded RAM & scan time).
pub const MAX_INDEXED_FILES: usize = 10_000;

/// Maximum bytes read from any single source file during symbol extraction (64 KiB).
pub const MAX_SOURCE_FILE_BYTES: u64 = 64 * 1024;

/// Maximum directory nesting depth to prevent pathological symlink/deep-tree walks.
const MAX_WALK_DEPTH: usize = 32;

/// Directories always skipped during workspace indexing.
const SKIP_DIRS: &[&str] = &[
    "target",
    "node_modules",
    ".git",
    "dist",
    ".venv",
    "venv",
    "__pycache__",
    ".next",
    ".nuxt",
    ".turbo",
    ".cache",
    ".idea",
    ".vs",
    "obj",
    "out",
    "vendor",
    "build",
    "_refs",
    "coverage",
    ".hg",
    ".svn",
];

/// Binary / media / archive extensions skipped from file indexing & reading.
const BINARY_EXTENSIONS: &[&str] = &[
    "exe", "dll", "pdb", "so", "dylib", "lib", "a", "o", "obj", "class", "pyc", "pyo", "wasm",
    "bin", "gguf", "onnx", "pt", "pth", "safetensors", "png", "jpg", "jpeg", "gif", "webp", "bmp",
    "ico", "icns", "svgz", "mp3", "wav", "ogg", "flac", "mp4", "mkv", "mov", "avi", "webm", "zip",
    "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "pdf", "ttf", "otf", "woff", "woff2", "eot",
    "sqlite", "db",
];

/// Pure English function words — if ALL spoken tokens of a symbol fall in this list,
/// we skip automatic spoken-phrase replacement to avoid mutating ordinary prose.
const FUNCTION_STOPWORDS: &[&str] = &[
    "a", "an", "the", "is", "are", "was", "were", "be", "been", "to", "of", "in", "on", "at",
    "by", "for", "with", "from", "as", "or", "and", "not", "no", "if", "it", "its", "this",
    "that", "these", "those", "up", "out", "off", "all", "any", "has", "have", "had", "can",
    "will", "do", "does", "did", "go", "into", "over", "back", "down", "here", "there", "then",
    "when", "what", "where", "which", "who", "how", "why", "some", "each", "new", "old", "set",
    "get", "one", "two", "my", "your", "our", "we", "you", "he", "she", "they", "them", "their",
    "me", "us", "him", "her",
    "should", "would", "could", "may", "might", "must", "let", "make", "take", "see", "look",
    "use", "try", "also", "just", "only", "more", "most", "very", "well", "first", "last",
    "next", "same", "other",
];

// Lightweight top-level symbol extraction regexes (multiline mode `(?m)`).
static RUST_SYM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?m)^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?(?:(?:default|async|unsafe|const|extern(?:\s+"[^"]*")?)[ \t]+)*(?:fn|struct|enum|trait|type)[ \t]+([A-Za-z_][A-Za-z0-9_]*)\b"#,
    )
    .unwrap()
});

static TS_JS_SYM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?m)^[ \t]*(?:export[ \t]+)?(?:default[ \t]+)?(?:declare[ \t]+)?(?:abstract[ \t]+)?(?:async[ \t]+)?(?:function\*?|class|interface|type|const)[ \t]+([A-Za-z_$][A-Za-z0-9_$]*)\b",
    )
    .unwrap()
});

static PYTHON_SYM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^[ \t]*(?:async[ \t]+)?(?:def|class)[ \t]+([A-Za-z_][A-Za-z0-9_]*)\b").unwrap()
});

static GO_SYM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?m)^[ \t]*(?:func[ \t]+(?:\([^)]*\)[ \t]+)?|type[ \t]+)([A-Za-z_][A-Za-z0-9_]*)\b",
    )
    .unwrap()
});

static CSHARP_SYM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?m)^[ \t]*(?:(?:public|private|protected|internal|static|sealed|abstract|partial|readonly|ref|file)[ \t]+)*(?:class|record(?:[ \t]+(?:struct|class))?|struct|interface)[ \t]+([A-Za-z_][A-Za-z0-9_]*)\b",
    )
    .unwrap()
});

static AT_FILE_SPAN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"@[A-Za-z0-9_./\\-]+\.[A-Za-z0-9]{1,8}").unwrap());

/// Summary statistics for UI badges and diagnostics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VibeIndexStats {
    pub roots_count: usize,
    pub files_count: usize,
    pub symbols_count: usize,
    pub truncated: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct IgnoreRule {
    pattern: String,
    dir_only: bool,
    anchored: bool,
    has_slash: bool,
    pub(crate) negated: bool,
}

impl IgnoreRule {
    pub(crate) fn parse(raw_line: &str) -> Option<Self> {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return None;
        }
        let (negated, rest) = match trimmed.strip_prefix('!') {
            Some(r) => (true, r),
            None => (false, trimmed),
        };
        let dir_only = rest.ends_with('/');
        let mut pat = rest.trim_end_matches('/').to_owned();
        let anchored = pat.starts_with('/');
        if anchored {
            pat = pat.trim_start_matches('/').to_owned();
        }
        if pat.is_empty() {
            return None;
        }
        let has_slash = pat.contains('/');
        Some(Self {
            pattern: pat,
            dir_only,
            anchored,
            has_slash,
            negated,
        })
    }

    pub(crate) fn matches(&self, rel_path: &str, name: &str, is_dir: bool) -> bool {
        if self.dir_only && !is_dir {
            return false;
        }
        let rel_lower = rel_path.to_ascii_lowercase();
        let name_lower = name.to_ascii_lowercase();
        let pat_lower = self.pattern.to_ascii_lowercase();

        if self.anchored || self.has_slash {
            if glob_match(&pat_lower, &rel_lower) {
                return true;
            }
            if let Some(sub) = pat_lower.strip_prefix("**/") {
                if glob_match(sub, &rel_lower) || glob_match(sub, &name_lower) {
                    return true;
                }
                for (idx, ch) in rel_lower.char_indices() {
                    if ch == '/' && glob_match(sub, &rel_lower[idx + 1..]) {
                        return true;
                    }
                }
            }
            false
        } else {
            glob_match(&pat_lower, &name_lower) || glob_match(&pat_lower, &rel_lower)
        }
    }
}

/// Iterative wildcard glob matcher supporting `*`, `**`, and `?` in O(N*M) time.
fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            while pi < p.len() && p[pi] == '*' {
                pi += 1;
            }
            star_pi = Some(pi);
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            star_ti += 1;
            ti = star_ti;
            pi = sp;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub(crate) fn is_skipped_dir_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SKIP_DIRS.iter().any(|&skip| lower == skip)
}

pub(crate) fn is_binary_extension(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    BINARY_EXTENSIONS.contains(&lower.as_str())
}

pub(crate) fn extract_symbols_for_extension(ext: &str, content: &str, out: &mut HashSet<String>) {
    let re: Option<&Regex> = match ext {
        "rs" => Some(&RUST_SYM_RE),
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => Some(&TS_JS_SYM_RE),
        "py" | "pyi" => Some(&PYTHON_SYM_RE),
        "go" => Some(&GO_SYM_RE),
        "cs" => Some(&CSHARP_SYM_RE),
        _ => None,
    };
    let Some(regex) = re else {
        return;
    };
    for caps in regex.captures_iter(content) {
        if let Some(m) = caps.get(1) {
            let ident = m.as_str();
            if ident.len() >= 3 && ident.len() <= 80 {
                out.insert(ident.to_owned());
            }
        }
    }
}

/// Splits a code identifier (`DraftrApp`, `clean_dictation`, `HTTPServer`, `parseJSON`,
/// `fix_counts_v2`) into lowercase word tokens (`["draftr", "app"]`, `["clean", "dictation"]`,
/// `["http", "server"]`, `["parse", "json"]`, `["fix", "counts", "v2"]`).
pub fn split_identifier_words(ident: &str) -> Vec<String> {
    let mut parts = Vec::new();
    for segment in ident.split(['_', '-', '$']) {
        if segment.is_empty() {
            continue;
        }
        let chars: Vec<char> = segment.chars().collect();
        let mut cur = String::new();
        for i in 0..chars.len() {
            let c = chars[i];
            if i > 0 {
                let prev = chars[i - 1];
                let next_is_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
                let boundary = (prev.is_lowercase() && c.is_uppercase())
                    || (prev.is_uppercase() && c.is_uppercase() && next_is_lower)
                    || (prev.is_ascii_digit() && c.is_alphabetic());
                if boundary && !cur.is_empty() {
                    parts.push(cur.to_ascii_lowercase());
                    cur.clear();
                }
            }
            cur.push(c);
        }
        if !cur.is_empty() {
            parts.push(cur.to_ascii_lowercase());
        }
    }
    parts
}

pub(crate) fn is_all_function_stopwords(words: &[String]) -> bool {
    !words.is_empty()
        && words
            .iter()
            .all(|w| FUNCTION_STOPWORDS.contains(&w.as_str()))
}

/// Validates a user-entered Vibe Coding workspace root before saving or scanning.
/// Blocks UNC shares, raw device namespaces, reserved DOS device names, and root symlinks/reparse points.
pub fn validate_vibe_root(raw: &str) -> Result<String, String> {
    let clean = raw.trim();
    if clean.is_empty() {
        return Err("Enter a workspace folder path.".into());
    }
    if crate::project_context::is_disallowed_network_or_device_path(clean)
        || crate::project_context::path_has_reserved_device_segment(clean)
    {
        return Err("Network shares and device paths cannot be indexed locally.".into());
    }
    let path = Path::new(clean);
    let meta = fs::symlink_metadata(path)
        .map_err(|_| "That workspace folder could not be found.".to_string())?;
    if crate::project_context::is_reparse_or_symlink(&meta) {
        return Err("Symlinked or junctioned folders cannot be indexed as workspace roots.".into());
    }
    if !meta.is_dir() {
        return Err("Choose a folder path, not a file.".into());
    }
    let canon = fs::canonicalize(path)
        .map_err(|_| "Could not resolve that workspace folder.".to_string())?;
    let display = crate::project_context::normalize_display_path(&canon);
    if crate::project_context::is_disallowed_network_or_device_path(&display)
        || crate::project_context::path_has_reserved_device_segment(&display)
    {
        return Err("Network shares and device paths cannot be indexed locally.".into());
    }
    Ok(display)
}

pub(crate) fn read_source_bounded(path: &Path, max_bytes: u64) -> Option<String> {
    if crate::project_context::path_has_reserved_device_segment(&path.to_string_lossy()) {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let limit = max_bytes.min(MAX_SOURCE_FILE_BYTES) as usize;
    let mut buf = Vec::with_capacity(limit.min(8192));
    file.by_ref().take(limit as u64).read_to_end(&mut buf).ok()?;
    // Reject binary files containing NUL bytes in the sampled prefix.
    let probe_len = buf.len().min(512);
    if buf[..probe_len].contains(&0) {
        return None;
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// Bounded in-memory index of workspace relative file paths and top-level symbols.
#[derive(Clone, Debug, Default)]
pub struct WorkspaceCodeIndex {
    roots_count: usize,
    truncated: bool,
    /// Relative paths with forward slashes (e.g. `"src/cleanup.rs"`, `"Cargo.toml"`).
    files: Vec<String>,
    /// Unique top-level identifiers extracted from indexed source files.
    symbols: Vec<String>,
    /// Known lowercase file extensions present in the index.
    extensions: HashSet<String>,
    /// Exact lowercase basename (`"cleanup.rs"`) -> matching relative paths.
    by_basename: HashMap<String, Vec<String>>,
    /// Normalized spoken file key (`"vibe code.rs"`, `"src/cleanup.rs"`) -> matching relative paths.
    by_spoken_file: HashMap<String, Vec<String>>,
    /// Spoken phrase (e.g. `"draftr app"`, `"clean dictation"`, `"fix counts"`) -> canonical symbol
    /// (`Some(sym)` when uniquely matched; `None` when ambiguous across 2+ distinct symbols).
    symbol_phrases: HashMap<String, Option<String>>,
    /// Compact lowercase identifier (`"draftrapp"`, `"clean_dictation"`) -> canonical symbol
    /// (`Some(sym)` when uniquely matched; `None` when ambiguous).
    symbol_compact: HashMap<String, Option<String>>,
    /// Maximum token count across all unique multi-word spoken symbol phrases (capped at 6).
    max_symbol_words: usize,
}

impl WorkspaceCodeIndex {
    /// Builds a bounded index across `roots` using the default limits (`10,000` files, `64 KiB`/file).
    pub fn build(roots: &[PathBuf]) -> Self {
        Self::build_with_limits(roots, MAX_INDEXED_FILES, MAX_SOURCE_FILE_BYTES)
    }

    /// Convenience builder accepting string directory paths from `Settings.vibe_coding_roots`.
    pub fn build_from_strings(roots: &[String]) -> Self {
        let paths: Vec<PathBuf> = roots
            .iter()
            .map(|r| r.trim())
            .filter(|r| !r.is_empty())
            .map(PathBuf::from)
            .collect();
        Self::build(&paths)
    }

    /// Builds an index with explicit file-count and per-file byte limits (useful for tests).
    pub fn build_with_limits(roots: &[PathBuf], max_files: usize, max_file_bytes: u64) -> Self {
        let mut files = Vec::new();
        let mut seen_files = HashSet::new();
        let mut symbols_set = HashSet::new();
        let mut truncated = false;
        let mut valid_roots = 0usize;
        let cap = max_files.min(MAX_INDEXED_FILES);
        let byte_cap = max_file_bytes.min(MAX_SOURCE_FILE_BYTES);

        for root in roots {
            let root_str = root.to_string_lossy();
            if crate::project_context::is_disallowed_network_or_device_path(&root_str)
                || crate::project_context::path_has_reserved_device_segment(&root_str)
            {
                continue;
            }
            let Ok(root_meta) = fs::symlink_metadata(root) else {
                continue;
            };
            if crate::project_context::is_reparse_or_symlink(&root_meta) || !root_meta.is_dir() {
                continue;
            }
            let Ok(canon_root) = fs::canonicalize(root) else {
                continue;
            };
            let display_root = crate::project_context::normalize_display_path(&canon_root);
            if crate::project_context::is_disallowed_network_or_device_path(&display_root)
                || crate::project_context::path_has_reserved_device_segment(&display_root)
            {
                continue;
            }
            valid_roots += 1;
            type RuleGroup = Rc<(String, Vec<IgnoreRule>)>;
            let mut visited_dirs: HashSet<PathBuf> = HashSet::new();
            visited_dirs.insert(canon_root.clone());
            let mut stack: Vec<(PathBuf, String, usize, Vec<RuleGroup>)> =
                vec![(canon_root.clone(), String::new(), 0, Vec::new())];

            while let Some((dir, rel_prefix, depth, mut active_rules)) = stack.pop() {
                if files.len() >= cap {
                    truncated = true;
                    break;
                }
                if depth > MAX_WALK_DEPTH {
                    continue;
                }
                let dir_rules =
                    crate::project_context::load_gitignore_rules_confined(&dir, &canon_root);
                if !dir_rules.is_empty() {
                    active_rules.push(Rc::new((rel_prefix.clone(), dir_rules)));
                }
                let Ok(entries) = fs::read_dir(&dir) else {
                    continue;
                };
                let mut children: Vec<fs::DirEntry> = entries
                    .flatten()
                    .take(MAX_INDEXED_FILES + 512)
                    .collect();
                children.sort_by_key(|e| e.file_name());

                for entry in children {
                    if files.len() >= cap {
                        truncated = true;
                        break;
                    }
                    let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                        continue;
                    };
                    if crate::project_context::is_reparse_or_symlink(&meta) {
                        continue;
                    }
                    let name_os = entry.file_name();
                    let name = name_os.to_string_lossy();
                    if crate::project_context::is_reserved_windows_device_name(&name) {
                        continue;
                    }
                    let rel_path = if rel_prefix.is_empty() {
                        name.to_string()
                    } else {
                        format!("{rel_prefix}/{name}")
                    };
                    if crate::project_context::is_sensitive_path(&rel_path, &name) {
                        continue;
                    }

                    if meta.is_dir() {
                        if is_skipped_dir_name(&name)
                            || crate::project_context::matches_scoped_gitignore(
                                &active_rules,
                                &rel_path,
                                &name,
                                true,
                            )
                        {
                            continue;
                        }
                        let Ok(canon_dir) = fs::canonicalize(entry.path()) else {
                            continue;
                        };
                        if !canon_dir.starts_with(&canon_root) || !visited_dirs.insert(canon_dir.clone()) {
                            continue;
                        }
                        stack.push((canon_dir, rel_path, depth + 1, active_rules.clone()));
                    } else if meta.is_file() {
                        if crate::project_context::matches_scoped_gitignore(
                            &active_rules,
                            &rel_path,
                            &name,
                            false,
                        ) {
                            continue;
                        }
                        let ext = entry
                            .path()
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.to_ascii_lowercase())
                            .unwrap_or_default();
                        if !ext.is_empty() && is_binary_extension(&ext) {
                            continue;
                        }
                        if seen_files.insert(rel_path.clone()) {
                            files.push(rel_path);
                        }
                        if matches!(
                            ext.as_str(),
                            "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "pyi" | "go" | "cs"
                        ) {
                            if let Some(content) = read_source_bounded(&entry.path(), byte_cap) {
                                extract_symbols_for_extension(&ext, &content, &mut symbols_set);
                            }
                        }
                    }
                }
            }
            if files.len() >= cap {
                truncated = true;
                break;
            }
        }

        files.sort();
        let mut symbols: Vec<String> = symbols_set.into_iter().collect();
        symbols.sort();

        Self::from_parts(valid_roots, truncated, files, symbols)
    }

    /// Constructs an index directly from explicit relative paths and symbol lists (ideal for unit tests).
    #[cfg(test)]
    pub fn from_entries(files: Vec<String>, symbols: Vec<String>) -> Self {
        let mut norm_files: Vec<String> = files
            .into_iter()
            .map(|f| f.replace('\\', "/").trim_start_matches("./").to_owned())
            .filter(|f| !f.is_empty())
            .collect();
        norm_files.sort();
        norm_files.dedup();
        let mut norm_syms: Vec<String> = symbols
            .into_iter()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect();
        norm_syms.sort();
        norm_syms.dedup();
        Self::from_parts(1, false, norm_files, norm_syms)
    }

    fn from_parts(
        roots_count: usize,
        truncated: bool,
        files: Vec<String>,
        symbols: Vec<String>,
    ) -> Self {
        let mut extensions = HashSet::new();
        let mut by_basename: HashMap<String, Vec<String>> = HashMap::new();
        let mut by_spoken_file: HashMap<String, Vec<String>> = HashMap::new();

        for rel in &files {
            let lower_rel = rel.to_ascii_lowercase();
            let base = lower_rel.rsplit('/').next().unwrap_or(&lower_rel);
            by_basename
                .entry(base.to_owned())
                .or_default()
                .push(rel.clone());

            if let Some((stem, ext)) = base.rsplit_once('.') {
                if !ext.is_empty() {
                    extensions.insert(ext.to_owned());
                    let spoken_stem = stem.replace(['_', '-'], " ");
                    let spoken_base = format!("{spoken_stem}.{ext}");
                    by_spoken_file
                        .entry(spoken_base)
                        .or_default()
                        .push(rel.clone());
                }
            }
            by_spoken_file
                .entry(lower_rel.clone())
                .or_default()
                .push(rel.clone());

            // Also index trailing 2-segment suffix (`"a/mod.rs"`, `"src/cleanup.rs"`)
            let segs: Vec<&str> = lower_rel.split('/').collect();
            if segs.len() >= 2 {
                let tail2 = format!("{}/{}", segs[segs.len() - 2], segs[segs.len() - 1]);
                if tail2 != lower_rel {
                    by_spoken_file.entry(tail2).or_default().push(rel.clone());
                }
            }
        }

        // Deduplicate path vectors in lookup maps.
        for v in by_basename.values_mut() {
            v.sort();
            v.dedup();
        }
        for v in by_spoken_file.values_mut() {
            v.sort();
            v.dedup();
        }

        let mut symbol_phrases: HashMap<String, Option<String>> = HashMap::new();
        let mut symbol_compact: HashMap<String, Option<String>> = HashMap::new();
        let mut max_symbol_words = 0usize;

        let insert_unique = |map: &mut HashMap<String, Option<String>>, key: String, sym: &str| {
            map.entry(key)
                .and_modify(|slot| {
                    if slot.as_deref() != Some(sym) {
                        *slot = None;
                    }
                })
                .or_insert_with(|| Some(sym.to_owned()));
        };

        for sym in &symbols {
            let parts = split_identifier_words(sym);
            // Only index multi-part identifiers (camelCase, PascalCase, snake_case) to prevent
            // mutating ordinary single English words like "run", "build", "load", "data".
            if parts.len() < 2 || parts.len() > 6 {
                continue;
            }
            if is_all_function_stopwords(&parts) {
                continue;
            }
            let phrase = parts.join(" ");
            if phrase.len() < 4 {
                continue;
            }
            max_symbol_words = max_symbol_words.max(parts.len());
            insert_unique(&mut symbol_phrases, phrase, sym);

            let compact = parts.concat();
            if compact.len() >= 4 {
                insert_unique(&mut symbol_compact, compact, sym);
            }
            let lower_exact = sym.to_ascii_lowercase();
            insert_unique(&mut symbol_compact, lower_exact, sym);
        }

        Self {
            roots_count,
            truncated,
            files,
            symbols,
            extensions,
            by_basename,
            by_spoken_file,
            symbol_phrases,
            symbol_compact,
            max_symbol_words,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.symbols.is_empty()
    }

    #[cfg(test)]
    pub fn files(&self) -> &[String] {
        &self.files
    }

    #[cfg(test)]
    pub fn symbols(&self) -> &[String] {
        &self.symbols
    }

    pub fn stats(&self) -> VibeIndexStats {
        VibeIndexStats {
            roots_count: self.roots_count,
            files_count: self.files.len(),
            symbols_count: self.symbols.len(),
            truncated: self.truncated,
        }
    }

    /// Resolves a spoken file specification (`name_part`, `ext`) to a unique relative path in the index.
    fn resolve_unique_file(&self, raw_name: &str, raw_ext: &str) -> Option<&str> {
        let ext = raw_ext.trim().to_ascii_lowercase();
        if ext.is_empty() || !self.extensions.contains(&ext) {
            return None;
        }

        // Normalize spoken separators: "src slash main" -> "src/main", "vibe underscore code" -> "vibe_code".
        let normalized_tokens = normalize_spoken_path_stem(raw_name);
        if normalized_tokens.is_empty() {
            return None;
        }

        // Candidate forms to try in order of specificity:
        let mut candidates = Vec::with_capacity(4);
        let direct = format!("{normalized_tokens}.{ext}");
        candidates.push(direct.clone());
        if normalized_tokens.contains(' ') {
            candidates.push(format!("{}.{ext}", normalized_tokens.replace(' ', "_")));
            candidates.push(format!("{}.{ext}", normalized_tokens.replace(' ', "-")));
            candidates.push(format!("{}.{ext}", normalized_tokens.replace(' ', "")));
        }

        for cand in &candidates {
            if let Some(paths) = self.by_basename.get(cand) {
                if paths.len() == 1 {
                    return Some(paths[0].as_str());
                }
            }
            if let Some(paths) = self.by_spoken_file.get(cand) {
                if paths.len() == 1 {
                    return Some(paths[0].as_str());
                }
            }
        }
        None
    }
}

fn normalize_spoken_path_stem(raw: &str) -> String {
    let lowered = raw.trim().replace('\\', "/").to_ascii_lowercase();
    let mut out = String::with_capacity(lowered.len());
    let mut need_space = false;
    for w in lowered.split_whitespace() {
        match w {
            "slash" => {
                if !out.ends_with('/') {
                    out.push('/');
                }
                need_space = false;
            }
            "underscore" => {
                if !out.ends_with('_') {
                    out.push('_');
                }
                need_space = false;
            }
            "dash" | "hyphen" => {
                if !out.ends_with('-') {
                    out.push('-');
                }
                need_space = false;
            }
            _ => {
                if need_space && !out.ends_with(['/', '_', '-']) {
                    out.push(' ');
                }
                out.push_str(w);
                need_space = true;
            }
        }
    }
    out.trim_matches('/').to_owned()
}

fn protected_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = crate::formatting::collect_code_url_email_ranges(text);
    for m in AT_FILE_SPAN_RE.find_iter(text) {
        ranges.push((m.start(), m.end()));
    }
    ranges.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    ranges
}

fn is_protected_vibe_span(text: &str, ranges: &[(usize, usize)], start: usize, end: usize) -> bool {
    overlaps_any(ranges, start, end)
        || crate::formatting::is_inside_quotes_or_backticks(text, start, end)
}

fn overlaps_any(ranges: &[(usize, usize)], start: usize, end: usize) -> bool {
    ranges.iter().any(|&(rs, re)| start < re && end > rs)
}

#[derive(Clone, Debug)]
struct WordToken {
    start: usize,
    end: usize,
    lower: String,
    raw: String,
}

fn tokenize_for_symbols(text: &str) -> Vec<WordToken> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        let ch = text[i..].chars().next().unwrap();
        if ch.is_alphanumeric() || ch == '_' {
            let start = i;
            i += ch.len_utf8();
            while i < bytes.len() {
                let c = text[i..].chars().next().unwrap();
                if c.is_alphanumeric() || c == '_' {
                    i += c.len_utf8();
                } else {
                    break;
                }
            }
            let raw = text[start..i].to_owned();
            let lower = raw.to_ascii_lowercase();
            out.push(WordToken {
                start,
                end: i,
                lower,
                raw,
            });
        } else {
            i += ch.len_utf8();
        }
    }
    out
}

fn is_whitespace_or_hyphen_gap(gap: &str) -> bool {
    !gap.is_empty()
        && !gap.contains(['\n', '\r'])
        && gap.chars().all(|c| c == ' ' || c == '\t' || c == '-')
}

#[derive(Clone, Debug)]
struct FileScanToken {
    start: usize,
    end: usize,
    raw: String,
    lower: String,
}

fn tokenize_for_files(text: &str) -> Vec<FileScanToken> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        let ch = text[i..].chars().next().unwrap();
        if ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/' | '\\' | '.') {
            let start = i;
            i += ch.len_utf8();
            while i < bytes.len() {
                let c = text[i..].chars().next().unwrap();
                if c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '\\' | '.') {
                    i += c.len_utf8();
                } else {
                    break;
                }
            }
            // Trim trailing sentence punctuation (e.g. `rs.` -> `rs`, `main.rs.` -> `main.rs`).
            let mut end = i;
            while end > start {
                let last = text[start..end].chars().next_back().unwrap();
                if last == '.' || last == '-' {
                    end -= last.len_utf8();
                } else {
                    break;
                }
            }
            if end > start {
                let raw = text[start..end].to_owned();
                let lower = raw.to_ascii_lowercase();
                out.push(FileScanToken {
                    start,
                    end,
                    raw,
                    lower,
                });
            }
        } else {
            i += ch.len_utf8();
        }
    }
    out
}

fn is_inline_spaces(gap: &str) -> bool {
    !gap.is_empty() && gap.chars().all(|c| c == ' ' || c == '\t')
}

/// Applies deterministic Vibe Coding post-passes using `index` (0 MB VRAM, <2 ms):
/// 1. Spoken file references (`"at main dot rs"`, `"at cleanup dot rs"`, `"file storage dot rs"`)
///    → `@src/main.rs`, `@src/cleanup.rs`, `@src/storage.rs` when uniquely matched in `index`.
/// 2. Spoken multi-word or lowercase symbol names (`"draftr app"`, `"clean dictation"`,
///    `"fix counts"`) → exact `DraftrApp` / `clean_dictation` / `FixCounts` casing when uniquely
///    matched in `index`.
///
/// Returns `(rewritten_text, replacement_count)`.
pub fn apply_vibe_coding(text: &str, index: &WorkspaceCodeIndex) -> (String, u32) {
    if text.is_empty() || text.len() > 2_000_000 || index.is_empty() {
        return (text.to_owned(), 0);
    }

    let mut total_replacements = 0u32;

    // Pass 1: Spoken file references ("at main dot rs" / "file storage dot rs" / "at main.rs" -> "@src/main.rs").
    let mut after_files = String::with_capacity(text.len() + 16);
    let mut file_protected = protected_ranges(text);
    let file_tokens = tokenize_for_files(text);
    let mut cursor = 0usize;
    let mut fi = 0usize;

    while fi < file_tokens.len() {
        let trigger = &file_tokens[fi];
        if (trigger.lower != "at" && trigger.lower != "file")
            || trigger.start < cursor
            || is_protected_vibe_span(text, &file_protected, trigger.start, trigger.end)
            || text[..trigger.start]
                .chars()
                .next_back()
                .is_some_and(|c| matches!(c, '@' | '/' | '\\'))
        {
            fi += 1;
            continue;
        }

        let mut resolved: Option<(usize, usize, &str)> = None;
        let max_look = (fi + 8).min(file_tokens.len());

        // Scan consecutive inline-space-separated tokens after "at"/"file" for either:
        //   (a) "<stem tokens> dot <ext>"
        //   (b) "<stem tokens>.<ext>" (ASR already emitted a literal dot)
        for j in (fi + 1)..max_look {
            if !is_inline_spaces(&text[file_tokens[j - 1].end..file_tokens[j].start]) {
                break;
            }
            let tok = &file_tokens[j];
            if is_protected_vibe_span(text, &file_protected, trigger.start, tok.end) {
                break;
            }
            // Stop scanning across a nested trigger keyword if we already collected stem words.
            if j > fi + 1 && (tok.lower == "at" || tok.lower == "file") {
                break;
            }

            // Case (a): "... dot <ext>"
            if tok.lower == "dot" && j > fi + 1 && j + 1 < file_tokens.len() {
                let ext_tok = &file_tokens[j + 1];
                if is_inline_spaces(&text[tok.end..ext_tok.start])
                    && !is_protected_vibe_span(text, &file_protected, trigger.start, ext_tok.end)
                {
                    let stem_str = file_tokens[fi + 1..j]
                        .iter()
                        .map(|t| t.raw.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    if let Some(path) = index.resolve_unique_file(&stem_str, &ext_tok.raw) {
                        resolved = Some((j + 2, ext_tok.end, path));
                        break;
                    }
                }
            }

            // Case (b): literal dot inside token (e.g. "main.rs", "src/storage.rs", "vibe code.rs")
            if let Some((before_dot, after_dot)) = tok.raw.rsplit_once('.') {
                if !before_dot.is_empty() && !after_dot.is_empty() {
                    let mut stem_parts: Vec<&str> = file_tokens[fi + 1..j]
                        .iter()
                        .map(|t| t.raw.as_str())
                        .collect();
                    stem_parts.push(before_dot);
                    let stem_str = stem_parts.join(" ");
                    if let Some(path) = index.resolve_unique_file(&stem_str, after_dot) {
                        resolved = Some((j + 1, tok.end, path));
                        break;
                    }
                }
            }
        }

        if let Some((next_fi, span_end, path)) = resolved {
            after_files.push_str(&text[cursor..trigger.start]);
            after_files.push('@');
            after_files.push_str(path);
            cursor = span_end;
            total_replacements = total_replacements.saturating_add(1);
            fi = next_fi;
        } else {
            fi += 1;
        }
    }
    after_files.push_str(&text[cursor..]);

    // Pass 2: Unique spoken symbol casing ("draftr app" -> "DraftrApp", "clean dictation" -> "clean_dictation").
    if index.max_symbol_words == 0 && index.symbol_compact.is_empty() {
        return (after_files, total_replacements);
    }

    file_protected = protected_ranges(&after_files);
    let tokens = tokenize_for_symbols(&after_files);
    if tokens.is_empty() {
        return (after_files, total_replacements);
    }

    let mut out = String::with_capacity(after_files.len() + 16);
    let mut byte_cursor = 0usize;
    let mut ti = 0usize;

    while ti < tokens.len() {
        let tok_start = tokens[ti].start;
        // Skip tokens inside protected spans (`@path`, backticks, URLs, emails) or after `/` or `@`.
        let preceded_by_path = after_files[..tok_start]
            .chars()
            .next_back()
            .is_some_and(|c| matches!(c, '@' | '/' | '\\' | '.'));
        if preceded_by_path
            || is_protected_vibe_span(&after_files, &file_protected, tok_start, tokens[ti].end)
        {
            ti += 1;
            continue;
        }

        // Try longest multi-word spoken phrase match first (up to `max_symbol_words`).
        let mut matched: Option<(usize, usize, &str)> = None;
        let max_n = index.max_symbol_words.min(tokens.len() - ti);
        for n in (2..=max_n).rev() {
            let span_end = tokens[ti + n - 1].end;
            if is_protected_vibe_span(&after_files, &file_protected, tok_start, span_end) {
                continue;
            }
            let contiguous = (0..n - 1).all(|k| {
                is_whitespace_or_hyphen_gap(&after_files[tokens[ti + k].end..tokens[ti + k + 1].start])
            });
            if !contiguous {
                continue;
            }
            let phrase: String = tokens[ti..ti + n]
                .iter()
                .map(|t| t.lower.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if let Some(Some(sym)) = index.symbol_phrases.get(&phrase) {
                let raw_span = &after_files[tok_start..span_end];
                if raw_span != sym.as_str() {
                    matched = Some((n, span_end, sym.as_str()));
                } else {
                    // Already exact; skip past this phrase without counting as a fix.
                    ti += n;
                    matched = None;
                }
                break;
            }
        }

        // Fall back to single-token compact/snake match (e.g. "draftrapp" -> "DraftrApp",
        // "Clean_Dictation" -> "clean_dictation").
        if matched.is_none() && ti < tokens.len() {
            let tok = &tokens[ti];
            if let Some(Some(sym)) = index.symbol_compact.get(&tok.lower) {
                if tok.raw != *sym {
                    matched = Some((1, tok.end, sym.as_str()));
                }
            }
        }

        if let Some((consumed, span_end, sym)) = matched {
            out.push_str(&after_files[byte_cursor..tok_start]);
            out.push_str(sym);
            byte_cursor = span_end;
            total_replacements = total_replacements.saturating_add(1);
            ti += consumed;
        } else {
            ti += 1;
        }
    }
    out.push_str(&after_files[byte_cursor..]);

    (out, total_replacements)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn fresh_temp_dir(label: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "draftr-vibe-test-{}-{}-{n}",
            label,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn resolves_spoken_file_mentions_and_skips_ambiguous_basenames() {
        let index = WorkspaceCodeIndex::from_entries(
            vec![
                "src/main.rs".into(),
                "src/cleanup.rs".into(),
                "src/storage.rs".into(),
                "src/vibe_code.rs".into(),
                "Cargo.toml".into(),
                "src/a/mod.rs".into(),
                "src/b/mod.rs".into(),
            ],
            Vec::new(),
        );

        let (out1, c1) = apply_vibe_coding("Check at main dot rs and file storage dot rs.", &index);
        assert_eq!(out1, "Check @src/main.rs and @src/storage.rs.");
        assert_eq!(c1, 2);

        let (out2, c2) = apply_vibe_coding("Open at cleanup dot rs and at cargo dot toml", &index);
        assert_eq!(out2, "Open @src/cleanup.rs and @Cargo.toml");
        assert_eq!(c2, 2);

        // Spoken multi-word filename with underscore
        let (out3, c3) = apply_vibe_coding("Inspect at vibe code dot rs please", &index);
        assert_eq!(out3, "Inspect @src/vibe_code.rs please");
        assert_eq!(c3, 1);

        // Ambiguous basename ("mod.rs") stays untouched unless qualified with parent directory
        let (ambig, c_ambig) = apply_vibe_coding("Check at mod dot rs", &index);
        assert_eq!(ambig, "Check at mod dot rs");
        assert_eq!(c_ambig, 0);

        let (qual, c_qual) = apply_vibe_coding("Check at a slash mod dot rs", &index);
        assert_eq!(qual, "Check @src/a/mod.rs");
        assert_eq!(c_qual, 1);

        // Nested "at" before "file" still resolves the inner file mention cleanly
        let (nested, c_nested) =
            apply_vibe_coding("Look at the file storage dot rs and check at main.rs.", &index);
        assert_eq!(nested, "Look at the @src/storage.rs and check @src/main.rs.");
        assert_eq!(c_nested, 2);

        // Already-formatted @path or code span is not double-prefixed
        let (already, c_already) =
            apply_vibe_coding("Already @src/main.rs and `at cleanup dot rs`", &index);
        assert_eq!(already, "Already @src/main.rs and `at cleanup dot rs`");
        assert_eq!(c_already, 0);
    }

    #[test]
    fn matches_camelcase_pascalcase_and_snakecase_symbols_uniquely() {
        let index = WorkspaceCodeIndex::from_entries(
            vec!["src/engine.rs".into()],
            vec![
                "DraftrApp".into(),
                "clean_dictation".into(),
                "clean_dictation_with_tone".into(),
                "FixCounts".into(),
                "WorkspaceCodeIndex".into(),
                // Ambiguous pair: both map to "foo bar"
                "FooBar".into(),
                "foo_bar".into(),
                // Stopword-only symbol should not mutate normal prose
                "is_in".into(),
                // Single-word symbol should not mutate ordinary English
                "build".into(),
            ],
        );

        let (out, count) = apply_vibe_coding(
            "In draftr app call clean dictation and update fix counts.",
            &index,
        );
        assert_eq!(out, "In DraftrApp call clean_dictation and update FixCounts.");
        assert_eq!(count, 3);

        // Longest-match-first prefers `clean_dictation_with_tone` over `clean_dictation`
        let (longest, c_long) = apply_vibe_coding("Use clean dictation with tone here", &index);
        assert_eq!(longest, "Use clean_dictation_with_tone here");
        assert_eq!(c_long, 1);

        // Compact single-token match & wrong-case snake_case match
        let (compact, c_comp) = apply_vibe_coding("Check draftrapp and Clean_Dictation", &index);
        assert_eq!(compact, "Check DraftrApp and clean_dictation");
        assert_eq!(c_comp, 2);

        // Ambiguous symbol ("foo bar"), stopword symbol ("is in"), and single-word ("build") stay untouched
        let (safe, c_safe) = apply_vibe_coding("Check foo bar is in the build", &index);
        assert_eq!(safe, "Check foo bar is in the build");
        assert_eq!(c_safe, 0);
    }

    #[test]
    fn workspace_scanner_extracts_multilang_symbols_skips_ignored_dirs_and_respects_cap() {
        let root = fresh_temp_dir("scan");

        // .gitignore rules
        fs::write(root.join(".gitignore"), "generated/\n*.gen.rs\nsecret.txt\n").unwrap();

        // Source files across Rust, TS, Python, Go, C#
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(
            root.join("src/cleanup.rs"),
            "pub struct FixCounts {}\npub async fn clean_dictation() {}\ntrait ToneMatcher {}\n",
        )
        .unwrap();
        fs::write(
            root.join("src/client.ts"),
            "export interface AudioStreamConfig {}\nexport async function fetchTranscript() {}\nconst defaultRetryCount = 3;\n",
        )
        .unwrap();
        fs::write(
            root.join("src/worker.py"),
            "class SpeechWorker:\n    pass\nasync def process_audio():\n    pass\n",
        )
        .unwrap();
        fs::write(
            root.join("src/server.go"),
            "type IndexCache struct{}\nfunc (s *IndexCache) RebuildIndex() {}\n",
        )
        .unwrap();
        fs::write(
            root.join("src/App.cs"),
            "public sealed record DeliveryReceipt();\npublic class HotkeyRouter {}\n",
        )
        .unwrap();

        // Ignored / skipped directories and binary / gitignored files
        fs::create_dir_all(root.join("target/debug")).unwrap();
        fs::write(root.join("target/debug/ignored.rs"), "pub fn target_only_fn() {}").unwrap();

        fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        fs::write(root.join("node_modules/pkg/index.js"), "function node_mod_fn() {}").unwrap();

        fs::create_dir_all(root.join(".git/hooks")).unwrap();
        fs::write(root.join(".git/hooks/pre-commit.py"), "def git_hook_fn(): pass").unwrap();

        fs::create_dir_all(root.join("generated")).unwrap();
        fs::write(root.join("generated/auto.rs"), "pub fn generated_dir_fn() {}").unwrap();

        fs::write(root.join("src/skip.gen.rs"), "pub fn gitignored_glob_fn() {}").unwrap();
        fs::write(root.join("secret.txt"), "top secret").unwrap();
        fs::write(root.join("src/logo.png"), [0x89, b'P', b'N', b'G', 0, 0]).unwrap();

        let idx = WorkspaceCodeIndex::build(std::slice::from_ref(&root));

        // Indexed files include real sources and exclude skipped/ignored/binary files
        assert!(idx.files().iter().any(|f| f == "src/cleanup.rs"));
        assert!(idx.files().iter().any(|f| f == "src/client.ts"));
        assert!(idx.files().iter().any(|f| f == "src/worker.py"));
        assert!(idx.files().iter().any(|f| f == "src/server.go"));
        assert!(idx.files().iter().any(|f| f == "src/App.cs"));

        assert!(!idx.files().iter().any(|f| f.contains("target/")));
        assert!(!idx.files().iter().any(|f| f.contains("node_modules/")));
        assert!(!idx.files().iter().any(|f| f.contains(".git/")));
        assert!(!idx.files().iter().any(|f| f.contains("generated/")));
        assert!(!idx.files().iter().any(|f| f.ends_with(".gen.rs")));
        assert!(!idx.files().iter().any(|f| f == "secret.txt"));
        assert!(!idx.files().iter().any(|f| f.ends_with(".png")));

        // Extracted symbols across all 5 languages
        for expected in [
            "FixCounts",
            "clean_dictation",
            "ToneMatcher",
            "AudioStreamConfig",
            "fetchTranscript",
            "defaultRetryCount",
            "SpeechWorker",
            "process_audio",
            "IndexCache",
            "RebuildIndex",
            "DeliveryReceipt",
            "HotkeyRouter",
        ] {
            assert!(
                idx.symbols().iter().any(|s| s == expected),
                "missing extracted symbol {expected}; got {:?}",
                idx.symbols()
            );
        }
        assert!(!idx.symbols().iter().any(|s| s == "target_only_fn"));
        assert!(!idx.symbols().iter().any(|s| s == "node_mod_fn"));
        assert!(!idx.symbols().iter().any(|s| s == "generated_dir_fn"));
        assert!(!idx.symbols().iter().any(|s| s == "gitignored_glob_fn"));

        // End-to-end spoken postpass on scanned workspace
        let (rewritten, count) = apply_vibe_coding(
            "Open at cleanup dot rs and check fix counts plus fetch transcript.",
            &idx,
        );
        assert_eq!(
            rewritten,
            "Open @src/cleanup.rs and check FixCounts plus fetchTranscript."
        );
        assert_eq!(count, 3);

        // Max-file cap test
        let capped = WorkspaceCodeIndex::build_with_limits(std::slice::from_ref(&root), 2, 64 * 1024);
        assert_eq!(capped.files().len(), 2);
        assert!(capped.stats().truncated);

        // Coding app context check
        assert!(crate::cleanup::is_coding_app_context("Cursor.exe"));
        assert!(crate::cleanup::is_coding_app_context("Code.exe"));
        assert!(crate::cleanup::is_coding_app_context("WindowsTerminal.exe"));
        assert!(crate::cleanup::is_coding_app_context("Antigravity"));
        assert!(!crate::cleanup::is_coding_app_context("Slack.exe"));
        assert!(!crate::cleanup::is_coding_app_context("OUTLOOK.EXE"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn validate_vibe_root_and_scan_block_unc_device_dos_and_sensitive_files() {
        for bad in [
            "",
            "   ",
            r"\\attacker\share\repo",
            "//attacker/share/repo",
            r"\/attacker\share\repo",
            r"/\attacker/share/repo",
            r"\\?\UNC\attacker\share\repo",
            r"\\.\PhysicalDrive0",
            "CON",
            r"C:\repo\NUL",
        ] {
            assert!(
                validate_vibe_root(bad).is_err(),
                "expected validate_vibe_root to reject {bad:?}"
            );
        }

        let root = std::env::temp_dir().join(format!("draftr-f12-s1-vibe-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/lib.rs"), "pub fn safe_vibe_symbol() {}\n").unwrap();
        fs::write(root.join(".env"), "API_KEY=secret_should_not_index\n").unwrap();

        let ok_root = validate_vibe_root(&root.to_string_lossy())
            .expect("normal local Windows folder must pass canonicalized validation");
        let idx = WorkspaceCodeIndex::build_from_strings(&[
            r"\\attacker\share\evil".into(),
            ok_root,
        ]);
        assert_eq!(idx.stats().roots_count, 1);
        assert!(idx.files().iter().any(|f| f == "src/lib.rs"));
        assert!(!idx.files().iter().any(|f| f.ends_with(".env")));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn f13_slice1_vibe_nested_gitignore_negation_and_quote_protection() {
        let root = fresh_temp_dir("f13_nested_gi");
        fs::create_dir_all(root.join("pkg")).unwrap();
        fs::create_dir_all(root.join("_refs/sub")).unwrap();
        fs::write(root.join(".gitignore"), "*.tmp.rs\n!keep.tmp.rs\n").unwrap();
        fs::write(root.join("pkg/.gitignore"), "local_ignored.rs\n").unwrap();
        fs::write(root.join("skip.tmp.rs"), "pub fn skipped_tmp_fn() {}\n").unwrap();
        fs::write(root.join("keep.tmp.rs"), "pub fn kept_negated_fn() {}\n").unwrap();
        fs::write(root.join("pkg/local_ignored.rs"), "pub fn nested_ignored_fn() {}\n").unwrap();
        fs::write(root.join("pkg/visible.rs"), "pub fn visible_pkg_fn() {}\n").unwrap();
        fs::write(root.join("_refs/sub/ref.rs"), "pub fn refs_only_fn() {}\n").unwrap();

        let idx = WorkspaceCodeIndex::build(std::slice::from_ref(&root));
        assert!(!idx.files().iter().any(|f| f == "skip.tmp.rs"));
        assert!(idx.files().iter().any(|f| f == "keep.tmp.rs"), "negated !keep.tmp.rs should be indexed");
        assert!(!idx.files().iter().any(|f| f == "pkg/local_ignored.rs"), "nested pkg/.gitignore must be respected");
        assert!(idx.files().iter().any(|f| f == "pkg/visible.rs"));
        assert!(!idx.files().iter().any(|f| f.starts_with("_refs/")), "_refs dir must be skipped");

        // Double-quoted prose spans must be protected from symbol & file rewriting.
        let quote_idx = WorkspaceCodeIndex::from_entries(
            vec!["src/main.rs".into()],
            vec!["DraftrApp".into()],
        );
        let (q_out, q_cnt) = apply_vibe_coding(
            "He literally said \"draftr app at main dot rs\" in quotes.",
            &quote_idx,
        );
        assert_eq!(q_out, "He literally said \"draftr app at main dot rs\" in quotes.");
        assert_eq!(q_cnt, 0);

        let _ = fs::remove_dir_all(&root);
    }
}
