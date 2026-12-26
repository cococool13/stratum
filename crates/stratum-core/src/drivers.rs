//! Which drivers hold up the processor, and for how long. While a driver's interrupt work runs,
//! nothing else can use that core, so one slow driver shows up as stutter or crackling sound.

use std::time::Duration;

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Driver {
    pub name: String,
    /// The longest single hold-up, in microseconds.
    pub worst_us: f64,
    pub total_ms: f64,
    pub runs: u64,
}

impl Driver {
    /// Long enough to eat a good part of a 240 Hz frame.
    pub fn slow(&self) -> bool {
        self.worst_us >= 1000.0
    }

    /// What the file belongs to, for the names people run into most.
    pub fn about(&self) -> &'static str {
        let eq = |s: &str| self.name.eq_ignore_ascii_case(s);
        if eq("nvlddmkm.sys") {
            "NVIDIA graphics"
        } else if eq("amdkmdag.sys") {
            "AMD graphics"
        } else if eq("igdkmdn64.sys") || eq("igdkmd64.sys") || eq("igdkmdnd64.sys") {
            "Intel graphics"
        } else if eq("dxgkrnl.sys") || eq("dxgmms2.sys") {
            "Windows graphics"
        } else if eq("ndis.sys") {
            "The network card"
        } else if eq("tcpip.sys") {
            "Windows networking"
        } else if eq("storport.sys") || eq("stornvme.sys") {
            "SSD and disk"
        } else if eq("usbxhci.sys") || eq("usbport.sys") {
            "USB"
        } else if eq("wdf01000.sys") {
            "Shared driver framework"
        } else if eq("hdaudbus.sys") || eq("portcls.sys") {
            "Sound"
        } else if eq("acpi.sys") {
            "Power management"
        } else if eq("ntoskrnl.exe") {
            "Windows itself"
        } else if eq("cldflt.sys") || eq("fltmgr.sys") {
            "File system"
        } else if starts_ci(&self.name, "rt6") || starts_ci(&self.name, "rtl") {
            "Realtek network"
        } else if starts_ci(&self.name, "e1") || starts_ci(&self.name, "e2f") {
            "Intel network"
        } else {
            ""
        }
    }
}

#[inline]
fn starts_ci(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

#[inline]
fn hash_str(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for &b in s.as_bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^ (h >> 32)
}

/// Adds what a later listen heard to an earlier one, the worst first. O(N + M) with zero string
/// clones via a single open-addressed index table into `all`.
pub fn merge(all: &mut Vec<Driver>, more: Vec<Driver>) {
    if all.len() + more.len() <= 16 {
        for d in more {
            match all.iter_mut().find(|a| a.name == d.name) {
                Some(a) => {
                    a.worst_us = a.worst_us.max(d.worst_us);
                    a.total_ms += d.total_ms;
                    a.runs += d.runs;
                }
                None => all.push(d),
            }
        }
    } else {
        let cap = ((all.len() + more.len()) * 2).next_power_of_two();
        let mask = cap - 1;
        let mut table = vec![u32::MAX; cap];
        for (i, d) in all.iter().enumerate() {
            let mut slot = (hash_str(&d.name) as usize) & mask;
            while table[slot] != u32::MAX {
                slot = (slot + 1) & mask;
            }
            table[slot] = i as u32;
        }
        for d in more {
            let mut slot = (hash_str(&d.name) as usize) & mask;
            let mut hit = None;
            while table[slot] != u32::MAX {
                let idx = table[slot] as usize;
                if all[idx].name == d.name {
                    hit = Some(idx);
                    break;
                }
                slot = (slot + 1) & mask;
            }
            if let Some(i) = hit {
                let a = &mut all[i];
                a.worst_us = a.worst_us.max(d.worst_us);
                a.total_ms += d.total_ms;
                a.runs += d.runs;
            } else {
                table[slot] = all.len() as u32;
                all.push(d);
            }
        }
    }
    all.sort_unstable_by(|a, b| b.worst_us.total_cmp(&a.worst_us));
}

/// Listens for `length` and returns every driver seen, the worst first.
#[cfg(windows)]
pub fn listen(length: Duration) -> Result<Vec<Driver>, String> {
    etw::listen(length)
}

/// An example, so the screen can be seen outside Windows.
#[cfg(not(windows))]
pub fn listen(length: Duration) -> Result<Vec<Driver>, String> {
    std::thread::sleep(length.min(Duration::from_secs(1)));
    let d = |name: &str, worst_us, total_ms, runs| Driver { name: name.into(), worst_us, total_ms, runs };
    Ok(vec![
        d("ndis.sys", 1420.0, 61.0, 18_204),
        d("nvlddmkm.sys", 312.0, 188.4, 40_112),
        d("USBXHCI.SYS", 94.1, 77.2, 80_233),
        d("dxgkrnl.sys", 81.5, 30.9, 12_001),
        d("storport.sys", 66.0, 12.4, 6_310),
        d("ntoskrnl.exe", 41.2, 25.0, 55_870),
    ])
}

/// Finds the driver a code address belongs to. `loaded` is sorted by start address.
#[cfg_attr(not(windows), allow(dead_code))]
fn owner(loaded: &[(u64, String)], address: u64) -> &str {
    let after = loaded.partition_point(|(base, _)| *base <= address);
    after.checked_sub(1).map_or("unknown", |i| &loaded[i].1)
}

#[cfg(windows)]
mod etw {
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::hash::{BuildHasher, Hasher};
    use std::ptr::{null, null_mut};
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, GetLastError, LUID,
    };
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
        TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
    };
    use windows_sys::Win32::System::Diagnostics::Etw::{
        CloseTrace, ControlTraceW, EVENT_RECORD, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_FLAG_DPC,
        EVENT_TRACE_FLAG_INTERRUPT, EVENT_TRACE_LOGFILEW, EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE,
        EVENT_TRACE_SYSTEM_LOGGER_MODE, OpenTraceW, PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_RAW_TIMESTAMP,
        PROCESS_TRACE_MODE_REAL_TIME, ProcessTrace, StartTraceW, WNODE_FLAG_TRACED_GUID,
    };
    use windows_sys::Win32::System::Performance::QueryPerformanceFrequency;
    use windows_sys::Win32::System::ProcessStatus::{K32EnumDeviceDrivers, K32GetDeviceDriverBaseNameW};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows_sys::core::GUID;

    use super::{Driver, owner};
    use crate::win::wide;

    const SESSION: &str = "Stratum driver check";
    const SESSION_ID: GUID = GUID::from_u128(0x7c2d_41e6_9f0b_4b5e_a1c3_5d1f_0e8a_6b27);
    /// PerfInfo, the kernel's own provider for interrupt timing.
    const PERF_INFO: u32 = 0xce1d_bfb4;

    /// Fast 1-multiply hasher for kernel routine pointers inside the hot 100k/sec ETW callback.
    #[derive(Default, Clone, Copy)]
    struct AddrHasher(u64);

    impl Hasher for AddrHasher {
        #[inline]
        fn finish(&self) -> u64 {
            self.0
        }
        #[inline]
        fn write(&mut self, bytes: &[u8]) {
            for &b in bytes {
                self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x517c_c1b7_2722_0a95);
            }
        }
        #[inline]
        fn write_u64(&mut self, i: u64) {
            self.0 = i.wrapping_mul(0x517c_c1b7_2722_0a95);
            self.0 ^= self.0 >> 32;
        }
    }

    #[derive(Default, Clone, Copy)]
    struct AddrBuildHasher;

    impl BuildHasher for AddrBuildHasher {
        type Hasher = AddrHasher;
        #[inline]
        fn build_hasher(&self) -> AddrHasher {
            AddrHasher(0)
        }
    }

    struct Seen {
        /// Per routine: longest, total and count, in clock ticks.
        routines: HashMap<u64, (u64, u64, u64), AddrBuildHasher>,
    }

    impl Default for Seen {
        fn default() -> Self {
            Self { routines: HashMap::with_capacity_and_hasher(512, AddrBuildHasher) }
        }
    }

    /// The settings struct with room for the session name Windows writes after it.
    #[repr(C)]
    struct Session {
        props: EVENT_TRACE_PROPERTIES,
        name: [u16; 64],
    }

    impl Session {
        fn new() -> Self {
            // SAFETY: plain data, for which all zeroes is valid.
            let mut s: Self = unsafe { std::mem::zeroed() };
            s.props.Wnode.BufferSize = size_of::<Self>() as u32;
            s.props.Wnode.Guid = SESSION_ID;
            s.props.Wnode.ClientContext = 1; // Use the performance counter as the clock.
            s.props.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
            s.props.BufferSize = 256;
            s.props.MinimumBuffers = 32;
            s.props.MaximumBuffers = 128;
            s.props.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_SYSTEM_LOGGER_MODE;
            s.props.FlushTimer = 1;
            s.props.EnableFlags = EVENT_TRACE_FLAG_DPC | EVENT_TRACE_FLAG_INTERRUPT;
            s.props.LoggerNameOffset = std::mem::offset_of!(Self, name) as u32;
            s
        }

        fn stop() -> u32 {
            let mut s = Self::new();
            // SAFETY: the name is null-terminated and the struct has room for the reply.
            unsafe {
                ControlTraceW(
                    std::mem::zeroed(),
                    wide(SESSION).as_ptr(),
                    (&raw mut s).cast(),
                    EVENT_TRACE_CONTROL_STOP,
                );
            }
            s.props.EventsLost + s.props.RealTimeBuffersLost
        }
    }

    unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
        // SAFETY: Windows passes a valid record, and the context set in `listen` outlives the trace.
        let (r, seen) = unsafe { (&*record, &mut *(*record).UserContext.cast::<Seen>()) };
        // 66, 68 and 69 are the kinds of deferred call; 67 is an interrupt.
        if r.EventHeader.ProviderId.data1 != PERF_INFO
            || !matches!(r.EventHeader.EventDescriptor.Opcode, 66..=69)
            || r.UserDataLength < 16
        {
            return;
        }
        // SAFETY: both kinds start with the entry time and the routine's address, 8 bytes each.
        let [began, routine] = unsafe { r.UserData.cast::<[u64; 2]>().read_unaligned() };
        let took = r.EventHeader.TimeStamp.cast_unsigned().saturating_sub(began);
        let e = seen.routines.entry(routine).or_default();
        *e = (e.0.max(took), e.1 + took, e.2 + 1);
    }

    pub fn listen(length: Duration) -> Result<Vec<Driver>, String> {
        let loaded = loaded()?;
        Session::stop(); // A run that was killed leaves its session behind.
        let mut session = Session::new();
        // SAFETY: a zeroed handle is what the call expects to overwrite.
        let mut control = unsafe { std::mem::zeroed() };
        // SAFETY: the struct has room for the name after it.
        match unsafe { StartTraceW(&mut control, wide(SESSION).as_ptr(), (&raw mut session).cast()) } {
            ERROR_SUCCESS => {}
            ERROR_ACCESS_DENIED => return Err("Checking drivers needs administrator rights".into()),
            ERROR_ALREADY_EXISTS => return Err("Another driver check is running".into()),
            n => {
                return Err(format!("Windows wouldn't start the driver check (error {n})"));
            }
        }
        let result = consume(length);
        let lost = Session::stop();
        let seen = result?;
        if seen.routines.is_empty() {
            return Err("Windows reported no driver activity. A virtual machine may hide it".into());
        }
        if lost > 0 {
            return Err("The PC was too busy to record everything. Close some programs and try again".into());
        }
        let mut hz = 0;
        // SAFETY: the out pointer is valid.
        unsafe { QueryPerformanceFrequency(&mut hz) };
        #[allow(clippy::cast_precision_loss)]
        let us = |ticks: u64| ticks as f64 * 1e6 / hz as f64;
        let mut drivers: HashMap<&str, Driver> = HashMap::new();
        for (routine, (worst, total, runs)) in &seen.routines {
            let name = owner(&loaded, *routine);
            let d = drivers.entry(name).or_insert_with(|| Driver {
                name: name.into(),
                worst_us: 0.0,
                total_ms: 0.0,
                runs: 0,
            });
            d.worst_us = d.worst_us.max(us(*worst));
            d.total_ms += us(*total) / 1000.0;
            d.runs += runs;
        }
        let mut drivers: Vec<_> = drivers.into_values().collect();
        drivers.sort_unstable_by(|a, b| b.worst_us.total_cmp(&a.worst_us));
        Ok(drivers)
    }

    /// Reads events until `length` has passed. Stopping the session ends `ProcessTrace`.
    fn consume(length: Duration) -> Result<Box<Seen>, String> {
        let mut seen = Box::<Seen>::default();
        let mut name = wide(SESSION);
        // SAFETY: plain data, for which all zeroes is valid.
        let mut log: EVENT_TRACE_LOGFILEW = unsafe { std::mem::zeroed() };
        log.LoggerName = name.as_mut_ptr();
        log.Anonymous1.ProcessTraceMode =
            PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
        log.Anonymous2.EventRecordCallback = Some(on_event);
        log.Context = (&raw mut *seen).cast::<c_void>();
        // SAFETY: the name and the context outlive the trace, which ends inside this function.
        let trace = unsafe { OpenTraceW(&mut log) };
        // SAFETY: the handle type is a plain 64-bit number on every version of the bindings.
        if unsafe { std::mem::transmute_copy::<_, u64>(&trace) } == u64::MAX {
            // SAFETY: reads the calling thread's last error.
            return Err(format!("Windows wouldn't share driver activity (error {})", unsafe { GetLastError() }));
        }
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(length);
                Session::stop();
            });
            // SAFETY: the handle is open. This blocks until the session stops.
            unsafe { ProcessTrace(&trace, 1, null(), null()) };
        });
        // SAFETY: opened above, closed once.
        unsafe { CloseTrace(trace) };
        Ok(seen)
    }

    /// Every loaded driver by start address. Since Windows 11 24H2 the addresses read as zero
    /// without the debug privilege.
    fn loaded() -> Result<Vec<(u64, String)>, String> {
        allow_debug();
        let mut bases = vec![null_mut::<c_void>(); 4096];
        let mut need = 0;
        let size = (bases.len() * size_of::<*mut c_void>()) as u32;
        // SAFETY: `size` is the buffer's size in bytes.
        if unsafe { K32EnumDeviceDrivers(bases.as_mut_ptr(), size, &mut need) } == 0 {
            return Err("Windows wouldn't list its drivers".into());
        }
        bases.truncate(need as usize / size_of::<*mut c_void>());
        let mut out: Vec<(u64, String)> = bases
            .into_iter()
            .filter(|b| !b.is_null())
            .map(|b| {
                let mut name = [0u16; 260];
                // SAFETY: the length passed is the buffer's own.
                let len = unsafe { K32GetDeviceDriverBaseNameW(b, name.as_mut_ptr(), 260) };
                (b as u64, String::from_utf16_lossy(&name[..len as usize]))
            })
            .collect();
        if out.is_empty() {
            return Err("Checking drivers needs administrator rights".into());
        }
        out.sort();
        Ok(out)
    }

    fn allow_debug() {
        // SAFETY: every pointer is to a live local and the token is closed once.
        unsafe {
            let mut token = null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token) == 0 {
                return;
            }
            let mut id = LUID { LowPart: 0, HighPart: 0 };
            if LookupPrivilegeValueW(null(), wide("SeDebugPrivilege").as_ptr(), &mut id) != 0 {
                let on = TOKEN_PRIVILEGES {
                    PrivilegeCount: 1,
                    Privileges: [LUID_AND_ATTRIBUTES { Luid: id, Attributes: SE_PRIVILEGE_ENABLED }],
                };
                AdjustTokenPrivileges(token, 0, &on, 0, null_mut(), null_mut());
            }
            CloseHandle(token);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_map_to_the_driver_below_them() {
        let loaded = [(100, "a.sys".to_string()), (200, "b.sys".to_string())];
        assert_eq!(owner(&loaded, 99), "unknown");
        assert_eq!(owner(&loaded, 100), "a.sys");
        assert_eq!(owner(&loaded, 199), "a.sys");
        assert_eq!(owner(&loaded, 5000), "b.sys");
    }
}
