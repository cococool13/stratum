//! The real Windows behind [`Host`], plus native Win32 hardware discovery and system calls.
//! Zero PowerShell or WMI spawns on the read/plan/status/undo/task hot paths.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    ALLOC_LOG_CONF, CM_Free_Log_Conf_Handle, CM_Free_Res_Des_Handle, CM_Get_DevNode_Status, CM_Get_Device_IDW,
    CM_Get_First_Log_Conf, CM_Get_Next_Res_Des, CM_Get_Parent, CM_Get_Res_Des_Data, CM_Get_Res_Des_Data_Size,
    CR_SUCCESS, DIGCF_PRESENT, DN_HAS_PROBLEM, HDEVINFO, MEM_DES, MEM_LARGE_DES, ResType_Mem, ResType_MemLarge,
    SP_DEVINFO_DATA, SPDRP_BUSNUMBER, SPDRP_DEVICEDESC, SPDRP_DRIVER, SPDRP_FRIENDLYNAME, SPDRP_SERVICE,
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDeviceInstanceIdW,
    SetupDiGetDeviceRegistryPropertyW,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, E_ACCESSDENIED, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS,
    ERROR_PATH_NOT_FOUND, ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SUCCESS, INVALID_HANDLE_VALUE, LocalFree,
    RPC_E_CHANGED_MODE, SysAllocString, SysFreeString, VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE,
};
use windows_sys::Win32::Graphics::Gdi::{
    CDS_UPDATEREGISTRY, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP,
    DISPLAY_DEVICE_PRIMARY_DEVICE, DISPLAY_DEVICEW, DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH,
    ENUM_CURRENT_SETTINGS, EnumDisplayDevicesW, EnumDisplaySettingsW,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, LookupAccountSidW, SID_NAME_USE, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER, TokenElevation,
    TokenUser,
};
use windows_sys::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows_sys::Win32::System::Power::{
    GetSystemPowerStatus, PowerGetActiveScheme, PowerReadACValueIndex, PowerSetActiveScheme, PowerWriteACValueIndex,
    SYSTEM_POWER_STATUS,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, KEY_WRITE, REG_OPTION_NON_VOLATILE,
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyExW, RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW, RegQueryInfoKeyW,
    RegQueryValueExW, RegSetValueExW,
};
use windows_sys::Win32::System::RemoteDesktop::{
    ProcessIdToSessionId, WTS_CURRENT_SERVER_HANDLE, WTSDomainName, WTSFreeMemory, WTSGetActiveConsoleSessionId,
    WTSQuerySessionInformationW, WTSUserName,
};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, ControlService, DeleteService, OpenSCManagerW,
    OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfig2W, QueryServiceConfigW, QueryServiceStatus, SC_HANDLE,
    SC_MANAGER_CONNECT, SERVICE_AUTO_START, SERVICE_CHANGE_CONFIG, SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
    SERVICE_CONTROL_STOP, SERVICE_DELAYED_AUTO_START_INFO, SERVICE_NO_CHANGE, SERVICE_QUERY_CONFIG,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED,
};
use windows_sys::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetSystemCpuSetInformation, GetSystemDirectoryW, GetSystemFirmwareTable,
    GlobalMemoryStatusEx, MEMORYSTATUSEX, RelationCache, SYSTEM_CPU_SET_INFORMATION,
    SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, GetCurrentProcess, GetCurrentProcessId, OpenProcessToken,
};
use windows_sys::Win32::System::Variant::{VARIANT, VT_I4, VT_UI4};
use windows_sys::Win32::UI::Shell::PropertiesSystem::{
    GPS_DEFAULT, PROPERTYKEY, PSGetPropertyKeyFromName, SHGetPropertyStoreFromParsingName,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath};
use windows_sys::core::{BSTR, GUID};

use crate::catalog::{Action, AntiCheat, Need, Rule, Target};
use crate::host::{Host, HostError, ancestors, is_within};
use crate::pc::{Board, Device, Display, Memory, Pc, Thread, clean_cpu_name, parse_smbios, parse_steam_vdf};
use crate::slot::{DELAYED, Hive, KEEPER, REG_BINARY, REG_QWORD, Slot, Value};

/// RAII wrapper for raw COM interface pointers.
struct ComPtr(*mut c_void);

impl Drop for ComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: valid COM pointer; vtable slot 2 is `IUnknown::Release`.
            unsafe {
                let vtbl = *(self.0 as *const *const *const c_void);
                let release = std::mem::transmute::<*const c_void, unsafe extern "system" fn(*mut c_void) -> u32>(
                    *vtbl.add(2),
                );
                release(self.0);
            }
        }
    }
}

/// RAII wrapper for Win32 `BSTR` strings allocated by `SysAllocString`.
struct Bstr(BSTR);

impl Bstr {
    fn new(s: &str) -> Self {
        with_wide(s, |p| {
            // SAFETY: `p` is null-terminated UTF-16.
            Self(unsafe { SysAllocString(p) })
        })
    }
}

impl Drop for Bstr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: allocated by `SysAllocString` above.
            unsafe { SysFreeString(self.0) };
        }
    }
}

/// Connected COM Task Scheduler 2.0 session (`ITaskService` -> root `ITaskFolder("\\")`).
/// Reads and toggles live scheduled task state in ~0.1–0.2 ms with zero `schtasks.exe` spawns.
struct TaskSched {
    root: Option<ComPtr>,
    com_owned: bool,
}

const CLSID_TASK_SCHEDULER: GUID = GUID::from_u128(0x0f87_369f_a4e5_4cfc_bd3e_73e6_1545_72dd);
const IID_ITASK_SERVICE: GUID = GUID::from_u128(0x2fab_a4c7_4da9_4013_9697_20cc_3fd4_0f85);
const HRESULT_FILE_NOT_FOUND: i32 = 0x8007_0002_u32 as i32;
const HRESULT_PATH_NOT_FOUND: i32 = 0x8007_0003_u32 as i32;

impl TaskSched {
    fn connect() -> Result<Self, HostError> {
        // SAFETY: COM apartment init + CoCreateInstance + ITaskService::Connect/GetFolder.
        unsafe {
            let hr_co = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
            let com_owned = hr_co >= 0;
            if hr_co < 0 && hr_co != RPC_E_CHANGED_MODE {
                return Err(HostError::Failed(format!("COM init failed (0x{:08x})", hr_co as u32)));
            }
            let mut svc_raw: *mut c_void = null_mut();
            let hr = CoCreateInstance(
                &CLSID_TASK_SCHEDULER,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_ITASK_SERVICE,
                &mut svc_raw,
            );
            if hr < 0 || svc_raw.is_null() {
                if com_owned {
                    CoUninitialize();
                }
                return Err(hresult_err(hr));
            }
            let svc = ComPtr(svc_raw);
            let vtbl = *(svc.0 as *const *const *const c_void);
            // ITaskService::Connect is vtable slot 10 (IUnknown=3, IDispatch=4, GetFolder=7, GetRunningTasks=8, NewTask=9, Connect=10).
            let connect = std::mem::transmute::<
                *const c_void,
                unsafe extern "system" fn(*mut c_void, VARIANT, VARIANT, VARIANT, VARIANT) -> i32,
            >(*vtbl.add(10));
            let empty: VARIANT = std::mem::zeroed();
            let hr = connect(svc.0, empty, empty, empty, empty);
            if hr < 0 {
                drop(svc);
                if com_owned {
                    CoUninitialize();
                }
                return Err(hresult_err(hr));
            }
            // ITaskService::GetFolder is vtable slot 7.
            let get_folder = std::mem::transmute::<
                *const c_void,
                unsafe extern "system" fn(*mut c_void, BSTR, *mut *mut c_void) -> i32,
            >(*vtbl.add(7));
            let slash = Bstr::new(r"\");
            let mut folder_raw: *mut c_void = null_mut();
            let hr = get_folder(svc.0, slash.0, &mut folder_raw);
            drop(slash);
            drop(svc);
            if hr < 0 || folder_raw.is_null() {
                if com_owned {
                    CoUninitialize();
                }
                return Err(hresult_err(hr));
            }
            Ok(Self { root: Some(ComPtr(folder_raw)), com_owned })
        }
    }

    /// Resolves `(folder, leaf_task_name)` for paths like `\Stratum\Keep my choices` by navigating
    /// subfolders via `ITaskFolder::GetFolder` (vtable slot 9) so `GetTask`/`DeleteTask` always
    /// receive a bare leaf name in the owning folder.
    fn open_folder_and_leaf<'a>(&self, path: &'a str) -> Result<(Option<ComPtr>, &'a str), HostError> {
        let root = self.root.as_ref().ok_or_else(|| HostError::Failed("Task Scheduler closed".into()))?;
        let trimmed = path.trim_start_matches('\\');
        let Some((dir, leaf)) = trimmed.rsplit_once('\\') else {
            return Ok((None, trimmed));
        };
        let bdir = Bstr::new(dir);
        let mut sub_raw: *mut c_void = null_mut();
        // SAFETY: ITaskFolder::GetFolder is vtable slot 9 (IUnknown=3, IDispatch=4, Name=7, Path=8, GetFolder=9).
        let hr = unsafe {
            let vtbl = *(root.0 as *const *const *const c_void);
            let get_sub = std::mem::transmute::<
                *const c_void,
                unsafe extern "system" fn(*mut c_void, BSTR, *mut *mut c_void) -> i32,
            >(*vtbl.add(9));
            get_sub(root.0, bdir.0, &mut sub_raw)
        };
        if hr < 0 || sub_raw.is_null() {
            return Err(hresult_err(hr));
        }
        Ok((Some(ComPtr(sub_raw)), leaf))
    }

    fn get_task(&self, path: &str) -> Result<ComPtr, HostError> {
        let root = self.root.as_ref().ok_or_else(|| HostError::Failed("Task Scheduler closed".into()))?;
        let (sub, leaf) = self.open_folder_and_leaf(path)?;
        let folder = sub.as_ref().unwrap_or(root);
        let bstr = Bstr::new(leaf);
        let mut task_raw: *mut c_void = null_mut();
        // SAFETY: ITaskFolder::GetTask is vtable slot 13.
        let hr = unsafe {
            let vtbl = *(folder.0 as *const *const *const c_void);
            let get_task = std::mem::transmute::<
                *const c_void,
                unsafe extern "system" fn(*mut c_void, BSTR, *mut *mut c_void) -> i32,
            >(*vtbl.add(13));
            get_task(folder.0, bstr.0, &mut task_raw)
        };
        if hr < 0 || task_raw.is_null() {
            return Err(hresult_err(hr));
        }
        Ok(ComPtr(task_raw))
    }

    fn get_enabled(&self, path: &str) -> Result<bool, HostError> {
        let task = self.get_task(path)?;
        let mut enabled: VARIANT_BOOL = VARIANT_FALSE;
        // SAFETY: IRegisteredTask::get_Enabled is vtable slot 10.
        let hr = unsafe {
            let vtbl = *(task.0 as *const *const *const c_void);
            let get_en = std::mem::transmute::<
                *const c_void,
                unsafe extern "system" fn(*mut c_void, *mut VARIANT_BOOL) -> i32,
            >(*vtbl.add(10));
            get_en(task.0, &mut enabled)
        };
        if hr < 0 {
            return Err(hresult_err(hr));
        }
        Ok(enabled != VARIANT_FALSE)
    }

    fn set_enabled(&self, path: &str, on: bool) -> Result<(), HostError> {
        let task = self.get_task(path)?;
        // SAFETY: IRegisteredTask::put_Enabled is vtable slot 11.
        let hr = unsafe {
            let vtbl = *(task.0 as *const *const *const c_void);
            let put_en = std::mem::transmute::<
                *const c_void,
                unsafe extern "system" fn(*mut c_void, VARIANT_BOOL) -> i32,
            >(*vtbl.add(11));
            put_en(task.0, if on { VARIANT_TRUE } else { VARIANT_FALSE })
        };
        if hr < 0 { Err(hresult_err(hr)) } else { Ok(()) }
    }

    fn exists(&self, path: &str) -> Result<bool, HostError> {
        match self.get_task(path) {
            Ok(_) => Ok(true),
            Err(HostError::Missing) => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn delete(&self, path: &str) -> Result<(), HostError> {
        let root = self.root.as_ref().ok_or_else(|| HostError::Failed("Task Scheduler closed".into()))?;
        let (sub, leaf) = match self.open_folder_and_leaf(path) {
            Ok(v) => v,
            Err(HostError::Missing) => return Ok(()),
            Err(e) => return Err(e),
        };
        let folder = sub.as_ref().unwrap_or(root);
        let bstr = Bstr::new(leaf);
        // SAFETY: ITaskFolder::DeleteTask is vtable slot 15.
        let hr = unsafe {
            let vtbl = *(folder.0 as *const *const *const c_void);
            let del = std::mem::transmute::<
                *const c_void,
                unsafe extern "system" fn(*mut c_void, BSTR, i32) -> i32,
            >(*vtbl.add(15));
            del(folder.0, bstr.0, 0)
        };
        if hr < 0 {
            match hresult_err(hr) {
                HostError::Missing => Ok(()),
                other => Err(other),
            }
        } else {
            Ok(())
        }
    }
}

impl Drop for TaskSched {
    fn drop(&mut self) {
        // Release COM pointer BEFORE uninitializing the apartment.
        self.root = None;
        if self.com_owned {
            // SAFETY: matches successful `CoInitializeEx` above.
            unsafe { CoUninitialize() };
        }
    }
}

fn hresult_err(hr: i32) -> HostError {
    if hr == HRESULT_FILE_NOT_FOUND || hr == HRESULT_PATH_NOT_FOUND {
        HostError::Missing
    } else if hr == E_ACCESSDENIED {
        HostError::Denied
    } else {
        HostError::Failed(io::Error::from_raw_os_error(hr).to_string())
    }
}

/// Cached Windows host handle. Reuses one SCM connection, one COM Task Scheduler session, and
/// refreshable per-pass caches for active power plan, boot entry, and installed app indexes.
pub struct WinHost {
    scm: RefCell<Option<SC_HANDLE>>,
    task_sched: RefCell<Option<TaskSched>>,
    power_plan: RefCell<Option<String>>,
    boot_id: RefCell<Option<String>>,
    repo_apps: RefCell<Option<HashMap<String, String>>>,
    prov_apps: RefCell<Option<HashSet<String>>>,
}

impl Default for WinHost {
    fn default() -> Self {
        Self::new()
    }
}

impl WinHost {
    pub fn new() -> Self {
        Self {
            scm: RefCell::new(None),
            task_sched: RefCell::new(None),
            power_plan: RefCell::new(None),
            boot_id: RefCell::new(None),
            repo_apps: RefCell::new(None),
            prov_apps: RefCell::new(None),
        }
    }

    fn scm(&self) -> Result<SC_HANDLE, HostError> {
        let mut guard = self.scm.borrow_mut();
        if let Some(h) = *guard {
            return Ok(h);
        }
        // SAFETY: null names mean this machine and its default database.
        let h = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) };
        if h.is_null() {
            Err(last_error())
        } else {
            *guard = Some(h);
            Ok(h)
        }
    }

    fn with_task_sched<R>(&self, f: impl FnOnce(&TaskSched) -> Result<R, HostError>) -> Result<R, HostError> {
        let mut guard = self.task_sched.borrow_mut();
        if guard.is_none() {
            *guard = Some(TaskSched::connect()?);
        }
        match guard.as_ref() {
            Some(ts) => f(ts),
            None => Err(HostError::Failed("Task Scheduler unavailable".into())),
        }
    }

    fn repo_lookup(&self, name: &str) -> Option<String> {
        let mut cache = self.repo_apps.borrow_mut();
        let map = cache.get_or_insert_with(|| {
            let mut out = HashMap::new();
            if let Ok(k) = Key::open(Hive::Hkcu, REPOSITORY, KEY_READ) {
                for pkg in k.children() {
                    if let Some(prefix) = pkg.split('_').next()
                        && let Some(fam) = family(&pkg)
                    {
                        out.entry(prefix.to_ascii_lowercase()).or_insert(fam);
                    }
                }
            }
            out
        });
        map.get(&name.to_ascii_lowercase()).cloned()
    }

    fn prov_has(&self, name: &str) -> bool {
        let mut cache = self.prov_apps.borrow_mut();
        let set = cache.get_or_insert_with(|| {
            let mut out = HashSet::new();
            if let Ok(k) = Key::open(Hive::Hklm, PROVISIONED, KEY_READ) {
                for pkg in k.children() {
                    if let Some(prefix) = pkg.split('_').next() {
                        out.insert(prefix.to_ascii_lowercase());
                    }
                }
            }
            out
        });
        set.contains(&name.to_ascii_lowercase())
    }
}

impl Drop for WinHost {
    fn drop(&mut self) {
        // Drop COM session first before closing handles.
        *self.task_sched.borrow_mut() = None;
        if let Some(h) = self.scm.borrow_mut().take()
            && !h.is_null()
        {
            // SAFETY: the handle came from a successful OpenSCManagerW and is closed once.
            unsafe { CloseServiceHandle(h) };
        }
    }
}

/// Runs `f` with a null-terminated UTF-16 pointer, using a stack buffer to avoid heap allocation
/// on 99.9% of Win32 keys, value names, and paths.
#[inline]
fn with_wide<R>(s: &str, f: impl FnOnce(*const u16) -> R) -> R {
    if s.len() < 256 {
        let mut buf = [0u16; 256];
        let mut n = 0usize;
        for u in s.encode_utf16() {
            if n + 1 >= buf.len() {
                let heap = wide(s);
                return f(heap.as_ptr());
            }
            buf[n] = u;
            n += 1;
        }
        buf[n] = 0;
        return f(buf.as_ptr());
    }
    let heap = wide(s);
    f(heap.as_ptr())
}

pub fn wide(s: &str) -> Vec<u16> {
    let mut out = Vec::with_capacity(s.len() + 1);
    out.extend(s.encode_utf16());
    out.push(0);
    out
}

fn narrow(units: &[u16]) -> String {
    String::from_utf16_lossy(units.split(|u| *u == 0).next().unwrap_or_default())
}

#[inline]
fn contains_ci(haystack: &str, needle: &str) -> bool {
    let (hb, nb) = (haystack.as_bytes(), needle.as_bytes());
    if nb.is_empty() {
        return true;
    }
    hb.windows(nb.len()).any(|w| w.eq_ignore_ascii_case(nb))
}

#[inline]
fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    let (hb, nb) = (haystack.as_bytes(), needle.as_bytes());
    if nb.is_empty() {
        return Some(0);
    }
    hb.windows(nb.len()).position(|w| w.eq_ignore_ascii_case(nb))
}

#[inline]
fn ends_with_ci(s: &str, suffix: &str) -> bool {
    let (sb, ub) = (s.as_bytes(), suffix.as_bytes());
    sb.len() >= ub.len() && sb[sb.len() - ub.len()..].eq_ignore_ascii_case(ub)
}

fn system32_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let mut buf = [0u16; 260];
        // SAFETY: the length passed is the buffer's own.
        unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), 260) };
        PathBuf::from(narrow(&buf))
    })
}

/// The user's real Downloads folder (respects folder redirection via `SHGetKnownFolderPath`).
pub fn downloads_dir() -> Option<PathBuf> {
    // SAFETY: `raw` is freed via `CoTaskMemFree` when the call succeeds.
    unsafe {
        let mut raw = null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Downloads, 0, null_mut(), &mut raw) >= 0 && !raw.is_null() {
            let mut len = 0usize;
            while *raw.add(len) != 0 {
                len += 1;
            }
            let path = PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(raw, len)));
            CoTaskMemFree(raw.cast());
            return Some(path);
        }
    }
    std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Downloads"))
}

/// A program in System32, by full path so nothing earlier on PATH can stand in for it.
pub fn system32(name: &str) -> PathBuf {
    system32_dir().join(name)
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

/// Checks whether the current process has an elevated administrator token (~5 µs).
pub fn is_admin() -> bool {
    // SAFETY: local handles and out pointers; handle is closed once.
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&raw mut elev).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        CloseHandle(token);
        ok != 0 && elev.TokenIsElevated != 0
    }
}

/// True when the named Windows service currently exists and is in `SERVICE_RUNNING` state.
pub fn service_running(name: &str) -> bool {
    // SAFETY: handles are checked for null and closed once.
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return false;
        }
        let svc = with_wide(name, |p| OpenServiceW(scm, p, SERVICE_QUERY_STATUS));
        let mut running = false;
        if !svc.is_null() {
            let mut st: SERVICE_STATUS = std::mem::zeroed();
            if QueryServiceStatus(svc, &mut st) != 0 {
                running = st.dwCurrentState == SERVICE_RUNNING;
            }
            CloseServiceHandle(svc);
        }
        CloseServiceHandle(scm);
        running
    }
}

/// Stops a temporary kernel driver service, waits synchronously for `SERVICE_STOPPED` (so the
/// `.sys` file handle is released before deleting its folder), and deletes the service entry.
pub fn stop_and_delete_service(name: &str) {
    const DELETE: u32 = 0x0001_0000;
    // SAFETY: handles are checked for null and closed once.
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return;
        }
        let svc = with_wide(name, |p| OpenServiceW(scm, p, SERVICE_STOP | SERVICE_QUERY_STATUS | DELETE));
        if !svc.is_null() {
            let mut st: SERVICE_STATUS = std::mem::zeroed();
            if ControlService(svc, SERVICE_CONTROL_STOP, &mut st) == 0 {
                let _ = QueryServiceStatus(svc, &mut st);
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            while st.dwCurrentState != SERVICE_STOPPED && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
                if QueryServiceStatus(svc, &mut st) == 0 {
                    break;
                }
            }
            let _ = DeleteService(svc);
            CloseServiceHandle(svc);
        }
        CloseServiceHandle(scm);
    }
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
        let code = with_wide(path, |p| {
            // SAFETY: the path is null-terminated and the out pointer is valid.
            unsafe { RegOpenKeyExW(root(hive), p, 0, access | KEY_WOW64_64KEY, &mut key) }
        });
        check(code)?;
        Ok(Self(key))
    }

    fn create(hive: Hive, path: &str) -> Result<Self, HostError> {
        let mut key = null_mut();
        let code = with_wide(path, |p| {
            // SAFETY: as in `open`; the optional pointers may be null.
            unsafe {
                RegCreateKeyExW(
                    root(hive),
                    p,
                    0,
                    null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_WRITE | KEY_WOW64_64KEY,
                    null(),
                    &mut key,
                    null_mut(),
                )
            }
        });
        check(code)?;
        Ok(Self(key))
    }

    fn get(&self, name: &str) -> Result<Value, HostError> {
        with_wide(name, |name_ptr| {
            // Stack fast-path avoids a second RegQueryValueExW syscall + allocation for small values.
            let mut stack = [0u8; 64];
            let (mut ty, mut len) = (0u32, stack.len() as u32);
            // SAFETY: `len` is the stack buffer's size.
            let code = unsafe { RegQueryValueExW(self.0, name_ptr, null(), &mut ty, stack.as_mut_ptr(), &mut len) };
            match code {
                ERROR_FILE_NOT_FOUND => return Ok(Value::Absent),
                ERROR_SUCCESS => {
                    return Ok(Value::Raw { ty, bytes: crate::slot::RawBytes::from_slice(&stack[..len as usize]) });
                }
                ERROR_MORE_DATA => {}
                code => check(code)?,
            }
            let mut bytes = vec![0u8; len as usize];
            loop {
                let mut cap = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
                // SAFETY: `cap` is the buffer's size.
                let code = unsafe { RegQueryValueExW(self.0, name_ptr, null(), &mut ty, bytes.as_mut_ptr(), &mut cap) };
                match code {
                    ERROR_FILE_NOT_FOUND => return Ok(Value::Absent),
                    ERROR_SUCCESS => {
                        bytes.truncate(cap as usize);
                        return Ok(Value::Raw { ty, bytes: bytes.into() });
                    }
                    ERROR_MORE_DATA => bytes.resize(cap as usize, 0),
                    code => check(code)?,
                }
            }
        })
    }

    fn set(&self, name: &str, value: &Value) -> Result<(), HostError> {
        with_wide(name, |name_ptr| match value {
            // SAFETY: the name is null-terminated.
            Value::Absent => match check(unsafe { RegDeleteValueW(self.0, name_ptr) }) {
                Err(HostError::Missing) => Ok(()),
                other => other,
            },
            Value::Raw { ty, bytes } => {
                let len = u32::try_from(bytes.len()).map_err(|_| wrong_kind())?;
                // An empty Vec points nowhere, and Windows checks the pointer even when the length is 0.
                let data = if bytes.is_empty() { null() } else { bytes.as_ptr() };
                // SAFETY: `len` is the length of `bytes`.
                check(unsafe { RegSetValueExW(self.0, name_ptr, 0, *ty, data, len) })
            }
            _ => Err(wrong_kind()),
        })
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

fn reg_text(hive: Hive, path: &str, name: &str) -> Option<String> {
    Key::open(hive, path, KEY_READ).ok()?.get(name).ok()?.as_text()
}

fn reg_dword(hive: Hive, path: &str, name: &str) -> Option<u32> {
    Key::open(hive, path, KEY_READ).ok()?.get(name).ok()?.as_dword()
}

fn reg_qword_or_dword(k: &Key, qname: &str, dname: &str) -> Option<u64> {
    if let Ok(Value::Raw { ty, bytes }) = k.get(qname)
        && matches!(ty, REG_QWORD | REG_BINARY)
        && let Ok(arr) = <[u8; 8]>::try_from(bytes.as_slice())
    {
        return Some(u64::from_le_bytes(arr));
    }
    if let Ok(v) = k.get(dname) {
        if let Some(d) = v.as_dword() {
            return Some(u64::from(d));
        }
        if let Value::Raw { ty: REG_BINARY, bytes } = v {
            if let Ok(arr) = <[u8; 8]>::try_from(bytes.as_slice()) {
                return Some(u64::from_le_bytes(arr));
            }
            if let Ok(arr) = <[u8; 4]>::try_from(bytes.as_slice()) {
                return Some(u64::from(u32::from_le_bytes(arr)));
            }
        }
    }
    None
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
    fn open_with(manager: SC_HANDLE, name: &str, access: u32) -> Result<Self, HostError> {
        // SAFETY: the manager handle is open and the name is null-terminated.
        let service = with_wide(name, |p| unsafe { OpenServiceW(manager, p, access) });
        if service.is_null() { Err(last_error()) } else { Ok(Self(service)) }
    }

    fn start(&self) -> Result<u32, HostError> {
        // The struct is followed by strings, so ask for more room than it needs. 8 KiB is the limit.
        let mut buf = [0u64; 1024];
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
    fn refresh(&mut self) {
        *self.power_plan.borrow_mut() = None;
        *self.boot_id.borrow_mut() = None;
        *self.repo_apps.borrow_mut() = None;
        *self.prov_apps.borrow_mut() = None;
    }

    fn read(&self, slot: &Slot) -> Result<Value, HostError> {
        match slot {
            Slot::Registry { hive, key, name } => match Key::open(*hive, key, KEY_READ) {
                Ok(k) => k.get(name),
                Err(HostError::Missing) => Ok(Value::Absent),
                Err(e) => Err(e),
            },
            Slot::Service { name } => {
                Ok(Value::number(Service::open_with(self.scm()?, name, SERVICE_QUERY_CONFIG)?.start()?))
            }
            Slot::Power { scheme, subgroup, setting } => {
                let (scheme, group, setting) = (self.scheme(scheme)?, guid(subgroup)?, guid(setting)?);
                let mut n = 0;
                // SAFETY: every pointer is to a live local.
                check(unsafe { PowerReadACValueIndex(null_mut(), &scheme, &group, &setting, &mut n) })?;
                Ok(Value::number(n))
            }
            Slot::Task { path } => match self.with_task_sched(|ts| ts.get_enabled(path)) {
                Ok(on) => Ok(Value::Bool { on }),
                Err(HostError::Missing) => Err(HostError::Missing),
                Err(_) => {
                    let xml = output("schtasks.exe", &["/Query", "/TN", path, "/XML", "ONE"])
                        .map_err(|_| HostError::Missing)?;
                    Ok(Value::Bool { on: task_enabled(&xml).ok_or(HostError::Missing)? })
                }
            },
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
            Slot::App { name } => Ok(self.repo_lookup(name).map_or(Value::Absent, |text| Value::Text { text })),
            Slot::Refresh { display } => {
                let now = with_wide(display, |p| mode_ptr(p, ENUM_CURRENT_SETTINGS)).ok_or(HostError::Missing)?;
                Ok(Value::number(now.dmDisplayFrequency))
            }
            Slot::ScanSkip { path } => {
                let key = r"SOFTWARE\Microsoft\Windows Defender\Exclusions\Paths";
                let slot = Slot::Registry { hive: Hive::Hklm, key: key.into(), name: path.clone() };
                Ok(if self.read(&slot)? == Value::Absent { Value::Absent } else { Value::Bool { on: true } })
            }
            Slot::Keeper => match self.with_task_sched(|ts| ts.exists(KEEPER)) {
                Ok(true) => Ok(Value::Bool { on: true }),
                Ok(false) => Ok(Value::Absent),
                Err(_) => Ok(match output("schtasks.exe", &["/Query", "/TN", KEEPER]) {
                    Ok(_) => Value::Bool { on: true },
                    Err(_) => Value::Absent,
                }),
            },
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
            (Slot::Service { name }, Value::Number { n }) => {
                Service::open_with(self.scm()?, name, SERVICE_CHANGE_CONFIG)?.set_start(*n)
            }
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
            (Slot::Task { path }, Value::Bool { on }) => match self.with_task_sched(|ts| ts.set_enabled(path, *on)) {
                Ok(()) => Ok(()),
                Err(e @ (HostError::Denied | HostError::Missing)) => Err(e),
                Err(_) => run("schtasks.exe", &["/Change", "/TN", path, if *on { "/ENABLE" } else { "/DISABLE" }]),
            },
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
                let r = powershell(&format!(
                    "$ErrorActionPreference='Stop'; Get-AppxPackage -Name '{name}' | Remove-AppxPackage"
                ))
                .map(|_| ())
                .map_err(HostError::Failed);
                *self.repo_apps.borrow_mut() = None;
                r
            }
            (Slot::App { .. }, Value::Text { text }) => {
                let family = plain_name(text)?;
                let r = powershell(&format!(
                    "$ErrorActionPreference='Stop'; Add-AppxPackage -RegisterByFamilyName -MainPackage '{family}'"
                ))
                .map(|_| ())
                .map_err(HostError::Failed);
                *self.repo_apps.borrow_mut() = None;
                r
            }
            (Slot::Refresh { display }, Value::Number { n }) => with_wide(display, |p| {
                let mut m = mode_ptr(p, ENUM_CURRENT_SETTINGS).ok_or(HostError::Missing)?;
                m.dmDisplayFrequency = *n;
                m.dmFields = DM_DISPLAYFREQUENCY | DM_PELSWIDTH | DM_PELSHEIGHT;
                // SAFETY: the name is null-terminated and the mode came from Windows itself.
                let code = unsafe { ChangeDisplaySettingsExW(p, &m, null_mut(), CDS_UPDATEREGISTRY, null()) };
                match code {
                    DISP_CHANGE_SUCCESSFUL => Ok(()),
                    _ => Err(HostError::Failed(format!("the display refused {n} Hz"))),
                }
            }),
            (Slot::ScanSkip { path }, _) => {
                let verb = if *value == Value::Absent { "Remove" } else { "Add" };
                let script =
                    format!("$ErrorActionPreference='Stop'; {verb}-MpPreference -ExclusionPath $env:STRATUM_PATH");
                powershell_with(&script, &[("STRATUM_PATH", path)]).map(|_| ()).map_err(HostError::Failed)
            }
            (Slot::Keeper, Value::Absent) => match self.with_task_sched(|ts| ts.delete(KEEPER)) {
                Ok(()) => Ok(()),
                Err(_) => run("schtasks.exe", &["/Delete", "/TN", KEEPER, "/F"]),
            },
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
            let code = with_wide(k, |p| {
                // SAFETY: the path is null-terminated. Windows refuses to delete a key with subkeys.
                unsafe { RegDeleteKeyExW(root(hive), p, KEY_WOW64_64KEY, 0) }
            });
            check(code)?;
        }
        Ok(())
    }

    fn active_power_plan(&self) -> Result<String, HostError> {
        if let Some(cached) = self.power_plan.borrow().as_ref() {
            return Ok(cached.clone());
        }
        let mut scheme: *mut GUID = null_mut();
        // SAFETY: Windows allocates the GUID, and it is freed below.
        check(unsafe { PowerGetActiveScheme(null_mut(), &mut scheme) })?;
        // SAFETY: the call succeeded, so the pointer is valid until freed.
        let text = guid_text(unsafe { &*scheme });
        // SAFETY: allocated by the call above.
        unsafe { LocalFree(scheme.cast()) };
        *self.power_plan.borrow_mut() = Some(text.clone());
        Ok(text)
    }

    fn boot_entry(&self) -> Result<String, HostError> {
        if let Some(cached) = self.boot_id.borrow().as_ref() {
            return Ok(cached.clone());
        }
        // Fast path (~50 µs): if BCD has exactly one non-WinPE Windows OS loader (Type 0x10200003
        // without Element 26000022 WinPE=true), it MUST be `{current}`, skipping `bcdedit.exe`.
        if let Ok(objs) = Key::open(Hive::Hklm, r"BCD00000000\Objects", KEY_READ) {
            let mut loaders = Vec::new();
            for id in objs.children() {
                if reg_dword(Hive::Hklm, &format!(r"BCD00000000\Objects\{id}\Description"), "Type")
                    != Some(0x1020_0003)
                {
                    continue;
                }
                let is_winpe = Key::open(Hive::Hklm, &format!(r"BCD00000000\Objects\{id}\Elements\26000022"), KEY_READ)
                    .ok()
                    .and_then(|k| k.get("Element").ok())
                    .is_some_and(|v| matches!(v, Value::Raw { bytes, .. } if bytes.first().copied() == Some(1)));
                if !is_winpe {
                    loaders.push(id);
                }
            }
            if loaders.len() == 1
                && loaders[0].starts_with('{')
                && loaders[0].ends_with('}')
                && guid(&loaders[0]).is_ok()
            {
                let id = loaders.remove(0);
                *self.boot_id.borrow_mut() = Some(id.clone());
                return Ok(id);
            }
        }
        // Dual-boot / VHDX fallback: ask bcdedit once and cache until refresh().
        let text = output("bcdedit.exe", &["/enum", "{current}", "/v"]).map_err(HostError::Failed)?;
        let id = text
            .split_once('{')
            .and_then(|(_, rest)| rest.split_once('}'))
            .map(|(id, _)| format!("{{{id}}}"))
            .filter(|id| guid(id).is_ok())
            .ok_or(HostError::Missing)?;
        *self.boot_id.borrow_mut() = Some(id.clone());
        Ok(id)
    }

    fn app_can_return(&self, name: &str) -> bool {
        self.prov_has(name)
    }
}

// ============================================================================
// Native Win32 PC discovery (parallelized ~1–2 ms vs ~4,100 ms for `pc.ps1`)
// ============================================================================

const GUID_DEVCLASS_DISPLAY: GUID = GUID::from_u128(0x4d36_e968_e325_11ce_bfc1_0800_2be1_0318);
const GUID_DEVCLASS_NET: GUID = GUID::from_u128(0x4d36_e972_e325_11ce_bfc1_0800_2be1_0318);
const GUID_DEVCLASS_SCSIADAPTER: GUID = GUID::from_u128(0x4d36_e97b_e325_11ce_bfc1_0800_2be1_0318);
const GUID_DEVCLASS_MOUSE: GUID = GUID::from_u128(0x4d36_e96f_e325_11ce_bfc1_0800_2be1_0318);
const IID_IPROPERTYSTORE: GUID = GUID::from_u128(0x886d_8eeb_8cf2_4446_8d02_cdba_1dbd_cf99);

/// Reads every hardware and OS fact in parallel across threads.
pub fn read_pc() -> Pc {
    let (windows, build) = match Key::open(Hive::Hklm, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", KEY_READ) {
        Ok(k) => {
            let build: u32 = k.get("CurrentBuildNumber").ok().and_then(|v| v.as_text()).and_then(|s| s.parse().ok()).unwrap_or(0);
            let raw = k.get("ProductName").ok().and_then(|v| v.as_text()).unwrap_or_else(|| "Windows".into());
            (format_windows_name(&raw, build), build)
        }
        Err(_) => ("Windows".into(), 0),
    };
    let cpu = reg_text(Hive::Hklm, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")
        .map(|s| clean_cpu_name(&s))
        .unwrap_or_default();
    let admin = is_admin();
    let running_as = detect_running_as();
    let tamper_protection = read_tamper_protection();
    let secure_boot =
        reg_dword(Hive::Hklm, r"SYSTEM\CurrentControlSet\Control\SecureBoot\State", "UEFISecureBootEnabled")
            == Some(1);

    std::thread::scope(|s| {
        let t_smbios = s.spawn(read_board_memory_laptop);
        let t_gpu_net = s.spawn(|| (enum_gpus(), enum_ethernet()));
        let t_storage_mouse = s.spawn(|| (enum_nvme(), enum_mouse_usb()));
        let t_disp_threads = s.spawn(|| (displays(), threads()));
        let t_misc = s.spawn(|| (find_game_folders(), is_system_drive_bitlocker(), has_game_bar(), probe_services()));

        let (board, memory, laptop) = t_smbios.join().unwrap_or_default();
        let ((gpus, rebar), ethernet) = t_gpu_net.join().unwrap_or_default();
        let (storage, mouse_usb) = t_storage_mouse.join().unwrap_or_default();
        let (displays, threads) = t_disp_threads.join().unwrap_or_default();
        let (game_folders, bitlocker, game_bar, (vcache_driver, anti_cheats)) = t_misc.join().unwrap_or_default();

        Pc {
            windows,
            build,
            cpu,
            threads,
            gpus,
            ethernet,
            storage,
            mouse_usb,
            displays,
            memory,
            board,
            game_folders,
            laptop,
            admin,
            running_as,
            rebar,
            secure_boot,
            bitlocker,
            tamper_protection,
            game_bar,
            vcache_driver,
            anti_cheats,
        }
    })
}

/// Selective hardware probe for single/subset rule commands (`stratum apply <id>`, `stratum rules <id>`).
/// Only queries the Win32 subsystems actually referenced by `selected`, dropping simple registry
/// commands from ~2 ms to ~0.05 ms of probe time.
pub fn read_pc_for_rules(selected: &[&Rule]) -> Pc {
    let mut need_laptop = false;
    let mut need_threads = false;
    let mut need_cpu = false;
    let mut need_gpus = false;
    let mut need_eth = false;
    let mut need_storage = false;
    let mut need_mouse = false;
    let mut need_displays = false;
    let mut need_games = false;
    let mut need_tamper = false;
    let mut need_ac = false;
    let mut need_running_as = false;
    let mut need_build = false;

    for r in selected {
        if !r.blocked_by.is_empty() {
            need_ac = true;
        }
        for n in r.needs {
            match n {
                Need::Desktop => need_laptop = true,
                Need::Hybrid | Need::Threads(_) => need_threads = true,
                Need::SplitCache | Need::NotSplitCache => {
                    need_threads = true;
                    need_cpu = true;
                }
                Need::Has(_) => need_ac = true,
                Need::TamperOff => need_tamper = true,
                Need::Build(_) => need_build = true,
            }
        }
        for a in r.actions {
            match a {
                Action::Registry { hive: Hive::Hkcu, .. }
                | Action::ListItem { hive: Hive::Hkcu, .. }
                | Action::Clear { hive: Hive::Hkcu, .. }
                | Action::RemoveApp { .. }
                | Action::KeepAfterUpdates => need_running_as = true,
                Action::Device { target, .. } | Action::Driver { target, .. } | Action::InterruptCore { target } => {
                    if matches!(a, Action::InterruptCore { .. }) {
                        need_threads = true;
                    }
                    match target {
                        Target::Gpu => need_gpus = true,
                        Target::Ethernet => need_eth = true,
                        Target::Storage => need_storage = true,
                        Target::MouseUsb => need_mouse = true,
                    }
                }
                Action::GpuDriver { .. } => need_gpus = true,
                Action::TopRefresh => need_displays = true,
                Action::SkipGameScans => need_games = true,
                _ => {}
            }
        }
    }

    let cv = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = if need_build {
        reg_text(Hive::Hklm, cv, "CurrentBuildNumber").and_then(|s| s.parse().ok()).unwrap_or(0)
    } else {
        0
    };
    let cpu = if need_cpu {
        reg_text(Hive::Hklm, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")
            .map(|s| clean_cpu_name(&s))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let laptop = if need_laptop { read_smbios().2 || has_battery() } else { false };
    let heavy_count = usize::from(need_gpus)
        + usize::from(need_eth)
        + usize::from(need_storage)
        + usize::from(need_mouse)
        + usize::from(need_displays)
        + usize::from(need_games)
        + usize::from(need_ac);

    let (gpus, rebar, ethernet, storage, mouse_usb, displays_vec, game_folders, anti_cheats) = if heavy_count > 1 {
        std::thread::scope(|s| {
            let t_gpus = need_gpus.then(|| s.spawn(enum_gpus));
            let t_eth = need_eth.then(|| s.spawn(enum_ethernet));
            let t_nvme = need_storage.then(|| s.spawn(enum_nvme));
            let t_mouse = need_mouse.then(|| s.spawn(enum_mouse_usb));
            let t_disp = need_displays.then(|| s.spawn(displays));
            let t_games = need_games.then(|| s.spawn(find_game_folders));
            let t_ac = need_ac.then(|| s.spawn(|| probe_services().1));
            let (gpus, rebar) = t_gpus.and_then(|h| h.join().ok()).unwrap_or((Vec::new(), None));
            (
                gpus,
                rebar,
                t_eth.and_then(|h| h.join().ok()).unwrap_or_default(),
                t_nvme.and_then(|h| h.join().ok()).unwrap_or_default(),
                t_mouse.and_then(|h| h.join().ok()).unwrap_or_default(),
                t_disp.and_then(|h| h.join().ok()).unwrap_or_default(),
                t_games.and_then(|h| h.join().ok()).unwrap_or_default(),
                t_ac.and_then(|h| h.join().ok()).unwrap_or_default(),
            )
        })
    } else {
        let (gpus, rebar) = if need_gpus { enum_gpus() } else { (Vec::new(), None) };
        (
            gpus,
            rebar,
            if need_eth { enum_ethernet() } else { Vec::new() },
            if need_storage { enum_nvme() } else { Vec::new() },
            if need_mouse { enum_mouse_usb() } else { Vec::new() },
            if need_displays { displays() } else { Vec::new() },
            if need_games { find_game_folders() } else { Vec::new() },
            if need_ac { probe_services().1 } else { Vec::new() },
        )
    };

    Pc {
        windows: String::new(),
        build,
        cpu,
        threads: if need_threads { threads() } else { Vec::new() },
        gpus,
        ethernet,
        storage,
        mouse_usb,
        displays: displays_vec,
        memory: Memory::default(),
        board: Board::default(),
        game_folders,
        laptop,
        admin: is_admin(),
        running_as: if need_running_as { detect_running_as() } else { None },
        rebar,
        secure_boot: false,
        bitlocker: false,
        tamper_protection: if need_tamper { read_tamper_protection() } else { false },
        game_bar: false,
        vcache_driver: false,
        anti_cheats,
    }
}

fn read_board_memory_laptop() -> (Board, Memory, bool) {
    let (mut board, mut memory, mut laptop) = read_smbios();
    if (board.maker.is_empty() || board.model.is_empty() || board.bios_maker.is_empty() || board.bios.is_empty())
        && let Ok(k) = Key::open(Hive::Hklm, r"HARDWARE\DESCRIPTION\System\BIOS", KEY_READ)
    {
        if board.maker.is_empty() {
            board.maker = k.get("BaseBoardManufacturer").ok().and_then(|v| v.as_text()).unwrap_or_default();
        }
        if board.model.is_empty() {
            board.model = k.get("BaseBoardProduct").ok().and_then(|v| v.as_text()).unwrap_or_default();
        }
        if board.bios_maker.is_empty() {
            board.bios_maker = k.get("BIOSVendor").ok().and_then(|v| v.as_text()).unwrap_or_default();
        }
        if board.bios.is_empty() {
            board.bios = k.get("BIOSVersion").ok().and_then(|v| v.as_text()).unwrap_or_default();
        }
    }
    if memory.gb == 0 {
        memory.gb = total_ram_gb();
    }
    if !laptop {
        laptop = has_battery();
    }
    (board, memory, laptop)
}

fn read_tamper_protection() -> bool {
    match Key::open(Hive::Hklm, r"SOFTWARE\Microsoft\Windows Defender\Features", KEY_READ) {
        Ok(k) => k.get("TamperProtection").ok().and_then(|v| v.as_dword()).is_some_and(|v| v & 1 == 1),
        // Non-admin processes get ACCESS_DENIED on Defender\Features: fail closed so we never
        // claim Tamper Protection is off when we could not read it.
        Err(HostError::Denied) => true,
        Err(_) => false,
    }
}

fn has_game_bar() -> bool {
    Key::open(Hive::Hkcu, REPOSITORY, KEY_READ).is_ok_and(|k| {
        k.children().iter().any(|p| {
            p.split('_').next().is_some_and(|n| n.eq_ignore_ascii_case("Microsoft.XboxGamingOverlay"))
        })
    })
}

fn format_windows_name(raw: &str, build: u32) -> String {
    let trimmed = raw.strip_prefix("Microsoft ").unwrap_or(raw);
    if build >= 22000 && let Some(rest) = trimmed.strip_prefix("Windows 10") {
        return format!("Windows 11{rest}");
    }
    trimmed.to_owned()
}

fn read_smbios() -> (Board, Memory, bool) {
    const RSMB: u32 = u32::from_be_bytes(*b"RSMB");
    // SAFETY: first call queries required size; second fills buffer of exact size.
    unsafe {
        let need = GetSystemFirmwareTable(RSMB, 0, null_mut(), 0);
        if need <= 8 {
            return (Board::default(), Memory::default(), false);
        }
        let mut buf = vec![0u8; need as usize];
        let got = GetSystemFirmwareTable(RSMB, 0, buf.as_mut_ptr(), need);
        if got <= 8 {
            return (Board::default(), Memory::default(), false);
        }
        parse_smbios(&buf[..got as usize])
    }
}

fn total_ram_gb() -> u32 {
    // SAFETY: plain struct with `dwLength` initialized.
    unsafe {
        let mut st: MEMORYSTATUSEX = std::mem::zeroed();
        st.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut st) != 0 {
            ((st.ullTotalPhys + (1u64 << 29)) >> 30) as u32
        } else {
            0
        }
    }
}

fn has_battery() -> bool {
    // SAFETY: plain out struct.
    unsafe {
        let mut st: SYSTEM_POWER_STATUS = std::mem::zeroed();
        GetSystemPowerStatus(&mut st) != 0 && st.BatteryFlag != 128 && st.BatteryFlag != 255
    }
}

/// Returns the current process token's `(domain, username)` directly from its SID (unspoofable).
fn current_token_user() -> Option<(String, String)> {
    // SAFETY: token handle and buffers are bounded and closed once.
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut need = 0u32;
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut need);
        if need == 0 {
            CloseHandle(token);
            return None;
        }
        let mut buf = vec![0u64; (need as usize).div_ceil(8)];
        let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), need, &mut need);
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let tu = &*buf.as_ptr().cast::<TOKEN_USER>();
        let mut name = [0u16; 256];
        let mut dom = [0u16; 256];
        let mut name_len = name.len() as u32;
        let mut dom_len = dom.len() as u32;
        let mut use_kind: SID_NAME_USE = 0;
        if LookupAccountSidW(
            null(),
            tu.User.Sid,
            name.as_mut_ptr(),
            &mut name_len,
            dom.as_mut_ptr(),
            &mut dom_len,
            &mut use_kind,
        ) == 0
        {
            return None;
        }
        Some((String::from_utf16_lossy(&dom[..dom_len as usize]), String::from_utf16_lossy(&name[..name_len as usize])))
    }
}

/// Compares the current process token's account against the owning interactive session's account
/// (works on both local console and RDP sessions, and does not trust environment variables).
fn detect_running_as() -> Option<String> {
    // SAFETY: WTS buffers are freed with WTSFreeMemory when call succeeds.
    unsafe {
        let mut sid = u32::MAX;
        if ProcessIdToSessionId(GetCurrentProcessId(), &mut sid) == 0 || sid == 0 {
            sid = WTSGetActiveConsoleSessionId();
        }
        if sid == u32::MAX {
            return None;
        }
        let query = |class| -> Option<String> {
            let mut ptr = null_mut();
            let mut bytes = 0u32;
            if WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, sid, class, &mut ptr, &mut bytes) == 0
                || ptr.is_null()
            {
                return None;
            }
            let units = std::slice::from_raw_parts(ptr, (bytes as usize) / 2);
            let s = narrow(units);
            WTSFreeMemory(ptr.cast());
            (!s.is_empty()).then_some(s)
        };
        let session_user = query(WTSUserName)?;
        let session_dom = query(WTSDomainName).unwrap_or_default();
        let (me_dom, me_user) = current_token_user()?;
        let same = session_user.eq_ignore_ascii_case(&me_user)
            && (session_dom.is_empty() || me_dom.is_empty() || session_dom.eq_ignore_ascii_case(&me_dom));
        (!same).then_some(me_user)
    }
}

struct DevList(HDEVINFO);
impl Drop for DevList {
    fn drop(&mut self) {
        // SAFETY: valid HDEVINFO from SetupDiGetClassDevsW.
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

fn dev_reg_string(list: HDEVINFO, info: &SP_DEVINFO_DATA, prop: u32) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut need = 0u32;
    // SAFETY: buffer size in bytes matches `buf`.
    let ok = unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            list,
            info,
            prop,
            null_mut(),
            buf.as_mut_ptr().cast(),
            (buf.len() * 2) as u32,
            &mut need,
        )
    };
    (ok != 0).then(|| narrow(&buf)).filter(|s| !s.is_empty())
}

fn dev_instance_id(list: HDEVINFO, info: &SP_DEVINFO_DATA) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut need = 0u32;
    // SAFETY: `buf.len()` is character capacity.
    let ok = unsafe { SetupDiGetDeviceInstanceIdW(list, info, buf.as_mut_ptr(), buf.len() as u32, &mut need) };
    (ok != 0).then(|| narrow(&buf)).filter(|s| !s.is_empty())
}

fn enum_class(class: &GUID, mut visit: impl FnMut(HDEVINFO, &SP_DEVINFO_DATA, String)) {
    // SAFETY: valid class GUID; list is destroyed by `DevList::drop`.
    let raw = unsafe { SetupDiGetClassDevsW(class, null(), null_mut(), DIGCF_PRESENT) };
    // `HDEVINFO` is `isize` in `windows-sys` 0.59 (`INVALID_HANDLE_VALUE` is -1).
    if raw == -1 || raw == 0 {
        return;
    }
    let list = DevList(raw);
    for idx in 0.. {
        // SAFETY: plain struct with `cbSize` set.
        let mut info: SP_DEVINFO_DATA = unsafe { std::mem::zeroed() };
        info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        if unsafe { SetupDiEnumDeviceInfo(list.0, idx, &mut info) } == 0 {
            break;
        }
        if let Some(id) = dev_instance_id(list.0, &info) {
            visit(list.0, &info, id);
        }
    }
}

fn starts_pci(id: &str) -> bool {
    id.len() >= 4 && id.as_bytes()[..4].eq_ignore_ascii_case(b"PCI\\")
}

/// Largest allocated PCI memory BAR for a device node, in bytes.
fn max_pci_mem_bar(dev_inst: u32) -> u64 {
    let mut max_size = 0u64;
    // SAFETY: cfgmgr32 handles are freed on every exit path.
    unsafe {
        let mut lc = 0usize;
        if CM_Get_First_Log_Conf(&mut lc, dev_inst, ALLOC_LOG_CONF) != CR_SUCCESS {
            return 0;
        }
        for res_type in [ResType_Mem, ResType_MemLarge] {
            let mut cur = lc;
            loop {
                let mut next = 0usize;
                let mut got_type = 0u32;
                let cr = CM_Get_Next_Res_Des(&mut next, cur, res_type, &mut got_type, 0);
                if cur != lc {
                    CM_Free_Res_Des_Handle(cur);
                }
                if cr != CR_SUCCESS {
                    break;
                }
                cur = next;
                let mut bytes = 0u32;
                if CM_Get_Res_Des_Data_Size(&mut bytes, cur, 0) == CR_SUCCESS && bytes > 0 {
                    let mut buf = vec![0u64; (bytes as usize).div_ceil(8)];
                    if CM_Get_Res_Des_Data(cur, buf.as_mut_ptr().cast(), bytes, 0) == CR_SUCCESS {
                        if res_type == ResType_Mem && (bytes as usize) >= size_of::<MEM_DES>() {
                            let des = &*buf.as_ptr().cast::<MEM_DES>();
                            let sz = des.MD_Alloc_End.saturating_sub(des.MD_Alloc_Base).saturating_add(1);
                            max_size = max_size.max(sz);
                        } else if res_type == ResType_MemLarge && (bytes as usize) >= size_of::<MEM_LARGE_DES>() {
                            let des = &*buf.as_ptr().cast::<MEM_LARGE_DES>();
                            let sz = des.MLD_Alloc_End.saturating_sub(des.MLD_Alloc_Base).saturating_add(1);
                            max_size = max_size.max(sz);
                        }
                    }
                }
            }
        }
        CM_Free_Log_Conf_Handle(lc);
    }
    max_size
}

fn dev_reg_dword(list: HDEVINFO, info: &SP_DEVINFO_DATA, prop: u32) -> Option<u32> {
    let mut val = 0u32;
    let mut need = 0u32;
    // SAFETY: `val` is 4 bytes.
    let ok = unsafe {
        SetupDiGetDeviceRegistryPropertyW(list, info, prop, null_mut(), (&raw mut val).cast(), 4, &mut need)
    };
    (ok != 0 && need >= 4).then_some(val)
}

fn dev_has_problem(dev_inst: u32) -> bool {
    let (mut status, mut problem) = (0u32, 0u32);
    // SAFETY: local out pointers.
    unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, dev_inst, 0) == CR_SUCCESS && (status & DN_HAS_PROBLEM != 0) }
}

fn enum_gpus() -> (Vec<Device>, Option<bool>) {
    const FOUR_GIB: u64 = 4 * 1024 * 1024 * 1024;
    let mut out = Vec::new();
    let mut nv_rebar: Option<bool> = None;
    let mut other_rebar: Option<bool> = None;
    enum_class(&GUID_DEVCLASS_DISPLAY, |list, info, id| {
        if !starts_pci(&id) || dev_has_problem(info.DevInst) {
            return;
        }
        let name = dev_reg_string(list, info, SPDRP_FRIENDLYNAME)
            .or_else(|| dev_reg_string(list, info, SPDRP_DEVICEDESC))
            .unwrap_or_default();
        let cls_open = dev_reg_string(list, info, SPDRP_DRIVER)
            .and_then(|cls| Key::open(Hive::Hklm, &format!(r"SYSTEM\CurrentControlSet\Control\Class\{cls}"), KEY_READ).ok());
        let driver = cls_open
            .as_ref()
            .and_then(|k| k.get("DriverVersion").ok()?.as_text())
            .unwrap_or_default();
        let vram = cls_open
            .as_ref()
            .and_then(|k| reg_qword_or_dword(k, "HardwareInformation.qwMemorySize", "HardwareInformation.MemorySize"))
            .unwrap_or(0);
        let bus = dev_reg_dword(list, info, SPDRP_BUSNUMBER).unwrap_or(0);
        // Prefer NVIDIA discrete GPU for ReBAR (matching original nvidia-smi); for AMD/Intel
        // require a non-zero PCIe bus + >= 4 GiB dedicated VRAM so APUs/iGPUs never false-positive.
        let is_nvidia = contains_ci(&id, "VEN_10DE");
        let is_discrete_other = (contains_ci(&id, "VEN_1002") || contains_ci(&id, "VEN_8086")) && bus > 0 && vram >= FOUR_GIB;
        if is_nvidia {
            let max_bar = max_pci_mem_bar(info.DevInst);
            if max_bar > 256 * 1024 * 1024 {
                nv_rebar = Some(true);
            } else if max_bar >= 128 * 1024 * 1024 && nv_rebar.is_none() {
                nv_rebar = Some(false);
            }
        } else if is_discrete_other {
            let max_bar = max_pci_mem_bar(info.DevInst);
            if max_bar > 256 * 1024 * 1024 {
                other_rebar = Some(true);
            } else if max_bar >= 128 * 1024 * 1024 && other_rebar.is_none() {
                other_rebar = Some(false);
            }
        }
        out.push(Device { name, path: id, driver });
    });
    (out, nv_rebar.or(other_rebar))
}

fn enum_ethernet() -> Vec<Device> {
    const NCF_PHYSICAL: u32 = 0x4;
    let mut out = Vec::new();
    enum_class(&GUID_DEVCLASS_NET, |list, info, id| {
        if !starts_pci(&id) || dev_has_problem(info.DevInst) {
            return;
        }
        let Some(cls) = dev_reg_string(list, info, SPDRP_DRIVER) else { return };
        let Ok(k) = Key::open(Hive::Hklm, &format!(r"SYSTEM\CurrentControlSet\Control\Class\{cls}"), KEY_READ) else {
            return;
        };
        let chars = k.get("Characteristics").ok().and_then(|v| v.as_dword()).unwrap_or(0);
        let if_type = k.get("*IfType").ok().and_then(|v| v.as_dword()).unwrap_or(0);
        let phys = k.get("*PhysicalMediaType").ok().and_then(|v| v.as_dword()).unwrap_or(0);
        // Physical 802.3 Ethernet only: exclude WirelessLan (1), Native 802.11 (9), Bluetooth (10).
        if chars & NCF_PHYSICAL == 0 || if_type != 6 || matches!(phys, 1 | 9 | 10) {
            return;
        }
        let name = k
            .get("DriverDesc")
            .ok()
            .and_then(|v| v.as_text())
            .or_else(|| dev_reg_string(list, info, SPDRP_FRIENDLYNAME))
            .or_else(|| dev_reg_string(list, info, SPDRP_DEVICEDESC))
            .unwrap_or_default();
        out.push(Device { name, path: id, driver: String::new() });
    });
    out
}

fn enum_nvme() -> Vec<Device> {
    let mut out = Vec::new();
    enum_class(&GUID_DEVCLASS_SCSIADAPTER, |list, info, id| {
        if !starts_pci(&id) {
            return;
        }
        if !dev_reg_string(list, info, SPDRP_SERVICE).is_some_and(|s| s.eq_ignore_ascii_case("stornvme")) {
            return;
        }
        let name = dev_reg_string(list, info, SPDRP_FRIENDLYNAME)
            .or_else(|| dev_reg_string(list, info, SPDRP_DEVICEDESC))
            .unwrap_or_default();
        out.push(Device { name, path: id, driver: String::new() });
    });
    out
}

fn enum_mouse_usb() -> Vec<String> {
    let mut out = Vec::new();
    enum_class(&GUID_DEVCLASS_MOUSE, |_list, info, mut id| {
        let mut dev = info.DevInst;
        for _ in 0..12 {
            if starts_pci(&id) {
                if !out.iter().any(|x: &String| x.eq_ignore_ascii_case(&id)) {
                    out.push(id);
                }
                break;
            }
            let mut parent = 0u32;
            // SAFETY: valid devinst; out pointer is local.
            if unsafe { CM_Get_Parent(&mut parent, dev, 0) } != CR_SUCCESS {
                break;
            }
            let mut buf = [0u16; 512];
            if unsafe { CM_Get_Device_IDW(parent, buf.as_mut_ptr(), buf.len() as u32, 0) } != CR_SUCCESS {
                break;
            }
            dev = parent;
            id = narrow(&buf);
        }
    });
    out
}

fn find_game_folders() -> Vec<String> {
    let mut raw = Vec::new();
    if let Some(steam) = reg_text(Hive::Hklm, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath")
        && let Ok(vdf) = std::fs::read_to_string(Path::new(&steam).join(r"steamapps\libraryfolders.vdf"))
    {
        for lib in parse_steam_vdf(&vdf) {
            raw.push(Path::new(&lib).join(r"steamapps\common").display().to_string());
        }
    }
    if let Some(pd) = std::env::var_os("ProgramData") {
        let manifests = PathBuf::from(pd).join(r"Epic\EpicGamesLauncher\Data\Manifests");
        if let Ok(entries) = std::fs::read_dir(manifests) {
            for e in entries.flatten() {
                if e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("item"))
                    && let Ok(txt) = std::fs::read_to_string(e.path())
                    && let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt)
                    && let Some(loc) = val["InstallLocation"].as_str()
                {
                    raw.push(loc.to_owned());
                }
            }
        }
    }
    if let Some(drive) = std::env::var_os("SystemDrive") {
        raw.push(format!(r"{}\Riot Games", PathBuf::from(drive).display()));
    }
    let mut out = Vec::new();
    for p in raw {
        if p.len() > 3 && Path::new(&p).is_dir() && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(&p)) {
            out.push(p);
        }
    }
    out
}

fn is_system_drive_bitlocker() -> bool {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let path = wide(&format!(r"{drive}\"));
    let prop_name = wide("System.Volume.BitLockerProtection");
    // SAFETY: standard COM property store query with explicit Release and PropVariantClear.
    unsafe {
        let hr_co = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mut store: *mut c_void = null_mut();
        let hr = SHGetPropertyStoreFromParsingName(
            path.as_ptr(),
            null_mut(),
            GPS_DEFAULT,
            &IID_IPROPERTYSTORE,
            &mut store,
        );
        let mut locked = false;
        if hr >= 0 && !store.is_null() {
            let store = ComPtr(store);
            let mut key: PROPERTYKEY = std::mem::zeroed();
            if PSGetPropertyKeyFromName(prop_name.as_ptr(), &mut key) >= 0 {
                let vtbl = *(store.0 as *const *const *const c_void);
                let get_value = std::mem::transmute::<
                    *const c_void,
                    unsafe extern "system" fn(*mut c_void, *const PROPERTYKEY, *mut PROPVARIANT) -> i32,
                >(*vtbl.add(5));
                let mut pv: PROPVARIANT = std::mem::zeroed();
                if get_value(store.0, &key, &mut pv) >= 0 {
                    let vt = pv.Anonymous.Anonymous.vt;
                    let val = if vt == VT_I4 {
                        pv.Anonymous.Anonymous.Anonymous.lVal
                    } else if vt == VT_UI4 {
                        pv.Anonymous.Anonymous.Anonymous.ulVal as i32
                    } else {
                        0
                    };
                    locked = matches!(val, 1 | 3 | 5);
                    PropVariantClear(&mut pv);
                }
            }
        }
        if hr_co >= 0 {
            CoUninitialize();
        }
        locked
    }
}

fn probe_services() -> (bool, Vec<AntiCheat>) {
    let mut anti_cheats = Vec::new();
    // SAFETY: single SCM handle opened and closed once.
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return (false, anti_cheats);
        }
        let exists = |name: &str| {
            let h = with_wide(name, |p| OpenServiceW(scm, p, SERVICE_QUERY_STATUS));
            if h.is_null() {
                false
            } else {
                CloseServiceHandle(h);
                true
            }
        };
        let vcache = exists("amd3dvcacheSvc");
        for (ac, svc) in [
            (AntiCheat::Vanguard, "vgk"),
            (AntiCheat::Faceit, "FACEIT"),
            (AntiCheat::Javelin, "EAAntiCheatService"),
            (AntiCheat::Ricochet, "atvi-randgrid_sr"),
        ] {
            if exists(svc) {
                anti_cheats.push(ac);
            }
        }
        CloseServiceHandle(scm);
        (vcache, anti_cheats)
    }
}

/// Native replacement for `gpu.ps1 -Do find` (~0.5 ms vs ~800 ms PowerShell spawn).
pub fn gpu_find(device: &str) -> Result<crate::gpu::Package, String> {
    let is_nvidia = contains_ci(device, "VEN_10DE");
    let is_amd = contains_ci(device, "VEN_1002");
    if !is_nvidia && !is_amd {
        return Err("This works with NVIDIA and AMD graphics cards.".into());
    }
    let matches_pkg = |name: &str| -> bool {
        let low = name.to_ascii_lowercase();
        if !low.ends_with(".exe") {
            return false;
        }
        if is_nvidia {
            let b = low.as_bytes();
            b.len() > 14
                && b[0..3].iter().all(u8::is_ascii_digit)
                && b[3] == b'.'
                && b[4..6].iter().all(u8::is_ascii_digit)
                && (low[6..].starts_with("-desktop-") || low[6..].starts_with("-notebook-"))
        } else {
            low.contains("whql-amd-software") || low.contains("amd-software-adrenalin")
        }
    };
    let package = downloads_dir()
        .and_then(|dir| std::fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()) && matches_pkg(&e.file_name().to_string_lossy()))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path().display().to_string())
        .unwrap_or_default();

    let mut extras = Vec::new();
    let uninstall = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    if let Ok(root_key) = Key::open(Hive::Hklm, uninstall, KEY_READ) {
        for child in root_key.children() {
            let is_extra = ends_with_ci(&child, "_display.nvapp")
                || ends_with_ci(&child, "_display.gfexperience")
                || ends_with_ci(&child, "_display.update")
                || ends_with_ci(&child, "_frameviewsdk")
                || ends_with_ci(&child, "_shadowplay")
                || find_ci(&child, "_nvtelemetry").is_some_and(|pos| {
                    child[pos + 12..].chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                });
            if is_extra
                && let Some(name) = reg_text(Hive::Hklm, &format!(r"{uninstall}\{child}"), "DisplayName")
                && !name.is_empty()
            {
                extras.push(name);
            }
        }
    }
    let undo = crate::ledger::home().join("gpu.json").is_file();
    Ok(crate::gpu::Package { package, extras, undo })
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
    let user = match current_token_user() {
        Some((d, u)) if !d.is_empty() && !u.is_empty() => format!(r"{d}\{u}"),
        _ => output("whoami.exe", &[])?.trim().to_owned(),
    };
    let xml = include_str!("keeper.xml")
        .replace("{user}", &crate::image::escape(&user))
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
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    // SAFETY: a snapshot of all processes needs no other input.
    let list = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if list == INVALID_HANDLE_VALUE {
        return Err("Windows wouldn't list the running programs".into());
    }
    let mut out = Vec::with_capacity(256);
    // SAFETY: plain data, for which all zeroes is valid.
    let mut p: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    p.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: the snapshot is open and the struct says how big it is.
    let mut more = unsafe { Process32FirstW(list, &mut p) } != 0;
    while more {
        out.push((p.th32ProcessID, narrow(&p.szExeFile)));
        // SAFETY: as above.
        more = unsafe { Process32NextW(list, &mut p) } != 0;
    }
    // SAFETY: opened above, closed once.
    unsafe { CloseHandle(list) };
    Ok(out)
}

/// The full path of a running program, if Windows shares it.
pub fn program_path(id: u32) -> Option<String> {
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

/// Mode `n` of a display. The pointer must be null-terminated UTF-16.
fn mode_ptr(display: *const u16, n: u32) -> Option<DEVMODEW> {
    // SAFETY: plain data, for which all zeroes is valid.
    let mut m: DEVMODEW = unsafe { std::mem::zeroed() };
    m.dmSize = size_of::<DEVMODEW>() as u16;
    // SAFETY: the caller passes a null-terminated name.
    (unsafe { EnumDisplaySettingsW(display, n, &mut m) } != 0).then_some(m)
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
        let mode = |n: u32| mode_ptr(dev.DeviceName.as_ptr(), n);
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

    fn slot(key: &str, name: &'static str) -> Slot {
        Slot::Registry { hive: Hive::Hkcu, key: format!(r"{TOP}\{key}").into(), name: name.into() }
    }

    /// Runs against the real registry, under a key of its own.
    #[test]
    fn the_registry_comes_back_byte_for_byte() {
        let mut host = WinHost::new();
        let odd = Value::Raw { ty: 0x1234, bytes: vec![1, 2, 3].into() };
        let empty = Value::Raw { ty: 3, bytes: vec![].into() };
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

    /// Exports the three registry roots in parallel across threads.
    fn registry() -> String {
        let dir = std::env::temp_dir().join(format!("stratum-reg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let roots = [r"HKLM\SOFTWARE", r"HKLM\SYSTEM\CurrentControlSet", "HKCU"];
        let parts: Vec<String> = std::thread::scope(|s| {
            let handles: Vec<_> = roots
                .iter()
                .enumerate()
                .map(|(i, root)| {
                    let file = dir.join(format!("{i}.reg"));
                    s.spawn(move || {
                        output("reg.exe", &["export", root, &file.display().to_string(), "/y"]).unwrap();
                        let bytes = std::fs::read(&file).unwrap();
                        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
                        String::from_utf16_lossy(&units)
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let _ = std::fs::remove_dir_all(&dir);
        parts.join("\n")
    }

    /// Applies every rule that fits a real Windows machine, then undoes them all and checks that
    /// the registry is back where it started. Only run on a throwaway machine (`--ignored`).
    #[test]
    #[ignore = "writes to real Windows settings; run on a throwaway VM"]
    fn every_rule_applies_and_undoes_on_real_windows() {
        use crate::engine::Outcome;
        use crate::ledger::Ledger;
        use crate::plan::plan;

        let pc = Pc::read().unwrap();
        assert!(pc.admin, "run this test as administrator");
        let mut host = WinHost::new();
        let todo = plan(&pc, &host, &Ledger::default());
        let dir = std::env::temp_dir().join(format!("stratum-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ledger = dir.join("ledger.json");

        let before = registry();
        let mut engine = Engine::new(&mut host, ledger.clone());
        let mut ready_batch: Vec<(&str, &[Change])> = Vec::new();
        for item in &todo.items {
            if !item.ready() {
                println!("skipped {}: {:?}", item.rule.id, item.state);
                continue;
            }
            // Keeping changes after updates copies stratum.exe next to itself, which a test binary
            // does not have. Everything else runs for real.
            if item.rule.id == "keep-after-updates" {
                continue;
            }
            ready_batch.push((item.rule.id, item.changes()));
        }
        let mut tried = 0usize;
        engine
            .apply_batch(&ready_batch, |id, outcome| {
                assert!(matches!(outcome, Outcome::Changed { .. }), "{id}: {outcome:?}");
                tried += 1;
            })
            .unwrap();
        assert!(tried >= 30, "only {tried} rules ran");
        for row in engine.undo(None).unwrap() {
            assert!(matches!(row.outcome, Outcome::Changed { .. }), "undo {row:?}");
        }
        let after = registry();
        let _ = std::fs::remove_dir_all(&dir);

        // Compare only keys Stratum actually touched, because Windows writes timestamps and MRU
        // lists into unrelated parts of the registry while a test runs.
        let mut touched: Vec<String> = todo
            .items
            .iter()
            .flat_map(|i| i.changes())
            .filter_map(|c| match &c.slot {
                Slot::Registry { hive, key, .. } => Some(
                    format!(
                        "[{}\\{key}]",
                        if *hive == Hive::Hklm { "HKEY_LOCAL_MACHINE" } else { "HKEY_CURRENT_USER" }
                    )
                    .to_ascii_lowercase(),
                ),
                _ => None,
            })
            .collect();
        touched.sort();
        touched.dedup();
        let sections = |dump: &str| -> String {
            let mut keep = false;
            let mut out = String::new();
            for line in dump.lines() {
                if line.starts_with('[') {
                    let low = line.to_ascii_lowercase();
                    keep = touched.iter().any(|t| low == *t || low.starts_with(&t[..t.len() - 1]));
                }
                if keep {
                    out.push_str(line);
                    out.push('\n');
                }
            }
            out
        };
        let (b, a) = (sections(&before), sections(&after));
        println!("{tried} rules applied and undone. Registry lines that differ:");
        let mut diffs = 0;
        for line in a.lines() {
            if !b.lines().any(|l| l == line) {
                println!("  + {line}");
                diffs += 1;
            }
        }
        for line in b.lines() {
            if !a.lines().any(|l| l == line) {
                println!("  - {line}");
                diffs += 1;
            }
        }
        assert_eq!(diffs, 0, "the registry did not return to where it started");
    }
}
