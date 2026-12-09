//! Release signing tool for Draftr auto-updates (Ed25519 via `ring`).
//!
//! Usage:
//!   draftr-sign keygen <private-key-path> [--force]
//!   draftr-sign sign [--key <private-key-path>] [--version <X.Y.Z>] \
//!                    --exe <path/to/Draftr.exe> --out <path/to/update-manifest.json> \
//!                    [--notes "..."]
//!   draftr-sign verify --manifest <path/to/update-manifest.json> \
//!                      --exe <path/to/Draftr.exe> [--version <X.Y.Z>] [--pubkey <b64>]

use base64::Engine;
use ring::digest::{Context, SHA256};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[path = "../release_notes.rs"]
mod release_notes;

const MIN_EXE_BYTES: u64 = 1024;
const MAX_EXE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_NOTES_CHARS: usize = 160;
/// Base64-encoded 32-byte Ed25519 public key matching `src/updater.rs::UPDATE_PUBLIC_KEY_B64`.
const DEFAULT_PUBLIC_KEY_B64: &str = "9q484u2HNAx+XNPV0fyXm5rldUH+8Q2QR9fu1N4rFFM=";

fn sanitize_notes(raw: &str) -> String {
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

fn resolve_notes(version: &str, explicit_notes: Option<&str>) -> String {
    if let Some(n) = explicit_notes.map(str::trim).filter(|s| !s.is_empty()) {
        return n.to_owned();
    }
    release_notes::for_version(version)
        .map(|entry| entry.summary.to_owned())
        .unwrap_or_default()
}

fn canonical_payload(version: &str, asset: &str, size: u64, sha256: &str, notes: &str) -> String {
    let clean_notes = sanitize_notes(notes);
    format!("listen-rs-update-v1\n{version}\n{asset}\n{size}\n{sha256}\n{clean_notes}\n")
}

fn sha256_size_and_pe_check(path: &Path) -> Result<(String, u64), String> {
    let mut file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut ctx = Context::new(&SHA256);
    let mut buf = [0_u8; 65_536];
    let mut total = 0_u64;
    let mut header = [0_u8; 2];
    let mut header_len = 0_usize;
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        if header_len < 2 {
            let take = (2 - header_len).min(n);
            header[header_len..header_len + take].copy_from_slice(&buf[..take]);
            header_len += take;
        }
        ctx.update(&buf[..n]);
        total += n as u64;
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

fn keygen(out: &Path, force: bool) -> Result<(), String> {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| "failed to generate Ed25519 keypair".to_owned())?;
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| "generated keypair could not be parsed".to_owned())?;
    let b64 = base64::engine::general_purpose::STANDARD;
    let priv_b64 = b64.encode(pkcs8.as_ref());
    let pub_b64 = b64.encode(pair.public_key().as_ref());

    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
        }
    }
    let mut file = if force {
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(out)
    } else {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(out)
    }
    .map_err(|e| format!("create private key {} (pass --force to overwrite): {e}", out.display()))?;

    file.write_all(format!("{priv_b64}\n").as_bytes())
        .map_err(|e| format!("write private key {}: {e}", out.display()))?;
    file.sync_all()
        .map_err(|e| format!("flush private key {}: {e}", out.display()))?;

    // Print ONLY the public key (never print private key material).
    println!("Saved private key to: {}", out.display());
    println!("PUBLIC_KEY_B64={pub_b64}");
    Ok(())
}

fn load_keypair(key_arg: Option<&str>) -> Result<Ed25519KeyPair, String> {
    let raw_b64 = if let Some(path) = key_arg {
        std::fs::read_to_string(path)
            .map_err(|e| format!("read signing key {path}: {e}"))?
    } else if let Ok(env_val) = std::env::var("DRAFTR_UPDATE_SIGNING_KEY") {
        env_val
    } else {
        return Err("Provide --key <path> or set DRAFTR_UPDATE_SIGNING_KEY".into());
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw_b64.trim())
        .map_err(|e| format!("invalid base64 signing key: {e}"))?;
    Ed25519KeyPair::from_pkcs8(&bytes)
        .map_err(|_| "invalid Ed25519 PKCS#8 private key".to_owned())
}

fn parse_canonical_semver(s: &str) -> Result<String, String> {
    let trimmed = s.trim().strip_prefix('v').unwrap_or(s.trim());
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() != 3
        || parts.iter().any(|p| {
            p.is_empty()
                || !p.bytes().all(|b| b.is_ascii_digit())
                || (p.len() > 1 && p.starts_with('0'))
        })
    {
        return Err(format!("invalid canonical SemVer version '{s}' (expected X.Y.Z)"));
    }
    Ok(trimmed.to_owned())
}

fn sign(
    key_path: Option<&str>,
    version: &str,
    asset: &str,
    exe_path: &Path,
    out_path: &Path,
    notes: &str,
) -> Result<(), String> {
    if asset != "Draftr.exe" {
        return Err(format!(
            "unsupported --asset '{asset}' (expected Draftr.exe)"
        ));
    }
    let version = parse_canonical_semver(version)?;
    let pair = load_keypair(key_path)?;
    let (sha256, size) = sha256_size_and_pe_check(exe_path)?;
    let clean_notes = sanitize_notes(notes);
    let payload = canonical_payload(&version, asset, size, &sha256, &clean_notes);
    let sig = pair.sign(payload.as_bytes());

    // Self-verify signature immediately before writing manifest.
    let verifier = UnparsedPublicKey::new(&ED25519, pair.public_key().as_ref());
    verifier
        .verify(payload.as_bytes(), sig.as_ref())
        .map_err(|_| "self-verification of signature failed".to_owned())?;

    let b64 = base64::engine::general_purpose::STANDARD;
    let sig_b64 = b64.encode(sig.as_ref());
    let pub_b64 = b64.encode(pair.public_key().as_ref());

    let manifest = serde_json::json!({
        "version": version,
        "asset": asset,
        "sha256": sha256,
        "size": size,
        "signature": sig_b64,
        "notes": clean_notes,
    });
    let pretty = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("serialize manifest: {e}"))?;
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
        }
    }
    std::fs::write(out_path, format!("{pretty}\n"))
        .map_err(|e| format!("write manifest {}: {e}", out_path.display()))?;
    println!("Signed {asset} v{version} ({size} bytes, sha256={sha256})");
    println!("Wrote manifest: {}", out_path.display());
    println!("PUBLIC_KEY_B64={pub_b64}");
    Ok(())
}

fn verify_manifest(
    pubkey_b64: &str,
    manifest_path: &Path,
    exe_path: &Path,
    expected_version: Option<&str>,
) -> Result<(), String> {
    let raw = std::fs::read_to_string(manifest_path)
        .map_err(|e| format!("read manifest {}: {e}", manifest_path.display()))?;
    let val: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("parse manifest {}: {e}", manifest_path.display()))?;
    let version_raw = val
        .get("version")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "manifest missing string 'version'".to_owned())?;
    let version = parse_canonical_semver(version_raw)?;
    if let Some(exp) = expected_version {
        let exp_ver = parse_canonical_semver(exp)?;
        if version != exp_ver {
            return Err(format!(
                "manifest version '{version}' does not match expected '{exp_ver}'"
            ));
        }
    }
    let asset = val
        .get("asset")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "manifest missing string 'asset'".to_owned())?;
    if asset != "Draftr.exe" {
        return Err(format!("unsupported manifest asset '{asset}' (expected Draftr.exe)"));
    }
    let expected_sha = val
        .get("sha256")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "manifest missing string 'sha256'".to_owned())?;
    let expected_size = val
        .get("size")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| "manifest missing integer 'size'".to_owned())?;
    let sig_b64 = val
        .get("signature")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "manifest missing string 'signature'".to_owned())?;
    let notes = val
        .get("notes")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if notes != sanitize_notes(notes) {
        return Err("manifest 'notes' is not properly sanitized or exceeds 160 chars".to_owned());
    }

    let (actual_sha, actual_size) = sha256_size_and_pe_check(exe_path)?;
    if actual_size != expected_size {
        return Err(format!(
            "executable size mismatch: manifest={expected_size}, actual={actual_size}"
        ));
    }
    if !actual_sha.eq_ignore_ascii_case(expected_sha) {
        return Err(format!(
            "executable sha256 mismatch: manifest={expected_sha}, actual={actual_sha}"
        ));
    }

    let b64 = base64::engine::general_purpose::STANDARD;
    let pub_bytes = b64
        .decode(pubkey_b64.trim())
        .map_err(|e| format!("invalid base64 public key: {e}"))?;
    let sig_bytes = b64
        .decode(sig_b64.trim())
        .map_err(|e| format!("invalid base64 signature: {e}"))?;
    let payload = canonical_payload(
        &version,
        asset,
        actual_size,
        &actual_sha.to_ascii_lowercase(),
        notes,
    );
    UnparsedPublicKey::new(&ED25519, &pub_bytes)
        .verify(payload.as_bytes(), &sig_bytes)
        .map_err(|_| "Ed25519 signature verification failed".to_owned())?;

    println!("Verified {asset} v{version} ({actual_size} bytes, sha256={actual_sha}, Ed25519 signature OK)");
    Ok(())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(cmd) = args.next() else {
        eprintln!("Usage: draftr-sign <keygen|sign|verify> ...");
        std::process::exit(2);
    };
    let result = match cmd.as_str() {
        "keygen" => {
            let mut out: Option<PathBuf> = None;
            let mut force = false;
            for a in args {
                if a == "--force" {
                    force = true;
                } else if a.starts_with('-') {
                    eprintln!("Unknown flag: {a}");
                    std::process::exit(2);
                } else if out.is_none() {
                    out = Some(PathBuf::from(a));
                } else {
                    eprintln!("Unexpected argument: {a}");
                    std::process::exit(2);
                }
            }
            match out {
                Some(path) => keygen(&path, force),
                None => Err("Usage: draftr-sign keygen <private-key-path> [--force]".into()),
            }
        }
        "sign" => {
            let mut key: Option<String> = None;
            let mut version: String = env!("CARGO_PKG_VERSION").to_owned();
            let mut asset = String::from("Draftr.exe");
            let mut exe: Option<PathBuf> = None;
            let mut out: Option<PathBuf> = None;
            let mut explicit_notes: Option<String> = None;
            while let Some(a) = args.next() {
                match a.as_str() {
                    "--key" => key = args.next(),
                    "--version" => {
                        let Some(v) = args.next() else {
                            eprintln!("--version requires a value");
                            std::process::exit(2);
                        };
                        version = v;
                    }
                    "--asset" => {
                        let Some(v) = args.next() else {
                            eprintln!("--asset requires a value");
                            std::process::exit(2);
                        };
                        asset = v;
                    }
                    "--exe" => exe = args.next().map(PathBuf::from),
                    "--out" => out = args.next().map(PathBuf::from),
                    "--notes" => explicit_notes = Some(args.next().unwrap_or_default()),
                    other => {
                        eprintln!("Unknown flag: {other}");
                        std::process::exit(2);
                    }
                }
            }
            let notes = resolve_notes(&version, explicit_notes.as_deref());
            match (exe, out) {
                (Some(e), Some(o)) => sign(key.as_deref(), &version, &asset, &e, &o, &notes),
                _ => Err(
                    "Usage: draftr-sign sign [--key <path>] [--version <X.Y.Z>] [--asset Draftr.exe] --exe <path> --out <update-manifest.json> [--notes \"...\"]"
                        .into(),
                ),
            }
        }
        "verify" => {
            let mut manifest: Option<PathBuf> = None;
            let mut exe: Option<PathBuf> = None;
            let mut expected_version: Option<String> = None;
            let mut pubkey = DEFAULT_PUBLIC_KEY_B64.to_owned();
            while let Some(a) = args.next() {
                match a.as_str() {
                    "--manifest" => manifest = args.next().map(PathBuf::from),
                    "--exe" => exe = args.next().map(PathBuf::from),
                    "--version" => {
                        let Some(v) = args.next() else {
                            eprintln!("--version requires a value");
                            std::process::exit(2);
                        };
                        expected_version = Some(v);
                    }
                    "--pubkey" => {
                        let Some(v) = args.next() else {
                            eprintln!("--pubkey requires a value");
                            std::process::exit(2);
                        };
                        pubkey = v;
                    }
                    other => {
                        eprintln!("Unknown flag: {other}");
                        std::process::exit(2);
                    }
                }
            }
            match (manifest, exe) {
                (Some(m), Some(e)) => {
                    verify_manifest(&pubkey, &m, &e, expected_version.as_deref())
                }
                _ => Err(
                    "Usage: draftr-sign verify --manifest <update-manifest.json> --exe <Draftr.exe> [--version <X.Y.Z>] [--pubkey <b64>]"
                        .into(),
                ),
            }
        }
        other => Err(format!("Unknown subcommand '{other}' (expected keygen, sign, or verify)")),
    };
    if let Err(err) = result {
        eprintln!("draftr-sign error: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_semver_rejects_leading_zeros_and_prerelease() {
        assert_eq!(parse_canonical_semver("v1.2.3").unwrap(), "1.2.3");
        assert!(parse_canonical_semver("01.2.0").is_err());
        assert!(parse_canonical_semver("1.2.0-rc.1").is_err());
    }

    #[test]
    fn keygen_and_sign_roundtrip_verifies_pe_and_rejects_non_pe() {
        let dir = std::env::temp_dir().join(format!("draftr_sign_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let key_file = dir.join("key.b64");
        let manifest_file = dir.join("update-manifest.json");
        keygen(&key_file, true).unwrap();
        // Second call without --force must fail rather than overwrite key.
        assert!(keygen(&key_file, false).is_err());

        let bad_exe = dir.join("not_pe.exe");
        std::fs::write(&bad_exe, vec![0_u8; 2048]).unwrap();
        assert!(sign(key_file.to_str(), "1.4.0", "Draftr.exe", &bad_exe, &manifest_file, "Notes").is_err());

        let mut good_exe = vec![0x55_u8; 2048];
        good_exe[0] = b'M';
        good_exe[1] = b'Z';
        let exe_file = dir.join("Draftr.exe");
        std::fs::write(&exe_file, &good_exe).unwrap();
        sign(key_file.to_str(), "1.4.0", "Draftr.exe", &exe_file, &manifest_file, "Notes\nLine 2").unwrap();

        let raw = std::fs::read_to_string(&manifest_file).unwrap();
        let val: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(val["version"], "1.4.0");
        assert_eq!(val["asset"], "Draftr.exe");
        assert_eq!(val["notes"], "Notes Line 2");

        for disallowed in ["Listen.exe", "Keywick.exe", "Evil.exe"] {
            assert!(sign(key_file.to_str(), "1.4.0", disallowed, &exe_file, &manifest_file, "Bad").is_err());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_notes_defaults_to_release_summary_and_respects_override() {
        let auto = resolve_notes(env!("CARGO_PKG_VERSION"), None);
        assert!(!auto.is_empty());
        assert_eq!(auto, release_notes::current().summary);
        assert_eq!(resolve_notes(env!("CARGO_PKG_VERSION"), Some("   ")), auto);
        assert_eq!(
            resolve_notes(env!("CARGO_PKG_VERSION"), Some("Custom note")),
            "Custom note"
        );
    }

    #[test]
    fn verify_accepts_signed_manifest_and_rejects_tampered_exe_notes_or_version() {
        let dir = std::env::temp_dir().join(format!(
            "draftr_sign_verify_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key_file = dir.join("key.b64");
        let manifest_file = dir.join("update-manifest.json");
        let exe_file = dir.join("Draftr.exe");

        keygen(&key_file, true).unwrap();
        let pair = load_keypair(key_file.to_str()).unwrap();
        let pub_b64 =
            base64::engine::general_purpose::STANDARD.encode(pair.public_key().as_ref());

        let mut good_exe = vec![0x42_u8; 2048];
        good_exe[0] = b'M';
        good_exe[1] = b'Z';
        std::fs::write(&exe_file, &good_exe).unwrap();

        sign(
            key_file.to_str(),
            "1.17.0",
            "Draftr.exe",
            &exe_file,
            &manifest_file,
            "Release summary",
        )
        .unwrap();

        // Valid manifest + matching exe + matching version must pass.
        verify_manifest(&pub_b64, &manifest_file, &exe_file, Some("1.17.0")).unwrap();
        // Wrong expected version must fail.
        assert!(verify_manifest(&pub_b64, &manifest_file, &exe_file, Some("1.16.0")).is_err());

        // Tampered exe bytes must fail.
        let mut tampered_exe = good_exe.clone();
        tampered_exe[100] ^= 0xFF;
        let bad_exe_file = dir.join("Draftr-bad.exe");
        std::fs::write(&bad_exe_file, &tampered_exe).unwrap();
        assert!(verify_manifest(&pub_b64, &manifest_file, &bad_exe_file, Some("1.17.0")).is_err());

        // Tampered manifest notes must fail signature check.
        let mut manifest_val: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&manifest_file).unwrap()).unwrap();
        manifest_val["notes"] = serde_json::json!("Tampered notes");
        let bad_manifest = dir.join("bad-manifest.json");
        std::fs::write(
            &bad_manifest,
            serde_json::to_string_pretty(&manifest_val).unwrap(),
        )
        .unwrap();
        assert!(verify_manifest(&pub_b64, &bad_manifest, &exe_file, Some("1.17.0")).is_err());

        // Wrong public key must fail signature check.
        let other_key = dir.join("other-key.b64");
        keygen(&other_key, true).unwrap();
        let other_pair = load_keypair(other_key.to_str()).unwrap();
        let other_pub_b64 =
            base64::engine::general_purpose::STANDARD.encode(other_pair.public_key().as_ref());
        assert!(verify_manifest(&other_pub_b64, &manifest_file, &exe_file, Some("1.17.0")).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
