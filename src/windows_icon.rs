//! Windows uses separate icons for a running window and a desktop shortcut.

use crate::{mark, storage};
use image::codecs::ico::{IcoEncoder, IcoFrame};
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows::core::{Interface, HRESULT, HSTRING};
use windows::Win32::{
    Foundation::{ERROR_UNABLE_TO_MOVE_REPLACEMENT_2, HANDLE, RPC_E_CHANGED_MODE},
    Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS},
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
    },
    UI::Shell::{
        FOLDERID_Desktop, IShellLinkW, SHChangeNotify, SHGetKnownFolderPath, ShellLink,
        KNOWN_FOLDER_FLAG, SHCNE_UPDATEITEM, SHCNF_FLUSHNOWAIT, SHCNF_PATHW, SLGP_RAWPATH,
    },
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        DestroyIcon, LoadImageW, SendMessageW, HICON, ICON_BIG, IMAGE_ICON, LR_DEFAULTSIZE,
        LR_LOADFROMFILE, WM_GETICON, WM_SETICON,
    },
};

pub struct WindowIcon {
    hwnd: HWND,
    icon: HICON,
    cache: PathBuf,
    desktop: bool,
}

impl WindowIcon {
    pub fn new(hwnd: isize, cache: PathBuf, desktop: bool) -> Self {
        Self {
            hwnd: hwnd as HWND,
            icon: null_mut(),
            cache,
            desktop,
        }
    }

    pub fn apply(&mut self, accent: [u8; 3]) {
        let asset = match themed_asset(&self.cache, accent, false) {
            Ok(asset) => asset,
            Err(error) => {
                eprintln!("could not write themed icon: {:?}", error.kind());
                return;
            }
        };
        let mut icon = load_icon(&asset);
        if icon.is_null() {
            if let Ok(rebuilt) = themed_asset(&self.cache, accent, true) {
                icon = load_icon(&rebuilt);
            }
        }
        if icon.is_null() {
            eprintln!("Windows could not load the themed icon");
            return;
        }
        // SAFETY: the root HWND belongs to the UI thread. Keep its new icon alive in self.
        unsafe {
            SendMessageW(self.hwnd, WM_SETICON, ICON_BIG as usize, icon as isize);
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
        self.icon = icon;
        if self.desktop {
            if let Err(error) = refresh_desktop_shortcut(&asset) {
                eprintln!("could not update desktop shortcut icon: {:?}", error.kind());
            }
        }
    }
}

fn load_icon(asset: &Path) -> HICON {
    let wide: Vec<u16> = asset.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the path stays live for the call, and neither flag shares ownership of the icon.
    unsafe {
        LoadImageW(
            null_mut(),
            wide.as_ptr(),
            IMAGE_ICON,
            0,
            0,
            LR_LOADFROMFILE | LR_DEFAULTSIZE,
        )
    }
}

impl Drop for WindowIcon {
    fn drop(&mut self) {
        if self.icon.is_null() {
            return;
        }
        // SAFETY: clear our icon if the window still uses it. Never free a Windows-owned icon.
        unsafe {
            if SendMessageW(self.hwnd, WM_GETICON, ICON_BIG as usize, 0) == self.icon as isize {
                SendMessageW(self.hwnd, WM_SETICON, ICON_BIG as usize, 0);
            }
            DestroyIcon(self.icon);
        }
    }
}

fn themed_asset(cache: &Path, accent: [u8; 3], rebuild: bool) -> io::Result<PathBuf> {
    let [red, green, blue] = accent;
    // Explorer can cache by filename, so each theme color has a stable, distinct path.
    let asset = cache.join(format!(
        "draftr-{}-{red:02x}{green:02x}{blue:02x}.ico",
        env!("CARGO_PKG_VERSION")
    ));
    if rebuild || !asset.is_file() {
        let frames = [16, 24, 32, 48, 64, 128, 256]
            .into_iter()
            .map(|size| {
                IcoFrame::as_png(
                    &mark::rgba(size, accent, None),
                    size,
                    size,
                    image::ExtendedColorType::Rgba8,
                )
            })
            .collect::<image::ImageResult<Vec<_>>>()
            .map_err(io::Error::other)?;
        let mut bytes = Vec::new();
        IcoEncoder::new(&mut bytes)
            .encode_images(&frames)
            .map_err(io::Error::other)?;
        std::fs::create_dir_all(cache)?;
        storage::atomic_write(&asset, &bytes)?;
    }
    Ok(asset)
}

struct ComScope(bool);

impl ComScope {
    fn enter() -> windows::core::Result<Self> {
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if result == RPC_E_CHANGED_MODE {
            return Ok(Self(false));
        }
        result.ok()?;
        Ok(Self(true))
    }
}

impl Drop for ComScope {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn refresh_desktop_shortcut(asset: &Path) -> io::Result<()> {
    let _com = ComScope::enter().map_err(io::Error::other)?;
    // SAFETY: the Shell provides a terminated string allocated for the caller to free.
    let desktop = unsafe {
        let folder =
            SHGetKnownFolderPath(&FOLDERID_Desktop, KNOWN_FOLDER_FLAG(0), HANDLE::default())
                .map_err(io::Error::other)?;
        let desktop = PathBuf::from(OsString::from_wide(folder.as_wide()));
        CoTaskMemFree(Some(folder.0.cast()));
        desktop
    };
    update_shortcut(
        &desktop.join("Draftr.lnk"),
        &std::env::current_exe()?,
        asset,
    )
    .map(|_| ())
}

fn read_path(buffer: &[u16]) -> PathBuf {
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    PathBuf::from(OsString::from_wide(&buffer[..end]))
}

fn same_path(first: &Path, second: &Path) -> bool {
    first.as_os_str().eq_ignore_ascii_case(second.as_os_str())
}

fn update_shortcut(shortcut: &Path, executable: &Path, asset: &Path) -> io::Result<bool> {
    let found = match std::fs::symlink_metadata(shortcut) {
        Ok(found) => found,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    if !found.file_type().is_file() || found.len() > 1024 * 1024 {
        return Ok(false);
    }
    let original = std::fs::read(shortcut)?;
    let shortcut_wide = HSTRING::from(shortcut.as_os_str());
    // SAFETY: COM is initialized, and GetPath only reads the stored link. Never resolve or launch it.
    let (link, persist) = unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(io::Error::other)?;
        let persist: IPersistFile = link.cast().map_err(io::Error::other)?;
        persist
            .Load(&shortcut_wide, STGM_READ)
            .map_err(io::Error::other)?;
        let mut target = [0u16; 32768];
        link.GetPath(&mut target, null_mut(), SLGP_RAWPATH.0 as u32)
            .map_err(io::Error::other)?;
        if !same_path(&read_path(&target), executable) {
            return Ok(false);
        }
        let mut existing = [0u16; 32768];
        let mut index = 0;
        link.GetIconLocation(&mut existing, &mut index)
            .map_err(io::Error::other)?;
        let current = read_path(&existing);
        let managed = current
            .parent()
            .zip(asset.parent())
            .is_some_and(|(a, b)| same_path(a, b))
            && current
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("draftr-") && name.ends_with(".ico"));
        if index != 0
            || same_path(&current, asset)
            || !(current.as_os_str().is_empty() || same_path(&current, executable) || managed)
        {
            return Ok(false);
        }
        link.SetIconLocation(&HSTRING::from(asset.as_os_str()), 0)
            .map_err(io::Error::other)?;
        (link, persist)
    };
    let staging = shortcut.with_file_name(format!(".Draftr-icon-{}.lnk", std::process::id()));
    let backup = staging.with_extension("backup");
    if backup.try_exists()? {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "shortcut backup exists",
        ));
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staging)?;
    let replace = (|| {
        unsafe { persist.Save(&HSTRING::from(staging.as_os_str()), false) }
            .map_err(io::Error::other)?;
        drop(persist);
        drop(link);
        if std::fs::read(shortcut)? != original {
            return Ok(false);
        }
        // Preserve the shortcut's file permissions and Windows alternate data streams.
        let result = unsafe {
            ReplaceFileW(
                &shortcut_wide,
                &HSTRING::from(staging.as_os_str()),
                &HSTRING::from(backup.as_os_str()),
                REPLACE_FILE_FLAGS(0),
                None,
                None,
            )
        };
        if let Err(error) = result {
            if error.code() == HRESULT::from_win32(ERROR_UNABLE_TO_MOVE_REPLACEMENT_2.0)
                && !shortcut.try_exists()?
            {
                std::fs::rename(&backup, shortcut)?;
            }
            return Err(io::Error::other(error));
        }
        let _ = std::fs::remove_file(&backup);
        unsafe {
            SHChangeNotify(
                SHCNE_UPDATEITEM,
                SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                Some(shortcut_wide.as_ptr().cast()),
                None,
            );
        }
        Ok(true)
    })();
    if !matches!(replace, Ok(true)) {
        let _ = std::fs::remove_file(&staging);
    }
    replace
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_updates_only_its_icon_and_skips_custom_or_unrelated_links() {
        let _com = ComScope::enter().unwrap();
        let root = std::env::temp_dir().join(format!("draftr-icon-test-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let first = themed_asset(&root, [0x52, 0xa5, 0xff], false).unwrap();
        let second = themed_asset(&root, [0xdf, 0x71, 0x82], false).unwrap();
        assert_ne!(first, second);
        assert_ne!(
            std::fs::read(&first).unwrap(),
            std::fs::read(&second).unwrap()
        );
        let executable = std::env::current_exe().unwrap();
        let shortcut = root.join("Draftr.lnk");
        let shortcut_wide = HSTRING::from(shortcut.as_os_str());
        let custom = root.join("custom.ico");
        let stream = shortcut.with_file_name("Draftr.lnk:DraftrIconTest");
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(executable.as_os_str()))
                .unwrap();
            link.SetArguments(&HSTRING::from("--isolated-sample"))
                .unwrap();
            let persist: IPersistFile = link.cast().unwrap();
            persist.Save(&shortcut_wide, true).unwrap();
            let has_streams = std::fs::write(&stream, b"keep").is_ok();

            assert!(!update_shortcut(&shortcut, &root.join("unrelated.exe"), &first).unwrap());
            assert!(update_shortcut(&shortcut, &executable, &first).unwrap());
            assert!(update_shortcut(&shortcut, &executable, &second).unwrap());
            assert!(!update_shortcut(&shortcut, &executable, &second).unwrap());
            if has_streams {
                assert_eq!(std::fs::read(&stream).unwrap(), b"keep");
            }

            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            let persist: IPersistFile = link.cast().unwrap();
            persist.Load(&shortcut_wide, STGM_READ).unwrap();
            let mut buffer = [0u16; 512];
            link.GetArguments(&mut buffer).unwrap();
            assert_eq!(read_path(&buffer), Path::new("--isolated-sample"));
            let mut index = 0;
            link.GetIconLocation(&mut buffer, &mut index).unwrap();
            assert!(same_path(&read_path(&buffer), &second));

            link.SetIconLocation(&HSTRING::from(custom.as_os_str()), 0)
                .unwrap();
            persist.Save(&shortcut_wide, true).unwrap();
        }
        let before = std::fs::read(&shortcut).unwrap();
        assert!(!update_shortcut(&shortcut, &executable, &first).unwrap());
        assert_eq!(std::fs::read(&shortcut).unwrap(), before);
        for file in [shortcut, first, second] {
            std::fs::remove_file(file).unwrap();
        }
        std::fs::remove_dir(root).unwrap();
    }
}
