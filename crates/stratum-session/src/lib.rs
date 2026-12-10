use serde::{Deserialize, Serialize};
use stratum_types::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionIsolationPlan {
    pub recommended_for_hardware: bool,
    pub reason: String,
    pub game_cpu_set_ids: Vec<u32>,
    pub background_cpu_set_ids: Vec<u32>,
    pub default_quarantine_processes: Vec<String>,
    pub active_session_epp: u32,
    pub restore_desktop_epp: u32,
}

/// Computes exact CPU Sets isolation partitions without hard CPU affinity
/// (using `SetProcessDefaultCpuSets` avoids anti-cheat/thread-starvation issues).
pub fn build_session_isolation_plan(fp: &HardwareFingerprint) -> SessionIsolationPlan {
    let default_quarantine = vec![
        "Discord.exe".into(),
        "chrome.exe".into(),
        "msedge.exe".into(),
        "brave.exe".into(),
        "obs64.exe".into(),
        "Spotify.exe".into(),
        "steamwebhelper.exe".into(),
    ];

    match fp.cpu.topology_class {
        CpuTopologyClass::DualCcdX3d => {
            let game_ids: Vec<u32> = fp
                .cpu
                .cpu_set_groups
                .iter()
                .filter(|g| g.is_vcache_ccd)
                .flat_map(|g| g.logical_processors.iter().copied())
                .collect();
            let bg_ids: Vec<u32> = fp
                .cpu
                .cpu_set_groups
                .iter()
                .filter(|g| !g.is_vcache_ccd)
                .flat_map(|g| g.logical_processors.iter().copied())
                .collect();
            SessionIsolationPlan {
                recommended_for_hardware: true,
                reason: "Dual-CCD AMD X3D detected: pinning games to 3D V-Cache CCD0 and quarantining background apps to frequency CCD1 eliminates cross-die Infinity Fabric hops.".into(),
                game_cpu_set_ids: game_ids,
                background_cpu_set_ids: bg_ids,
                default_quarantine_processes: default_quarantine,
                active_session_epp: 0,
                restore_desktop_epp: 50,
            }
        }
        CpuTopologyClass::IntelHybridPE => {
            let max_eff = fp
                .cpu
                .cpu_set_groups
                .iter()
                .map(|g| g.efficiency_class)
                .max()
                .unwrap_or(0);
            let game_ids: Vec<u32> = fp
                .cpu
                .cpu_set_groups
                .iter()
                .filter(|g| g.efficiency_class == max_eff)
                .flat_map(|g| g.logical_processors.iter().copied())
                .collect();
            let bg_ids: Vec<u32> = fp
                .cpu
                .cpu_set_groups
                .iter()
                .filter(|g| g.efficiency_class < max_eff)
                .flat_map(|g| g.logical_processors.iter().copied())
                .collect();
            SessionIsolationPlan {
                recommended_for_hardware: true,
                reason: "Intel hybrid P+E architecture detected: isolating active games onto P-cores and containing background apps onto E-cores reduces preemption spikes.".into(),
                game_cpu_set_ids: game_ids,
                background_cpu_set_ids: bg_ids,
                default_quarantine_processes: default_quarantine,
                active_session_epp: 0,
                restore_desktop_epp: 50,
            }
        }
        CpuTopologyClass::SingleCcdX3d | CpuTopologyClass::UniformSmp => SessionIsolationPlan {
            recommended_for_hardware: false,
            reason: "Uniform / single-CCD topology: zero-resident default mode is preferred unless you explicitly want background-process CPU Set containment.".into(),
            game_cpu_set_ids: vec![],
            background_cpu_set_ids: vec![],
            default_quarantine_processes: default_quarantine,
            active_session_epp: 0,
            restore_desktop_epp: 33,
        },
    }
}

#[cfg(windows)]
pub fn apply_process_cpu_sets(pid: u32, cpu_set_ids: &[u32]) -> Result<(), String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, SetProcessDefaultCpuSets, PROCESS_SET_LIMITED_INFORMATION,
    };

    let handle = unsafe { OpenProcess(PROCESS_SET_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return Err(format!("OpenProcess failed for pid {pid}"));
    }
    let ok = unsafe {
        SetProcessDefaultCpuSets(
            handle,
            if cpu_set_ids.is_empty() {
                std::ptr::null()
            } else {
                cpu_set_ids.as_ptr()
            },
            cpu_set_ids.len() as u32,
        )
    };
    unsafe {
        CloseHandle(handle);
    }
    if ok == 0 {
        Err(format!("SetProcessDefaultCpuSets failed for pid {pid}"))
    } else {
        Ok(())
    }
}

#[cfg(windows)]
pub fn get_process_cpu_sets(pid: u32) -> Result<Vec<u32>, String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetProcessDefaultCpuSets, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return Err(format!("OpenProcess failed for pid {pid}"));
    }
    let mut required = 0u32;
    unsafe {
        GetProcessDefaultCpuSets(handle, std::ptr::null_mut(), 0, &mut required);
    }
    if required == 0 {
        unsafe { CloseHandle(handle) };
        return Ok(Vec::new());
    }
    let mut ids = vec![0u32; required as usize];
    let ok = unsafe { GetProcessDefaultCpuSets(handle, ids.as_mut_ptr(), required, &mut required) };
    unsafe { CloseHandle(handle) };
    if ok == 0 {
        Err(format!("GetProcessDefaultCpuSets failed for pid {pid}"))
    } else {
        ids.truncate(required as usize);
        Ok(ids)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn partitions_dual_ccd_x3d_into_vcache_and_frequency_sets() {
        let fp = HardwareFingerprint {
            schema_version: 1,
            hostname: "X3D".into(),
            os: OsInfo {
                edition: "Win11 Pro".into(),
                build_number: 26100,
                ubr: 1,
                is_ltsc: false,
                is_admin: true,
                active_power_scheme_guid: None,
                game_bar_installed: true,
                amd_3d_vcache_service_present: true,
            },
            cpu: CpuInfo {
                vendor: CpuVendor::Amd,
                brand: "AMD Ryzen 9 9950X3D".into(),
                physical_cores: 16,
                logical_processors: 32,
                topology_class: CpuTopologyClass::DualCcdX3d,
                cpu_set_groups: vec![
                    CpuSetGroup {
                        id: 0,
                        efficiency_class: 0,
                        last_level_cache_group: 0,
                        logical_processors: vec![256, 257, 258, 259],
                        is_vcache_ccd: true,
                    },
                    CpuSetGroup {
                        id: 1,
                        efficiency_class: 0,
                        last_level_cache_group: 1,
                        logical_processors: vec![260, 261, 262, 263],
                        is_vcache_ccd: false,
                    },
                ],
                virtualization_enabled: true,
            },
            gpus: vec![],
            usb_controllers: vec![],
            network_adapters: vec![],
            uefi: UefiPosture {
                motherboard_vendor: "ASUS".into(),
                motherboard_model: "X870E".into(),
                bios_vendor: BiosVendor::AmiAptio,
                bios_version: "1001".into(),
                secure_boot_enabled: true,
                tpm_2_0_present: true,
                vbs_running: true,
                hvci_running: true,
                memory_speed_mhz: Some(6000),
                memory_rated_xmp_mhz: Some(6000),
                is_laptop_or_oem_battery: false,
            },
            anti_cheats: vec![],
        };

        let plan = build_session_isolation_plan(&fp);
        assert!(plan.recommended_for_hardware);
        assert_eq!(plan.game_cpu_set_ids, vec![256, 257, 258, 259]);
        assert_eq!(plan.background_cpu_set_ids, vec![260, 261, 262, 263]);
    }

    #[cfg(windows)]
    #[test]
    fn windows_cpu_sets_pin_and_clear_e2e() {
        use std::process::Command;

        // Spawn a harmless short-lived sleeping child process so we never alter any user process.
        let mut child = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", "Start-Sleep -Seconds 10"])
            .spawn()
            .expect("spawn child process");
        let pid = child.id();

        // Pin child to the first two real Windows CPU Set IDs (256, 257) then clear back to default.
        let target_ids = [256u32, 257u32];
        let applied = apply_process_cpu_sets(pid, &target_ids);
        let observed = get_process_cpu_sets(pid);
        let cleared = apply_process_cpu_sets(pid, &[]);
        let after_clear = get_process_cpu_sets(pid);

        let _ = child.kill();
        let _ = child.wait();

        applied.expect("SetProcessDefaultCpuSets");
        assert_eq!(observed.expect("GetProcessDefaultCpuSets"), target_ids);
        cleared.expect("clear SetProcessDefaultCpuSets");
        assert!(after_clear.expect("GetProcessDefaultCpuSets after clear").is_empty());
    }
}
