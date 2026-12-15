//! Delivery of the optional Windows input binaries through the signed app.

use std::{
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};

const SETUP: &str = "draftr-live-input-setup.exe";
const SERVICE: &str = "draftr_live_input_service.dll";
const PROFILE_STATE: [&str; 5] = [
    "live-input-installed.txt",
    "live-input-profile-rollback.txt",
    "live-input-profile-rollback.enabled",
    "previous-input-profile.txt",
    "previous-input-profile.enabled",
];
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

struct Payload {
    helper: &'static [u8],
    service: &'static [u8],
}

const EMBEDDED: Payload = Payload {
    helper: include_bytes!(concat!(env!("OUT_DIR"), "/draftr-live-input-setup.exe")),
    service: include_bytes!(concat!(env!("OUT_DIR"), "/draftr_live_input_service.dll")),
};

pub(crate) fn setup_available(folder: &Path) -> bool {
    EMBEDDED.is_complete() || adjacent_setup(folder).is_ok()
}

pub(crate) fn prepare_setup(folder: &Path, install: bool) -> io::Result<PathBuf> {
    // The uninstaller must always use the helper belonging to the registered DLL.
    if !install || !EMBEDDED.is_complete() {
        return adjacent_setup(folder);
    }
    EMBEDDED.materialize(folder)
}

fn adjacent_setup(folder: &Path) -> io::Result<PathBuf> {
    let helper = folder.join(SETUP);
    if !regular_file(&helper)? || !regular_file(&folder.join(SERVICE))? {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "The Windows input setup files are missing.",
        ));
    }
    Ok(helper)
}

fn regular_metadata(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta)
            if meta.is_file() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 =>
        {
            Ok(Some(meta))
        }
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "A Windows input setup path is not a regular file.",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn regular_file(path: &Path) -> io::Result<bool> {
    Ok(regular_metadata(path)?.is_some())
}

fn matches_payload(path: &Path, bytes: &[u8]) -> io::Result<bool> {
    let Some(meta) = regular_metadata(path)? else {
        return Ok(false);
    };
    Ok(meta.len() == bytes.len() as u64 && fs::read(path)? == bytes)
}

impl Payload {
    fn is_complete(&self) -> bool {
        !self.helper.is_empty() && !self.service.is_empty()
    }

    fn materialize(&self, folder: &Path) -> io::Result<PathBuf> {
        let helper = folder.join(SETUP);
        let service = folder.join(SERVICE);
        let helper_matches = matches_payload(&helper, self.helper)?;
        let service_matches = matches_payload(&service, self.service)?;
        if helper_matches && service_matches {
            return Ok(helper);
        }

        // A rollback journal also exists while setup or removal is in progress.
        // The registered DLL may remain mapped in an editor after removal. In
        // that case the atomic replacement fails and setup must not continue.
        for name in PROFILE_STATE {
            if regular_file(&folder.join(name))? {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "Remove the current Windows input setup before installing these files.",
                ));
            }
        }

        for (path, payload, matches) in [
            (&service, self.service, service_matches),
            (&helper, self.helper, helper_matches),
        ] {
            if !matches {
                crate::storage::atomic_write(path, payload).map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        format!(
                            "Could not write {}. Close any app using it and try again. ({error})",
                            path.display()
                        ),
                    )
                })?;
            }
        }
        if !matches_payload(&helper, self.helper)? || !matches_payload(&service, self.service)? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The Windows input setup files failed verification.",
            ));
        }
        Ok(helper)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::windows::fs::OpenOptionsExt,
        sync::atomic::{AtomicUsize, Ordering},
    };

    const SAMPLE: Payload = Payload {
        helper: b"MZtest helper",
        service: b"MZtest service",
    };

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let name = format!(
                "draftr-input-pack-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let folder = std::env::temp_dir().join(name);
            fs::create_dir(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            // Only remove the known artifacts created by these tests.
            for name in [SETUP, SERVICE, PROFILE_STATE[0], PROFILE_STATE[1]] {
                let _ = fs::remove_file(self.0.join(name));
            }
            let _ = fs::remove_dir(&self.0);
        }
    }

    #[test]
    fn install_extracts_the_exact_pair_and_reuses_matching_files() {
        let folder = Temp::new();
        let helper = SAMPLE.materialize(&folder.0).unwrap();
        assert_eq!(helper, folder.0.join(SETUP));
        assert_eq!(fs::read(&helper).unwrap(), SAMPLE.helper);
        assert_eq!(fs::read(folder.0.join(SERVICE)).unwrap(), SAMPLE.service);
        fs::write(folder.0.join(PROFILE_STATE[0]), b"").unwrap();
        assert_eq!(SAMPLE.materialize(&folder.0).unwrap(), helper);
    }

    #[test]
    fn install_refuses_to_replace_binaries_when_registration_is_present() {
        let folder = Temp::new();
        let service = folder.0.join(SERVICE);
        fs::write(&service, b"older service").unwrap();
        fs::write(folder.0.join(PROFILE_STATE[1]), b"rollback state").unwrap();
        assert_eq!(
            SAMPLE.materialize(&folder.0).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(fs::read(&service).unwrap(), b"older service");
        assert!(!folder.0.join(SETUP).exists());
    }

    #[test]
    fn install_does_not_start_extraction_if_an_asset_path_is_invalid() {
        let folder = Temp::new();
        let service = folder.0.join(SERVICE);
        fs::create_dir(&service).unwrap();
        assert_eq!(
            SAMPLE.materialize(&folder.0).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(!folder.0.join(SETUP).exists());
        fs::remove_dir(service).unwrap();
    }

    #[test]
    fn removal_does_not_extract_a_missing_helper() {
        let folder = Temp::new();
        assert_eq!(
            prepare_setup(&folder.0, false).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert!(!folder.0.join(SETUP).exists());
        assert!(!folder.0.join(SERVICE).exists());
    }

    #[test]
    fn install_can_refresh_old_files_only_after_the_dll_is_unlocked() {
        let folder = Temp::new();
        let service = folder.0.join(SERVICE);
        fs::write(&service, b"old service").unwrap();
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&service)
            .unwrap();
        assert!(SAMPLE.materialize(&folder.0).is_err());
        assert!(!folder.0.join(SETUP).exists());
        drop(locked);
        assert_eq!(fs::read(&service).unwrap(), b"old service");

        SAMPLE.materialize(&folder.0).unwrap();
        assert_eq!(fs::read(service).unwrap(), SAMPLE.service);
        assert_eq!(fs::read(folder.0.join(SETUP)).unwrap(), SAMPLE.helper);
    }
}
