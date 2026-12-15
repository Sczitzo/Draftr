//! Release signing tool for Draftr auto-updates (Ed25519 via `ring`).
//!
//! Usage:
//!   draftr-sign keygen <private-key-path> [--force]
//!   draftr-sign sign [--key <private-key-path>] [--version <X.Y.Z>] \
//!                    --exe <path/to/Draftr.exe> [--cli-exe <path/to/draftr-cli.exe>] \
//!                    --out <path/to/update-manifest.json> [--notes "..."]
//!   draftr-sign verify --manifest <path/to/update-manifest.json> \
//!                      --exe <path/to/Draftr.exe> [--cli-exe <path/to/draftr-cli.exe>] \
//!                      [--version <X.Y.Z>] [--pubkey <b64>]

use base64::Engine;
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "../release_notes.rs"]
mod release_notes;
#[path = "../update_manifest.rs"]
mod update_manifest;

use update_manifest::{
    canonical_payload, companion_payload, read_manifest_file, sanitize_notes,
    sha256_size_and_pe_check, verify_manifest_signature, SemVer, SignedManifest, CLI_ASSET_NAME,
    EXE_ASSET_NAME, UPDATE_PUBLIC_KEY_B64,
};

fn resolve_notes(version: &str, explicit_notes: Option<&str>) -> String {
    if let Some(n) = explicit_notes.map(str::trim).filter(|s| !s.is_empty()) {
        return n.to_owned();
    }
    release_notes::for_version(version)
        .map(|entry| entry.summary.to_owned())
        .unwrap_or_default()
}

fn parse_canonical_semver(s: &str) -> Result<String, String> {
    let trimmed = s.trim().strip_prefix('v').unwrap_or(s.trim());
    if SemVer::parse_canonical(trimmed).is_none() {
        return Err(format!("invalid canonical SemVer version '{s}' (expected X.Y.Z)"));
    }
    Ok(trimmed.to_owned())
}

#[cfg(windows)]
fn restrict_file_to_current_user(path: &Path) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_ALL};
    use windows_sys::Win32::Security::{
        AddAccessAllowedAce, GetLengthSid, GetTokenInformation, InitializeAcl,
        InitializeSecurityDescriptor, SetFileSecurityW, SetSecurityDescriptorDacl, TokenUser, ACL,
        ACL_REVISION, DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
        SECURITY_DESCRIPTOR, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    const SECURITY_DESCRIPTOR_REVISION: u32 = 1;
    // ACCESS_ALLOWED_ACE header size (8 bytes) minus trailing SidStart DWORD (4 bytes) = 8 bytes overhead.
    const ACE_HEADER_OVERHEAD: usize = 16;

    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 || token.is_null() {
            return Err("OpenProcessToken failed while restricting key file permissions".into());
        }
        let mut needed = 0u32;
        let _ = GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
        if needed == 0 {
            CloseHandle(token);
            return Err("GetTokenInformation(TokenUser) returned 0 length".into());
        }
        let mut token_words = vec![0u64; (needed as usize).div_ceil(8)];
        let token_buf_len = (token_words.len() * std::mem::size_of::<u64>()) as u32;
        debug_assert_eq!(
            token_words
                .as_ptr()
                .align_offset(std::mem::align_of::<TOKEN_USER>()),
            0
        );
        let ok = GetTokenInformation(
            token,
            TokenUser,
            token_words.as_mut_ptr().cast(),
            token_buf_len,
            &mut needed,
        );
        CloseHandle(token);
        if ok == 0 {
            return Err("GetTokenInformation(TokenUser) failed".into());
        }
        // SAFETY: `token_words` is `u64`-aligned (>= `align_of::<TOKEN_USER>()`) and at least
        // `needed` bytes long, populated by `GetTokenInformation(TokenUser)`.
        let user = &*(token_words.as_ptr() as *const TOKEN_USER);
        let sid = user.User.Sid;
        let sid_len = GetLengthSid(sid) as usize;
        if sid_len == 0 {
            return Err("GetLengthSid returned 0".into());
        }

        // Align ACL byte length up to a 4-byte DWORD boundary (required by `InitializeAcl`).
        let acl_len = (std::mem::size_of::<ACL>() + ACE_HEADER_OVERHEAD + sid_len + 3) & !3;
        let mut acl_words = vec![0u32; acl_len / 4];
        debug_assert_eq!(
            acl_words
                .as_mut_ptr()
                .align_offset(std::mem::align_of::<ACL>()),
            0
        );
        // SAFETY: `acl_words` is `u32`-aligned (DWORD aligned per Win32 `InitializeAcl` contract)
        // and `acl_len` bytes long.
        let acl_ptr = acl_words.as_mut_ptr().cast::<ACL>();
        if InitializeAcl(acl_ptr, acl_len as u32, ACL_REVISION) == 0 {
            return Err("InitializeAcl failed".into());
        }
        if AddAccessAllowedAce(acl_ptr, ACL_REVISION, GENERIC_ALL, sid) == 0 {
            return Err("AddAccessAllowedAce failed".into());
        }

        let mut sd: SECURITY_DESCRIPTOR = std::mem::zeroed();
        if InitializeSecurityDescriptor(
            (&mut sd as *mut SECURITY_DESCRIPTOR).cast(),
            SECURITY_DESCRIPTOR_REVISION,
        ) == 0
        {
            return Err("InitializeSecurityDescriptor failed".into());
        }
        if SetSecurityDescriptorDacl(
            (&mut sd as *mut SECURITY_DESCRIPTOR).cast(),
            1,
            acl_ptr,
            0,
        ) == 0
        {
            return Err("SetSecurityDescriptorDacl failed".into());
        }
        if SetFileSecurityW(
            wide.as_ptr(),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            (&mut sd as *mut SECURITY_DESCRIPTOR).cast(),
        ) == 0
        {
            return Err("SetFileSecurityW failed while locking down private key ACL".into());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn restrict_file_to_current_user(_path: &Path) -> Result<(), String> {
    Ok(())
}

fn atomic_write_file(
    out: &Path,
    bytes: &[u8],
    allow_overwrite: bool,
    restrict_acl: bool,
) -> Result<(), String> {
    if update_manifest::is_symlink_or_reparse(out)? {
        return Err(format!("Refusing symlink or reparse point {}.", out.display()));
    }
    if !allow_overwrite && fs::symlink_metadata(out).is_ok() {
        return Err(format!(
            "refusing to overwrite existing {} (pass --force to overwrite)",
            out.display()
        ));
    }
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
        }
    }
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let tmp = out.with_extension(format!(
        "{}.{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| format!("create temp file {}: {e}", tmp.display()))?;

    // Lock down DACL on the empty 0-byte temp file BEFORE writing any secret key bytes
    // so the private key never exists on disk under inherited directory permissions.
    if restrict_acl {
        if let Err(err) = restrict_file_to_current_user(&tmp) {
            drop(file);
            let _ = fs::remove_file(&tmp);
            return Err(err);
        }
    }

    let write_res = (|| -> Result<(), String> {
        file.write_all(bytes)
            .map_err(|e| format!("write {}: {e}", out.display()))?;
        file.sync_all()
            .map_err(|e| format!("flush {}: {e}", out.display()))?;
        Ok(())
    })();
    drop(file);
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }

    let finish_res = if allow_overwrite {
        fs::rename(&tmp, out).map_err(|e| format!("replace {}: {e}", out.display()))
    } else {
        fs::hard_link(&tmp, out)
            .map_err(|e| format!("create {} (pass --force to overwrite): {e}", out.display()))
            .and_then(|()| {
                let _ = fs::remove_file(&tmp);
                Ok(())
            })
    };
    if finish_res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    finish_res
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

    atomic_write_file(out, format!("{priv_b64}\n").as_bytes(), force, true)?;

    // Print ONLY the public key (never print private key material).
    println!("Saved private key to: {}", out.display());
    println!("PUBLIC_KEY_B64={pub_b64}");
    Ok(())
}

fn load_keypair(key_arg: Option<&str>) -> Result<Ed25519KeyPair, String> {
    let raw_b64 = if let Some(path) = key_arg {
        if update_manifest::is_symlink_or_reparse(Path::new(path))? {
            return Err(format!("Refusing symlink signing key {path}."));
        }
        fs::read_to_string(path).map_err(|e| format!("read signing key {path}: {e}"))?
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

fn sign(
    key_path: Option<&str>,
    version: &str,
    asset: &str,
    exe_path: &Path,
    cli_exe_path: Option<&Path>,
    out_path: &Path,
    notes: &str,
) -> Result<(), String> {
    if asset != EXE_ASSET_NAME {
        return Err(format!(
            "unsupported --asset '{asset}' (expected {EXE_ASSET_NAME})"
        ));
    }
    let version = parse_canonical_semver(version)?;
    let pair = load_keypair(key_path)?;
    let (sha256, size) = sha256_size_and_pe_check(exe_path)?;
    let clean_notes = sanitize_notes(notes);
    let payload = canonical_payload(&version, asset, size, &sha256, &clean_notes);
    let sig = pair.sign(payload.as_bytes());

    let verifier = UnparsedPublicKey::new(&ED25519, pair.public_key().as_ref());
    verifier
        .verify(payload.as_bytes(), sig.as_ref())
        .map_err(|_| "self-verification of signature failed".to_owned())?;

    let b64 = base64::engine::general_purpose::STANDARD;
    let sig_b64 = b64.encode(sig.as_ref());
    let pub_b64 = b64.encode(pair.public_key().as_ref());

    let (cli_asset, cli_sha256, cli_size, cli_signature) = if let Some(cli_path) = cli_exe_path {
        let (c_sha, c_size) = sha256_size_and_pe_check(cli_path)?;
        let c_payload = companion_payload(&version, CLI_ASSET_NAME, c_size, &c_sha);
        let c_sig = pair.sign(c_payload.as_bytes());
        verifier
            .verify(c_payload.as_bytes(), c_sig.as_ref())
            .map_err(|_| "self-verification of companion CLI signature failed".to_owned())?;
        (
            Some(CLI_ASSET_NAME.to_owned()),
            Some(c_sha),
            Some(c_size),
            Some(b64.encode(c_sig.as_ref())),
        )
    } else {
        (None, None, None, None)
    };

    let manifest = SignedManifest {
        version: version.clone(),
        asset: asset.to_owned(),
        sha256: sha256.clone(),
        size,
        signature: sig_b64,
        notes: clean_notes,
        cli_asset,
        cli_sha256: cli_sha256.clone(),
        cli_size,
        cli_signature,
    };
    verify_manifest_signature(&manifest, &pub_b64)?;

    let pretty = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("serialize manifest: {e}"))?;
    atomic_write_file(out_path, format!("{pretty}\n").as_bytes(), true, false)?;

    println!("Signed {asset} v{version} ({size} bytes, sha256={sha256})");
    if let (Some(c_size), Some(c_sha)) = (cli_size, cli_sha256) {
        println!("Signed {CLI_ASSET_NAME} v{version} ({c_size} bytes, sha256={c_sha})");
    }
    println!("Wrote manifest: {}", out_path.display());
    println!("PUBLIC_KEY_B64={pub_b64}");
    Ok(())
}

fn verify_manifest(
    pubkey_b64: &str,
    manifest_path: &Path,
    exe_path: &Path,
    cli_exe_path: Option<&Path>,
    expected_version: Option<&str>,
) -> Result<(), String> {
    let manifest = read_manifest_file(manifest_path)?;
    let verified_ver = verify_manifest_signature(&manifest, pubkey_b64)?;

    if let Some(exp) = expected_version {
        let exp_str = parse_canonical_semver(exp)?;
        let exp_ver = SemVer::parse_canonical(&exp_str).unwrap();
        if verified_ver != exp_ver {
            return Err(format!(
                "manifest version '{}' does not match expected '{exp_str}'",
                manifest.version
            ));
        }
    }

    let (actual_sha, actual_size) = sha256_size_and_pe_check(exe_path)?;
    if actual_size != manifest.size {
        return Err(format!(
            "executable size mismatch: manifest={}, actual={actual_size}",
            manifest.size
        ));
    }
    if actual_sha != manifest.sha256 {
        return Err(format!(
            "executable sha256 mismatch: manifest={}, actual={actual_sha}",
            manifest.sha256
        ));
    }

    if let Some(cli_path) = cli_exe_path {
        let comp = manifest.companion()?.ok_or_else(|| {
            "manifest does not include companion draftr-cli.exe metadata".to_owned()
        })?;
        let (cli_actual_sha, cli_actual_size) = sha256_size_and_pe_check(cli_path)?;
        if cli_actual_size != comp.size {
            return Err(format!(
                "companion CLI size mismatch: manifest={}, actual={cli_actual_size}",
                comp.size
            ));
        }
        if cli_actual_sha != comp.sha256 {
            return Err(format!(
                "companion CLI sha256 mismatch: manifest={}, actual={cli_actual_sha}",
                comp.sha256
            ));
        }
    }

    println!(
        "Verified {} v{} ({actual_size} bytes, sha256={actual_sha}, Ed25519 signature OK)",
        manifest.asset, manifest.version
    );
    Ok(())
}

fn require_flag_value(flag: &str, args: &mut impl Iterator<Item = String>) -> String {
    match args.next() {
        Some(v) => v,
        None => {
            eprintln!("{flag} requires a value");
            std::process::exit(2);
        }
    }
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
            let mut asset = String::from(EXE_ASSET_NAME);
            let mut exe: Option<PathBuf> = None;
            let mut cli_exe: Option<PathBuf> = None;
            let mut out: Option<PathBuf> = None;
            let mut explicit_notes: Option<String> = None;
            while let Some(a) = args.next() {
                match a.as_str() {
                    "--key" => key = Some(require_flag_value("--key", &mut args)),
                    "--version" => version = require_flag_value("--version", &mut args),
                    "--asset" => asset = require_flag_value("--asset", &mut args),
                    "--exe" => exe = Some(PathBuf::from(require_flag_value("--exe", &mut args))),
                    "--cli-exe" => {
                        cli_exe = Some(PathBuf::from(require_flag_value("--cli-exe", &mut args)))
                    }
                    "--out" => out = Some(PathBuf::from(require_flag_value("--out", &mut args))),
                    "--notes" => explicit_notes = Some(require_flag_value("--notes", &mut args)),
                    other => {
                        eprintln!("Unknown flag: {other}");
                        std::process::exit(2);
                    }
                }
            }
            let notes = resolve_notes(&version, explicit_notes.as_deref());
            match (exe, out) {
                (Some(e), Some(o)) => sign(
                    key.as_deref(),
                    &version,
                    &asset,
                    &e,
                    cli_exe.as_deref(),
                    &o,
                    &notes,
                ),
                _ => Err(
                    "Usage: draftr-sign sign [--key <path>] [--version <X.Y.Z>] [--asset Draftr.exe] --exe <path> [--cli-exe <path>] --out <update-manifest.json> [--notes \"...\"]"
                        .into(),
                ),
            }
        }
        "verify" => {
            let mut manifest: Option<PathBuf> = None;
            let mut exe: Option<PathBuf> = None;
            let mut cli_exe: Option<PathBuf> = None;
            let mut expected_version: Option<String> = None;
            let mut pubkey = UPDATE_PUBLIC_KEY_B64.to_owned();
            while let Some(a) = args.next() {
                match a.as_str() {
                    "--manifest" => {
                        manifest = Some(PathBuf::from(require_flag_value("--manifest", &mut args)))
                    }
                    "--exe" => exe = Some(PathBuf::from(require_flag_value("--exe", &mut args))),
                    "--cli-exe" => {
                        cli_exe = Some(PathBuf::from(require_flag_value("--cli-exe", &mut args)))
                    }
                    "--version" => {
                        expected_version = Some(require_flag_value("--version", &mut args))
                    }
                    "--pubkey" => pubkey = require_flag_value("--pubkey", &mut args),
                    other => {
                        eprintln!("Unknown flag: {other}");
                        std::process::exit(2);
                    }
                }
            }
            match (manifest, exe) {
                (Some(m), Some(e)) => verify_manifest(
                    &pubkey,
                    &m,
                    &e,
                    cli_exe.as_deref(),
                    expected_version.as_deref(),
                ),
                _ => Err(
                    "Usage: draftr-sign verify --manifest <update-manifest.json> --exe <Draftr.exe> [--cli-exe <draftr-cli.exe>] [--version <X.Y.Z>] [--pubkey <b64>]"
                        .into(),
                ),
            }
        }
        other => Err(format!(
            "Unknown subcommand '{other}' (expected keygen, sign, or verify)"
        )),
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
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let key_file = dir.join("key.b64");
        let manifest_file = dir.join("update-manifest.json");
        keygen(&key_file, true).unwrap();
        // Second call without --force must fail rather than overwrite key.
        assert!(keygen(&key_file, false).is_err());

        let bad_exe = dir.join("not_pe.exe");
        fs::write(&bad_exe, vec![0_u8; 2048]).unwrap();
        assert!(sign(
            key_file.to_str(),
            "1.4.0",
            EXE_ASSET_NAME,
            &bad_exe,
            None,
            &manifest_file,
            "Notes"
        )
        .is_err());

        let mut good_exe = vec![0x55_u8; 2048];
        good_exe[0] = b'M';
        good_exe[1] = b'Z';
        let exe_file = dir.join("Draftr.exe");
        fs::write(&exe_file, &good_exe).unwrap();
        sign(
            key_file.to_str(),
            "1.4.0",
            EXE_ASSET_NAME,
            &exe_file,
            None,
            &manifest_file,
            "Notes\nLine 2",
        )
        .unwrap();

        let raw = fs::read_to_string(&manifest_file).unwrap();
        let val: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(val["version"], "1.4.0");
        assert_eq!(val["asset"], "Draftr.exe");
        assert_eq!(val["notes"], "Notes Line 2");
        assert!(val.get("cli_asset").is_none());

        for disallowed in ["Listen.exe", "Keywick.exe", "Evil.exe"] {
            assert!(sign(
                key_file.to_str(),
                "1.4.0",
                disallowed,
                &exe_file,
                None,
                &manifest_file,
                "Bad"
            )
            .is_err());
        }

        let _ = fs::remove_dir_all(&dir);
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
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let key_file = dir.join("key.b64");
        let manifest_file = dir.join("update-manifest.json");
        let exe_file = dir.join("Draftr.exe");
        let cli_file = dir.join("draftr-cli.exe");

        keygen(&key_file, true).unwrap();
        let pair = load_keypair(key_file.to_str()).unwrap();
        let pub_b64 =
            base64::engine::general_purpose::STANDARD.encode(pair.public_key().as_ref());

        let mut good_exe = vec![0x42_u8; 2048];
        good_exe[0] = b'M';
        good_exe[1] = b'Z';
        fs::write(&exe_file, &good_exe).unwrap();

        let mut good_cli = vec![0x33_u8; 1536];
        good_cli[0] = b'M';
        good_cli[1] = b'Z';
        fs::write(&cli_file, &good_cli).unwrap();

        sign(
            key_file.to_str(),
            "1.17.0",
            EXE_ASSET_NAME,
            &exe_file,
            Some(&cli_file),
            &manifest_file,
            "Release summary",
        )
        .unwrap();

        // Valid manifest + matching exe + matching companion cli + matching version must pass.
        verify_manifest(&pub_b64, &manifest_file, &exe_file, Some(&cli_file), Some("1.17.0"))
            .unwrap();
        // Wrong expected version must fail.
        assert!(verify_manifest(&pub_b64, &manifest_file, &exe_file, None, Some("1.16.0")).is_err());

        // Tampered exe bytes must fail.
        let mut tampered_exe = good_exe.clone();
        tampered_exe[100] ^= 0xFF;
        let bad_exe_file = dir.join("Draftr-bad.exe");
        fs::write(&bad_exe_file, &tampered_exe).unwrap();
        assert!(verify_manifest(&pub_b64, &manifest_file, &bad_exe_file, None, Some("1.17.0")).is_err());

        // Tampered companion CLI bytes must fail.
        let mut tampered_cli = good_cli.clone();
        tampered_cli[50] ^= 0xFF;
        let bad_cli_file = dir.join("draftr-cli-bad.exe");
        fs::write(&bad_cli_file, &tampered_cli).unwrap();
        assert!(verify_manifest(
            &pub_b64,
            &manifest_file,
            &exe_file,
            Some(&bad_cli_file),
            Some("1.17.0")
        )
        .is_err());

        // Tampered manifest notes must fail signature check.
        let mut manifest_val: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&manifest_file).unwrap()).unwrap();
        manifest_val["notes"] = serde_json::json!("Tampered notes");
        let bad_manifest = dir.join("bad-manifest.json");
        fs::write(
            &bad_manifest,
            serde_json::to_string_pretty(&manifest_val).unwrap(),
        )
        .unwrap();
        assert!(verify_manifest(&pub_b64, &bad_manifest, &exe_file, None, Some("1.17.0")).is_err());

        // Wrong public key must fail signature check.
        let other_key = dir.join("other-key.b64");
        keygen(&other_key, true).unwrap();
        let other_pair = load_keypair(other_key.to_str()).unwrap();
        let other_pub_b64 =
            base64::engine::general_purpose::STANDARD.encode(other_pair.public_key().as_ref());
        assert!(verify_manifest(&other_pub_b64, &manifest_file, &exe_file, None, Some("1.17.0")).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn f13_slice2_verify_rejects_v_prefix_uppercase_sha_and_oversized_manifest() {
        let dir = std::env::temp_dir().join(format!("draftr_sign_f13_s2_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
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
        fs::write(&exe_file, &good_exe).unwrap();

        sign(
            key_file.to_str(),
            "1.18.0",
            EXE_ASSET_NAME,
            &exe_file,
            None,
            &manifest_file,
            "Release summary",
        )
        .unwrap();

        let base: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&manifest_file).unwrap()).unwrap();

        // 1. "v1.18.0" must be rejected (updater.rs rejects non-canonical version).
        let mut v_prefixed = base.clone();
        v_prefixed["version"] = serde_json::json!("v1.18.0");
        let v_path = dir.join("v-prefixed.json");
        fs::write(&v_path, serde_json::to_string_pretty(&v_prefixed).unwrap()).unwrap();
        assert!(
            verify_manifest(&pub_b64, &v_path, &exe_file, None, Some("1.18.0")).is_err(),
            "draftr-sign verify must reject 'v1.18.0' just like updater.rs"
        );

        // 2. Uppercase hex sha256 must be rejected.
        let mut upper_sha = base.clone();
        upper_sha["sha256"] = serde_json::json!(base["sha256"].as_str().unwrap().to_uppercase());
        let u_path = dir.join("upper-sha.json");
        fs::write(&u_path, serde_json::to_string_pretty(&upper_sha).unwrap()).unwrap();
        assert!(
            verify_manifest(&pub_b64, &u_path, &exe_file, None, Some("1.18.0")).is_err(),
            "draftr-sign verify must reject uppercase hex sha256 just like updater.rs"
        );

        // 3. Oversized (> 64 KiB) manifest must be rejected.
        let mut big = serde_json::to_string(&base).unwrap();
        big.push_str(&" ".repeat(70 * 1024));
        let big_path = dir.join("oversized.json");
        fs::write(&big_path, big).unwrap();
        assert!(
            verify_manifest(&pub_b64, &big_path, &exe_file, None, Some("1.18.0")).is_err(),
            "draftr-sign verify must enforce 64 KiB manifest cap"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
