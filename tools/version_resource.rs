//! Windows version details for every file Draftr ships.
//!
//! The build scripts of the app and of both live dictation helpers include this file, so all
//! four files carry the same product name and the one version in the root `Cargo.toml`.

use std::path::Path;

pub const PRODUCT: &str = "Draftr";
const COPYRIGHT: &str = "Copyright (c) 2026 Sczitzo";

#[allow(dead_code)] // Each build script needs only the kinds it builds.
pub enum Kind {
    App,
    Dll,
}

/// The `[package]` version in a `Cargo.toml`.
pub fn package_version(manifest: &str) -> Option<&str> {
    manifest
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "[package]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| {
            let value = line
                .strip_prefix("version")?
                .trim_start()
                .strip_prefix('=')?;
            value.trim().strip_prefix('"')?.split('"').next()
        })
}

/// `1.29.1` as the four numbers Windows wants.
fn four_numbers(version: &str) -> Option<[u16; 4]> {
    let core = version.split(['-', '+']).next()?;
    let mut numbers = [0; 4];
    let mut parts = core.split('.');
    for slot in numbers.iter_mut().take(3) {
        *slot = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

/// The resource script for one file. Every value is plain ASCII without quotes.
pub fn script(kind: Kind, file_name: &str, description: &str, version: &str) -> String {
    let [a, b, c, d] = four_numbers(version)
        .unwrap_or_else(|| panic!("{version} is not a major.minor.patch version"));
    let numbers = format!("{a},{b},{c},{d}");
    let file_type = match kind {
        Kind::App => "0x1L",
        Kind::Dll => "0x2L",
    };
    let internal = file_name
        .rsplit_once('.')
        .map_or(file_name, |(stem, _)| stem);
    let values = [
        ("CompanyName", "Sczitzo"),
        ("FileDescription", description),
        ("FileVersion", version),
        ("InternalName", internal),
        ("LegalCopyright", COPYRIGHT),
        ("OriginalFilename", file_name),
        ("ProductName", PRODUCT),
        ("ProductVersion", version),
    ]
    .iter()
    .map(|(key, value)| {
        assert!(
            value.is_ascii() && !value.contains(['"', '\\']),
            "{key}: {value}"
        );
        format!("      VALUE \"{key}\", \"{value}\\0\"\n")
    })
    .collect::<String>();
    format!(
        "1 VERSIONINFO\n\
         FILEVERSION {numbers}\n\
         PRODUCTVERSION {numbers}\n\
         FILEFLAGSMASK 0x3fL\n\
         FILEFLAGS 0x0L\n\
         FILEOS 0x40004L\n\
         FILETYPE {file_type}\n\
         FILESUBTYPE 0x0L\n\
         BEGIN\n  \
           BLOCK \"StringFileInfo\"\n  \
           BEGIN\n    \
             BLOCK \"040904b0\"\n    \
             BEGIN\n{values}    \
             END\n  \
           END\n  \
           BLOCK \"VarFileInfo\"\n  \
           BEGIN\n    \
             VALUE \"Translation\", 0x409, 1200\n  \
           END\n\
         END\n"
    )
}

/// Reads the shared version from the root `Cargo.toml` and rebuilds when it changes.
#[allow(dead_code)] // The app reads its own version from Cargo.
pub fn shared_version(root_manifest: &Path) -> String {
    println!("cargo:rerun-if-changed={}", root_manifest.display());
    let manifest = std::fs::read_to_string(root_manifest)
        .unwrap_or_else(|error| panic!("read {}: {error}", root_manifest.display()));
    package_version(&manifest)
        .unwrap_or_else(|| panic!("no version in {}", root_manifest.display()))
        .to_owned()
}

/// Compiles `<name>.rc` in `folder` with the Windows SDK and returns the `.res` file to link.
#[cfg(windows)]
pub fn compile(folder: &Path, name: &str, script: &str) -> std::path::PathBuf {
    use std::{env, fs, path::PathBuf, process::Command};

    let rc_file = format!("{name}.rc");
    let res_file = format!("{name}.res");
    fs::write(folder.join(&rc_file), script).expect("write the Windows resource script");
    let rc = find_msvc_tools::find_windows_sdk(env::consts::ARCH)
        .as_ref()
        .and_then(|sdk| {
            sdk.path()
                .map(|bin| bin.join("rc.exe"))
                .find(|path| path.is_file())
        })
        .unwrap_or_else(|| PathBuf::from("rc.exe"));
    let status = Command::new(rc)
        .current_dir(folder)
        .args(["/nologo", "/fo", &res_file, &rc_file])
        .status()
        .expect("run the Windows SDK resource compiler (rc.exe)");
    assert!(status.success(), "could not compile {rc_file}");
    folder.join(res_file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_the_package_version() {
        let manifest = "[workspace]\nversion = \"9.9.9\"\n[package]\nname = \"x\"\nversion = \"1.29.1\"\n[dependencies]\nversion = \"3\"\n";
        assert_eq!(package_version(manifest), Some("1.29.1"));
        assert_eq!(
            package_version("[package]\nname = \"x\"\n[a]\nversion = \"1.0.0\""),
            None
        );
    }

    #[test]
    fn versions_become_four_numbers() {
        assert_eq!(four_numbers("1.29.1"), Some([1, 29, 1, 0]));
        assert_eq!(four_numbers("2.0.0-beta.1"), Some([2, 0, 0, 0]));
        for bad in ["1.29", "1.2.3.4", "1.x.0", "70000.0.0", ""] {
            assert_eq!(four_numbers(bad), None, "{bad}");
        }
    }

    #[test]
    fn script_names_the_product_and_file() {
        let app = script(Kind::App, "draftr-cli.exe", "Draftr command line", "1.29.1");
        for wanted in [
            "FILEVERSION 1,29,1,0",
            "PRODUCTVERSION 1,29,1,0",
            "FILETYPE 0x1L",
            "VALUE \"ProductName\", \"Draftr\\0\"",
            "VALUE \"ProductVersion\", \"1.29.1\\0\"",
            "VALUE \"InternalName\", \"draftr-cli\\0\"",
            "VALUE \"OriginalFilename\", \"draftr-cli.exe\\0\"",
        ] {
            assert!(app.contains(wanted), "missing {wanted} in:\n{app}");
        }
        assert_eq!(app.matches("BEGIN").count(), app.matches("END\n").count());
        assert!(script(Kind::Dll, "a.dll", "x", "1.0.0").contains("FILETYPE 0x2L"));
    }
}
