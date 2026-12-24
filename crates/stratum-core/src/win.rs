//! The real Windows behind [`Host`], plus the few system calls the rest of the crate needs.

use std::ffi::c_void;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND,
    ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SUCCESS, LocalFree,
};
use windows_sys::Win32::Graphics::Gdi::{
    CDS_UPDATEREGISTRY, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP,
    DISPLAY_DEVICE_PRIMARY_DEVICE, DISPLAY_DEVICEW, DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH,
    ENUM_CURRENT_SETTINGS, EnumDisplayDevicesW, EnumDisplaySettingsW,
};
use windows_sys::Win32::System::Power::{
    PowerGetActiveScheme, PowerReadACValueIndex, PowerSetActiveScheme, PowerWriteACValueIndex,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, KEY_WRITE, REG_OPTION_NON_VOLATILE,
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyExW, RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW, RegQueryInfoKeyW,
    RegQueryValueExW, RegSetValueExW,
};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, OpenSCManagerW, OpenServiceW,
    QUERY_SERVICE_CONFIGW, QueryServiceConfig2W, QueryServiceConfigW, SC_HANDLE, SC_MANAGER_CONNECT,
    SERVICE_AUTO_START, SERVICE_CHANGE_CONFIG, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, SERVICE_DELAYED_AUTO_START_INFO,
    SERVICE_NO_CHANGE, SERVICE_QUERY_CONFIG,
};
use windows_sys::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetSystemCpuSetInformation, GetSystemDirectoryW, RelationCache,
    SYSTEM_CPU_SET_INFORMATION, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use windows_sys::core::GUID;

use crate::host::{Host, HostError, ancestors, is_within};
use crate::pc::{Display, Thread};
use crate::slot::{DELAYED, Hive, KEEPER, Slot, Value};

pub struct WinHost;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn narrow(units: &[u16]) -> String {
    String::from_utf16_lossy(units.split(|u| *u == 0).next().unwrap_or_default())
}

/// A program in System32, by full path so nothing earlier on PATH can stand in for it.
pub fn system32(name: &str) -> PathBuf {
    let mut buf = [0u16; 260];
    // SAFETY: the length passed is the buffer's own.
    unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), 260) };
    PathBuf::from(narrow(&buf)).join(name)
}

pub fn command(name: &str) -> Command {
    let mut c = Command::new(system32(name));
    c.creation_flags(CREATE_NO_WINDOW);
    // Started from PowerShell 7, this points at modules that Windows PowerShell can't load.
    c.env_remove("PSModulePath");
    c
}

pub const POWERSHELL: &str = r"WindowsPowerShell\v1.0\powershell.exe";

pub fn output(name: &str, args: &[&str]) -> Result<String, String> {
    finish(command(name).args(args), name)
}

fn finish(run: &mut Command, name: &str) -> Result<String, String> {
    let out = run.output().map_err(|e| format!("{name}: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        return Ok(text);
    }
    let said = String::from_utf8_lossy(&out.stderr);
    let said = if said.trim().is_empty() { text.trim() } else { said.trim() };
    Err(said.lines().next().unwrap_or("it failed without saying why").to_string())
}

pub fn powershell(script: &str) -> Result<String, String> {
    powershell_with(script, &[])
}

pub fn powershell_with(script: &str, vars: &[(&str, &str)]) -> Result<String, String> {
    let flags = ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script];
    finish(command(POWERSHELL).args(flags).envs(vars.iter().copied()), "PowerShell")
}

fn check(code: u32) -> Result<(), HostError> {
    match code {
        ERROR_SUCCESS => Ok(()),
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_SERVICE_DOES_NOT_EXIST => Err(HostError::Missing),
        ERROR_ACCESS_DENIED => Err(HostError::Denied),
        n => Err(HostError::Failed(io::Error::from_raw_os_error(n.cast_signed()).to_string())),
    }
}

fn last_error() -> HostError {
    let code = io::Error::last_os_error().raw_os_error().unwrap_or(0).cast_unsigned();
    check(code).err().unwrap_or_else(|| HostError::Failed("it failed without saying why".into()))
}

/// An open registry key. The 64-bit view is always the one meant.
struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful open and is closed once.
        unsafe { RegCloseKey(self.0) };
    }
}

fn root(hive: Hive) -> HKEY {
    match hive {
        Hive::Hklm => HKEY_LOCAL_MACHINE,
        Hive::Hkcu => HKEY_CURRENT_USER,
    }
}

impl Key {
    fn open(hive: Hive, path: &str, access: u32) -> Result<Self, HostError> {
        let mut key = null_mut();
        // SAFETY: the path is null-terminated and the out pointer is valid.
        check(unsafe { RegOpenKeyExW(root(hive), wide(path).as_ptr(), 0, access | KEY_WOW64_64KEY, &mut key) })?;
        Ok(Self(key))
    }

    fn create(hive: Hive, path: &str) -> Result<Self, HostError> {
        let mut key = null_mut();
        // SAFETY: as in `open`; the optional pointers may be null.
        check(unsafe {
            RegCreateKeyExW(
                root(hive),
                wide(path).as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE | KEY_WOW64_64KEY,
                null(),
                &mut key,
                null_mut(),
            )
        })?;
        Ok(Self(key))
    }

    fn get(&self, name: &str) -> Result<Value, HostError> {
        let name = wide(name);
        let mut bytes = Vec::new();
        loop {
            let (mut ty, mut len) = (0, u32::try_from(bytes.len()).unwrap_or(u32::MAX));
            let data = if bytes.is_empty() { null_mut() } else { bytes.as_mut_ptr() };
            // SAFETY: `len` is the buffer's size, or the buffer is null and only the size is asked.
            let code = unsafe { RegQueryValueExW(self.0, name.as_ptr(), null(), &mut ty, data, &mut len) };
            match code {
                ERROR_FILE_NOT_FOUND => return Ok(Value::Absent),
                ERROR_SUCCESS if len as usize <= bytes.len() => {
                    bytes.truncate(len as usize);
                    return Ok(Value::Raw { ty, bytes });
                }
                ERROR_SUCCESS | ERROR_MORE_DATA => bytes.resize(len as usize, 0),
                code => check(code)?,
            }
        }
    }

    fn set(&self, name: &str, value: &Value) -> Result<(), HostError> {
        let name = wide(name);
        match value {
            // SAFETY: the name is null-terminated.
            Value::Absent => match check(unsafe { RegDeleteValueW(self.0, name.as_ptr()) }) {
                Err(HostError::Missing) => Ok(()),
                other => other,
            },
            Value::Raw { ty, bytes } => {
                let len = u32::try_from(bytes.len()).map_err(|_| wrong_kind())?;
                // An empty Vec points nowhere, and Windows checks the pointer even when the length is 0.
                let data = if bytes.is_empty() { null() } else { bytes.as_ptr() };
                // SAFETY: `len` is the length of `bytes`.
                check(unsafe { RegSetValueExW(self.0, name.as_ptr(), 0, *ty, data, len) })
            }
            _ => Err(wrong_kind()),
        }
    }

    fn children(&self) -> Vec<String> {
        let mut out = Vec::new();
        for i in 0.. {
            let mut name = [0u16; 256];
            let mut len = 256;
            // SAFETY: `len` is the buffer's size; the optional pointers may be null.
            let code = unsafe {
                RegEnumKeyExW(self.0, i, name.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut())
            };
            match code {
                ERROR_SUCCESS => out.push(narrow(&name)),
                ERROR_NO_MORE_ITEMS => break,
                _ => break,
            }
        }
        out
    }

    fn is_empty(&self) -> Result<bool, HostError> {
        let (mut keys, mut values) = (0, 0);
        // SAFETY: every out pointer is valid or null.
        check(unsafe {
            RegQueryInfoKeyW(
                self.0,
                null_mut(),
                null_mut(),
                null(),
                &mut keys,
                null_mut(),
                null_mut(),
                &mut values,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        })?;
        Ok(keys == 0 && values == 0)
    }
}

fn wrong_kind() -> HostError {
    HostError::Failed("the recorded value doesn't fit this setting".into())
}

struct Service(SC_HANDLE);

impl Drop for Service {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful open and is closed once.
        unsafe { CloseServiceHandle(self.0) };
    }
}

impl Service {
    fn open(name: &str, access: u32) -> Result<Self, HostError> {
        // SAFETY: null names mean this machine and its default database.
        let manager = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) };
        if manager.is_null() {
            return Err(last_error());
        }
        let manager = Self(manager);
        // SAFETY: the manager handle is open and the name is null-terminated.
        let service = unsafe { OpenServiceW(manager.0, wide(name).as_ptr(), access) };
        if service.is_null() { Err(last_error()) } else { Ok(Self(service)) }
    }

    fn start(&self) -> Result<u32, HostError> {
        // The struct is followed by strings, so ask for more room than it needs. 8 KiB is the limit.
        let mut buf = vec![0u64; 1024];
        let mut need = 0;
        // SAFETY: the buffer is 8 KiB and aligned for the struct.
        if unsafe { QueryServiceConfigW(self.0, buf.as_mut_ptr().cast(), 8192, &mut need) } == 0 {
            return Err(last_error());
        }
        // SAFETY: the call above filled in the struct.
        let start = unsafe { (*buf.as_ptr().cast::<QUERY_SERVICE_CONFIGW>()).dwStartType };
        if start != SERVICE_AUTO_START {
            return Ok(start);
        }
        let mut info = SERVICE_DELAYED_AUTO_START_INFO { fDelayedAutostart: 0 };
        // SAFETY: the buffer is the struct this level asks for.
        let ok = unsafe {
            QueryServiceConfig2W(self.0, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, (&raw mut info).cast(), 4, &mut need)
        };
        Ok(if ok != 0 && info.fDelayedAutostart != 0 { start | DELAYED } else { start })
    }

    fn set_start(&self, n: u32) -> Result<(), HostError> {
        const SAME: u32 = SERVICE_NO_CHANGE;
        // SAFETY: null strings and SERVICE_NO_CHANGE leave everything but the start type alone.
        let ok = unsafe {
            ChangeServiceConfigW(
                self.0,
                SAME,
                n & !DELAYED,
                SAME,
                null(),
                null(),
                null_mut(),
                null(),
                null(),
                null(),
                null(),
            )
        };
        if ok == 0 {
            return Err(last_error());
        }
        if n & !DELAYED == SERVICE_AUTO_START {
            let info = SERVICE_DELAYED_AUTO_START_INFO { fDelayedAutostart: i32::from(n & DELAYED != 0) };
            // SAFETY: the pointer is to the struct this level expects.
            if unsafe {
                ChangeServiceConfig2W(self.0, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, (&raw const info).cast())
            } == 0
            {
                return Err(last_error());
            }
        }
        Ok(())
    }
}

fn guid(text: &str) -> Result<GUID, HostError> {
    let hex = text.trim_matches(['{', '}']).replace('-', "");
    match u128::from_str_radix(&hex, 16) {
        Ok(n) if hex.len() == 32 => Ok(GUID::from_u128(n)),
        _ => Err(HostError::Failed(format!("{text} is not an identifier"))),
    }
}

fn guid_text(g: &GUID) -> String {
    let d = g.data4;
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1, g.data2, g.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
    )
}

/// The registry's name for each boot setting Stratum knows.
fn boot_code(element: &str) -> Result<&'static str, HostError> {
    Ok(match element.to_ascii_lowercase().as_str() {
        "useplatformclock" => "260000a2",
        "disabledynamictick" => "260000a5",
        "tscsyncpolicy" => "250000a6",
        other => return Err(HostError::Failed(format!("unknown boot setting {other}"))),
    })
}

const TSC_POLICIES: [&str; 3] = ["default", "legacy", "enhanced"];
const REPOSITORY: &str =
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
const PROVISIONED: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Appx\AppxAllUserStore\Applications";

/// `Name_1.2.3.4_x64__publisher` gives `Name_publisher`, unless it only holds language or scale
/// resources.
fn family(full: &str) -> Option<String> {
    let parts: Vec<&str> = full.split('_').collect();
    match parts[..] {
        [name, _, _, resource, publisher] if !resource.starts_with("split.") => Some(format!("{name}_{publisher}")),
        _ => None,
    }
}

fn plain_name(name: &str) -> Result<&str, HostError> {
    let fine = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    if !name.is_empty() && name.chars().all(fine) { Ok(name) } else { Err(wrong_kind()) }
}

impl WinHost {
    fn scheme(&self, scheme: &str) -> Result<GUID, HostError> {
        if scheme.is_empty() { guid(&self.active_power_plan()?) } else { guid(scheme) }
    }

    fn entry(&self, entry: &str) -> Result<String, HostError> {
        if entry == "{current}" { self.boot_entry() } else { Ok(entry.into()) }
    }
}

impl Host for WinHost {
    fn read(&self, slot: &Slot) -> Result<Value, HostError> {
        match slot {
            Slot::Registry { hive, key, name } => match Key::open(*hive, key, KEY_READ) {
                Ok(k) => k.get(name),
                Err(HostError::Missing) => Ok(Value::Absent),
                Err(e) => Err(e),
            },
            Slot::Service { name } => Ok(Value::number(Service::open(name, SERVICE_QUERY_CONFIG)?.start()?)),
            Slot::Power { scheme, subgroup, setting } => {
                let (scheme, group, setting) = (self.scheme(scheme)?, guid(subgroup)?, guid(setting)?);
                let mut n = 0;
                // SAFETY: every pointer is to a live local.
                check(unsafe { PowerReadACValueIndex(null_mut(), &scheme, &group, &setting, &mut n) })?;
                Ok(Value::number(n))
            }
            Slot::Task { path } => {
                let xml =
                    output("schtasks.exe", &["/Query", "/TN", path, "/XML", "ONE"]).map_err(|_| HostError::Missing)?;
                task_enabled(&xml).map(|on| Value::Bool { on }).ok_or(HostError::Missing)
            }
            Slot::Boot { entry, element } => {
                let code = boot_code(element)?;
                let base = format!(r"BCD00000000\Objects\{}", self.entry(entry)?);
                // A wrong entry must not pass for "nothing set".
                Key::open(Hive::Hklm, &base, KEY_READ)?;
                let raw = match Key::open(Hive::Hklm, &format!(r"{base}\Elements\{code}"), KEY_READ) {
                    Ok(k) => k.get("Element")?,
                    Err(HostError::Missing) => return Ok(Value::Absent),
                    Err(e) => return Err(e),
                };
                let Value::Raw { bytes, .. } = raw else {
                    return Ok(Value::Absent);
                };
                let n = usize::from(bytes.first().copied().unwrap_or(0));
                let text = if code.starts_with("26") {
                    if n == 0 { "no" } else { "yes" }
                } else {
                    TSC_POLICIES.get(n).copied().unwrap_or("default")
                };
                Ok(Value::Text { text: text.into() })
            }
            Slot::App { name } => {
                let packages = Key::open(Hive::Hkcu, REPOSITORY, KEY_READ).map(|k| k.children()).unwrap_or_default();
                Ok(packages
                    .iter()
                    .filter(|p| p.split('_').next().is_some_and(|n| n.eq_ignore_ascii_case(name)))
                    .find_map(|p| family(p))
                    .map_or(Value::Absent, |text| Value::Text { text }))
            }
            Slot::Refresh { display } => {
                let now = mode(&wide(display), ENUM_CURRENT_SETTINGS).ok_or(HostError::Missing)?;
                Ok(Value::number(now.dmDisplayFrequency))
            }
            Slot::ScanSkip { path } => {
                let key = r"SOFTWARE\Microsoft\Windows Defender\Exclusions\Paths";
                let slot = Slot::Registry { hive: Hive::Hklm, key: key.into(), name: path.clone() };
                Ok(if self.read(&slot)? == Value::Absent { Value::Absent } else { Value::Bool { on: true } })
            }
            Slot::Keeper => Ok(match output("schtasks.exe", &["/Query", "/TN", KEEPER]) {
                Ok(_) => Value::Bool { on: true },
                Err(_) => Value::Absent,
            }),
        }
    }

    fn write(&mut self, slot: &Slot, value: &Value) -> Result<(), HostError> {
        let run = |name: &str, args: &[&str]| output(name, args).map(|_| ()).map_err(HostError::Failed);
        match (slot, value) {
            (Slot::Registry { hive, key, name }, Value::Absent) => match Key::open(*hive, key, KEY_WRITE) {
                Ok(k) => k.set(name, value),
                Err(HostError::Missing) => Ok(()),
                Err(e) => Err(e),
            },
            (Slot::Registry { hive, key, name }, _) => Key::create(*hive, key)?.set(name, value),
            (Slot::Service { name }, Value::Number { n }) => Service::open(name, SERVICE_CHANGE_CONFIG)?.set_start(*n),
            (Slot::Power { scheme, subgroup, setting }, Value::Number { n }) => {
                let (scheme, group, setting) = (self.scheme(scheme)?, guid(subgroup)?, guid(setting)?);
                // SAFETY: every pointer is to a live local.
                check(unsafe { PowerWriteACValueIndex(null_mut(), &scheme, &group, &setting, *n) })?;
                // A plan in use only picks up new values when it is chosen again.
                if self.active_power_plan()? == guid_text(&scheme) {
                    // SAFETY: as above.
                    check(unsafe { PowerSetActiveScheme(null_mut(), &scheme) })?;
                }
                Ok(())
            }
            (Slot::Task { path }, Value::Bool { on }) => {
                run("schtasks.exe", &["/Change", "/TN", path, if *on { "/ENABLE" } else { "/DISABLE" }])
            }
            (Slot::Boot { entry, element }, Value::Absent) => {
                boot_code(element)?;
                run("bcdedit.exe", &["/deletevalue", &self.entry(entry)?, element])
            }
            (Slot::Boot { entry, element }, Value::Text { text }) => {
                boot_code(element)?;
                run("bcdedit.exe", &["/set", &self.entry(entry)?, element, plain_name(text)?])
            }
            (Slot::App { name }, Value::Absent) => {
                let name = plain_name(name)?;
                powershell(&format!(
                    "$ErrorActionPreference='Stop'; Get-AppxPackage -Name '{name}' | Remove-AppxPackage"
                ))
                .map(|_| ())
                .map_err(HostError::Failed)
            }
            (Slot::App { .. }, Value::Text { text }) => {
                let family = plain_name(text)?;
                powershell(&format!(
                    "$ErrorActionPreference='Stop'; Add-AppxPackage -RegisterByFamilyName -MainPackage '{family}'"
                ))
                .map(|_| ())
                .map_err(HostError::Failed)
            }
            (Slot::Refresh { display }, Value::Number { n }) => {
                let display = wide(display);
                let mut m = mode(&display, ENUM_CURRENT_SETTINGS).ok_or(HostError::Missing)?;
                m.dmDisplayFrequency = *n;
                m.dmFields = DM_DISPLAYFREQUENCY | DM_PELSWIDTH | DM_PELSHEIGHT;
                // SAFETY: the name is null-terminated and the mode came from Windows itself.
                let code =
                    unsafe { ChangeDisplaySettingsExW(display.as_ptr(), &m, null_mut(), CDS_UPDATEREGISTRY, null()) };
                match code {
                    DISP_CHANGE_SUCCESSFUL => Ok(()),
                    _ => Err(HostError::Failed(format!("the display refused {n} Hz"))),
                }
            }
            (Slot::ScanSkip { path }, _) => {
                let verb = if *value == Value::Absent { "Remove" } else { "Add" };
                // The path travels outside the command, so nothing in it can be read as code.
                let script =
                    format!("$ErrorActionPreference='Stop'; {verb}-MpPreference -ExclusionPath $env:STRATUM_PATH");
                powershell_with(&script, &[("STRATUM_PATH", path)]).map(|_| ()).map_err(HostError::Failed)
            }
            (Slot::Keeper, Value::Absent) => run("schtasks.exe", &["/Delete", "/TN", KEEPER, "/F"]),
            (Slot::Keeper, _) => keeper().map_err(HostError::Failed),
            _ => Err(wrong_kind()),
        }
    }

    fn missing_key(&self, slot: &Slot) -> Option<String> {
        let Slot::Registry { hive, key, .. } = slot else {
            return None;
        };
        ancestors(key)
            .take_while(|k| matches!(Key::open(*hive, k, KEY_READ), Err(HostError::Missing)))
            .last()
            .map(str::to_string)
    }

    fn prune(&mut self, hive: Hive, key: &str, top: &str) -> Result<(), HostError> {
        for k in ancestors(key).take_while(|k| is_within(k, top)) {
            match Key::open(hive, k, KEY_READ) {
                Ok(open) if !open.is_empty()? => break,
                Ok(_) => {}
                Err(HostError::Missing) => continue,
                Err(e) => return Err(e),
            }
            // SAFETY: the path is null-terminated. Windows refuses to delete a key with subkeys.
            check(unsafe { RegDeleteKeyExW(root(hive), wide(k).as_ptr(), KEY_WOW64_64KEY, 0) })?;
        }
        Ok(())
    }

    fn active_power_plan(&self) -> Result<String, HostError> {
        let mut scheme: *mut GUID = null_mut();
        // SAFETY: Windows allocates the GUID, and it is freed below.
        check(unsafe { PowerGetActiveScheme(null_mut(), &mut scheme) })?;
        // SAFETY: the call succeeded, so the pointer is valid until freed.
        let text = guid_text(unsafe { &*scheme });
        // SAFETY: allocated by the call above.
        unsafe { LocalFree(scheme.cast()) };
        Ok(text)
    }

    fn boot_entry(&self) -> Result<String, HostError> {
        let text = output("bcdedit.exe", &["/enum", "{current}", "/v"]).map_err(HostError::Failed)?;
        // The labels are translated, but the first thing in braces is always the entry itself.
        text.split_once('{')
            .and_then(|(_, rest)| rest.split_once('}'))
            .map(|(id, _)| format!("{{{id}}}"))
            .filter(|id| guid(id).is_ok())
            .ok_or(HostError::Missing)
    }

    fn app_can_return(&self, name: &str) -> bool {
        Key::open(Hive::Hklm, PROVISIONED, KEY_READ).is_ok_and(|k| {
            k.children().iter().any(|p| p.split('_').next().is_some_and(|n| n.eq_ignore_ascii_case(name)))
        })
    }
}

/// Creates the task that sets changes again after an update. It runs its own copy of Stratum from
/// Program Files, because a task with administrator rights must not run a file anyone could swap.
fn keeper() -> Result<(), String> {
    let say = |e: io::Error| e.to_string();
    let home = crate::ledger::home();
    std::fs::create_dir_all(&home).map_err(say)?;
    let mine = std::env::current_exe().map_err(say)?.with_file_name("stratum.exe");
    let copy = home.join("stratum.exe");
    if mine != copy && mine.is_file() {
        std::fs::copy(&mine, &copy).map_err(say)?;
    }
    if !copy.is_file() {
        return Err("stratum.exe has to sit next to this program".into());
    }
    let xml = include_str!("keeper.xml")
        .replace("{user}", &crate::image::escape(output("whoami.exe", &[])?.trim()))
        .replace("{exe}", &crate::image::escape(&copy.display().to_string()));
    let file = home.join("keeper.xml");
    // The task scheduler wants UTF-16, and the file starts with its byte order mark.
    std::fs::write(
        &file,
        wide(&format!("\u{feff}{xml}"))
            .split_last()
            .map_or(&[][..], |(_, t)| t)
            .iter()
            .flat_map(|u| u.to_le_bytes())
            .collect::<Vec<_>>(),
    )
    .map_err(say)?;
    let made = output("schtasks.exe", &["/Create", "/TN", KEEPER, "/XML", &file.display().to_string(), "/F"]);
    let _ = std::fs::remove_file(&file);
    made.map(|_| ())
}

/// Triggers have their own `Enabled`, so only the one in `Settings` counts. Left out, it means on.
fn task_enabled(xml: &str) -> Option<bool> {
    let (_, rest) = xml.split_once("<Settings>")?;
    let (settings, _) = rest.split_once("</Settings>")?;
    Some(!settings.contains("<Enabled>false</Enabled>"))
}

/// Calls a Windows function that wants a buffer of unknown size, and returns 8-byte aligned words.
fn sized(mut fill: impl FnMut(*mut c_void, &mut u32) -> i32) -> Option<(Vec<u64>, usize)> {
    let mut len = 0;
    fill(null_mut(), &mut len);
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    (len > 0 && fill(buf.as_mut_ptr().cast(), &mut len) != 0).then_some((buf, len as usize))
}

/// Every running program: its id and file name.
pub fn programs() -> Result<Vec<(u32, String)>, String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    // SAFETY: a snapshot of all processes needs no other input.
    let list = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if list == INVALID_HANDLE_VALUE {
        return Err("Windows wouldn't list the running programs".into());
    }
    let mut out = Vec::new();
    // SAFETY: plain data, for which all zeroes is valid.
    let mut p: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    p.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: the snapshot is open and the struct says how big it is.
    let mut more = unsafe { Process32FirstW(list, &mut p) } != 0;
    while more {
        let name = String::from_utf16_lossy(&p.szExeFile);
        out.push((p.th32ProcessID, name.split('\0').next().unwrap_or_default().to_string()));
        // SAFETY: as above.
        more = unsafe { Process32NextW(list, &mut p) } != 0;
    }
    // SAFETY: opened above, closed once.
    unsafe { CloseHandle(list) };
    Ok(out)
}

/// The full path of a running program, if Windows shares it.
pub fn program_path(id: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    // SAFETY: the buffer outlives the call and its size is given. The handle is closed once.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len) != 0;
        CloseHandle(process);
        ok.then(|| String::from_utf16_lossy(&path[..len as usize]))
    }
}

/// Hardware threads in the first processor group, which is all of them on a gaming PC.
pub fn threads() -> Vec<Thread> {
    // SAFETY: `sized` passes either null with length 0 or a buffer of the length given.
    let caches = sized(|p, len| unsafe { GetLogicalProcessorInformationEx(RelationCache, p.cast(), len) });
    let mut shared = Vec::new();
    if let Some((buf, len)) = &caches {
        let mut at = 0;
        while at + 8 < *len {
            // SAFETY: records are packed back to back and each gives its own size.
            let r = unsafe { &*buf.as_ptr().cast::<u8>().add(at).cast::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>() };
            if r.Size == 0 {
                break;
            }
            // SAFETY: only cache records were asked for.
            let c = unsafe { &r.Anonymous.Cache };
            // SAFETY: every member of the union starts with the first group's mask.
            let mask = unsafe { c.Anonymous.GroupMask };
            if c.Level == 3 && mask.Group == 0 {
                shared.push((mask.Mask, c.CacheSize >> 20));
            }
            at += r.Size as usize;
        }
    }
    // SAFETY: as above; the null process asks about the whole system.
    let sets = sized(|p, len| unsafe { GetSystemCpuSetInformation(p.cast(), *len, len, null_mut(), 0) });
    let mut out = Vec::new();
    if let Some((buf, len)) = &sets {
        let mut at = 0;
        while at + size_of::<SYSTEM_CPU_SET_INFORMATION>() <= *len {
            // SAFETY: records are packed back to back and each gives its own size.
            let r = unsafe { &*buf.as_ptr().cast::<u8>().add(at).cast::<SYSTEM_CPU_SET_INFORMATION>() };
            if r.Size == 0 {
                break;
            }
            // SAFETY: CpuSet is the only kind of record there is.
            let s = unsafe { r.Anonymous.CpuSet };
            if s.Group == 0 {
                let mine = |(mask, _): &&(usize, u32)| mask >> s.LogicalProcessorIndex & 1 == 1;
                out.push(Thread {
                    id: s.Id,
                    logical: s.LogicalProcessorIndex,
                    core: s.CoreIndex,
                    class: s.EfficiencyClass,
                    cache: s.LastLevelCacheIndex,
                    cache_mb: shared.iter().find(mine).map_or(0, |(_, mb)| *mb),
                });
            }
            at += r.Size as usize;
        }
    }
    out
}

/// Mode `n` of a display. The name is null-terminated.
fn mode(display: &[u16], n: u32) -> Option<DEVMODEW> {
    // SAFETY: plain data, for which all zeroes is valid.
    let mut m: DEVMODEW = unsafe { std::mem::zeroed() };
    m.dmSize = size_of::<DEVMODEW>() as u16;
    // SAFETY: the caller passes a null-terminated name.
    (unsafe { EnumDisplaySettingsW(display.as_ptr(), n, &mut m) } != 0).then_some(m)
}

pub fn displays() -> Vec<Display> {
    let mut out = Vec::new();
    for i in 0.. {
        // SAFETY: both structs are plain data, and `cb`/`dmSize` tell Windows how big they are.
        let mut dev: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        dev.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        // SAFETY: as above.
        if unsafe { EnumDisplayDevicesW(null(), i, &mut dev, 0) } == 0 {
            break;
        }
        if dev.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP == 0 {
            continue;
        }
        let mode = |n: u32| mode(&dev.DeviceName, n);
        let Some(now) = mode(ENUM_CURRENT_SETTINGS) else {
            continue;
        };
        let size = |m: &DEVMODEW| (m.dmPelsWidth, m.dmPelsHeight);
        let max = (0..).map_while(mode).filter(|m| size(m) == size(&now)).map(|m| m.dmDisplayFrequency).max();
        let main = dev.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0;
        out.push(Display {
            device: narrow(&dev.DeviceName),
            name: if main { "Main display".into() } else { format!("Display {}", i + 1) },
            width: now.dmPelsWidth,
            height: now.dmPelsHeight,
            hz: now.dmDisplayFrequency,
            max_hz: max.unwrap_or(0).max(now.dmDisplayFrequency),
        });
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::engine::Engine;
    use crate::plan::Change;

    const TOP: &str = r"Software\StratumTest";

    fn slot(key: &str, name: &str) -> Slot {
        Slot::Registry { hive: Hive::Hkcu, key: format!(r"{TOP}\{key}"), name: name.into() }
    }

    /// Runs against the real registry, under a key of its own.
    #[test]
    fn the_registry_comes_back_byte_for_byte() {
        let mut host = WinHost;
        let odd = Value::Raw { ty: 0x1234, bytes: vec![1, 2, 3] };
        let empty = Value::Raw { ty: 3, bytes: vec![] };
        host.write(&slot("Old", ""), &Value::string("the default value")).unwrap();
        host.write(&slot("Old", "Odd"), &odd).unwrap();
        host.write(&slot("Old", "Empty"), &empty).unwrap();
        let dir = std::env::temp_dir().join(format!("stratum-win-{}", std::process::id()));
        let todo: Vec<Change> = [
            (slot(r"New\Deep", "A"), Value::dword(1)),
            (slot("Old", ""), Value::Absent),
            (slot("Old", "Odd"), Value::string("changed")),
            (slot("Old", "Empty"), Value::dword(5)),
        ]
        .into_iter()
        .map(|(slot, want)| Change { now: host.read(&slot).unwrap(), slot, want })
        .collect();
        let mut e = Engine::new(&mut host, dir.join("ledger.json"));
        e.apply("test", &todo).unwrap();
        for c in &todo {
            assert_eq!(e.host.read(&c.slot).unwrap(), c.want);
        }
        e.undo(None).unwrap();
        assert_eq!(host.read(&slot("Old", "")).unwrap(), Value::string("the default value"));
        assert_eq!(host.read(&slot("Old", "Odd")).unwrap(), odd);
        assert_eq!(host.read(&slot("Old", "Empty")).unwrap(), empty);
        assert_eq!(host.missing_key(&slot(r"New\Deep", "A")), Some(format!(r"{TOP}\New")));
        for name in ["", "Odd", "Empty"] {
            host.write(&slot("Old", name), &Value::Absent).unwrap();
        }
        host.prune(Hive::Hkcu, &format!(r"{TOP}\Old"), TOP).unwrap();
        assert!(host.missing_key(&slot("Old", "")).is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn registry() -> String {
        let dir = std::env::temp_dir().join(format!("stratum-reg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut all = String::new();
        for (n, root) in [r"HKLM\SOFTWARE", r"HKLM\SYSTEM\CurrentControlSet", "HKCU"].iter().enumerate() {
            let file = dir.join(format!("{n}.reg"));
            output("reg.exe", &["export", root, &file.display().to_string(), "/y"]).unwrap();
            let bytes = std::fs::read(&file).unwrap();
            let units: Vec<u16> = bytes.as_chunks().0.iter().map(|p| u16::from_le_bytes(*p)).collect();
            all += &String::from_utf16_lossy(&units);
        }
        let _ = std::fs::remove_dir_all(dir);
        all
    }

    /// Applies every rule that fits, then undoes them all and compares the whole registry. It
    /// changes the machine it runs on, so run it only on one you can throw away:
    /// `cargo test -p stratum-core -- --ignored`
    #[test]
    #[ignore = "changes the whole machine"]
    fn every_rule_on_a_throwaway_windows() {
        use crate::engine::Outcome;
        use crate::plan::plan;
        let pc = crate::Pc::read().unwrap_or_else(|e| {
            println!("using the example PC: {e}");
            crate::Pc::example()
        });
        let mut host = WinHost;
        let dir = std::env::temp_dir().join(format!("stratum-all-{}", std::process::id()));
        let before = plan(&pc, &host, &Default::default());
        let start = registry();
        let mut engine = Engine::new(&mut host, dir.join("ledger.json"));
        let (mut changed, mut failed) = (0, Vec::new());
        for item in before.items.iter() {
            match &item.state {
                crate::State::Ready { changes } => match engine.apply(&item.rule.id, changes).unwrap() {
                    Outcome::Failed { why } => failed.push(format!("{}: {why}", item.rule.id)),
                    _ => changed += 1,
                },
                other => println!("skipped {}: {other:?}", item.rule.id),
            }
        }
        let middle = registry();
        let undone = engine.undo(None).unwrap();
        failed.extend(undone.iter().filter(|r| matches!(r.outcome, Outcome::Failed { .. })).map(|r| format!("{r:?}")));
        assert_ne!(middle, start);
        // Windows itself keeps writing to the registry, so look only at what the rules touched.
        let after = plan(&pc, &host, &Default::default());
        for (b, a) in before.items.iter().zip(&after.items) {
            assert_eq!(b.state, a.state, "{} did not come back", b.rule.id);
        }
        let lines = |text: &str| text.lines().map(str::to_string).collect::<std::collections::BTreeSet<_>>();
        let (was, is) = (lines(&start), lines(&registry()));
        println!("{changed} rules applied and undone. Registry lines that differ:");
        for l in was.symmetric_difference(&is).take(40) {
            println!("  {l}");
        }
        let _ = std::fs::remove_dir_all(dir);
        assert!(failed.is_empty(), "{failed:#?}");
    }

    #[test]
    fn missing_things_are_missing() {
        assert_eq!(WinHost.read(&Slot::Service { name: "NoSuchService".into() }), Err(HostError::Missing));
        assert_eq!(WinHost.read(&Slot::App { name: "No.Such.App".into() }), Ok(Value::Absent));
        assert!(!threads().is_empty());
    }

    #[test]
    fn text_formats_are_understood() {
        let id = "381b4222-f694-41f0-9685-ff5bb260df2e";
        assert_eq!(guid_text(&guid(&format!("{{{id}}}")).unwrap()), id);
        assert!(guid("381b4222").is_err());
        assert_eq!(
            family("Microsoft.BingNews_4.1.2.0_x64__8wekyb3d8bbwe").unwrap(),
            "Microsoft.BingNews_8wekyb3d8bbwe"
        );
        assert_eq!(family("Microsoft.BingNews_4.1.2.0_neutral_split.scale-150_8wekyb3d8bbwe"), None);
        assert!(plain_name("x'; Remove-Item").is_err());
        let trigger =
            "<Triggers><T><Enabled>false</Enabled></T></Triggers><Settings><Enabled>true</Enabled></Settings>";
        assert_eq!(task_enabled(trigger), Some(true));
        assert_eq!(task_enabled("<Settings>\r\n <Enabled>false</Enabled>\r\n</Settings>"), Some(false));
        assert_eq!(task_enabled(""), None);
    }
}
