//! Pure-Rust self-updater for distributed Draftr builds via GitHub Releases.
//!
//! Trust model:
//! - Fetches latest stable release metadata from `Sczitzo/draftr` (with GitHub repository ID
//!   `1472242417` redirect support) over HTTPS with manual redirect validation (HTTPS-only,
//!   strict GitHub host & repo path allowlist) and bounded reads.
//! - Downloads `update-manifest.json` (<= 64 KiB) and verifies its Ed25519 signature
//!   (covering canonical version, asset, size, SHA-256, and sanitized notes) against the
//!   compiled-in public key BEFORE downloading any executable.
//! - Streams the verified `Draftr.exe` asset (<= 64 MiB) to `<exe>.new`
//!   (refusing symlinks/reparse points), checking exact byte length, PE `MZ` header, and
//!   SHA-256 hash before staging.
//! - Re-verifies signature, version upgrade (> current), PE header, and SHA-256 on disk
//!   right before atomically swapping via Windows rename (`<exe>` -> `<exe>.old`,
//!   `<exe>.new` -> `<exe>`), rolling back with retries on any failure.

use base64::Engine;
use ring::digest::{Context, SHA256};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_SLUG: &str = "Sczitzo/draftr";
pub const ALLOWED_REPO_SLUGS: &[&str] = &[REPO_SLUG];
const REPO_ID: &str = "1472242417";
pub const MANIFEST_ASSET_NAME: &str = "update-manifest.json";
pub const EXE_ASSET_NAME: &str = "Draftr.exe";
pub const ALLOWED_EXE_ASSET_NAMES: &[&str] = &[EXE_ASSET_NAME];

/// Base64-encoded 32-byte Ed25519 public key used to verify signed release manifests.
/// Private signing key lives outside the repository.
pub const UPDATE_PUBLIC_KEY_B64: &str = "9q484u2HNAx+XNPV0fyXm5rldUH+8Q2QR9fu1N4rFFM=";

const MAX_API_BYTES: usize = 256 * 1024;
const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const MAX_NOTES_CHARS: usize = 160;
const MIN_EXE_BYTES: u64 = 1024;
const MAX_EXE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SemVer {
    /// Parses a release tag or version string (`v1.2.3` or `1.2.3`), rejecting prereleases
    /// and leading-zero components like `01.2.0`.
    pub fn parse_tag(raw: &str) -> Option<Self> {
        let s = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
        Self::parse_canonical(s)
    }

    /// Parses strictly canonical `MAJOR.MINOR.PATCH` (no leading `v`, no whitespace,
    /// no leading zeros on multi-digit components).
    pub fn parse_canonical(s: &str) -> Option<Self> {
        let mut parts = s.split('.');
        let major = parse_canonical_num(parts.next()?)?;
        let minor = parse_canonical_num(parts.next()?)?;
        let patch = parse_canonical_num(parts.next()?)?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self { major, minor, patch })
    }
}

fn parse_canonical_num(part: &str) -> Option<u64> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if part.len() > 1 && part.starts_with('0') {
        return None;
    }
    part.parse::<u64>().ok()
}

pub fn sanitize_notes(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
        if out.chars().count() >= MAX_NOTES_CHARS {
            break;
        }
    }
    out.trim().to_owned()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SignedManifest {
    pub version: String,
    pub asset: String,
    pub sha256: String,
    pub size: u64,
    pub signature: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Clone, Debug)]
pub struct AvailableUpdate {
    pub version: String,
    pub asset: String,
    pub sha256: String,
    pub size: u64,
    pub signature: String,
    pub notes: String,
    pub download_url: String,
}

#[derive(Clone, Debug, Default)]
pub enum UpdatePhase {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(AvailableUpdate),
    Downloading {
        update: AvailableUpdate,
        downloaded: u64,
        total: u64,
    },
    ReadyToApply {
        update: AvailableUpdate,
        staged_path: PathBuf,
    },
    Error(String),
}

#[derive(Clone, Debug, Default)]
pub struct UpdateSnapshot {
    pub phase: UpdatePhase,
    pub dismissed_version: Option<String>,
}

pub struct UpdateManager {
    state: Mutex<UpdateSnapshot>,
    check_gen: AtomicU64,
    cancel: AtomicBool,
    repaint: Mutex<Option<eframe::egui::Context>>,
}

impl UpdateManager {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(UpdateSnapshot::default()),
            check_gen: AtomicU64::new(0),
            cancel: AtomicBool::new(false),
            repaint: Mutex::new(None),
        }
    }

    pub fn set_ctx(&self, ctx: eframe::egui::Context) {
        *self.repaint.lock().unwrap() = Some(ctx);
    }

    fn wake(&self) {
        if let Some(ctx) = self.repaint.lock().unwrap().as_ref() {
            ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
        }
    }

    pub fn snapshot(&self) -> UpdateSnapshot {
        self.state.lock().unwrap().clone()
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.state.lock().unwrap().phase,
            UpdatePhase::Checking
                | UpdatePhase::Downloading { .. }
                | UpdatePhase::ReadyToApply { .. }
        )
    }

    pub fn dismiss_banner(&self, version: &str) {
        let mut st = self.state.lock().unwrap();
        st.dismissed_version = Some(version.to_owned());
    }

    /// Cancels an active download OR postpones a `ReadyToApply` staged update back to `Available`.
    pub fn cancel_or_postpone(&self) {
        self.cancel.store(true, Ordering::Release);
        let staged_to_remove = {
            let mut st = self.state.lock().unwrap();
            match &st.phase {
                UpdatePhase::ReadyToApply { update, staged_path } => {
                    let u = update.clone();
                    let p = staged_path.clone();
                    st.phase = UpdatePhase::Available(u);
                    Some(p)
                }
                _ => None,
            }
        };
        if let Some(path) = staged_to_remove {
            let _ = remove_file_if_regular(&path);
        }
        self.wake();
    }

    pub fn check_async(self: &Arc<Self>, delay: Duration, silent_error: bool) {
        let my_gen = {
            let mut st = self.state.lock().unwrap();
            if matches!(
                st.phase,
                UpdatePhase::Downloading { .. } | UpdatePhase::ReadyToApply { .. }
            ) {
                return;
            }
            if !silent_error && matches!(st.phase, UpdatePhase::Checking) {
                return;
            }
            let gen = self.check_gen.fetch_add(1, Ordering::AcqRel) + 1;
            if !silent_error {
                st.phase = UpdatePhase::Checking;
            }
            gen
        };
        self.wake();

        let mgr = Arc::clone(self);
        let spawn = std::thread::Builder::new()
            .name("draftr-update-check".into())
            .spawn(move || {
                if !delay.is_zero() {
                    std::thread::sleep(delay);
                    if mgr.check_gen.load(Ordering::Acquire) != my_gen {
                        return;
                    }
                }
                let result =
                    check_latest_github_release(REPO_SLUG, CURRENT_VERSION, UPDATE_PUBLIC_KEY_B64);
                mgr.finish_check(my_gen, silent_error, result);
            });
        if let Err(err) = spawn {
            self.finish_check(
                my_gen,
                silent_error,
                Err(format!("Could not start update check thread: {err}")),
            );
        }
    }

    fn finish_check(
        &self,
        my_gen: u64,
        silent_error: bool,
        result: Result<Option<AvailableUpdate>, String>,
    ) {
        {
            let mut st = self.state.lock().unwrap();
            if self.check_gen.load(Ordering::Acquire) != my_gen {
                return;
            }
            if matches!(
                st.phase,
                UpdatePhase::Downloading { .. } | UpdatePhase::ReadyToApply { .. }
            ) {
                return;
            }
            match result {
                Ok(Some(update)) => st.phase = UpdatePhase::Available(update),
                Ok(None) => st.phase = UpdatePhase::UpToDate,
                Err(err) => {
                    st.phase = if silent_error {
                        UpdatePhase::Idle
                    } else {
                        UpdatePhase::Error(err)
                    };
                }
            }
        }
        self.wake();
    }

    pub fn start_download(self: &Arc<Self>) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            return Err(
                "In-place self-updating is disabled on macOS for now. Click Open Releases to download the latest .dmg."
                    .into(),
            );
        }
        #[cfg(not(target_os = "macos"))]
        {
        let current_exe = std::env::current_exe()
            .map_err(|e| format!("Could not locate the running Draftr executable: {e}"))?;
        let staged_path = staged_exe_path(&current_exe);

        let update = {
            let mut st = self.state.lock().unwrap();
            match &st.phase {
                UpdatePhase::Available(u) => {
                    let u = u.clone();
                    st.phase = UpdatePhase::Downloading {
                        update: u.clone(),
                        downloaded: 0,
                        total: u.size,
                    };
                    u
                }
                UpdatePhase::Downloading { .. } => {
                    return Err("An update is already downloading.".into());
                }
                UpdatePhase::ReadyToApply { .. } => {
                    return Ok(());
                }
                _ => return Err("No verified update is currently available.".into()),
            }
        };

        self.cancel.store(false, Ordering::Release);
        self.wake();

        let mgr = Arc::clone(self);
        let update_for_err = update.clone();
        let spawn = std::thread::Builder::new()
            .name("draftr-update-download".into())
            .spawn(move || {
                let res = download_and_verify_update(
                    &update,
                    &staged_path,
                    CURRENT_VERSION,
                    UPDATE_PUBLIC_KEY_B64,
                    &mgr.cancel,
                    |downloaded, total| {
                        let mut st = mgr.state.lock().unwrap();
                        if let UpdatePhase::Downloading {
                            downloaded: d,
                            total: t,
                            ..
                        } = &mut st.phase
                        {
                            *d = downloaded;
                            *t = total;
                        }
                        drop(st);
                        mgr.wake();
                    },
                );
                mgr.finish_download(update, staged_path, res);
            });
        if let Err(err) = spawn {
            let mut st = self.state.lock().unwrap();
            st.phase = UpdatePhase::Available(update_for_err);
            drop(st);
            self.wake();
            return Err(format!("Could not start download thread: {err}"));
        }
        Ok(())
        }
    }

    fn finish_download(
        &self,
        update: AvailableUpdate,
        staged_path: PathBuf,
        res: Result<(), String>,
    ) {
        let should_delete_staged = {
            let mut st = self.state.lock().unwrap();
            // Re-check cancellation under the state lock so a Cancel click near download
            // completion can never race into ReadyToApply and trigger an unwanted restart.
            if self.cancel.load(Ordering::Acquire) {
                st.phase = UpdatePhase::Available(update);
                true
            } else {
                match res {
                    Ok(()) => {
                        st.phase = UpdatePhase::ReadyToApply {
                            update,
                            staged_path: staged_path.clone(),
                        };
                        false
                    }
                    Err(err) if err == "CANCELLED" => {
                        st.phase = UpdatePhase::Available(update);
                        true
                    }
                    Err(err) => {
                        st.phase = UpdatePhase::Error(err);
                        true
                    }
                }
            }
        };
        if should_delete_staged {
            let _ = remove_file_if_regular(&staged_path);
        }
        self.wake();
    }

    pub fn take_ready_update(&self) -> Option<(AvailableUpdate, PathBuf)> {
        let st = self.state.lock().unwrap();
        match &st.phase {
            UpdatePhase::ReadyToApply {
                update,
                staged_path,
            } => Some((update.clone(), staged_path.clone())),
            _ => None,
        }
    }

    pub fn set_error(&self, msg: String) {
        let mut st = self.state.lock().unwrap();
        st.phase = UpdatePhase::Error(msg);
        drop(st);
        self.wake();
    }
}

pub fn canonical_payload(
    version: &str,
    asset: &str,
    size: u64,
    sha256: &str,
    notes: &str,
) -> String {
    let clean_notes = sanitize_notes(notes);
    format!("listen-rs-update-v1\n{version}\n{asset}\n{size}\n{sha256}\n{clean_notes}\n")
}

pub fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UrlKind {
    GitHubApi,
    ReleaseAsset,
}

fn parse_https_host_and_path(url: &str) -> Option<(String, &str)> {
    let rest = url.strip_prefix("https://")?;
    if rest.is_empty() || rest.bytes().any(|b| b.is_ascii_control() || b == b' ') {
        return None;
    }
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains('?')
        || authority.contains('#')
        || path.contains('\\')
    {
        return None;
    }
    let clean_path = path.split(['?', '#']).next().unwrap_or("");
    if clean_path
        .split('/')
        .any(|seg| seg == ".." || seg == "." || seg.eq_ignore_ascii_case("%2e%2e") || seg.eq_ignore_ascii_case("%2e"))
    {
        return None;
    }
    // Reject explicit non-443 ports.
    let host = if let Some((h, port)) = authority.split_once(':') {
        if port != "443" {
            return None;
        }
        h
    } else {
        authority
    };
    if host.is_empty() {
        return None;
    }
    Some((host.to_ascii_lowercase(), path))
}

pub fn is_allowed_download_url(url: &str) -> bool {
    is_allowed_url(url, UrlKind::ReleaseAsset)
}

fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len()
        && s.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn matches_releases_prefix(path: &str, prefix: &str) -> bool {
    starts_with_ignore_ascii_case(path, prefix)
        && matches!(
            path.as_bytes().get(prefix.len()),
            None | Some(b'/') | Some(b'?')
        )
}

fn is_allowed_url(url: &str, kind: UrlKind) -> bool {
    let Some((host, path)) = parse_https_host_and_path(url) else {
        return false;
    };
    match kind {
        UrlKind::GitHubApi => {
            host == "api.github.com"
                && (ALLOWED_REPO_SLUGS.iter().any(|slug| {
                    matches_releases_prefix(path, &format!("/repos/{slug}/releases"))
                }) || matches_releases_prefix(path, &format!("/repositories/{REPO_ID}/releases")))
        }
        UrlKind::ReleaseAsset => match host.as_str() {
            "github.com" => ALLOWED_REPO_SLUGS.iter().any(|slug| {
                let prefix = format!("/{slug}/releases/download/");
                path.len() > prefix.len() && starts_with_ignore_ascii_case(path, &prefix)
            }),
            "objects.githubusercontent.com" | "release-assets.githubusercontent.com" => true,
            _ => false,
        },
    }
}

enum HttpGetError {
    NotFound,
    Other(String),
}

impl HttpGetError {
    fn into_message(self) -> String {
        match self {
            HttpGetError::NotFound => "HTTP status 404 (not found)".into(),
            HttpGetError::Other(msg) => msg,
        }
    }
}

fn https_get_verified(
    agent: &ureq::Agent,
    initial_url: &str,
    kind: UrlKind,
    user_agent: &str,
    accept: Option<&str>,
) -> Result<ureq::Response, HttpGetError> {
    let mut url = initial_url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        if !is_allowed_url(&url, kind) {
            return Err(HttpGetError::Other(
                "Refused update request to an untrusted URL or host.".into(),
            ));
        }
        let mut req = agent.get(&url).set("User-Agent", user_agent);
        if let Some(acc) = accept {
            req = req.set("Accept", acc);
        }
        let resp = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(404, _)) => return Err(HttpGetError::NotFound),
            Err(e) => {
                return Err(HttpGetError::Other(format!(
                    "Network request failed: {e}"
                )));
            }
        };
        let status = resp.status();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let loc = resp.header("Location").ok_or_else(|| {
                HttpGetError::Other("Redirect missing Location header.".to_owned())
            })?;
            if !is_allowed_url(loc, kind) {
                return Err(HttpGetError::Other(
                    "Refused redirect to an untrusted host or non-HTTPS URL.".into(),
                ));
            }
            url = loc.to_owned();
            continue;
        }
        return Ok(resp);
    }
    Err(HttpGetError::Other(
        "Too many redirects while fetching update.".into(),
    ))
}

pub fn verify_manifest_signature(
    manifest: &SignedManifest,
    public_key_b64: &str,
) -> Result<SemVer, String> {
    let ver = SemVer::parse_canonical(&manifest.version)
        .ok_or_else(|| format!("Invalid canonical update version '{}'.", manifest.version))?;
    if !ALLOWED_EXE_ASSET_NAMES.contains(&manifest.asset.as_str()) {
        return Err(format!("Unexpected update asset '{}'.", manifest.asset));
    }
    if !(MIN_EXE_BYTES..=MAX_EXE_BYTES).contains(&manifest.size) {
        return Err(format!(
            "Update size ({} bytes) is outside the allowed range.",
            manifest.size
        ));
    }
    if !is_valid_sha256_hex(&manifest.sha256) {
        return Err("Update manifest has a malformed SHA-256 hash.".into());
    }
    let clean_notes = sanitize_notes(&manifest.notes);
    let b64 = base64::engine::general_purpose::STANDARD;
    let pub_bytes = b64
        .decode(public_key_b64.trim())
        .map_err(|_| "Update public key is not configured.".to_owned())?;
    if pub_bytes.len() != 32 {
        return Err("Update public key has an invalid length.".into());
    }
    let sig_bytes = b64
        .decode(manifest.signature.trim())
        .map_err(|_| "Update manifest signature is malformed.".to_owned())?;
    if sig_bytes.len() != 64 {
        return Err("Update manifest signature has an invalid length.".into());
    }
    let payload = canonical_payload(
        &manifest.version,
        &manifest.asset,
        manifest.size,
        &manifest.sha256,
        &clean_notes,
    );
    let key = UnparsedPublicKey::new(&ED25519, &pub_bytes);
    key.verify(payload.as_bytes(), &sig_bytes)
        .map_err(|_| "Update signature verification failed. Refusing to install.".to_owned())?;
    Ok(ver)
}

fn check_latest_github_release(
    repo: &str,
    current_version: &str,
    public_key_b64: &str,
) -> Result<Option<AvailableUpdate>, String> {
    let current = SemVer::parse_canonical(current_version)
        .ok_or_else(|| format!("Invalid local version '{current_version}'."))?;
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(10))
        .timeout_connect(Duration::from_secs(4))
        .timeout_read(Duration::from_secs(6))
        .build();
    let ua = format!("draftr/{current_version}");

    let mut candidates = vec![repo];
    for &slug in ALLOWED_REPO_SLUGS {
        if slug != repo {
            candidates.push(slug);
        }
    }
    let mut last_err = None;
    let mut found_resp = None;
    for slug in candidates {
        let api_url = format!("https://api.github.com/repos/{slug}/releases/latest");
        match https_get_verified(
            &agent,
            &api_url,
            UrlKind::GitHubApi,
            &ua,
            Some("application/vnd.github+json"),
        ) {
            Ok(r) => {
                found_resp = Some(r);
                break;
            }
            Err(HttpGetError::NotFound) => {
                last_err = Some(HttpGetError::NotFound);
            }
            Err(e) => return Err(format!("Could not check GitHub Releases: {}", e.into_message())),
        }
    }
    let resp = match found_resp {
        Some(r) => r,
        None => {
            return Err(format!(
                "Could not check GitHub Releases: {}",
                last_err
                    .unwrap_or(HttpGetError::NotFound)
                    .into_message()
            ));
        }
    };

    let mut api_raw = Vec::new();
    resp.into_reader()
        .take((MAX_API_BYTES + 1) as u64)
        .read_to_end(&mut api_raw)
        .map_err(|e| format!("Could not read release metadata: {e}"))?;
    if api_raw.len() > MAX_API_BYTES {
        return Err("GitHub release metadata exceeded safety size limit.".into());
    }
    let release: serde_json::Value = serde_json::from_slice(&api_raw)
        .map_err(|e| format!("Could not parse release metadata: {e}"))?;

    if release["draft"].as_bool() == Some(true) || release["prerelease"].as_bool() == Some(true) {
        return Ok(None);
    }
    let tag = release["tag_name"]
        .as_str()
        .ok_or_else(|| "Latest release is missing a tag name.".to_owned())?;
    let Some(tag_ver) = SemVer::parse_tag(tag) else {
        return Ok(None);
    };
    if tag_ver <= current {
        return Ok(None);
    }

    #[cfg(target_os = "macos")]
    {
        let _ = public_key_b64;
        let release_url = release["html_url"]
            .as_str()
            .filter(|u| u.starts_with(crate::diagnostics::APPROVED_GITHUB_PREFIX))
            .unwrap_or("https://github.com/Sczitzo/draftr/releases/latest")
            .to_owned();
        let notes = release["body"].as_str().map(sanitize_notes).unwrap_or_default();
        return Ok(Some(AvailableUpdate {
            version: format!("{}.{}.{}", tag_ver.major, tag_ver.minor, tag_ver.patch),
            asset: String::new(),
            sha256: String::new(),
            size: 0,
            signature: String::new(),
            notes,
            download_url: release_url,
        }));
    }

    let assets = release["assets"]
        .as_array()
        .ok_or_else(|| "Latest release has no downloadable assets.".to_owned())?;
    let manifest_url = assets
        .iter()
        .find(|a| a["name"].as_str() == Some(MANIFEST_ASSET_NAME))
        .and_then(|a| a["browser_download_url"].as_str())
        .ok_or_else(|| {
            format!("Release {tag} does not include a signed {MANIFEST_ASSET_NAME} yet.")
        })?;

    if !is_allowed_download_url(manifest_url) {
        return Err("Refused update asset from an untrusted download host.".into());
    }

    let manifest_resp =
        https_get_verified(&agent, manifest_url, UrlKind::ReleaseAsset, &ua, None)
            .map_err(|e| format!("Could not download update manifest: {}", e.into_message()))?;

    let mut raw = Vec::new();
    manifest_resp
        .into_reader()
        .take((MAX_MANIFEST_BYTES + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(|e| format!("Could not read update manifest: {e}"))?;
    if raw.len() > MAX_MANIFEST_BYTES {
        return Err("Update manifest exceeded the 64 KiB safety limit.".into());
    }
    let manifest: SignedManifest = serde_json::from_slice(&raw)
        .map_err(|e| format!("Update manifest is not valid JSON: {e}"))?;

    let manifest_ver = verify_manifest_signature(&manifest, public_key_b64)?;
    if manifest_ver != tag_ver {
        return Err(format!(
            "Manifest version ({}) does not match release tag ({tag}).",
            manifest.version
        ));
    }
    if manifest_ver <= current {
        return Ok(None);
    }

    let exe_url = assets
        .iter()
        .find(|a| a["name"].as_str() == Some(manifest.asset.as_str()))
        .and_then(|a| a["browser_download_url"].as_str())
        .ok_or_else(|| format!("Release {tag} does not include {}.", manifest.asset))?;
    if !is_allowed_download_url(exe_url) {
        return Err("Refused update asset from an untrusted download host.".into());
    }

    Ok(Some(AvailableUpdate {
        version: manifest.version,
        asset: manifest.asset,
        sha256: manifest.sha256,
        size: manifest.size,
        signature: manifest.signature,
        notes: sanitize_notes(&manifest.notes),
        download_url: exe_url.to_owned(),
    }))
}

fn is_symlink_or_reparse(path: &Path) -> Result<bool, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("Could not inspect {}: {e}", path.display())),
    };
    if meta.file_type().is_symlink() {
        return Ok(true);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

fn remove_file_if_regular(path: &Path) -> Result<(), String> {
    if is_symlink_or_reparse(path)? {
        return Err(format!("Refusing to modify symlink or reparse point {}.", path.display()));
    }
    if !path.exists() {
        return Ok(());
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
    }
    fs::remove_file(path).map_err(|e| format!("Could not remove {}: {e}", path.display()))
}

fn download_and_verify_update(
    update: &AvailableUpdate,
    staged_path: &Path,
    current_version: &str,
    public_key_b64: &str,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    let current = SemVer::parse_canonical(current_version)
        .ok_or_else(|| format!("Invalid local version '{current_version}'."))?;
    if !is_allowed_download_url(&update.download_url) {
        return Err("Refused download from an untrusted host.".into());
    }
    let manifest = SignedManifest {
        version: update.version.clone(),
        asset: update.asset.clone(),
        sha256: update.sha256.clone(),
        size: update.size,
        signature: update.signature.clone(),
        notes: update.notes.clone(),
    };
    let manifest_ver = verify_manifest_signature(&manifest, public_key_b64)?;
    if manifest_ver <= current {
        return Err("Refused downgrade or duplicate update version.".into());
    }

    // Refuse symlinks/reparse points and clear any stale partial file before creating atomically.
    remove_file_if_regular(staged_path)?;
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(staged_path)
        .map_err(|e| {
            format!(
                "Draftr cannot write to its app folder ({e}). Download the latest release manually from GitHub."
            )
        })?;

    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(120))
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .build();
    let ua = format!("draftr/{current_version}");

    let resp = https_get_verified(&agent, &update.download_url, UrlKind::ReleaseAsset, &ua, None)
        .map_err(|e| format!("Could not download {}: {}", update.asset, e.into_message()))?;

    let mut reader = resp.into_reader();
    let mut hasher = Context::new(&SHA256);
    let mut buf = [0_u8; 65_536];
    let mut downloaded = 0_u64;
    let mut header = [0_u8; 2];
    let mut header_len = 0_usize;

    loop {
        if cancel.load(Ordering::Acquire) {
            return Err("CANCELLED".into());
        }
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Download interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        downloaded = downloaded.saturating_add(n as u64);
        if downloaded > update.size || downloaded > MAX_EXE_BYTES {
            return Err("Downloaded file exceeded the signed update size.".into());
        }
        if header_len < 2 {
            let take = (2 - header_len).min(n);
            header[header_len..header_len + take].copy_from_slice(&buf[..take]);
            header_len += take;
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])
            .map_err(|e| format!("Failed writing staged update: {e}"))?;
        on_progress(downloaded, update.size);
    }

    out.sync_all()
        .map_err(|e| format!("Failed flushing staged update to disk: {e}"))?;
    drop(out);

    if cancel.load(Ordering::Acquire) {
        return Err("CANCELLED".into());
    }
    if downloaded != update.size {
        return Err(format!(
            "Downloaded size ({downloaded} bytes) did not match signed size ({} bytes).",
            update.size
        ));
    }
    if header != *b"MZ" {
        return Err("Downloaded file is not a valid Windows executable.".into());
    }
    let digest = hasher.finish();
    let actual_sha: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if actual_sha != update.sha256 {
        return Err("Downloaded executable failed SHA-256 verification.".into());
    }
    Ok(())
}

pub fn staged_exe_path(current_exe: &Path) -> PathBuf {
    let mut os = current_exe.as_os_str().to_os_string();
    os.push(".new");
    PathBuf::from(os)
}

pub fn backup_exe_path(current_exe: &Path) -> PathBuf {
    let mut os = current_exe.as_os_str().to_os_string();
    os.push(".old");
    PathBuf::from(os)
}

pub fn verify_staged_file(
    staged_path: &Path,
    update: &AvailableUpdate,
    current_version: &str,
    public_key_b64: &str,
) -> Result<(), String> {
    let current = SemVer::parse_canonical(current_version)
        .ok_or_else(|| format!("Invalid local version '{current_version}'."))?;
    let manifest = SignedManifest {
        version: update.version.clone(),
        asset: update.asset.clone(),
        sha256: update.sha256.clone(),
        size: update.size,
        signature: update.signature.clone(),
        notes: update.notes.clone(),
    };
    let manifest_ver = verify_manifest_signature(&manifest, public_key_b64)?;
    if manifest_ver <= current {
        return Err("Refused downgrade or duplicate update version.".into());
    }
    if is_symlink_or_reparse(staged_path)? {
        return Err("Refusing to install a symlink or reparse point.".into());
    }

    let mut file = File::open(staged_path)
        .map_err(|e| format!("Staged update file is missing: {e}"))?;
    let mut hasher = Context::new(&SHA256);
    let mut buf = [0_u8; 65_536];
    let mut total = 0_u64;
    let mut header = [0_u8; 2];
    let mut header_len = 0_usize;
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Could not read staged update: {e}"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > update.size || total > MAX_EXE_BYTES {
            return Err("Staged update file exceeded signed size.".into());
        }
        if header_len < 2 {
            let take = (2 - header_len).min(n);
            header[header_len..header_len + take].copy_from_slice(&buf[..take]);
            header_len += take;
        }
        hasher.update(&buf[..n]);
    }
    if total != update.size {
        return Err("Staged update size mismatch.".into());
    }
    if header != *b"MZ" {
        return Err("Staged update is not a valid Windows executable.".into());
    }
    let digest = hasher.finish();
    let actual_sha: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if actual_sha != update.sha256 {
        return Err("Staged update failed SHA-256 verification.".into());
    }
    Ok(())
}

fn retry_rename(from: &Path, to: &Path) -> Result<(), std::io::Error> {
    let mut last_err = None;
    for attempt in 0..5 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if attempt < 4 {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
    Err(last_err.unwrap())
}

fn retired_backup_path(backup: &Path, stamp: u64, attempt: u32) -> PathBuf {
    let mut os = backup.as_os_str().to_os_string();
    os.push(format!(".{stamp}"));
    if attempt > 0 {
        os.push(format!(".{attempt}"));
    }
    PathBuf::from(os)
}

fn clear_or_retire_backup_with(
    backup: &Path,
    remove_fn: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if is_symlink_or_reparse(backup)? {
        return Err(format!("Refusing to modify symlink or reparse point {}.", backup.display()));
    }
    match fs::symlink_metadata(backup) {
        Ok(meta) => {
            if !meta.file_type().is_file() {
                return Err(format!("Refusing to modify non-regular file {}.", backup.display()));
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("Could not inspect {}: {e}", backup.display())),
    }
    let remove_err = match remove_fn(backup) {
        Ok(()) => return Ok(()),
        Err(err) => err,
    };

    // Windows refuses to delete an image still mapped by a long-lived child/MCP process,
    // but permits renaming it aside so the current swap can still proceed cleanly.
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut last_rename_err = None;
    for attempt in 0..8_u32 {
        let candidate = retired_backup_path(backup, stamp, attempt);
        if candidate.exists() || is_symlink_or_reparse(&candidate).unwrap_or(true) {
            continue;
        }
        match retry_rename(backup, &candidate) {
            Ok(()) => return Ok(()),
            Err(e) => last_rename_err = Some(e),
        }
    }
    if let Some(e) = last_rename_err {
        Err(format!("{remove_err} (and moving aside failed: {e})"))
    } else {
        Err(remove_err)
    }
}

/// Atomically swaps `current_exe` with `staged_path` (keeping `current_exe.old` as a backup
/// for automatic rollback on any failure) and launches the replacement process.
pub fn swap_and_relaunch(
    current_exe: &Path,
    staged_path: &Path,
    update: &AvailableUpdate,
    current_version: &str,
    public_key_b64: &str,
    launch_replacement: bool,
) -> Result<(), String> {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        let _ = (current_exe, staged_path, update, current_version, public_key_b64, launch_replacement);
        return Err("In-place executable swap is not enabled on macOS.".into());
    }
    #[cfg(not(all(target_os = "macos", not(test))))]
    {
    verify_staged_file(staged_path, update, current_version, public_key_b64)?;

    let backup = backup_exe_path(current_exe);
    clear_or_retire_backup_with(&backup, remove_file_if_regular)?;

    fs::rename(current_exe, &backup)
        .map_err(|e| format!("Could not move current Draftr executable aside for update: {e}"))?;

    if let Err(err) = fs::rename(staged_path, current_exe) {
        return match retry_rename(&backup, current_exe) {
            Ok(()) => Err(format!("Could not install new Draftr update (rolled back): {err}")),
            Err(rb) => Err(format!(
                "Could not install new Draftr update ({err}) and rollback failed ({rb}); previous executable is saved at {}.",
                backup.display()
            )),
        };
    }

    if launch_replacement {
        let spawn = std::process::Command::new(current_exe)
            .arg("--after-update")
            .arg(std::process::id().to_string())
            .spawn();
        if let Err(err) = spawn {
            let _ = retry_rename(current_exe, staged_path);
            return match retry_rename(&backup, current_exe) {
                Ok(()) => Err(format!(
                    "New Draftr update failed to launch (rolled back to previous version): {err}"
                )),
                Err(rb) => Err(format!(
                    "New Draftr update failed to launch ({err}) and rollback failed ({rb}); previous executable is saved at {}.",
                    backup.display()
                )),
            };
        }
    }
    Ok(())
    }
}

/// Runs BEFORE `single_instance()` ONLY when launched with `--after-update <pid>`.
/// Waits for the exiting previous instance (verified by image path against `<exe>.old`)
/// so the single-instance mutex is released cleanly before acquiring it.
pub fn wait_for_previous_instance(wait_pid: Option<u32>) {
    #[cfg(windows)]
    if let Some(pid) = wait_pid {
        if let Ok(current) = std::env::current_exe() {
            let expected_backup = backup_exe_path(&current);
            wait_for_pid_exit(pid, &expected_backup, 15_000);
        }
    }
    #[cfg(not(windows))]
    let _ = wait_pid;
}

/// Runs AFTER `single_instance()` returns `true` (sole instance ownership guaranteed).
/// Removes leftover `<exe>.old` (plus unlocked retired `<exe>.old.*` files) and any stale
/// `<exe>.new` files next to the executable.
pub fn cleanup_update_files() {
    let Ok(current) = std::env::current_exe() else {
        return;
    };
    cleanup_update_files_for(&current);
}

fn cleanup_update_files_for(current: &Path) {
    let backup = backup_exe_path(current);
    if backup.exists() {
        for _ in 0..15 {
            if remove_file_if_regular(&backup).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    if let (Some(parent), Some(backup_name)) = (
        backup.parent(),
        backup.file_name().and_then(|n| n.to_str()),
    ) {
        let prefix = format!("{backup_name}.").to_ascii_lowercase();
        if let Ok(entries) = fs::read_dir(parent) {
            for entry in entries.flatten() {
                let matches_prefix = entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| n.to_ascii_lowercase().starts_with(&prefix));
                let is_file = entry.file_type().map(|ft| ft.is_file()).unwrap_or(false);
                if matches_prefix && is_file {
                    let _ = remove_file_if_regular(&entry.path());
                }
            }
        }
    }
    let stale_new = staged_exe_path(current);
    if stale_new.exists() {
        let _ = remove_file_if_regular(&stale_new);
    }
}

#[cfg(windows)]
fn wait_for_pid_exit(pid: u32, expected_image: &Path, timeout_ms: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };
    if pid == 0 || pid == std::process::id() {
        return;
    }
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return;
        }
        let mut buf = vec![0_u16; 1024];
        let mut len = buf.len() as u32;
        let matches_image = if QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0 {
            let actual = String::from_utf16_lossy(&buf[..len as usize]);
            let expected = expected_image.to_string_lossy();
            actual.eq_ignore_ascii_case(&expected)
        } else {
            false
        };
        if matches_image {
            WaitForSingleObject(h, timeout_ms);
        }
        CloseHandle(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    fn test_keypair() -> (Ed25519KeyPair, String) {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let pub_b64 = base64::engine::general_purpose::STANDARD.encode(pair.public_key().as_ref());
        (pair, pub_b64)
    }

    fn sign_bytes_for_asset(
        pair: &Ed25519KeyPair,
        version: &str,
        asset: &str,
        bytes: &[u8],
        notes: &str,
    ) -> (SignedManifest, AvailableUpdate) {
        let mut ctx = Context::new(&SHA256);
        ctx.update(bytes);
        let sha256: String = ctx
            .finish()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let size = bytes.len() as u64;
        let clean_notes = sanitize_notes(notes);
        let payload = canonical_payload(version, asset, size, &sha256, &clean_notes);
        let sig = pair.sign(payload.as_bytes());
        let signature = base64::engine::general_purpose::STANDARD.encode(sig.as_ref());
        let manifest = SignedManifest {
            version: version.to_owned(),
            asset: asset.to_owned(),
            sha256: sha256.clone(),
            size,
            signature: signature.clone(),
            notes: clean_notes.clone(),
        };
        let update = AvailableUpdate {
            version: version.to_owned(),
            asset: asset.to_owned(),
            sha256,
            size,
            signature,
            notes: clean_notes,
            download_url: format!(
                "https://github.com/Sczitzo/draftr/releases/download/v{version}/{asset}"
            ),
        };
        (manifest, update)
    }

    fn sign_bytes(
        pair: &Ed25519KeyPair,
        version: &str,
        bytes: &[u8],
        notes: &str,
    ) -> (SignedManifest, AvailableUpdate) {
        sign_bytes_for_asset(pair, version, EXE_ASSET_NAME, bytes, notes)
    }

    #[test]
    fn semver_ordering_and_strict_canonical_validation() {
        assert_eq!(
            SemVer::parse_tag("v1.2.3"),
            Some(SemVer { major: 1, minor: 2, patch: 3 })
        );
        assert_eq!(
            SemVer::parse_canonical("1.10.0"),
            Some(SemVer { major: 1, minor: 10, patch: 0 })
        );
        assert!(SemVer::parse_canonical("1.10.0") > SemVer::parse_canonical("1.9.9"));
        assert!(SemVer::parse_canonical("2.0.0") > SemVer::parse_canonical("1.99.99"));
        // Reject non-canonical forms, leading zeros, whitespace, and prereleases.
        assert_eq!(SemVer::parse_canonical("v1.2.3"), None);
        assert_eq!(SemVer::parse_canonical("01.2.0"), None);
        assert_eq!(SemVer::parse_canonical("1.02.0"), None);
        assert_eq!(SemVer::parse_canonical(" 1.2.0 "), None);
        assert_eq!(SemVer::parse_tag("1.2.3-beta.1"), None);
        assert_eq!(SemVer::parse_canonical("1.2"), None);
        assert_eq!(SemVer::parse_canonical(""), None);
    }

    #[test]
    fn download_url_allowlist_enforces_https_host_port_and_repo_path() {
        assert!(is_allowed_download_url(
            "https://github.com/Sczitzo/draftr/releases/download/v1.4.0/Draftr.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/Sczitzo/listen-rs/releases/download/v1.4.0/Draftr.exe"
        ));
        assert!(is_allowed_url(
            "https://api.github.com/repos/Sczitzo/draftr/releases/latest",
            UrlKind::GitHubApi
        ));
        assert!(!is_allowed_url(
            "https://api.github.com/repos/Sczitzo/listen-rs/releases/latest",
            UrlKind::GitHubApi
        ));
        assert!(is_allowed_url(
            "https://api.github.com/repositories/1472242417/releases/latest",
            UrlKind::GitHubApi
        ));
        assert!(!is_allowed_url(
            "https://api.github.com/repositories/999999999/releases/latest",
            UrlKind::GitHubApi
        ));
        assert!(!is_allowed_url(
            "https://api.github.com/repositories/1472242417/releases_other",
            UrlKind::GitHubApi
        ));
        assert!(!is_allowed_url(
            "https://api.github.com/repos/Sczitzo/draftr/releases/../other",
            UrlKind::GitHubApi
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/Sczitzo/draftr/releases/download/v1.4.0\\Draftr.exe"
        ));
        assert!(is_allowed_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        ));
        assert!(is_allowed_download_url(
            "https://release-assets.githubusercontent.com/asset/123"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/OtherUser/other-repo/releases/download/v1.4.0/Draftr.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/Sczitzo/keywick/releases/download/v1.3.0/Draftr.exe"
        ));
        assert!(!is_allowed_download_url("http://github.com/Sczitzo/draftr/releases/download/v1.4.0/Draftr.exe"));
        assert!(!is_allowed_download_url("https://github.com:8443/Sczitzo/draftr/releases/download/v1.4.0/Draftr.exe"));
        assert!(!is_allowed_download_url("https://evil.example.com/Draftr.exe"));
        assert!(!is_allowed_download_url("https://github.com.evil.com/Draftr.exe"));
        assert!(!is_allowed_download_url("https://user@github.com/Sczitzo/draftr/releases/download/v1.4.0/Draftr.exe"));
    }

    #[test]
    fn verify_manifest_accepts_only_draftr_asset() {
        let (pair, pub_b64) = test_keypair();
        let mut fake_exe = vec![0_u8; 2048];
        fake_exe[0] = b'M';
        fake_exe[1] = b'Z';
        let (draftr_manifest, draftr_update) =
            sign_bytes_for_asset(&pair, "1.4.0", EXE_ASSET_NAME, &fake_exe, "Draftr");
        assert!(verify_manifest_signature(&draftr_manifest, &pub_b64).is_ok());

        for disallowed in ["Listen.exe", "Keywick.exe", "Evil.exe"] {
            let (bad_manifest, _) =
                sign_bytes_for_asset(&pair, "1.4.0", disallowed, &fake_exe, "Rejected");
            assert!(verify_manifest_signature(&bad_manifest, &pub_b64).is_err());
        }

        let dir = std::env::temp_dir().join(format!("draftr_asset_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let staged = dir.join("Draftr.exe.new");
        fs::write(&staged, &fake_exe).unwrap();
        verify_staged_file(&staged, &draftr_update, "1.3.9", &pub_b64).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ed25519_signature_covers_version_asset_size_hash_and_notes() {
        let (pair, pub_b64) = test_keypair();
        let mut fake_exe = vec![0_u8; 2048];
        fake_exe[0] = b'M';
        fake_exe[1] = b'Z';
        let (manifest, _) = sign_bytes(&pair, "1.2.0", &fake_exe, "Bug fixes and polish.");

        assert_eq!(
            verify_manifest_signature(&manifest, &pub_b64).unwrap(),
            SemVer { major: 1, minor: 2, patch: 0 }
        );

        // Tampering notes, version, size, hash, or asset must all fail verification.
        let mut bad_notes = manifest.clone();
        bad_notes.notes = "Click evil.example.com for prize".into();
        assert!(verify_manifest_signature(&bad_notes, &pub_b64).is_err());

        let mut bad_ver = manifest.clone();
        bad_ver.version = "1.2.1".into();
        assert!(verify_manifest_signature(&bad_ver, &pub_b64).is_err());

        let mut non_canon_ver = manifest.clone();
        non_canon_ver.version = "v1.2.0".into();
        assert!(verify_manifest_signature(&non_canon_ver, &pub_b64).is_err());

        let mut bad_size = manifest.clone();
        bad_size.size += 1;
        assert!(verify_manifest_signature(&bad_size, &pub_b64).is_err());

        let mut bad_asset = manifest.clone();
        bad_asset.asset = "..\\evil.exe".into();
        assert!(verify_manifest_signature(&bad_asset, &pub_b64).is_err());

        let (_, other_pub) = test_keypair();
        assert!(verify_manifest_signature(&manifest, &other_pub).is_err());

        // Sanitizer strips control chars/newlines and bounds length.
        let dirty = format!("Line 1\n\r\tLine 2 {}", "x".repeat(300));
        let clean = sanitize_notes(&dirty);
        assert!(!clean.contains('\n') && !clean.contains('\r'));
        assert!(clean.chars().count() <= MAX_NOTES_CHARS);
    }

    #[test]
    fn staged_swap_rejects_tampering_and_downgrade_and_replaces_cleanly() {
        let (pair, pub_b64) = test_keypair();
        let dir = std::env::temp_dir().join(format!(
            "draftr_updater_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();

        let old_bytes = b"MZ_old_binary_content_padded_for_test";
        let mut new_bytes = vec![0x42_u8; 2048];
        new_bytes[0] = b'M';
        new_bytes[1] = b'Z';
        let (_, update) = sign_bytes(&pair, "1.4.0", &new_bytes, "Faster startup");

        let current_exe = dir.join("Draftr.exe");
        let staged_exe = staged_exe_path(&current_exe);
        let backup_exe = backup_exe_path(&current_exe);
        fs::write(&current_exe, old_bytes).unwrap();

        // Downgrade or equal version must be rejected even with a valid signature.
        fs::write(&staged_exe, &new_bytes).unwrap();
        assert!(swap_and_relaunch(&current_exe, &staged_exe, &update, "1.4.0", &pub_b64, false).is_err());
        assert!(swap_and_relaunch(&current_exe, &staged_exe, &update, "2.0.0", &pub_b64, false).is_err());
        assert_eq!(fs::read(&current_exe).unwrap(), old_bytes);

        // Tampered staged binary must be rejected without touching current_exe.
        let mut tampered = new_bytes.clone();
        tampered[500] ^= 0xFF;
        fs::write(&staged_exe, &tampered).unwrap();
        assert!(swap_and_relaunch(&current_exe, &staged_exe, &update, "1.3.0", &pub_b64, false).is_err());
        assert_eq!(fs::read(&current_exe).unwrap(), old_bytes);

        // Non-PE (missing MZ header) must be rejected even if signed.
        let non_pe = vec![0x20_u8; 2048];
        let (_, bad_pe_update) = sign_bytes(&pair, "1.4.0", &non_pe, "Bad");
        fs::write(&staged_exe, &non_pe).unwrap();
        assert!(
            swap_and_relaunch(&current_exe, &staged_exe, &bad_pe_update, "1.3.0", &pub_b64, false)
                .is_err()
        );
        assert_eq!(fs::read(&current_exe).unwrap(), old_bytes);

        // Valid signed PE swaps cleanly and preserves backup.
        fs::write(&staged_exe, &new_bytes).unwrap();
        swap_and_relaunch(&current_exe, &staged_exe, &update, "1.3.0", &pub_b64, false).unwrap();
        assert_eq!(fs::read(&current_exe).unwrap(), new_bytes);
        assert_eq!(fs::read(&backup_exe).unwrap(), old_bytes);
        assert!(!staged_exe.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_race_and_stale_check_generation_are_handled_safely() {
        let (pair, _) = test_keypair();
        let mut fake_exe = vec![0_u8; 2048];
        fake_exe[0] = b'M';
        fake_exe[1] = b'Z';
        let (_, update) = sign_bytes(&pair, "1.2.0", &fake_exe, "Notes");

        let mgr = UpdateManager::new();
        // Stale check generation (0) must not overwrite newer check generation (1).
        mgr.check_gen.store(1, Ordering::Release);
        mgr.finish_check(0, false, Err("stale".into()));
        assert!(matches!(mgr.snapshot().phase, UpdatePhase::Idle));

        // Cancel set right as download finishes must revert to Available (never ReadyToApply).
        let dir = std::env::temp_dir().join(format!("draftr_cancel_race_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let staged = dir.join("Draftr.exe.new");
        fs::write(&staged, &fake_exe).unwrap();
        mgr.cancel.store(true, Ordering::Release);
        mgr.finish_download(update.clone(), staged.clone(), Ok(()));
        assert!(matches!(mgr.snapshot().phase, UpdatePhase::Available(_)));
        assert!(!staged.exists());

        // ReadyToApply can be canceled/postponed back to Available cleanly.
        fs::write(&staged, &fake_exe).unwrap();
        mgr.cancel.store(false, Ordering::Release);
        mgr.finish_download(update, staged.clone(), Ok(()));
        assert!(matches!(mgr.snapshot().phase, UpdatePhase::ReadyToApply { .. }));
        mgr.cancel_or_postpone();
        assert!(matches!(mgr.snapshot().phase, UpdatePhase::Available(_)));
        assert!(!staged.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_defaults_and_search_keywords_support_updates() {
        let legacy: crate::storage::Settings = serde_json::from_str("{}").unwrap();
        assert!(legacy.auto_check_updates);
        assert!(crate::ui::SettingsSection::System.keywords().contains("update"));
    }

    #[test]
    fn locked_backup_is_retired_aside_and_cleaned_up_on_later_launch() {
        let (pair, pub_b64) = test_keypair();
        let dir = std::env::temp_dir().join(format!(
            "draftr_retired_backup_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();

        let current_exe = dir.join("Draftr.exe");
        let cli_exe = dir.join("draftr-cli.exe");
        let backup_exe = backup_exe_path(&current_exe);
        let staged_exe = staged_exe_path(&current_exe);
        let old_exe_bytes = b"MZ_current_running_binary";
        let locked_mcp_bytes = b"MZ_locked_mcp_binary";
        let mut new_bytes = vec![0x55_u8; 2048];
        new_bytes[0] = b'M';
        new_bytes[1] = b'Z';
        let (_, update) = sign_bytes(&pair, "1.5.4", &new_bytes, "Updater fix");

        fs::write(&current_exe, old_exe_bytes).unwrap();
        fs::write(&cli_exe, b"MZ_cli").unwrap();
        fs::write(&backup_exe, locked_mcp_bytes).unwrap();
        fs::write(&staged_exe, &new_bytes).unwrap();

        clear_or_retire_backup_with(&backup_exe, |p| {
            Err(format!("Could not remove {}: Access is denied. (os error 5)", p.display()))
        })
        .unwrap();
        assert!(!backup_exe.exists());

        let retired_files: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("Draftr.exe.old."))
            })
            .collect();
        assert_eq!(retired_files.len(), 1);
        assert_eq!(fs::read(&retired_files[0]).unwrap(), locked_mcp_bytes);

        let dir_backup = dir.join("not_a_file_backup");
        fs::create_dir_all(&dir_backup).unwrap();
        assert!(clear_or_retire_backup_with(&dir_backup, |_| Ok(())).is_err());
        assert!(dir_backup.exists());

        swap_and_relaunch(&current_exe, &staged_exe, &update, "1.5.3", &pub_b64, false).unwrap();
        assert_eq!(fs::read(&current_exe).unwrap(), new_bytes);
        assert_eq!(fs::read(&backup_exe).unwrap(), old_exe_bytes);
        assert!(!staged_exe.exists());

        fs::write(&staged_exe, b"stale_new").unwrap();
        cleanup_update_files_for(&current_exe);
        assert!(!backup_exe.exists());
        assert!(!retired_files[0].exists());
        assert!(!staged_exe.exists());
        assert!(current_exe.exists());
        assert!(cli_exe.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
