//! Isolated Windows input profile setup for the live dictation trial.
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
    core::{s, w, GUID, PCWSTR},
    Win32::{
        Foundation::{
            FreeLibrary, LocalFree, BOOL, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND,
            ERROR_SUCCESS, HANDLE, HLOCAL, HWND,
        },
        Security::{
            Authorization::ConvertStringSidToSidW, EqualSid, GetTokenInformation, TokenUser, PSID,
            TOKEN_QUERY, TOKEN_USER,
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
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
        UI::{
            Input::KeyboardAndMouse::HKL,
            TextServices::{
                CLSID_TF_CategoryMgr, CLSID_TF_InputProcessorProfiles, CLSID_TF_ThreadMgr,
                ITfCategoryMgr, ITfInputProcessorProfileMgr, ITfInputProcessorProfiles,
                ITfThreadMgr, GUID_TFCAT_TIP_KEYBOARD, TF_INPUTPROCESSORPROFILE,
                TF_IPPMF_FORPROCESS, TF_IPPMF_FORSESSION, TF_PROFILETYPE_INPUTPROCESSOR,
                TF_PROFILETYPE_KEYBOARDLAYOUT,
            },
            WindowsAndMessaging::{
                DispatchMessageW, PeekMessageW, SystemParametersInfoW, TranslateMessage, MSG,
                PM_REMOVE, SPI_GETTHREADLOCALINPUTSETTINGS, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
            },
        },
    },
};

// A fresh identity lets Codex load this trial while its old trial DLL is still cached.
const CLASS: GUID = GUID::from_u128(0x366ef8f0_18a3_4ab6_b63b_21846a82cfc7);
const PROFILE: GUID = GUID::from_u128(0x40fdc90d_0345_4195_82b0_0e90ead88b8d);
const CLASS_KEY: &str = r"Software\Classes\CLSID\{366EF8F0-18A3-4AB6-B63B-21846A82CFC7}";
const TIP_ROOT: &str = r"Software\Microsoft\CTF\TIP";
const TIP_KEY: &str = r"Software\Microsoft\CTF\TIP\{366EF8F0-18A3-4AB6-B63B-21846A82CFC7}";
const TRIAL_TIP: &str = concat!(
    "{366EF8F0-18A3-4AB6-B63B-21846A82CFC7}",
    "{40FDC90D-0345-4195-82B0-0E90EAD88B8D}"
);
const NAME: &str = "Draftr Live Dictation Trial";
const LEASE_DURATION: Duration = Duration::from_secs(360);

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
    fn trial(language: u16) -> Self {
        Self {
            kind: TF_PROFILETYPE_INPUTPROCESSOR,
            language,
            class: CLASS,
            id: PROFILE,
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
        let data = fs::read_to_string(path)?;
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
        if previous.class == CLASS || previous.language == 0 {
            return Err("Invalid previous keyboard profile".into());
        }
        match previous.kind {
            TF_PROFILETYPE_INPUTPROCESSOR
                if previous.class != GUID::zeroed()
                    && previous.id != GUID::zeroed()
                    && previous.layout == 0 =>
            {
                Ok(previous)
            }
            TF_PROFILETYPE_KEYBOARDLAYOUT
                if previous.class == GUID::zeroed()
                    && previous.id == GUID::zeroed()
                    && previous.layout != 0 =>
            {
                Ok(previous)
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

fn tip_registered() -> Result<bool> {
    Ok(exists(HKEY_LOCAL_MACHINE, TIP_KEY)? || exists(HKEY_CURRENT_USER, TIP_KEY)?)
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

fn remove_class() -> Result<()> {
    let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide(CLASS_KEY).as_ptr())) };
    if status != ERROR_FILE_NOT_FOUND && status != ERROR_PATH_NOT_FOUND {
        status.ok()?;
    }
    Ok(())
}

fn add_class(dll: &Path) -> Result<()> {
    let (class, newly_created) = create(HKEY_CURRENT_USER, CLASS_KEY)?;
    if !newly_created {
        return Err("Trial COM class is already registered".into());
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
        remove_class().map_err(|rollback| format!("{error}; registry rollback: {rollback}"))?;
        return Err(error);
    }
    Ok(())
}

fn owns_class(dll: &Path) -> Result<bool> {
    if !exists(HKEY_CURRENT_USER, CLASS_KEY)? {
        return Ok(false);
    }
    let key = wide(format!(r"{CLASS_KEY}\InprocServer32"));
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
            "Trial registration points to a different DLL. No settings were removed.".into(),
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

fn check_identity(expected_sid: &OsStr) -> Result<()> {
    let mut token = HANDLE::default();
    let mut expected = PSID::default();
    let sid_text = wide(expected_sid);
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
        let actual = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        ConvertStringSidToSidW(PCWSTR(sid_text.as_ptr()), &mut expected)?;
        let same = EqualSid(actual, expected).is_ok();
        let _ = LocalFree(HLOCAL(expected.0));
        if !same {
            return Err("Administrator consent must come from the same Windows account that started this trial".into());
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

fn set_trial_enabled(language: u16, enabled: bool) -> Result<()> {
    // This API changes only the named keyboard profile. It does not set a default.
    const ILOT_DISABLED: u32 = 0x80;
    let spec = wide(format!("0x{language:04X}:{TRIAL_TIP}"));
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
            return Err("Windows did not confirm the change to the trial keyboard choice".into());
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
        format!("Windows administrator approval is required for the trial profile: {error}")
    })?;
    drop(Key(key));
    Ok(())
}

struct Services {
    profiles: ITfInputProcessorProfileMgr,
    categories: ITfCategoryMgr,
    registration: ITfInputProcessorProfiles,
}

impl Services {
    fn connect() -> Result<Self> {
        unsafe {
            Ok(Self {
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
                if item[0] == CLASS {
                    return Ok(true);
                }
            }
        }
    }

    fn register(&self, dll: &Path, journal: &Path) -> Result<()> {
        if per_app_input()? {
            return Err(
                "The trial cannot safely restore separate keyboard profiles for each app".into(),
            );
        }
        require_registration_access()?;
        if self.has_keyboard_category()? {
            return Err("A prior trial keyboard category already exists".into());
        }
        for (root, key) in [
            (HKEY_CURRENT_USER, CLASS_KEY),
            (HKEY_LOCAL_MACHINE, CLASS_KEY),
            (HKEY_CURRENT_USER, TIP_KEY),
            (HKEY_LOCAL_MACHINE, TIP_KEY),
        ] {
            if exists(root, key)? {
                return Err("A prior trial registration already exists".into());
            }
        }
        let previous = Profile::active(&self.profiles)?;
        previous.save(journal)?;
        if let Err(error) = add_class(dll) {
            if !exists(HKEY_CURRENT_USER, CLASS_KEY)? {
                fs::remove_file(journal)?;
            }
            return Err(error);
        }
        let trial = Profile::trial(previous.language);
        let install = (|| {
            let description: Vec<u16> = NAME.encode_utf16().collect();
            unsafe {
                self.profiles
                    .RegisterProfile(
                        &CLASS,
                        trial.language,
                        &PROFILE,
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
                    .RegisterCategory(&CLASS, &GUID_TFCAT_TIP_KEYBOARD, &CLASS)
                    .map_err(|e| format!("RegisterCategory: {e}"))?;
            }
            Ok(())
        })();
        if let Err(error) = install {
            self.leave(dll, journal)
                .map_err(|rollback| format!("{error}; rollback: {rollback}"))?;
            return Err(error);
        }
        println!("status=trial_registered");
        Ok(())
    }

    fn enable(&self, dll: &Path, journal: &Path) -> Result<()> {
        if per_app_input()?
            || !owns_class(dll)?
            || !tip_registered()?
            || !self.has_keyboard_category()?
        {
            return Err("Windows has not confirmed the temporary input registration".into());
        }
        let previous = Profile::from_journal(journal)?;
        if Profile::active(&self.profiles)? != previous {
            return Err("The active keyboard profile changed before the trial started".into());
        }
        let enable_record = journal.with_extension("enabled");
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(enable_record)?;
        set_trial_enabled(previous.language, true)?;
        println!("trial_keyboard_choice_available=true");
        Ok(())
    }

    fn leave(&self, dll: &Path, journal: &Path) -> Result<()> {
        let previous = Profile::from_journal(journal)?;
        let trial = Profile::trial(previous.language);
        let owns_class = owns_class(dll)?;
        let owns_tip = tip_registered()?;
        let owns_category = self.has_keyboard_category()?;
        if (owns_tip || owns_category) && !owns_class {
            return Err("Trial text service exists without its verified COM registration".into());
        }
        let active = Profile::active(&self.profiles)?;
        let expected = if active == trial { previous } else { active };
        let enable_record = journal.with_extension("enabled");
        if enable_record.try_exists()? {
            // The enable operation may have partially succeeded even if it returned an error.
            set_trial_enabled(trial.language, false)?;
            fs::remove_file(enable_record)?;
        }
        if Profile::active(&self.profiles)? != expected {
            if per_app_input()? {
                return Err("Per-app keyboard settings changed during the trial. The rollback file is still available.".into());
            }
            expected.activate(&self.profiles)?;
        }
        if owns_category {
            unsafe {
                self.categories
                    .UnregisterCategory(&CLASS, &GUID_TFCAT_TIP_KEYBOARD, &CLASS)?;
            }
        }
        if owns_tip {
            unsafe {
                // Unregister also removes any language profile left by a partial setup.
                let _ = self
                    .profiles
                    .UnregisterProfile(&CLASS, trial.language, &PROFILE, 0);
                if tip_registered()? {
                    self.registration.Unregister(&CLASS)?;
                }
            }
        }
        if tip_registered()? || self.has_keyboard_category()? {
            confirm_profile_removed()?;
        }
        if owns_class {
            remove_class()?;
        }
        if exists(HKEY_CURRENT_USER, CLASS_KEY)? || Profile::active(&self.profiles)? != expected {
            return Err(
                "Windows did not confirm trial removal and the expected keyboard profile".into(),
            );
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

fn confirm_profile_removed() -> Result<()> {
    // Windows can cache this catalog for the lifetime of the caller that removed it.
    // A fresh process reads the catalog before we discard the rollback file.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let executable = std::env::current_exe()?;
    let expires = Instant::now() + Duration::from_secs(5);
    loop {
        let status = Command::new(&executable)
            .arg("check-profile-removed")
            .creation_flags(CREATE_NO_WINDOW)
            .status()?;
        if status.success() {
            return Ok(());
        }
        if Instant::now() >= expires {
            return Err("Windows still reports the trial text service or keyboard category".into());
        }
        std::thread::sleep(Duration::from_millis(220));
    }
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
    let journal = home.join("previous-input-profile.txt");
    let _com = Com::init()?;
    let services = Services::connect()?;
    match args.as_slice() {
        [command, sid] if command == "lease" => {
            check_identity(sid)?;
            if !dll.is_file() || fs::symlink_metadata(&dll)?.file_type().is_symlink() {
                return Err("The verified trial DLL must be beside this tool".into());
            }
            let stop = home.join("stop-input-trial");
            if stop.try_exists()? {
                return Err("There is an existing trial stop marker".into());
            }
            services.register(&dll, &journal)?;
            let expires = Instant::now() + LEASE_DURATION;
            // Roll back even if an I/O error interrupted the stop-file check.
            let stop_result = (|| -> Result<()> {
                while Instant::now() < expires && !stop.try_exists()? {
                    std::thread::sleep(Duration::from_millis(200));
                }
                Ok(())
            })();
            Services::connect()?.leave(&dll, &journal)?;
            stop_result
        }
        [command, sid] if command == "enable" => {
            check_identity(sid)?;
            services.enable(&dll, &journal)
        }
        [command, sid] if command == "leave" => {
            check_identity(sid)?;
            services.leave(&dll, &journal)
        }
        [command] if command == "check-profile-removed" => {
            if tip_registered()? || services.has_keyboard_category()? {
                return Err("The trial input profile is still registered".into());
            }
            Ok(())
        }
        [command] if command == "status" => {
            let active = Profile::active(&services.profiles)?;
            println!(
                "trial_active={}",
                active.class == CLASS && active.id == PROFILE
            );
            println!(
                "trial_com_registered={}",
                exists(HKEY_CURRENT_USER, CLASS_KEY)?
            );
            println!("trial_tip_registered={}", tip_registered()?);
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
        _ => {
            Err("Usage: draftr-live-input-setup status | lease SID | enable SID | leave SID".into())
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
