//! Windows input profile setup for opt-in Draftr dictation and isolated trials.
use std::{
    ffi::{c_void, OsStr},
    fs,
    io::Write,
    os::windows::process::CommandExt,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use windows::{
    core::{s, w, GUID, PCWSTR, PWSTR},
    Win32::{
        Foundation::{
            FreeLibrary, LocalFree, BOOL, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND,
            ERROR_SUCCESS, HANDLE, HLOCAL, HWND, WAIT_ABANDONED, WAIT_OBJECT_0,
        },
        Security::{
            Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW},
            EqualSid, GetTokenInformation, TokenUser, PSID, TOKEN_QUERY, TOKEN_USER,
        },
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                COINIT_APARTMENTTHREADED,
            },
            LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
            Registry::{
                RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegOpenKeyExW,
                RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE,
                REG_CREATED_NEW_KEY, REG_CREATE_KEY_DISPOSITION, REG_OPTION_NON_VOLATILE, REG_SZ,
                RRF_RT_REG_SZ,
            },
            Threading::{
                CreateMutexW, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken,
                ReleaseMutex, WaitForSingleObject, INFINITE,
            },
        },
        UI::{
            Input::KeyboardAndMouse::HKL,
            Shell::{
                ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
            },
            TextServices::{
                CLSID_TF_CategoryMgr, CLSID_TF_InputProcessorProfiles, CLSID_TF_ThreadMgr,
                ITfCategoryMgr, ITfInputProcessorProfileMgr, ITfInputProcessorProfiles,
                ITfThreadMgr, GUID_TFCAT_TIP_KEYBOARD, TF_INPUTPROCESSORPROFILE,
                TF_IPPMF_FORPROCESS, TF_IPPMF_FORSESSION, TF_PROFILETYPE_INPUTPROCESSOR,
                TF_PROFILETYPE_KEYBOARDLAYOUT,
            },
            WindowsAndMessaging::{
                DispatchMessageW, PeekMessageW, SystemParametersInfoW, TranslateMessage, MSG,
                PM_REMOVE, SPI_GETTHREADLOCALINPUTSETTINGS, SW_HIDE,
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
            },
        },
    },
};

const TIP_ROOT: &str = r"Software\Microsoft\CTF\TIP";
const LEASE_DURATION: Duration = Duration::from_secs(360);
const INSTALL_MARKER: &str = "live-input-installed.txt";
const INSTALL_JOURNAL: &str = "live-input-profile-rollback.txt";

struct InputIdentity {
    class: GUID,
    profile: GUID,
    class_key: &'static str,
    tip_key: &'static str,
    tip: &'static str,
    name: &'static str,
    removed_check: &'static str,
}

const TRIAL: InputIdentity = InputIdentity {
    class: GUID::from_u128(0x366ef8f0_18a3_4ab6_b63b_21846a82cfc7),
    profile: GUID::from_u128(0x40fdc90d_0345_4195_82b0_0e90ead88b8d),
    class_key: r"Software\Classes\CLSID\{366EF8F0-18A3-4AB6-B63B-21846A82CFC7}",
    tip_key: r"Software\Microsoft\CTF\TIP\{366EF8F0-18A3-4AB6-B63B-21846A82CFC7}",
    tip: "{366EF8F0-18A3-4AB6-B63B-21846A82CFC7}{40FDC90D-0345-4195-82B0-0E90EAD88B8D}",
    name: "Draftr Live Dictation Trial",
    removed_check: "check-profile-removed",
};
const INSTALLED: InputIdentity = InputIdentity {
    class: GUID::from_u128(0x2966ad96_a02f_4e62_87d6_b87777ae24bf),
    profile: GUID::from_u128(0xdc94d91e_f04f_4c93_876f_2d00d801c478),
    class_key: r"Software\Classes\CLSID\{2966AD96-A02F-4E62-87D6-B87777AE24BF}",
    tip_key: r"Software\Microsoft\CTF\TIP\{2966AD96-A02F-4E62-87D6-B87777AE24BF}",
    tip: "{2966AD96-A02F-4E62-87D6-B87777AE24BF}{DC94D91E-F04F-4C93-876F-2D00D801C478}",
    name: "Draftr Live Dictation",
    removed_check: "check-installed-profile-removed",
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
struct Profile {
    kind: u32,
    language: u16,
    class: GUID,
    id: GUID,
    layout: isize,
}

impl Profile {
    fn for_service(identity: &InputIdentity, language: u16) -> Self {
        Self {
            kind: TF_PROFILETYPE_INPUTPROCESSOR,
            language,
            class: identity.class,
            id: identity.profile,
            layout: 0,
        }
    }

    fn active(manager: &ITfInputProcessorProfileMgr) -> Result<Self> {
        let mut profile = TF_INPUTPROCESSORPROFILE::default();
        unsafe { manager.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut profile)? };
        match profile.dwProfileType {
            TF_PROFILETYPE_INPUTPROCESSOR => Ok(Self {
                kind: profile.dwProfileType,
                language: profile.langid,
                class: profile.clsid,
                id: profile.guidProfile,
                layout: 0,
            }),
            TF_PROFILETYPE_KEYBOARDLAYOUT if !profile.hkl.0.is_null() => Ok(Self {
                kind: profile.dwProfileType,
                language: profile.langid,
                class: GUID::zeroed(),
                id: GUID::zeroed(),
                layout: profile.hkl.0 as isize,
            }),
            _ => Err("Windows did not report an active keyboard profile".into()),
        }
    }

    fn from_journal(path: &Path) -> Result<Self> {
        Self::parse_journal(&fs::read_to_string(path)?)
    }

    fn parse_journal(data: &str) -> Result<Self> {
        let fields: Vec<&str> = data.split_whitespace().collect();
        let [kind, language, class, id, layout] = fields.as_slice() else {
            return Err("Invalid profile rollback file".into());
        };
        let previous = Self {
            kind: kind.parse()?,
            language: language.parse()?,
            class: GUID::from_u128(class.parse()?),
            id: GUID::from_u128(id.parse()?),
            layout: layout.parse()?,
        };
        previous.validate_as_previous()
    }

    fn validate_as_previous(self) -> Result<Self> {
        if [TRIAL.class, INSTALLED.class].contains(&self.class) || self.language == 0 {
            return Err("Invalid previous keyboard profile".into());
        }
        match self.kind {
            TF_PROFILETYPE_INPUTPROCESSOR
                if self.class != GUID::zeroed()
                    && self.id != GUID::zeroed()
                    && self.layout == 0 =>
            {
                Ok(self)
            }
            TF_PROFILETYPE_KEYBOARDLAYOUT
                if self.class == GUID::zeroed()
                    && self.id == GUID::zeroed()
                    && self.layout != 0 =>
            {
                Ok(self)
            }
            _ => Err("Invalid previous keyboard profile".into()),
        }
    }

    fn save(self, path: &Path) -> Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        writeln!(
            file,
            "{} {} {} {} {}",
            self.kind,
            self.language,
            self.class.to_u128(),
            self.id.to_u128(),
            self.layout
        )?;
        file.sync_all()?;
        Ok(())
    }

    fn activate(self, manager: &ITfInputProcessorProfileMgr) -> Result<()> {
        let _services = ActiveTextServices::start()?;
        let flags = TF_IPPMF_FORSESSION | TF_IPPMF_FORPROCESS;
        unsafe {
            manager.ActivateProfile(
                self.kind,
                self.language,
                &self.class,
                &self.id,
                HKL(self.layout as *mut c_void),
                flags,
            )?;
        }
        for _ in 0..40 {
            unsafe {
                let mut message = MSG::default();
                while PeekMessageW(&mut message, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            if Self::active(manager)? == self {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err("Windows did not confirm the requested keyboard profile".into())
    }
}

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn exists(root: HKEY, path: &str) -> Result<bool> {
    let mut key = HKEY::default();
    let status = unsafe { RegOpenKeyExW(root, PCWSTR(wide(path).as_ptr()), 0, KEY_READ, &mut key) };
    match status {
        ERROR_SUCCESS => {
            drop(Key(key));
            Ok(true)
        }
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(false),
        other => {
            other.ok()?;
            unreachable!()
        }
    }
}

fn create(root: HKEY, path: &str) -> Result<(Key, bool)> {
    let mut key = HKEY::default();
    let mut disposition = REG_CREATE_KEY_DISPOSITION::default();
    unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR(wide(path).as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            Some(&mut disposition),
        )
        .ok()?
    };
    Ok((Key(key), disposition == REG_CREATED_NEW_KEY))
}

fn set_string(key: &Key, name: PCWSTR, value: impl AsRef<OsStr>) -> Result<()> {
    let encoded: Vec<u8> = wide(value)
        .iter()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    unsafe { RegSetValueExW(key.0, name, 0, REG_SZ, Some(&encoded)).ok()? };
    Ok(())
}

fn remove_class(identity: &InputIdentity) -> Result<()> {
    let status =
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide(identity.class_key).as_ptr())) };
    if status != ERROR_FILE_NOT_FOUND && status != ERROR_PATH_NOT_FOUND {
        status.ok()?;
    }
    Ok(())
}

fn add_class(identity: &InputIdentity, dll: &Path) -> Result<()> {
    let (class, newly_created) = create(HKEY_CURRENT_USER, identity.class_key)?;
    if !newly_created {
        return Err("The text service COM class is already registered".into());
    }
    let result = (|| {
        let (server, _) = create(class.0, "InprocServer32")?;
        set_string(&server, PCWSTR::null(), dll.as_os_str())?;
        set_string(
            &server,
            PCWSTR(wide("ThreadingModel").as_ptr()),
            "Apartment",
        )
    })();
    drop(class);
    if let Err(error) = result {
        remove_class(identity)
            .map_err(|rollback| format!("{error}; registry rollback: {rollback}"))?;
        return Err(error);
    }
    Ok(())
}

fn owns_class(identity: &InputIdentity, dll: &Path) -> Result<bool> {
    if !exists(HKEY_CURRENT_USER, identity.class_key)? {
        return Ok(false);
    }
    let key = wide(format!(r"{}\InprocServer32", identity.class_key));
    let mut buffer = vec![0u16; 32768];
    let mut bytes = (buffer.len() * 2) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
        .ok()?
    };
    let expected = wide(dll.as_os_str());
    if bytes as usize != expected.len() * 2 || buffer[..expected.len()] != expected {
        return Err(
            "The input registration points to a different DLL. No settings were removed.".into(),
        );
    }
    Ok(true)
}

fn per_app_input() -> Result<bool> {
    let mut local = BOOL::default();
    unsafe {
        SystemParametersInfoW(
            SPI_GETTHREADLOCALINPUTSETTINGS,
            0,
            Some((&mut local as *mut BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )?;
    }
    Ok(local.as_bool())
}

fn with_current_sid<T>(read: impl FnOnce(PSID) -> Result<T>) -> Result<T> {
    let mut token = HANDLE::default();
    let mut user = [0usize; 32];
    let mut used = 0;
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = OwnedHandle::from_raw_handle(token.0);
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenUser,
            Some(user.as_mut_ptr().cast()),
            std::mem::size_of_val(&user) as u32,
            &mut used,
        )?;
        read((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}

fn check_identity(expected_sid: &OsStr) -> Result<()> {
    let sid_text = wide(expected_sid);
    with_current_sid(|actual| unsafe {
        let mut expected = PSID::default();
        ConvertStringSidToSidW(PCWSTR(sid_text.as_ptr()), &mut expected)?;
        let same = EqualSid(actual, expected).is_ok();
        let _ = LocalFree(HLOCAL(expected.0));
        if !same {
            return Err(
                "Administrator consent must come from the same Windows account that started setup"
                    .into(),
            );
        }
        Ok(())
    })
}

fn current_sid_string() -> Result<String> {
    with_current_sid(|sid| unsafe {
        let mut rendered = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut rendered)?;
        let result = rendered.to_string();
        let _ = LocalFree(HLOCAL(rendered.0.cast()));
        Ok(result?)
    })
}

fn request_setup(command: &str) -> Result<()> {
    let executable = wide(std::env::current_exe()?.as_os_str());
    let parameters = wide(format!("{command} {}", current_sid_string()?));
    let mut request = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(executable.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut request)?;
        if request.hProcess.is_invalid() {
            return Err("Windows did not start the input setup".into());
        }
        let process = OwnedHandle::from_raw_handle(request.hProcess.0);
        let handle = HANDLE(process.as_raw_handle());
        if WaitForSingleObject(handle, INFINITE) != WAIT_OBJECT_0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let mut exit_code = 0;
        GetExitCodeProcess(handle, &mut exit_code)?;
        if exit_code != 0 {
            return Err("Windows input setup did not finish successfully".into());
        }
    }
    Ok(())
}

struct ActiveTextServices(ITfThreadMgr);

impl ActiveTextServices {
    fn start() -> Result<Self> {
        unsafe {
            let manager: ITfThreadMgr =
                CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER)?;
            manager.Activate()?;
            Ok(Self(manager))
        }
    }
}

impl Drop for ActiveTextServices {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Deactivate();
        }
    }
}

fn set_keyboard_choice(identity: &InputIdentity, language: u16, enabled: bool) -> Result<()> {
    // This API changes only the named keyboard profile. It does not set a default.
    const ILOT_DISABLED: u32 = 0x80;
    let spec = wide(format!("0x{language:04X}:{}", identity.tip));
    unsafe {
        let input = LoadLibraryExW(
            w!("input.dll"),
            HANDLE::default(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )?;
        let entry = GetProcAddress(input, s!("InstallLayoutOrTip"));
        let applied = entry.is_some_and(|function| {
            let install: unsafe extern "system" fn(PCWSTR, u32) -> BOOL =
                std::mem::transmute(function);
            install(
                PCWSTR(spec.as_ptr()),
                if enabled { 0 } else { ILOT_DISABLED },
            )
            .as_bool()
        });
        let _ = FreeLibrary(input);
        if !applied {
            return Err("Windows did not confirm the change to the Draftr keyboard choice".into());
        }
    }
    Ok(())
}

fn require_registration_access() -> Result<()> {
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(wide(TIP_ROOT).as_ptr()),
            0,
            KEY_WRITE,
            &mut key,
        )
    };
    status.ok().map_err(|error| {
        format!("Windows administrator approval is required for the Draftr profile: {error}")
    })?;
    drop(Key(key));
    Ok(())
}

struct Services {
    identity: &'static InputIdentity,
    profiles: ITfInputProcessorProfileMgr,
    categories: ITfCategoryMgr,
    registration: ITfInputProcessorProfiles,
}

impl Services {
    fn connect(identity: &'static InputIdentity) -> Result<Self> {
        unsafe {
            Ok(Self {
                identity,
                profiles: CoCreateInstance(
                    &CLSID_TF_InputProcessorProfiles,
                    None,
                    CLSCTX_INPROC_SERVER,
                )?,
                categories: CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)?,
                registration: CoCreateInstance(
                    &CLSID_TF_InputProcessorProfiles,
                    None,
                    CLSCTX_INPROC_SERVER,
                )?,
            })
        }
    }

    fn has_keyboard_category(&self) -> Result<bool> {
        unsafe {
            let entries = self
                .categories
                .EnumItemsInCategory(&GUID_TFCAT_TIP_KEYBOARD)?;
            loop {
                let mut item = [GUID::zeroed()];
                let mut fetched = 0;
                entries.Next(&mut item, Some(&mut fetched)).ok()?;
                if fetched == 0 {
                    return Ok(false);
                }
                if item[0] == self.identity.class {
                    return Ok(true);
                }
            }
        }
    }

    fn tip_registered(&self) -> Result<bool> {
        Ok(exists(HKEY_LOCAL_MACHINE, self.identity.tip_key)?
            || exists(HKEY_CURRENT_USER, self.identity.tip_key)?)
    }

    fn registration_ready(&self, dll: &Path) -> Result<bool> {
        Ok(owns_class(self.identity, dll)?
            && self.tip_registered()?
            && self.has_keyboard_category()?)
    }

    fn registration_missing(&self) -> Result<bool> {
        Ok(!exists(HKEY_CURRENT_USER, self.identity.class_key)?
            && !exists(HKEY_LOCAL_MACHINE, self.identity.class_key)?
            && !self.tip_registered()?
            && !self.has_keyboard_category()?)
    }

    fn register(&self, dll: &Path, journal: &Path) -> Result<()> {
        let identity = self.identity;
        if per_app_input()? {
            return Err(
                "Draftr cannot safely restore separate keyboard profiles for each app".into(),
            );
        }
        require_registration_access()?;
        if self.has_keyboard_category()? {
            return Err("The Draftr keyboard category already exists".into());
        }
        for (root, key) in [
            (HKEY_CURRENT_USER, identity.class_key),
            (HKEY_LOCAL_MACHINE, identity.class_key),
            (HKEY_CURRENT_USER, identity.tip_key),
            (HKEY_LOCAL_MACHINE, identity.tip_key),
        ] {
            if exists(root, key)? {
                return Err("The Draftr input service is already registered".into());
            }
        }
        let previous = Profile::active(&self.profiles)?.validate_as_previous()?;
        previous.save(journal)?;
        if let Err(error) = add_class(identity, dll) {
            if !exists(HKEY_CURRENT_USER, identity.class_key)? {
                fs::remove_file(journal)?;
            }
            return Err(error);
        }
        let profile = Profile::for_service(identity, previous.language);
        let install = (|| {
            let description: Vec<u16> = identity.name.encode_utf16().collect();
            unsafe {
                self.profiles
                    .RegisterProfile(
                        &identity.class,
                        profile.language,
                        &identity.profile,
                        &description,
                        &[],
                        0,
                        HKL::default(),
                        0,
                        false,
                        0,
                    )
                    .map_err(|e| format!("RegisterProfile: {e}"))?;
                self.categories
                    .RegisterCategory(&identity.class, &GUID_TFCAT_TIP_KEYBOARD, &identity.class)
                    .map_err(|e| format!("RegisterCategory: {e}"))?;
            }
            Ok(())
        })();
        if let Err(error) = install {
            self.leave(dll, journal)
                .map_err(|rollback| format!("{error}; rollback: {rollback}"))?;
            return Err(error);
        }
        Ok(())
    }

    fn enable(&self, dll: &Path, journal: &Path, preserve_active: bool) -> Result<()> {
        if per_app_input()? || !self.registration_ready(dll)? {
            return Err("Windows has not confirmed the Draftr input registration".into());
        }
        let previous = Profile::from_journal(journal)?;
        if Profile::active(&self.profiles)? != previous {
            return Err("The active keyboard profile changed during setup".into());
        }
        let enable_record = journal.with_extension("enabled");
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(enable_record)?;
        set_keyboard_choice(self.identity, previous.language, true)?;
        if preserve_active {
            let active = Profile::active(&self.profiles)?;
            if active == Profile::for_service(self.identity, previous.language) {
                previous.activate(&self.profiles)?;
            }
        }
        Ok(())
    }

    fn leave(&self, dll: &Path, journal: &Path) -> Result<()> {
        let identity = self.identity;
        let previous = Profile::from_journal(journal)?;
        let profile = Profile::for_service(identity, previous.language);
        let owns_class = owns_class(identity, dll)?;
        let owns_tip = self.tip_registered()?;
        let owns_category = self.has_keyboard_category()?;
        if (owns_tip || owns_category) && !owns_class {
            return Err("The text service exists without its verified COM registration".into());
        }
        let active = Profile::active(&self.profiles)?;
        let expected = if active == profile { previous } else { active };
        let enable_record = journal.with_extension("enabled");
        if enable_record.try_exists()? {
            // The enable operation may have partially succeeded even if it returned an error.
            set_keyboard_choice(identity, profile.language, false)?;
            fs::remove_file(enable_record)?;
        }
        if Profile::active(&self.profiles)? != expected {
            if per_app_input()? {
                return Err(
                    "Per-app keyboard settings changed. The rollback file is still available."
                        .into(),
                );
            }
            expected.activate(&self.profiles)?;
        }
        if owns_category {
            unsafe {
                self.categories.UnregisterCategory(
                    &identity.class,
                    &GUID_TFCAT_TIP_KEYBOARD,
                    &identity.class,
                )?;
            }
        }
        if owns_tip {
            unsafe {
                // Unregister also removes any language profile left by a partial setup.
                let _ = self.profiles.UnregisterProfile(
                    &identity.class,
                    profile.language,
                    &identity.profile,
                    0,
                );
                if self.tip_registered()? {
                    self.registration.Unregister(&identity.class)?;
                }
            }
        }
        if identity.class == INSTALLED.class
            || self.tip_registered()?
            || self.has_keyboard_category()?
        {
            verify_in_fresh_process(identity.removed_check)?;
        }
        if owns_class {
            remove_class(identity)?;
        }
        if exists(HKEY_CURRENT_USER, identity.class_key)?
            || Profile::active(&self.profiles)? != expected
        {
            return Err("Windows did not confirm removal and the expected keyboard profile".into());
        }
        fs::remove_file(journal)?;
        println!(
            "{}",
            if expected == previous {
                "status=previous_profile_restored"
            } else {
                "status=new_keyboard_choice_preserved"
            }
        );
        Ok(())
    }
}

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn verify_in_fresh_process(command: &str) -> Result<()> {
    // Windows can cache this catalog for the lifetime of the caller that removed it.
    // A fresh process reads the catalog before we discard the rollback file.
    let executable = std::env::current_exe()?;
    let expires = Instant::now() + Duration::from_secs(5);
    loop {
        let result = Command::new(&executable)
            .arg(command)
            .creation_flags(CREATE_NO_WINDOW)
            .output()?;
        if result.status.success() {
            return Ok(());
        }
        if Instant::now() >= expires {
            return Err(String::from_utf8_lossy(&result.stderr)
                .trim()
                .to_owned()
                .into());
        }
        std::thread::sleep(Duration::from_millis(220));
    }
}

struct SetupLock(OwnedHandle);

impl SetupLock {
    fn acquire() -> Result<Self> {
        // The OS releases the mutex when the process exits, including partial setup.
        unsafe {
            let raw = CreateMutexW(None, false, w!(r"Global\Draftr.WindowsLiveInput.Setup"))?;
            let mutex = OwnedHandle::from_raw_handle(raw.0);
            match WaitForSingleObject(raw, 0) {
                WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self(mutex)),
                _ => Err("Another Draftr input setup is running".into()),
            }
        }
    }
}

impl Drop for SetupLock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(HANDLE(self.0.as_raw_handle()));
        }
    }
}

fn require_dll(dll: &Path) -> Result<()> {
    let file_type = fs::symlink_metadata(dll)?.file_type();
    if !file_type.is_file() || file_type.is_symlink() {
        return Err("The Windows input DLL must be beside this tool".into());
    }
    Ok(())
}

fn installed_ready(services: &Services, dll: &Path, journal: &Path) -> Result<bool> {
    if !journal.with_extension("enabled").try_exists()? || !services.registration_ready(dll)? {
        return Ok(false);
    }
    let previous = Profile::from_journal(journal)?;
    let identity = services.identity;
    let enabled = unsafe {
        services.registration.IsEnabledLanguageProfile(
            &identity.class,
            previous.language,
            &identity.profile,
        )?
    };
    Ok(enabled.as_bool())
}

fn install(
    services: &Services,
    dll: &Path,
    journal: &Path,
    marker: &Path,
    sid: &OsStr,
) -> Result<()> {
    require_dll(dll)?;
    require_registration_access()?;
    let _lock = SetupLock::acquire()?;
    if marker.try_exists()? {
        verify_in_fresh_process("check-installed-committed")?;
        println!("status=already_installed");
        return Ok(());
    }
    services.register(dll, journal)?;
    let result = (|| -> Result<()> {
        // Windows can cache a registration's previous state in its creator.
        verify_in_fresh_process("check-installed-registration")?;
        let enabled = Command::new(std::env::current_exe()?)
            .arg("enable-installed-profile")
            .arg(sid)
            .creation_flags(CREATE_NO_WINDOW)
            .output()?;
        if !enabled.status.success() {
            return Err(String::from_utf8_lossy(&enabled.stderr)
                .trim()
                .to_owned()
                .into());
        }
        verify_in_fresh_process("check-installed-ready")?;
        let success = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(marker)?;
        if let Err(error) = success.sync_all() {
            drop(success);
            fs::remove_file(marker)?;
            return Err(error.into());
        }
        Ok(())
    })();
    if let Err(error) = result {
        Services::connect(&INSTALLED)?
            .leave(dll, journal)
            .map_err(|rollback| format!("{error}; rollback: {rollback}"))?;
        return Err(error);
    }
    println!("status=installed");
    Ok(())
}

fn uninstall(services: &Services, dll: &Path, journal: &Path, marker: &Path) -> Result<()> {
    require_registration_access()?;
    let _lock = SetupLock::acquire()?;
    if !journal.try_exists()? {
        if !marker.try_exists()? && services.registration_missing()? {
            println!("status=already_uninstalled");
            return Ok(());
        }
        return Err("The original keyboard profile is missing from the setup journal".into());
    }
    // Validate ownership and rollback data before withdrawing the startup gate.
    Profile::from_journal(journal)?;
    let _ = owns_class(services.identity, dll)?;
    if marker.try_exists()? {
        fs::remove_file(marker)?;
    }
    services.leave(dll, journal)?;
    verify_in_fresh_process("check-installed-uninstalled")?;
    println!("status=uninstalled");
    Ok(())
}

struct Com;
impl Com {
    fn init() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let home: PathBuf = std::env::current_exe()?
        .parent()
        .ok_or("Missing staging directory")?
        .into();
    let dll = home.join("draftr_live_input_service.dll");
    let installed_command = matches!(
        args.first().and_then(|arg| arg.to_str()),
        Some(
            "install"
                | "uninstall"
                | "installed-status"
                | "enable-installed-profile"
                | "check-installed-registration"
                | "check-installed-ready"
                | "check-installed-committed"
                | "check-installed-profile-removed"
                | "check-installed-uninstalled"
        )
    );
    let (identity, journal) = if installed_command {
        (&INSTALLED, home.join(INSTALL_JOURNAL))
    } else {
        (&TRIAL, home.join("previous-input-profile.txt"))
    };
    let marker = home.join(INSTALL_MARKER);
    let _com = Com::init()?;
    match args.as_slice() {
        [command] if command == "request-install" => {
            require_dll(&dll)?;
            if per_app_input()? {
                return Err("Turn off separate Windows keyboard choices for each app before setting up Draftr.".into());
            }
            return request_setup("install");
        }
        [command] if command == "request-uninstall" => return request_setup("uninstall"),
        _ => {}
    }
    let services = Services::connect(identity)?;
    match args.as_slice() {
        [command, sid] if command == "lease" => {
            check_identity(sid)?;
            require_dll(&dll)?;
            let stop = home.join("stop-input-trial");
            if stop.try_exists()? {
                return Err("There is an existing trial stop marker".into());
            }
            services.register(&dll, &journal)?;
            println!("status=trial_registered");
            let expires = Instant::now() + LEASE_DURATION;
            // Roll back even if an I/O error interrupted the stop-file check.
            let stop_result = (|| -> Result<()> {
                while Instant::now() < expires && !stop.try_exists()? {
                    std::thread::sleep(Duration::from_millis(200));
                }
                Ok(())
            })();
            Services::connect(&TRIAL)?.leave(&dll, &journal)?;
            stop_result
        }
        [command, sid] if command == "enable" => {
            check_identity(sid)?;
            services.enable(&dll, &journal, false)?;
            println!("trial_keyboard_choice_available=true");
            Ok(())
        }
        [command, sid] if command == "leave" => {
            check_identity(sid)?;
            services.leave(&dll, &journal)
        }
        [command] if command == identity.removed_check => {
            if services.tip_registered()? || services.has_keyboard_category()? {
                return Err("The Draftr input profile is still registered".into());
            }
            Ok(())
        }
        [command] if command == "status" => {
            let active = Profile::active(&services.profiles)?;
            println!(
                "trial_active={}",
                active.class == TRIAL.class && active.id == TRIAL.profile
            );
            println!(
                "trial_com_registered={}",
                exists(HKEY_CURRENT_USER, TRIAL.class_key)?
            );
            println!("trial_tip_registered={}", services.tip_registered()?);
            println!(
                "trial_category_registered={}",
                services.has_keyboard_category()?
            );
            println!("per_app_keyboard_settings={}", per_app_input()?);
            println!("rollback_file_present={}", journal.try_exists()?);
            println!(
                "enable_record_present={}",
                journal.with_extension("enabled").try_exists()?
            );
            Ok(())
        }
        [command, sid] if command == "install" => {
            check_identity(sid)?;
            install(&services, &dll, &journal, &marker, sid)
        }
        [command, sid] if command == "uninstall" => {
            check_identity(sid)?;
            uninstall(&services, &dll, &journal, &marker)
        }
        [command, sid] if command == "enable-installed-profile" => {
            check_identity(sid)?;
            require_registration_access()?;
            if marker.try_exists()? {
                return Err("The Draftr keyboard choice is already installed".into());
            }
            services.enable(&dll, &journal, true)
        }
        [command] if command == "check-installed-registration" => {
            if !journal.try_exists()? || !services.registration_ready(&dll)? {
                return Err("Windows has not confirmed the Draftr input registration".into());
            }
            Ok(())
        }
        [command] if command == "check-installed-ready" || command == "check-installed-committed" => {
            if (command == "check-installed-committed" && !marker.try_exists()?)
                || !installed_ready(&services, &dll, &journal)?
            {
                return Err("Windows has not confirmed the Draftr keyboard choice".into());
            }
            Ok(())
        }
        [command] if command == "check-installed-uninstalled" => {
            if !services.registration_missing()? || journal.try_exists()? || marker.try_exists()? {
                return Err("Windows still reports a Draftr input registration".into());
            }
            Ok(())
        }
        [command] if command == "installed-status" => {
            let marker_present = marker.try_exists()?;
            let installed = marker_present && installed_ready(&services, &dll, &journal)?;
            let active = Profile::active(&services.profiles)?;
            let cleanup_pending = !installed
                && (marker_present || journal.try_exists()? || !services.registration_missing()?);
            println!("installed={installed}");
            println!(
                "keyboard_active={}",
                active.class == INSTALLED.class && active.id == INSTALLED.profile
            );
            println!("cleanup_pending={cleanup_pending}");
            Ok(())
        }
        _ => {
            Err("Usage: draftr-live-input-setup request-install | request-uninstall | install SID | uninstall SID | installed-status | status | lease SID | enable SID | leave SID".into())
        }
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        if matches!(
            std::env::args_os()
                .nth(1)
                .as_deref()
                .and_then(OsStr::to_str),
            Some("lease" | "leave")
        ) {
            if let Ok(executable) = std::env::current_exe() {
                let diagnostic = executable.with_file_name("trial-setup-error.txt");
                if let Ok(mut file) = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(diagnostic)
                {
                    let _ = writeln!(file, "{error}");
                }
            }
        }
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_journal_never_accepts_a_draftr_profile() {
        let layout = Profile::parse_journal("2 1033 0 0 67699721").unwrap();
        assert_eq!(layout.language, 1033);
        for identity in [&TRIAL, &INSTALLED] {
            let prior = format!(
                "{} 1033 {} {} 0",
                TF_PROFILETYPE_INPUTPROCESSOR,
                identity.class.to_u128(),
                identity.profile.to_u128()
            );
            assert!(Profile::parse_journal(&prior).is_err());
        }
        assert!(Profile::parse_journal("2 0 0 0 0").is_err());
    }

    #[test]
    fn installed_identity_is_separate_from_the_trial() {
        let trial = Profile::for_service(&TRIAL, 1033);
        let installed = Profile::for_service(&INSTALLED, 1033);
        assert_ne!(trial.class, installed.class);
        assert_ne!(trial.id, installed.id);
        assert_ne!(TRIAL.class_key, INSTALLED.class_key);
        assert_ne!(TRIAL.tip_key, INSTALLED.tip_key);
        assert_ne!(TRIAL.removed_check, INSTALLED.removed_check);
    }

    #[test]
    fn elevation_request_identity_round_trips_the_users_windows_token() {
        let sid = current_sid_string().unwrap();
        assert!(sid.starts_with("S-1-"));
        check_identity(OsStr::new(&sid)).unwrap();
        assert!(check_identity(OsStr::new("S-1-0-0")).is_err());
    }
}
