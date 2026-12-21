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

pub use crate::update_manifest::{
    is_symlink_or_reparse, parse_manifest_bytes, sanitize_notes, verify_manifest_signature, SemVer,
    SignedManifest, CLI_ASSET_NAME, MAX_EXE_BYTES, MAX_MANIFEST_BYTES, UPDATE_PUBLIC_KEY_B64,
};
use ring::digest::{Context, SHA256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_SLUG: &str = "Sczitzo/draftr";
const REPO_ID: &str = "1472242417";
pub const MANIFEST_ASSET_NAME: &str = "update-manifest.json";

const MAX_API_BYTES: usize = 256 * 1024;
#[cfg(any(target_os = "macos", test))]
const MAX_RELEASES_LIST_API_BYTES: usize = 1024 * 1024;
const MAX_REDIRECTS: usize = 5;

#[derive(Clone, Debug)]
pub struct CompanionUpdate {
    pub asset: String,
    pub sha256: String,
    pub size: u64,
    pub signature: String,
    pub download_url: String,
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
    pub companion_cli: Option<CompanionUpdate>,
}

impl AvailableUpdate {
    fn to_signed_manifest(&self) -> SignedManifest {
        SignedManifest {
            version: self.version.clone(),
            asset: self.asset.clone(),
            sha256: self.sha256.clone(),
            size: self.size,
            signature: self.signature.clone(),
            notes: self.notes.clone(),
            cli_asset: self.companion_cli.as_ref().map(|c| c.asset.clone()),
            cli_sha256: self.companion_cli.as_ref().map(|c| c.sha256.clone()),
            cli_size: self.companion_cli.as_ref().map(|c| c.size),
            cli_signature: self.companion_cli.as_ref().map(|c| c.signature.clone()),
        }
    }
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
    pub restart_block_reason: Option<&'static str>,
}

pub struct UpdateManager {
    state: Mutex<UpdateSnapshot>,
    check_gen: AtomicU64,
    download_gen: AtomicU64,
    active_cancel: Mutex<Arc<AtomicBool>>,
    repaint: Mutex<Option<crate::ui_wake::UiWake>>,
}

impl UpdateManager {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(UpdateSnapshot::default()),
            check_gen: AtomicU64::new(0),
            download_gen: AtomicU64::new(0),
            active_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            repaint: Mutex::new(None),
        }
    }

    pub fn set_ui_wake(&self, wake: crate::ui_wake::UiWake) {
        *self.repaint.lock().unwrap() = Some(wake);
    }

    fn wake(&self) {
        let wake = self.repaint.lock().unwrap().clone();
        if let Some(wake) = wake {
            wake();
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

    pub fn clear_error(&self) {
        let mut st = self.state.lock().unwrap();
        if matches!(st.phase, UpdatePhase::Error(_)) {
            st.phase = UpdatePhase::Idle;
        }
        drop(st);
        self.wake();
    }

    /// Cancels an active download OR postpones a `ReadyToApply` staged update back to `Available`.
    pub fn cancel_or_postpone(&self) {
        let staged_to_remove = {
            let mut st = self.state.lock().unwrap();
            {
                let mut tok = self.active_cancel.lock().unwrap();
                tok.store(true, Ordering::Release);
                *tok = Arc::new(AtomicBool::new(false));
            }
            self.download_gen.fetch_add(1, Ordering::AcqRel);
            match &st.phase {
                UpdatePhase::Downloading { update, .. } => {
                    let u = update.clone();
                    st.phase = UpdatePhase::Available(u);
                    None
                }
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
            if let Some(cli_staged) = companion_cli_staged_path_for_staged_exe(&path) {
                let _ = remove_file_if_regular(&cli_staged);
            }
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

        let (update, my_dl_gen, cancel_tok) = {
            let mut st = self.state.lock().unwrap();
            match &st.phase {
                UpdatePhase::Available(u) => {
                    let u = u.clone();
                    let total = u.size + u.companion_cli.as_ref().map_or(0, |c| c.size);
                    st.phase = UpdatePhase::Downloading {
                        update: u.clone(),
                        downloaded: 0,
                        total,
                    };
                    let dl_gen = self.download_gen.fetch_add(1, Ordering::AcqRel) + 1;
                    let tok = Arc::new(AtomicBool::new(false));
                    *self.active_cancel.lock().unwrap() = Arc::clone(&tok);
                    (u, dl_gen, tok)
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

        let gen_exe_path = gen_staged_path(&staged_path, my_dl_gen);
        let gen_cli_path = update.companion_cli.as_ref().and_then(|_| {
            companion_cli_staged_path_for_staged_exe(&staged_path)
                .map(|p| gen_staged_path(&p, my_dl_gen))
        });

        self.wake();

        let mgr = Arc::clone(self);
        let update_for_err = update.clone();
        let spawn = std::thread::Builder::new()
            .name("draftr-update-download".into())
            .spawn(move || {
                let res = download_and_verify_update_to(
                    &update,
                    &gen_exe_path,
                    gen_cli_path.as_deref(),
                    CURRENT_VERSION,
                    UPDATE_PUBLIC_KEY_B64,
                    &cancel_tok,
                    |downloaded, total| {
                        if mgr.download_gen.load(Ordering::Acquire) != my_dl_gen
                            || cancel_tok.load(Ordering::Acquire)
                        {
                            return;
                        }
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
                mgr.finish_download(
                    my_dl_gen,
                    &cancel_tok,
                    update,
                    staged_path,
                    gen_exe_path,
                    gen_cli_path,
                    res,
                );
            });
        if let Err(err) = spawn {
            let mut st = self.state.lock().unwrap();
            if self.download_gen.load(Ordering::Acquire) == my_dl_gen {
                st.phase = UpdatePhase::Available(update_for_err);
            }
            drop(st);
            self.wake();
            return Err(format!("Could not start download thread: {err}"));
        }
        Ok(())
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_download(
        &self,
        my_dl_gen: u64,
        cancel_tok: &AtomicBool,
        update: AvailableUpdate,
        staged_path: PathBuf,
        gen_exe_path: PathBuf,
        gen_cli_path: Option<PathBuf>,
        res: Result<(), String>,
    ) {
        let should_delete_gen_temps = {
            let mut st = self.state.lock().unwrap();
            if self.download_gen.load(Ordering::Acquire) != my_dl_gen {
                // Obsolete download generation: never touch `st.phase` or shared `staged_path`.
                true
            } else if cancel_tok.load(Ordering::Acquire) {
                st.phase = UpdatePhase::Available(update);
                true
            } else {
                match res {
                    Ok(()) => {
                        let promote_res = (|| -> Result<(), String> {
                            if gen_exe_path != staged_path {
                                remove_file_if_regular(&staged_path)?;
                                fs::rename(&gen_exe_path, &staged_path).map_err(|e| {
                                    format!("Could not finalize staged update file: {e}")
                                })?;
                            }
                            if update.companion_cli.is_some() {
                                let final_cli = companion_cli_staged_path_for_staged_exe(&staged_path)
                                    .ok_or_else(|| {
                                        "Could not determine companion CLI staging path.".to_owned()
                                    })?;
                                let src_cli = gen_cli_path.as_ref().ok_or_else(|| {
                                    "Missing generation-scoped companion CLI staging path."
                                        .to_owned()
                                })?;
                                if src_cli != &final_cli {
                                    remove_file_if_regular(&final_cli)?;
                                    if let Err(e) = fs::rename(src_cli, &final_cli) {
                                        let _ = remove_file_if_regular(&staged_path);
                                        return Err(format!(
                                            "Could not finalize staged companion CLI file: {e}"
                                        ));
                                    }
                                }
                            }
                            Ok(())
                        })();
                        match promote_res {
                            Ok(()) => {
                                st.phase = UpdatePhase::ReadyToApply {
                                    update,
                                    staged_path: staged_path.clone(),
                                };
                                false
                            }
                            Err(err) => {
                                st.phase = UpdatePhase::Error(err);
                                true
                            }
                        }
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
        if should_delete_gen_temps {
            let _ = remove_file_if_regular(&gen_exe_path);
            if let Some(cli_tmp) = gen_cli_path {
                let _ = remove_file_if_regular(&cli_tmp);
            }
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
    let clean_lower = clean_path.to_ascii_lowercase();
    if clean_lower.contains("%2f") || clean_lower.contains("%5c") || clean_lower.contains("%00") {
        return None;
    }
    if clean_lower.split('/').any(|seg| {
        let decoded = seg.replace("%2e", ".");
        decoded == "." || decoded == ".."
    }) {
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
                && (matches_releases_prefix(path, &format!("/repos/{REPO_SLUG}/releases"))
                    || matches_releases_prefix(path, &format!("/repositories/{REPO_ID}/releases")))
        }
        UrlKind::ReleaseAsset => match host.as_str() {
            "github.com" => {
                let prefix = format!("/{REPO_SLUG}/releases/download/");
                path.len() > prefix.len() && starts_with_ignore_ascii_case(path, &prefix)
            }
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
    cancel: Option<&AtomicBool>,
) -> Result<ureq::Response, HttpGetError> {
    let mut url = initial_url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err(HttpGetError::Other("CANCELLED".into()));
        }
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

fn fetch_github_api_json(
    agent: &ureq::Agent,
    api_url: &str,
    ua: &str,
    max_bytes: usize,
) -> Result<serde_json::Value, String> {
    let resp = https_get_verified(
        agent,
        api_url,
        UrlKind::GitHubApi,
        ua,
        Some("application/vnd.github+json"),
        None,
    )
    .map_err(|e| format!("Could not check GitHub Releases: {}", e.into_message()))?;

    let mut api_raw = Vec::new();
    resp.into_reader()
        .take((max_bytes + 1) as u64)
        .read_to_end(&mut api_raw)
        .map_err(|e| format!("Could not read release metadata: {e}"))?;
    if api_raw.len() > max_bytes {
        return Err("GitHub release metadata exceeded safety size limit.".into());
    }
    serde_json::from_slice(&api_raw)
        .map_err(|e| format!("Could not parse release metadata: {e}"))
}

#[cfg(any(target_os = "macos", test))]
fn find_trusted_macos_dmg_asset(release: &serde_json::Value) -> Option<(&str, u64)> {
    let assets = release["assets"].as_array()?;
    assets.iter().find_map(|asset| {
        let name = asset["name"].as_str()?;
        if name.len() <= 4
            || name.starts_with('.')
            || name.contains(['/', '\\'])
            || !name.to_ascii_lowercase().ends_with(".dmg")
        {
            return None;
        }
        let size = asset["size"].as_u64()?;
        if size == 0 {
            return None;
        }
        let download_url = asset["browser_download_url"].as_str()?;
        if !is_allowed_download_url(download_url) {
            return None;
        }
        Some((name, size))
    })
}

#[cfg(any(target_os = "macos", test))]
fn parse_macos_release_update(
    release: &serde_json::Value,
    current: SemVer,
) -> Result<Option<AvailableUpdate>, String> {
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
    let Some((dmg_name, dmg_size)) = find_trusted_macos_dmg_asset(release) else {
        return Ok(None);
    };
    let version = format!("{}.{}.{}", tag_ver.major, tag_ver.minor, tag_ver.patch);
    let canonical_tag = if tag.trim().starts_with('v') {
        format!("v{version}")
    } else {
        version.clone()
    };
    let release_url = format!(
        "{}releases/tag/{canonical_tag}",
        crate::diagnostics::APPROVED_GITHUB_PREFIX
    );
    let notes = release["body"].as_str().map(sanitize_notes).unwrap_or_default();
    Ok(Some(AvailableUpdate {
        version,
        asset: dmg_name.to_owned(),
        sha256: String::new(),
        size: dmg_size,
        signature: String::new(),
        notes,
        download_url: release_url,
        companion_cli: None,
    }))
}

#[cfg(any(target_os = "macos", test))]
fn select_macos_update_from_releases(
    releases: &[serde_json::Value],
    current: SemVer,
) -> Option<AvailableUpdate> {
    releases
        .iter()
        .filter_map(|rel| parse_macos_release_update(rel, current).ok().flatten())
        .max_by_key(|u| SemVer::parse_canonical(&u.version))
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

    let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let release = fetch_github_api_json(&agent, &api_url, &ua, MAX_API_BYTES)?;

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
        if let Some(update) = parse_macos_release_update(&release, current)? {
            return Ok(Some(update));
        }
        let list_url = format!("https://api.github.com/repos/{repo}/releases?per_page=10");
        let releases_val =
            fetch_github_api_json(&agent, &list_url, &ua, MAX_RELEASES_LIST_API_BYTES)?;
        let releases = releases_val
            .as_array()
            .ok_or_else(|| "Could not parse GitHub releases list.".to_owned())?;
        Ok(select_macos_update_from_releases(releases, current))
    }

    #[cfg(not(target_os = "macos"))]
    {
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
        https_get_verified(&agent, manifest_url, UrlKind::ReleaseAsset, &ua, None, None)
            .map_err(|e| format!("Could not download update manifest: {}", e.into_message()))?;

    let mut raw = Vec::new();
    manifest_resp
        .into_reader()
        .take((MAX_MANIFEST_BYTES + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(|e| format!("Could not read update manifest: {e}"))?;
    let manifest = parse_manifest_bytes(&raw)?;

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

    let companion_cli = if let Some(comp) = manifest.companion()? {
        let cli_url = assets
            .iter()
            .find(|a| a["name"].as_str() == Some(comp.asset))
            .and_then(|a| a["browser_download_url"].as_str());
        if let Some(url) = cli_url {
            if !is_allowed_download_url(url) {
                return Err("Refused companion CLI asset from an untrusted download host.".into());
            }
            Some(CompanionUpdate {
                asset: comp.asset.to_owned(),
                sha256: comp.sha256.to_owned(),
                size: comp.size,
                signature: comp.signature.to_owned(),
                download_url: url.to_owned(),
            })
        } else {
            return Err(format!("Release {tag} does not include signed companion {}.", comp.asset));
        }
    } else {
        let local_cli_installed = std::env::current_exe()
            .ok()
            .and_then(|p| companion_cli_path_for_exe(&p))
            .is_some_and(|p| p.is_file());
        if release_requires_companion_cli(manifest_ver, local_cli_installed) {
            return Err(format!(
                "Release {tag} manifest is missing required signed companion {CLI_ASSET_NAME}."
            ));
        }
        None
    };

    Ok(Some(AvailableUpdate {
        version: manifest.version,
        asset: manifest.asset,
        sha256: manifest.sha256,
        size: manifest.size,
        signature: manifest.signature,
        notes: sanitize_notes(&manifest.notes),
        download_url: exe_url.to_owned(),
        companion_cli,
    }))
    }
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

fn companion_cli_path_for_exe(current_exe: &Path) -> Option<PathBuf> {
    current_exe.parent().map(|dir| dir.join(CLI_ASSET_NAME))
}

fn companion_cli_staged_path_for_staged_exe(staged_exe: &Path) -> Option<PathBuf> {
    staged_exe
        .parent()
        .map(|dir| staged_exe_path(&dir.join(CLI_ASSET_NAME)))
}

#[allow(clippy::too_many_arguments)]
fn stream_verified_pe_to_path(
    agent: &ureq::Agent,
    ua: &str,
    asset_name: &str,
    download_url: &str,
    expected_size: u64,
    expected_sha256: &str,
    dest_path: &Path,
    cancel: &AtomicBool,
    mut on_chunk: impl FnMut(u64),
) -> Result<(), String> {
    if !is_allowed_download_url(download_url) {
        return Err(format!("Refused download of {asset_name} from an untrusted host."));
    }
    remove_file_if_regular(dest_path)?;
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest_path)
        .map_err(|e| {
            format!(
                "Draftr cannot write to its app folder ({e}). Download the latest release manually from GitHub."
            )
        })?;

    let resp = https_get_verified(agent, download_url, UrlKind::ReleaseAsset, ua, None, Some(cancel))
        .map_err(|e| {
            let msg = e.into_message();
            if msg == "CANCELLED" {
                msg
            } else {
                format!("Could not download {asset_name}: {msg}")
            }
        })?;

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
        if downloaded > expected_size || downloaded > MAX_EXE_BYTES {
            return Err(format!("Downloaded {asset_name} exceeded the signed update size."));
        }
        if header_len < 2 {
            let take = (2 - header_len).min(n);
            header[header_len..header_len + take].copy_from_slice(&buf[..take]);
            header_len += take;
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])
            .map_err(|e| format!("Failed writing staged {asset_name}: {e}"))?;
        on_chunk(downloaded);
    }

    out.sync_all()
        .map_err(|e| format!("Failed flushing staged {asset_name} to disk: {e}"))?;
    drop(out);

    if cancel.load(Ordering::Acquire) {
        return Err("CANCELLED".into());
    }
    if downloaded != expected_size {
        return Err(format!(
            "Downloaded {asset_name} size ({downloaded} bytes) did not match signed size ({expected_size} bytes)."
        ));
    }
    if header != *b"MZ" {
        return Err(format!("Downloaded {asset_name} is not a valid Windows executable."));
    }
    let digest = hasher.finish();
    let actual_sha: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if actual_sha != expected_sha256 {
        return Err(format!("Downloaded {asset_name} failed SHA-256 verification."));
    }
    Ok(())
}

/// Enforces that `>= 1.18.0` releases cannot strip `cli_*` metadata when `draftr-cli.exe`
/// is installed locally, while preserving backward compatibility for `< 1.18.0` and single-exe setups.
#[cfg(any(not(target_os = "macos"), test))]
fn release_requires_companion_cli(manifest_ver: SemVer, local_cli_installed: bool) -> bool {
    local_cli_installed && manifest_ver >= SemVer { major: 1, minor: 18, patch: 0 }
}

fn gen_staged_path(final_staged: &Path, dl_gen: u64) -> PathBuf {
    let mut os = final_staged.as_os_str().to_os_string();
    os.push(format!(".{dl_gen}"));
    PathBuf::from(os)
}

fn download_and_verify_update_to(
    update: &AvailableUpdate,
    exe_dest: &Path,
    cli_dest: Option<&Path>,
    current_version: &str,
    public_key_b64: &str,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    let current = SemVer::parse_canonical(current_version)
        .ok_or_else(|| format!("Invalid local version '{current_version}'."))?;
    let manifest = update.to_signed_manifest();
    let manifest_ver = verify_manifest_signature(&manifest, public_key_b64)?;
    if manifest_ver <= current {
        return Err("Refused downgrade or duplicate update version.".into());
    }

    let total_bytes = update.size + update.companion_cli.as_ref().map_or(0, |c| c.size);
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(120))
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .build();
    let ua = format!("draftr/{current_version}");

    stream_verified_pe_to_path(
        &agent,
        &ua,
        &update.asset,
        &update.download_url,
        update.size,
        &update.sha256,
        exe_dest,
        cancel,
        |dl| on_progress(dl, total_bytes),
    )?;

    if let Some(comp) = &update.companion_cli {
        let cli_staged_buf;
        let cli_staged: &Path = match cli_dest {
            Some(p) => p,
            None => {
                cli_staged_buf = companion_cli_staged_path_for_staged_exe(exe_dest)
                    .ok_or_else(|| "Could not determine companion CLI staging path.".to_owned())?;
                &cli_staged_buf
            }
        };
        if let Err(err) = stream_verified_pe_to_path(
            &agent,
            &ua,
            &comp.asset,
            &comp.download_url,
            comp.size,
            &comp.sha256,
            cli_staged,
            cancel,
            |dl| on_progress(update.size.saturating_add(dl), total_bytes),
        ) {
            let _ = remove_file_if_regular(cli_staged);
            return Err(err);
        }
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

fn verify_pe_file_matches(
    path: &Path,
    expected_size: u64,
    expected_sha256: &str,
    label: &str,
) -> Result<(), String> {
    if is_symlink_or_reparse(path)? {
        return Err(format!("Refusing to install a symlink or reparse point ({label})."));
    }
    let mut file =
        File::open(path).map_err(|e| format!("Staged {label} file is missing: {e}"))?;
    let mut hasher = Context::new(&SHA256);
    let mut buf = [0_u8; 65_536];
    let mut total = 0_u64;
    let mut header = [0_u8; 2];
    let mut header_len = 0_usize;
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Could not read staged {label}: {e}"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > expected_size || total > MAX_EXE_BYTES {
            return Err(format!("Staged {label} file exceeded signed size."));
        }
        if header_len < 2 {
            let take = (2 - header_len).min(n);
            header[header_len..header_len + take].copy_from_slice(&buf[..take]);
            header_len += take;
        }
        hasher.update(&buf[..n]);
    }
    if total != expected_size {
        return Err(format!("Staged {label} size mismatch."));
    }
    if header != *b"MZ" {
        return Err(format!("Staged {label} is not a valid Windows executable."));
    }
    let digest = hasher.finish();
    let actual_sha: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if actual_sha != expected_sha256 {
        return Err(format!("Staged {label} failed SHA-256 verification."));
    }
    Ok(())
}

pub fn verify_staged_file(
    staged_path: &Path,
    update: &AvailableUpdate,
    current_version: &str,
    public_key_b64: &str,
) -> Result<(), String> {
    let current = SemVer::parse_canonical(current_version)
        .ok_or_else(|| format!("Invalid local version '{current_version}'."))?;
    let manifest = update.to_signed_manifest();
    let manifest_ver = verify_manifest_signature(&manifest, public_key_b64)?;
    if manifest_ver <= current {
        return Err("Refused downgrade or duplicate update version.".into());
    }
    verify_pe_file_matches(staged_path, update.size, &update.sha256, "update")?;
    if let Some(comp) = &update.companion_cli {
        let Some(cli_staged) = companion_cli_staged_path_for_staged_exe(staged_path) else {
            return Err("Could not determine companion CLI staging path.".into());
        };
        verify_pe_file_matches(&cli_staged, comp.size, &comp.sha256, "companion CLI")?;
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

/// Atomically swaps `current_exe` (and signed companion `draftr-cli.exe` when present)
/// with staged `.new` files, keeping `.old` backups for automatic rollback on any failure.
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

    swap_verified_binaries(current_exe, staged_path, update.companion_cli.is_some(), retry_rename, || {
        if launch_replacement {
            std::process::Command::new(current_exe)
                .arg("--after-update")
                .arg(std::process::id().to_string())
                .spawn()?;
        }
        Ok(())
    })
    }
}

// A successful rename alone does not establish that the previous pair is back.
// Read the old binaries once before touching either path, then again on failure.
fn installed_digest(path: &Path) -> Result<Option<ring::digest::Digest>, String> {
    if is_symlink_or_reparse(path)? {
        return Err(format!("Refusing to update a link at {}.", path.display()));
    }
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Could not open {}: {e}", path.display())),
    };
    let mut hasher = Context::new(&SHA256);
    let mut buffer = [0u8; 65536];
    loop {
        let n = file.read(&mut buffer).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        if n == 0 {
            return Ok(Some(hasher.finish()));
        }
        hasher.update(&buffer[..n]);
    }
}

struct BinarySwap {
    target: PathBuf,
    staged: PathBuf,
    backup: PathBuf,
    original: Option<ring::digest::Digest>,
    moved: bool,
    installed: bool,
}

impl BinarySwap {
    fn prepare(target: PathBuf, staged: PathBuf, optional: bool) -> Result<Self, String> {
        let backup = backup_exe_path(&target);
        let original = installed_digest(&target)?;
        if original.is_none() && (!optional || backup.try_exists().map_err(|e| e.to_string())?) {
            return Err(format!(
                "{} is missing. Check {} and restore the previous installation before updating.",
                target.display(), backup.display()
            ));
        }
        Ok(Self { target, staged, backup, original, moved: false, installed: false })
    }

    fn install(&mut self, rename: &impl Fn(&Path, &Path) -> std::io::Result<()>) -> Result<(), String> {
        if self.original.is_some() {
            rename(&self.target, &self.backup)
                .map_err(|e| format!("Could not move {} aside: {e}", self.target.display()))?;
            self.moved = true;
        }
        rename(&self.staged, &self.target)
            .map_err(|e| format!("Could not install {}: {e}", self.target.display()))?;
        self.installed = true;
        Ok(())
    }

    fn rollback(&self, rename: &impl Fn(&Path, &Path) -> std::io::Result<()>) -> Result<(), String> {
        let mut errors = Vec::new();
        if self.installed {
            if let Err(e) = rename(&self.target, &self.staged) {
                errors.push(format!("could not move the replacement aside ({e})"));
            }
        }
        if self.moved {
            if let Err(e) = rename(&self.backup, &self.target) {
                errors.push(format!("could not restore {} ({e})", self.backup.display()));
            }
        }
        match installed_digest(&self.target) {
            Ok(actual) if actual.as_ref().map(|d| d.as_ref()) == self.original.as_ref().map(|d| d.as_ref()) => return Ok(()),
            Ok(_) => errors.push("previous installation state does not match".into()),
            Err(e) => errors.push(e),
        }
        // An occupied target normally means .old is safe to clean on next launch.
        // Keep an unrestored original out of that cleanup namespace.
        let mut backup = self.backup.clone();
        if self.moved && self.target.exists() && self.backup.exists() {
            let mut recovery = self.target.as_os_str().to_owned();
            recovery.push(".recovery");
            let recovery = PathBuf::from(recovery);
            // A running CLI can deny renames but still allow reads. Keep a
            // verified copy outside the startup cleanup namespace in that case.
            let rescue = (|| -> Result<PathBuf, String> {
                let mut dest = recovery.clone();
                if dest.try_exists().map_err(|e| e.to_string())? {
                    dest = recovery.with_extension(format!("recovery.{}", std::process::id()));
                }
                let mut source = File::open(&self.backup).map_err(|e| e.to_string())?;
                let mut out = fs::OpenOptions::new().write(true).create_new(true)
                    .open(&dest).map_err(|e| e.to_string())?;
                std::io::copy(&mut source, &mut out).map_err(|e| e.to_string())?;
                out.sync_all().map_err(|e| e.to_string())?;
                drop(out);
                if installed_digest(&dest)?.as_ref().map(|d| d.as_ref()) != self.original.as_ref().map(|d| d.as_ref()) {
                    return Err("recovery copy did not match the original".into());
                }
                Ok(dest)
            })();
            match rescue {
                Ok(path) => backup = path,
                Err(e) => errors.push(format!("copy the .old backup before restarting Draftr ({e})")),
            }
        }
        Err(format!("{}: {}. Check {}.", self.target.display(), errors.join(", "), backup.display()))
    }
}

fn swap_verified_binaries(
    current_exe: &Path,
    staged_path: &Path,
    with_cli: bool,
    rename: impl Fn(&Path, &Path) -> std::io::Result<()>,
    launch: impl FnOnce() -> std::io::Result<()>,
) -> Result<(), String> {
    let mut binaries = Vec::new();
    if with_cli {
        let target = companion_cli_path_for_exe(current_exe)
            .ok_or("Could not determine companion CLI install path.")?;
        let staged = companion_cli_staged_path_for_staged_exe(staged_path)
            .ok_or("Could not determine companion CLI staging path.")?;
        binaries.push(BinarySwap::prepare(target, staged, true)?);
    }
    binaries.push(BinarySwap::prepare(current_exe.into(), staged_path.into(), false)?);
    for binary in &binaries {
        clear_or_retire_backup_with(&binary.backup, remove_file_if_regular)?;
    }
    let result = binaries.iter_mut().try_for_each(|binary| binary.install(&rename))
        .and_then(|_| launch().map_err(|e| format!("New Draftr update failed to launch: {e}")));
    if let Err(reason) = result {
        let failures: Vec<_> = binaries.iter().rev()
            .filter_map(|binary| binary.rollback(&rename).err())
            .collect();
        if failures.is_empty() {
            return Err(format!("{reason}. Update rolled back. Previous installation verified."));
        }
        return Err(format!(
            "Update rollback failed. {} Restore the previous files or reinstall the previous release. {reason}",
            failures.join(" ")
        ));
    }
    Ok(())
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
/// `<exe>.new` files next to `Draftr.exe` and companion `draftr-cli.exe` without blocking startup.
pub fn cleanup_update_files() {
    let Ok(current) = std::env::current_exe() else {
        return;
    };
    cleanup_update_files_for(&current);
}

fn cleanup_single_binary_update_files(target: &Path) {
    // A missing target can leave its only recoverable copy at .old.
    if !target.is_file() {
        return;
    }
    let backup = backup_exe_path(target);
    if backup.exists() {
        // Non-blocking single attempt so a long-lived IDE MCP session mapping `Draftr.exe.old`
        // never stalls cold startup by 1.5 s.
        let _ = remove_file_if_regular(&backup);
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
    let stale_new = staged_exe_path(target);
    if stale_new.exists() {
        let _ = remove_file_if_regular(&stale_new);
    }
    if let (Some(parent), Some(new_name)) = (
        stale_new.parent(),
        stale_new.file_name().and_then(|n| n.to_str()),
    ) {
        let prefix = format!("{new_name}.").to_ascii_lowercase();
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
}

fn cleanup_update_files_for(current: &Path) {
    cleanup_single_binary_update_files(current);
    if let Some(cli_target) = companion_cli_path_for_exe(current) {
        cleanup_single_binary_update_files(&cli_target);
    }
}

#[cfg(windows)]
fn normalized_exe_paths_match(actual: &str, expected: &Path) -> bool {
    let a = crate::storage::strip_verbatim_prefix(actual);
    let exp_lossy = expected.to_string_lossy();
    let e = crate::storage::strip_verbatim_prefix(&exp_lossy);
    a.eq_ignore_ascii_case(&e)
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
            normalized_exe_paths_match(&actual, expected_image)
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
    use crate::update_manifest::{canonical_payload, companion_payload, EXE_ASSET_NAME};
    use crate::update_manifest::MAX_NOTES_CHARS;
    use base64::Engine;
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
            cli_asset: None,
            cli_sha256: None,
            cli_size: None,
            cli_signature: None,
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
            companion_cli: None,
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
        let gen = mgr.download_gen.load(Ordering::Acquire);
        let gen_tmp = gen_staged_path(&staged, gen);
        fs::write(&gen_tmp, &fake_exe).unwrap();
        let tok_canceled = AtomicBool::new(true);
        mgr.finish_download(
            gen,
            &tok_canceled,
            update.clone(),
            staged.clone(),
            gen_tmp.clone(),
            None,
            Ok(()),
        );
        assert!(matches!(mgr.snapshot().phase, UpdatePhase::Available(_)));
        assert!(!gen_tmp.exists());
        assert!(!staged.exists());

        // ReadyToApply can be canceled/postponed back to Available cleanly.
        let gen2 = mgr.download_gen.load(Ordering::Acquire);
        let gen2_tmp = gen_staged_path(&staged, gen2);
        fs::write(&gen2_tmp, &fake_exe).unwrap();
        let tok_active = AtomicBool::new(false);
        mgr.finish_download(
            gen2,
            &tok_active,
            update,
            staged.clone(),
            gen2_tmp.clone(),
            None,
            Ok(()),
        );
        assert!(matches!(mgr.snapshot().phase, UpdatePhase::ReadyToApply { .. }));
        assert!(staged.exists());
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

    #[test]
    fn f13_slice1_rejects_mixed_encoded_traversal_urls() {
        for bad in [
            "https://github.com/Sczitzo/draftr/releases/download/v1.4.0/.%2e/Draftr.exe",
            "https://github.com/Sczitzo/draftr/releases/download/v1.4.0/%2e./Draftr.exe",
            "https://github.com/Sczitzo/draftr/releases/download/v1.4.0/%2E%2e/Draftr.exe",
            "https://github.com/Sczitzo/draftr/releases/download/v1.4.0/..%2fDraftr.exe",
            "https://github.com/Sczitzo/draftr/releases/download/v1.4.0/a%2Fb/Draftr.exe",
            "https://github.com/Sczitzo/draftr/releases/download/v1.4.0/a%5cb/Draftr.exe",
            "https://github.com/Sczitzo/draftr/releases/download/v1.4.0/Draftr%00.exe",
        ] {
            assert!(
                !is_allowed_download_url(bad),
                "expected traversal/encoded URL to be rejected: {bad}"
            );
        }
    }

    #[test]
    fn f13_slice2_cancel_immediately_returns_to_available() {
        let mgr = UpdateManager::new();
        let sample = AvailableUpdate {
            version: "1.99.0".into(),
            asset: EXE_ASSET_NAME.into(),
            sha256: "0".repeat(64),
            size: 2048,
            signature: "sig".into(),
            notes: "Test".into(),
            download_url: "https://github.com/Sczitzo/draftr/releases/download/v1.99.0/Draftr.exe"
                .into(),
            companion_cli: None,
        };
        {
            let mut st = mgr.state.lock().unwrap();
            st.phase = UpdatePhase::Downloading {
                update: sample.clone(),
                downloaded: 512,
                total: 2048,
            };
        }
        mgr.cancel_or_postpone();
        assert!(
            matches!(mgr.snapshot().phase, UpdatePhase::Available(ref u) if u.version == "1.99.0"),
            "cancel_or_postpone must transition Downloading -> Available immediately, got: {:?}",
            mgr.snapshot().phase
        );
    }

    #[test]
    fn update_rollback_verifies_both_paths_and_protects_unrestored_backups() {
        use std::io::{Error, ErrorKind};
        let root = std::env::temp_dir().join(format!(
            "draftr-rollback-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        for case in ["cli-install", "gui-move", "gui-install", "launch", "new-cli", "bad-restore",
                     "cli-lost", "both-lost", "cli-occupied"] {
            let dir = root.join(case);
            fs::create_dir_all(&dir).unwrap();
            let gui = dir.join("Draftr.exe");
            let cli = dir.join(CLI_ASSET_NAME);
            let staged = staged_exe_path(&gui);
            let staged_cli = staged_exe_path(&cli);
            fs::write(&gui, b"old GUI").unwrap();
            if case != "new-cli" {
                fs::write(&cli, b"old CLI").unwrap();
            }
            fs::write(&staged, b"next GUI").unwrap();
            fs::write(&staged_cli, b"next CLI").unwrap();
            let result = swap_verified_binaries(&gui, &staged, true, |from, to| {
                let denied = match case {
                    "cli-install" => from == staged_cli,
                    "gui-move" => from == gui,
                    "gui-install" => from == staged,
                    "cli-lost" => to == cli,
                    "both-lost" => from == backup_exe_path(&cli) || from == backup_exe_path(&gui),
                    "cli-occupied" => from == cli && to == staged_cli || from == backup_exe_path(&cli),
                    _ => false,
                };
                if denied {
                    return Err(Error::from(ErrorKind::PermissionDenied));
                }
                fs::rename(from, to)?;
                if case == "bad-restore" && from == backup_exe_path(&cli) {
                    fs::write(to, b"wrong CLI")?;
                }
                Ok(())
            }, || Err(Error::other("launch failure")));
            let message = result.unwrap_err();
            cleanup_update_files_for(&gui);
            if case == "both-lost" {
                assert!(message.contains("Draftr.exe.old"));
                assert_eq!(fs::read(backup_exe_path(&gui)).unwrap(), b"old GUI");
                assert!(!gui.exists());
            } else {
                assert_eq!(fs::read(&gui).unwrap(), b"old GUI");
            }
            if matches!(case, "cli-lost" | "both-lost" | "cli-occupied" | "bad-restore") {
                assert!(message.contains("rollback failed"), "{case}: {message}");
                assert!(message.contains(CLI_ASSET_NAME));
                assert!(!message.contains("rolled back"));
                if case == "cli-occupied" {
                    cleanup_single_binary_update_files(&cli);
                    assert!(message.contains("draftr-cli.exe.recovery"));
                    assert_eq!(fs::read(dir.join("draftr-cli.exe.recovery")).unwrap(), b"old CLI");
                } else if case != "bad-restore" {
                    assert!(!cli.exists());
                    assert_eq!(fs::read(backup_exe_path(&cli)).unwrap(), b"old CLI");
                    // A retry must not silently treat the missing CLI as a first install.
                    assert!(BinarySwap::prepare(cli.clone(), staged_cli, true).is_err());
                }
            } else {
                assert!(message.contains("rolled back"), "{case}: {message}");
                if case == "new-cli" {
                    assert!(!cli.exists());
                } else {
                    assert_eq!(fs::read(&cli).unwrap(), b"old CLI");
                }
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn f13_slice2_companion_cli_sign_verify_swap_and_verbatim_path() {
        #[cfg(windows)]
        assert!(normalized_exe_paths_match(
            r"G:\Apps\Draftr\Draftr.exe.old",
            Path::new(r"\\?\G:\Apps\Draftr\Draftr.exe.old"),
        ));

        let (pair, pub_b64) = test_keypair();
        let mut new_exe = vec![0x77_u8; 2048];
        new_exe[0] = b'M';
        new_exe[1] = b'Z';
        let mut new_cli = vec![0x88_u8; 1536];
        new_cli[0] = b'M';
        new_cli[1] = b'Z';

        let (mut manifest, mut update) = sign_bytes(&pair, "1.18.0", &new_exe, "Companion test");
        let mut c_ctx = Context::new(&SHA256);
        c_ctx.update(&new_cli);
        let cli_sha: String = c_ctx
            .finish()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let cli_sig_payload = companion_payload("1.18.0", CLI_ASSET_NAME, new_cli.len() as u64, &cli_sha);
        let cli_sig = base64::engine::general_purpose::STANDARD
            .encode(pair.sign(cli_sig_payload.as_bytes()).as_ref());

        manifest.cli_asset = Some(CLI_ASSET_NAME.into());
        manifest.cli_sha256 = Some(cli_sha.clone());
        manifest.cli_size = Some(new_cli.len() as u64);
        manifest.cli_signature = Some(cli_sig.clone());
        verify_manifest_signature(&manifest, &pub_b64).unwrap();

        // Partial companion metadata must be rejected.
        let mut partial = manifest.clone();
        partial.cli_signature = None;
        assert!(verify_manifest_signature(&partial, &pub_b64).is_err());

        // Tampered companion signature must be rejected.
        let mut bad_cli_sig = manifest.clone();
        bad_cli_sig.cli_size = Some(new_cli.len() as u64 + 1);
        assert!(verify_manifest_signature(&bad_cli_sig, &pub_b64).is_err());

        update.companion_cli = Some(CompanionUpdate {
            asset: CLI_ASSET_NAME.into(),
            sha256: cli_sha,
            size: new_cli.len() as u64,
            signature: cli_sig,
            download_url: "https://github.com/Sczitzo/draftr/releases/download/v1.18.0/draftr-cli.exe".into(),
        });

        let dir = std::env::temp_dir().join(format!("draftr_comp_swap_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cur_exe = dir.join("Draftr.exe");
        let cur_cli = dir.join("draftr-cli.exe");
        let stg_exe = staged_exe_path(&cur_exe);
        let stg_cli = staged_exe_path(&cur_cli);
        fs::write(&cur_exe, b"MZ_old_gui").unwrap();
        fs::write(&cur_cli, b"MZ_old_cli").unwrap();
        fs::write(&stg_exe, &new_exe).unwrap();
        fs::write(&stg_cli, &new_cli).unwrap();

        swap_and_relaunch(&cur_exe, &stg_exe, &update, "1.17.1", &pub_b64, false).unwrap();
        assert_eq!(fs::read(&cur_exe).unwrap(), new_exe);
        assert_eq!(fs::read(&cur_cli).unwrap(), new_cli);
        assert_eq!(fs::read(backup_exe_path(&cur_cli)).unwrap(), b"MZ_old_cli");

        cleanup_update_files_for(&cur_exe);
        assert!(!backup_exe_path(&cur_exe).exists());
        assert!(!backup_exe_path(&cur_cli).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn f13_review_cancel_then_retry_isolates_gen_staged_files_and_companion_floor() {
        let (pair, _pub_b64) = test_keypair();
        let mut fake_exe = vec![0x66_u8; 2048];
        fake_exe[0] = b'M';
        fake_exe[1] = b'Z';
        let (_, update) = sign_bytes(&pair, "1.18.0", &fake_exe, "Retry test");

        let dir = std::env::temp_dir().join(format!("draftr_retry_iso_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let staged = dir.join("Draftr.exe.new");
        let gen1_tmp = gen_staged_path(&staged, 1);
        let gen2_tmp = gen_staged_path(&staged, 2);
        fs::write(&gen1_tmp, b"MZ_gen1").unwrap();
        fs::write(&gen2_tmp, b"MZ_gen2").unwrap();
        fs::write(&staged, b"MZ_shared").unwrap();

        let mgr = UpdateManager::new();
        let tok1 = Arc::new(AtomicBool::new(false));
        {
            *mgr.active_cancel.lock().unwrap() = Arc::clone(&tok1);
            mgr.download_gen.store(1, Ordering::Release);
            mgr.state.lock().unwrap().phase = UpdatePhase::Downloading {
                update: update.clone(),
                downloaded: 10,
                total: 100,
            };
        }
        // User cancels gen 1 -> tok1 becomes true, phase returns to Available immediately.
        mgr.cancel_or_postpone();
        assert!(tok1.load(Ordering::Acquire), "old download token must stay canceled");

        // User immediately retries as gen 2 with a fresh cancel token.
        let tok2 = Arc::new(AtomicBool::new(false));
        {
            *mgr.active_cancel.lock().unwrap() = Arc::clone(&tok2);
            mgr.download_gen.store(2, Ordering::Release);
            mgr.state.lock().unwrap().phase = UpdatePhase::Downloading {
                update: update.clone(),
                downloaded: 20,
                total: 100,
            };
        }
        assert!(!tok2.load(Ordering::Acquire));

        // Obsolete gen 1 finishes late: must delete ONLY gen1_tmp and leave gen 2 + staged untouched.
        mgr.finish_download(1, &tok1, update.clone(), staged.clone(), gen1_tmp.clone(), None, Ok(()));
        assert!(!gen1_tmp.exists(), "obsolete gen 1 temp file must be cleaned up");
        assert!(gen2_tmp.exists(), "active gen 2 temp file must remain untouched");
        assert!(staged.exists(), "shared staged file must not be deleted by obsolete gen 1");
        assert!(
            matches!(mgr.snapshot().phase, UpdatePhase::Downloading { downloaded: 20, .. }),
            "obsolete gen 1 must not clobber gen 2 Downloading state"
        );

        // Verify v1.18+ companion-CLI stripping guard.
        assert!(release_requires_companion_cli(SemVer { major: 1, minor: 18, patch: 0 }, true));
        assert!(release_requires_companion_cli(SemVer { major: 2, minor: 0, patch: 0 }, true));
        assert!(!release_requires_companion_cli(SemVer { major: 1, minor: 17, patch: 9 }, true));
        assert!(!release_requires_companion_cli(SemVer { major: 1, minor: 18, patch: 0 }, false));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn macos_release_selection_requires_trusted_dmg_and_falls_back_past_windows_hotfix() {
        let current = SemVer { major: 1, minor: 24, patch: 1 };
        let win_only_1261 = serde_json::json!({
            "tag_name": "v1.26.1",
            "draft": false,
            "prerelease": false,
            "html_url": "https://github.com/Sczitzo/Draftr/releases/tag/v1.26.1",
            "body": "Windows hotfix",
            "assets": [
                {
                    "name": "Draftr-v1.26.1-windows-x64.zip",
                    "size": 733_403_489_u64,
                    "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/v1.26.1/Draftr-v1.26.1-windows-x64.zip"
                },
                {
                    "name": "update-manifest.json",
                    "size": 628_u64,
                    "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/v1.26.1/update-manifest.json"
                }
            ]
        });
        assert!(
            parse_macos_release_update(&win_only_1261, current).unwrap().is_none(),
            "Windows-only release without .dmg must not trigger a macOS update"
        );

        let cross_1270 = serde_json::json!({
            "tag_name": "v1.27.0",
            "draft": false,
            "prerelease": false,
            "html_url": "https://github.com/Sczitzo/Draftr/releases/tag/v1.27.0",
            "body": "Cross-platform release",
            "assets": [
                {
                    "name": "Draftr-v1.27.0-windows-x64.zip",
                    "size": 733_000_000_u64,
                    "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/v1.27.0/Draftr-v1.27.0-windows-x64.zip"
                },
                {
                    "name": "Draftr-v1.27.0-macos-arm64.dmg",
                    "size": 14_675_319_u64,
                    "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/v1.27.0/Draftr-v1.27.0-macos-arm64.dmg"
                }
            ]
        });
        let found = parse_macos_release_update(&cross_1270, current)
            .unwrap()
            .expect("cross-platform release with trusted .dmg must be accepted");
        assert_eq!(found.version, "1.27.0");
        assert_eq!(found.asset, "Draftr-v1.27.0-macos-arm64.dmg");
        assert_eq!(found.size, 14_675_319);
        assert_eq!(
            found.download_url,
            "https://github.com/Sczitzo/draftr/releases/tag/v1.27.0"
        );
        assert!(
            crate::diagnostics::validate_approved_github_url(&found.download_url).is_ok(),
            "canonical macOS release URL must pass APPROVED_GITHUB_PREFIX validation"
        );

        let win_only_1271 = serde_json::json!({
            "tag_name": "v1.27.1",
            "draft": false,
            "prerelease": false,
            "html_url": "https://github.com/Sczitzo/Draftr/releases/tag/v1.27.1",
            "body": "Windows-only hotfix",
            "assets": [
                {
                    "name": "Draftr-v1.27.1-windows-x64.zip",
                    "size": 733_000_000_u64,
                    "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/v1.27.1/Draftr-v1.27.1-windows-x64.zip"
                }
            ]
        });
        let old_1241 = serde_json::json!({
            "tag_name": "v1.24.1",
            "draft": false,
            "prerelease": false,
            "assets": [
                {
                    "name": "Draftr-v1.24.1-macos-arm64.dmg",
                    "size": 14_675_319_u64,
                    "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/v1.24.1/Draftr-v1.24.1-macos-arm64.dmg"
                }
            ]
        });
        let picked = select_macos_update_from_releases(
            &[win_only_1271.clone(), cross_1270.clone(), old_1241.clone()],
            current,
        )
        .expect("should skip Windows-only v1.27.1 and select v1.27.0");
        assert_eq!(picked.version, "1.27.0");
        assert!(
            select_macos_update_from_releases(
                &[win_only_1271, cross_1270, old_1241],
                SemVer { major: 1, minor: 27, patch: 0 },
            )
            .is_none()
        );

        // Adversarial / untrusted / draft / prerelease rejections.
        let bad_cases = [
            serde_json::json!({
                "tag_name": "v1.28.0",
                "draft": false,
                "prerelease": false,
                "assets": [{
                    "name": "Draftr-v1.28.0-macos-arm64.dmg",
                    "size": 14_000_000_u64,
                    "browser_download_url": "https://evil.example.com/Draftr.dmg"
                }]
            }),
            serde_json::json!({
                "tag_name": "v1.28.0",
                "draft": false,
                "prerelease": false,
                "assets": [{
                    "name": "Draftr-v1.28.0-macos-arm64.dmg",
                    "size": 0_u64,
                    "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/v1.28.0/Draftr-v1.28.0-macos-arm64.dmg"
                }]
            }),
            serde_json::json!({
                "tag_name": "v1.28.0",
                "draft": false,
                "prerelease": false,
                "assets": [{
                    "name": "../Draftr.dmg",
                    "size": 14_000_000_u64,
                    "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/v1.28.0/Draftr.dmg"
                }]
            }),
            serde_json::json!({
                "tag_name": "v1.28.0",
                "draft": false,
                "prerelease": false,
                "assets": [{
                    "name": ".dmg",
                    "size": 14_000_000_u64,
                    "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/v1.28.0/.dmg"
                }]
            }),
            serde_json::json!({
                "tag_name": "v1.28.0",
                "draft": true,
                "prerelease": false,
                "assets": [{
                    "name": "Draftr-v1.28.0-macos-arm64.dmg",
                    "size": 14_000_000_u64,
                    "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/v1.28.0/Draftr-v1.28.0-macos-arm64.dmg"
                }]
            }),
            serde_json::json!({
                "tag_name": "v1.28.0",
                "draft": false,
                "prerelease": true,
                "assets": [{
                    "name": "Draftr-v1.28.0-macos-arm64.dmg",
                    "size": 14_000_000_u64,
                    "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/v1.28.0/Draftr-v1.28.0-macos-arm64.dmg"
                }]
            }),
        ];
        for bad in &bad_cases {
            assert!(
                parse_macos_release_update(bad, current).unwrap().is_none(),
                "adversarial/untrusted release must be rejected: {bad}"
            );
        }

        // Verify releases list API allowlist, 1 MiB list cap, numeric SemVer selection across
        // unsorted/malformed entries, uppercase .DMG, second-asset fallback, and tag formats.
        const { assert!(MAX_RELEASES_LIST_API_BYTES >= 1024 * 1024); }
        assert!(is_allowed_url(
            "https://api.github.com/repos/Sczitzo/draftr/releases?per_page=10",
            UrlKind::GitHubApi
        ));
        assert!(is_allowed_url(
            "https://api.github.com/repositories/1472242417/releases?per_page=10",
            UrlKind::GitHubApi
        ));

        let v1_9 = serde_json::json!({
            "tag_name": "v1.9.0",
            "draft": false,
            "prerelease": false,
            "assets": [{
                "name": "Draftr-v1.9.0-macos-arm64.dmg",
                "size": 14_000_000_u64,
                "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/v1.9.0/Draftr-v1.9.0-macos-arm64.dmg"
            }]
        });
        let v1_10_multi_asset = serde_json::json!({
            "tag_name": " v1.10.0 ",
            "draft": false,
            "prerelease": false,
            "assets": [
                {
                    "name": "fake.dmg",
                    "size": 10_000_u64,
                    "browser_download_url": "https://evil.example.com/fake.dmg"
                },
                {
                    "name": "Draftr-v1.10.0-macos-arm64.DMG",
                    "size": 15_000_000_u64,
                    "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/v1.10.0/Draftr-v1.10.0-macos-arm64.DMG"
                }
            ]
        });
        let malformed_entry = serde_json::json!({ "draft": false });
        let uppercase_v_tag = serde_json::json!({
            "tag_name": "V9.9.9",
            "draft": false,
            "prerelease": false,
            "assets": [{
                "name": "Draftr-V9.9.9.dmg",
                "size": 15_000_000_u64,
                "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/V9.9.9/Draftr-V9.9.9.dmg"
            }]
        });
        let highest = select_macos_update_from_releases(
            &[malformed_entry, v1_9, uppercase_v_tag, v1_10_multi_asset],
            SemVer { major: 1, minor: 8, patch: 0 },
        )
        .expect("must skip malformed/invalid tags and pick numeric 1.10.0 over 1.9.0");
        assert_eq!(highest.version, "1.10.0");
        assert_eq!(highest.asset, "Draftr-v1.10.0-macos-arm64.DMG");
        assert_eq!(
            highest.download_url,
            "https://github.com/Sczitzo/draftr/releases/tag/v1.10.0"
        );

        let no_v_tag = serde_json::json!({
            "tag_name": "1.28.0",
            "draft": false,
            "prerelease": false,
            "assets": [{
                "name": "Draftr-1.28.0-macos-arm64.dmg",
                "size": 15_000_000_u64,
                "browser_download_url": "https://github.com/Sczitzo/Draftr/releases/download/1.28.0/Draftr-1.28.0-macos-arm64.dmg"
            }]
        });
        let parsed_no_v = parse_macos_release_update(&no_v_tag, current)
            .unwrap()
            .expect("canonical semver tag without v prefix should be accepted");
        assert_eq!(
            parsed_no_v.download_url,
            "https://github.com/Sczitzo/draftr/releases/tag/1.28.0"
        );
    }

    #[test]
    fn cargo_manifest_describes_windows_and_macos_within_five_keywords() {
        let desc = env!("CARGO_PKG_DESCRIPTION");
        assert!(desc.contains("Windows"), "Cargo.toml description missing Windows: {desc}");
        assert!(desc.contains("macOS"), "Cargo.toml description missing macOS: {desc}");

        let manifest = include_str!("../Cargo.toml");
        let kw_pos = manifest
            .find("\nkeywords")
            .expect("Cargo.toml must define keywords");
        let kw_tail = &manifest[kw_pos..];
        let start = kw_tail.find('[').expect("keywords missing '['");
        let end = kw_tail[start..].find(']').expect("keywords missing ']'") + start;
        let keywords: Vec<&str> = kw_tail[start + 1..end]
            .lines()
            .map(|line| line.split('#').next().unwrap_or(""))
            .flat_map(|line| line.split(','))
            .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\''))
            .filter(|s| !s.is_empty())
            .collect();
        assert!(
            keywords.len() <= 5,
            "Cargo.toml keywords must have <= 5 entries, found {}: {keywords:?}",
            keywords.len()
        );
        assert!(keywords.contains(&"windows"), "missing windows keyword: {keywords:?}");
        assert!(keywords.contains(&"macos"), "missing macos keyword: {keywords:?}");
    }
}
