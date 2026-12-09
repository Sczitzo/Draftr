//! Shared signed release manifest schema, canonical SemVer, PE/SHA-256 verification, and
//! Ed25519 signature verification used by both `src/updater.rs` and `src/bin/draftr_sign.rs`.
//!
//! Dual-signature compatibility design:
//! - `signature` signs `canonical_payload` (`listen-rs-update-v1\n...`), keeping `update-manifest.json`
//!   100% backward-compatible with v1.16.0/v1.17.1 updaters that only parse the main `Draftr.exe` fields.
//! - Optional `cli_*` fields are signed independently by `cli_signature` (`draftr-companion-v1\n...`),
//!   and `src/updater.rs` enforces that `>= 1.18.0` releases include a signed companion `draftr-cli.exe`
//!   whenever `draftr-cli.exe` is installed locally (preventing silent companion-CLI stripping).

use base64::Engine;
use ring::digest::{Context, SHA256};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

pub const EXE_ASSET_NAME: &str = "Draftr.exe";
pub const CLI_ASSET_NAME: &str = "draftr-cli.exe";
/// Base64-encoded 32-byte Ed25519 public key used to verify signed release manifests.
pub const UPDATE_PUBLIC_KEY_B64: &str = "9q484u2HNAx+XNPV0fyXm5rldUH+8Q2QR9fu1N4rFFM=";

pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
pub const MAX_NOTES_CHARS: usize = 160;
pub const MIN_EXE_BYTES: u64 = 1024;
pub const MAX_EXE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SemVer {
    /// Parses a release tag or version string (`v1.2.3` or `1.2.3`), rejecting prereleases
    /// and leading-zero components like `01.2.0`.
    #[allow(dead_code)]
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanionManifest<'a> {
    pub asset: &'a str,
    pub sha256: &'a str,
    pub size: u64,
    pub signature: &'a str,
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
    /// Optional signed companion `draftr-cli.exe` metadata (backward-compatible with v1.16/v1.17 updaters).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_signature: Option<String>,
}

impl SignedManifest {
    /// Returns `Ok(Some(companion))` when all four companion fields are present, `Ok(None)` when
    /// all four are absent (legacy manifest), or `Err` on partial/malformed companion metadata.
    pub fn companion(&self) -> Result<Option<CompanionManifest<'_>>, String> {
        match (
            self.cli_asset.as_deref(),
            self.cli_sha256.as_deref(),
            self.cli_size,
            self.cli_signature.as_deref(),
        ) {
            (None, None, None, None) => Ok(None),
            (Some(asset), Some(sha256), Some(size), Some(signature)) => Ok(Some(CompanionManifest {
                asset,
                sha256,
                size,
                signature,
            })),
            _ => Err("Update manifest has incomplete companion CLI metadata.".into()),
        }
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

pub fn companion_payload(version: &str, asset: &str, size: u64, sha256: &str) -> String {
    format!("draftr-companion-v1\n{version}\n{asset}\n{size}\n{sha256}\n")
}

pub fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn is_symlink_or_reparse(path: &Path) -> Result<bool, String> {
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

#[allow(dead_code)]
pub fn sha256_size_and_pe_check(path: &Path) -> Result<(String, u64), String> {
    if is_symlink_or_reparse(path)? {
        return Err(format!(
            "Refusing symlink or reparse point {}.",
            path.display()
        ));
    }
    let mut file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut ctx = Context::new(&SHA256);
    let mut buf = [0_u8; 65_536];
    let mut total = 0_u64;
    let mut header = [0_u8; 2];
    let mut header_len = 0_usize;
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > MAX_EXE_BYTES {
            return Err(format!(
                "executable {} exceeded maximum size ({MAX_EXE_BYTES} bytes)",
                path.display()
            ));
        }
        if header_len < 2 {
            let take = (2 - header_len).min(n);
            header[header_len..header_len + take].copy_from_slice(&buf[..take]);
            header_len += take;
        }
        ctx.update(&buf[..n]);
    }
    if !(MIN_EXE_BYTES..=MAX_EXE_BYTES).contains(&total) {
        return Err(format!(
            "executable {} size ({total} bytes) is outside allowed range ({MIN_EXE_BYTES}..={MAX_EXE_BYTES})",
            path.display()
        ));
    }
    if header != *b"MZ" {
        return Err(format!(
            "executable {} does not start with a valid Windows PE MZ header",
            path.display()
        ));
    }
    let digest = ctx.finish();
    let hex: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    Ok((hex, total))
}

#[allow(dead_code)]
pub fn read_manifest_file(path: &Path) -> Result<SignedManifest, String> {
    if is_symlink_or_reparse(path)? {
        return Err(format!(
            "Refusing symlink or reparse point manifest {}.",
            path.display()
        ));
    }
    let file = File::open(path).map_err(|e| format!("read manifest {}: {e}", path.display()))?;
    let mut raw = Vec::new();
    file.take((MAX_MANIFEST_BYTES + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(|e| format!("read manifest {}: {e}", path.display()))?;
    parse_manifest_bytes(&raw)
}

pub fn parse_manifest_bytes(raw: &[u8]) -> Result<SignedManifest, String> {
    if raw.len() > MAX_MANIFEST_BYTES {
        return Err("Update manifest exceeded the 64 KiB safety limit.".into());
    }
    serde_json::from_slice(raw).map_err(|e| format!("Update manifest is not valid JSON: {e}"))
}

pub fn verify_manifest_signature(
    manifest: &SignedManifest,
    public_key_b64: &str,
) -> Result<SemVer, String> {
    let ver = SemVer::parse_canonical(&manifest.version)
        .ok_or_else(|| format!("Invalid canonical update version '{}'.", manifest.version))?;
    if manifest.asset != EXE_ASSET_NAME {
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
    if manifest.notes != clean_notes {
        return Err("Update manifest 'notes' is not properly sanitized or exceeds 160 chars.".into());
    }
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

    if let Some(comp) = manifest.companion()? {
        if comp.asset != CLI_ASSET_NAME {
            return Err(format!("Unexpected companion CLI asset '{}'.", comp.asset));
        }
        if !(MIN_EXE_BYTES..=MAX_EXE_BYTES).contains(&comp.size) {
            return Err(format!(
                "Companion CLI size ({} bytes) is outside the allowed range.",
                comp.size
            ));
        }
        if !is_valid_sha256_hex(comp.sha256) {
            return Err("Companion CLI manifest has a malformed SHA-256 hash.".into());
        }
        let comp_sig = b64
            .decode(comp.signature.trim())
            .map_err(|_| "Companion CLI signature is malformed.".to_owned())?;
        if comp_sig.len() != 64 {
            return Err("Companion CLI signature has an invalid length.".into());
        }
        let comp_payload = companion_payload(&manifest.version, comp.asset, comp.size, comp.sha256);
        key.verify(comp_payload.as_bytes(), &comp_sig).map_err(|_| {
            "Companion CLI signature verification failed. Refusing to install.".to_owned()
        })?;
    }

    Ok(ver)
}
