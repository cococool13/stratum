use stratum_types::*;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FingerprintError {
    #[error("hardware fingerprinting requires Windows (current host: {0})")]
    UnsupportedOs(&'static str),
    #[error("system probe command failed: {0}")]
    ProbeFailed(String),
}

/// Classifies CPU topology from brand string + CPU Set efficiency/LLC groups.
pub fn classify_cpu_topology(
    vendor: CpuVendor,
    brand: &str,
    groups: &[CpuSetGroup],
) -> CpuTopologyClass {
    let upper = brand.to_ascii_uppercase();
    if vendor == CpuVendor::Amd && upper.contains("X3D") {
        let distinct_llc: std::collections::HashSet<u8> =
            groups.iter().map(|g| g.last_level_cache_group).collect();
        if distinct_llc.len() >= 2
            || upper.contains("7900X3D")
            || upper.contains("7950X3D")
            || upper.contains("9900X3D")
            || upper.contains("9950X3D")
        {
            return CpuTopologyClass::DualCcdX3d;
        }
        return CpuTopologyClass::SingleCcdX3d;
    }

    if vendor == CpuVendor::Intel {
        let distinct_eff: std::collections::HashSet<u8> =
            groups.iter().map(|g| g.efficiency_class).collect();
        if distinct_eff.len() >= 2 {
            return CpuTopologyClass::IntelHybridPE;
        }
    }

    CpuTopologyClass::UniformSmp
}

pub fn detect_bios_vendor(raw_vendor: &str) -> BiosVendor {
    let lower = raw_vendor.to_ascii_lowercase();
    if lower.contains("american megatrends") || lower.contains("ami") {
        BiosVendor::AmiAptio
    } else if lower.contains("insyde") {
        BiosVendor::Insyde
    } else if lower.contains("phoenix") || lower.contains("award") {
        BiosVendor::Phoenix
    } else if lower.contains("apple") || lower.contains("vmware") || lower.contains("qemu") {
        BiosVendor::AppleOrVm
    } else {
        BiosVendor::Unknown
    }
}

#[cfg(not(windows))]
pub fn collect_live_fingerprint() -> Result<HardwareFingerprint, FingerprintError> {
    Err(FingerprintError::UnsupportedOs(std::env::consts::OS))
}

#[cfg(windows)]
pub fn collect_live_fingerprint() -> Result<HardwareFingerprint, FingerprintError> {
    use std::process::Command;

    let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
$cs = Get-CimInstance Win32_ComputerSystem
$os = Get-CimInstance Win32_OperatingSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$bios = Get-CimInstance Win32_BIOS
$board = Get-CimInstance Win32_BaseBoard
$batt = Get-CimInstance Win32_Battery
$mem = Get-CimInstance Win32_PhysicalMemory
$gpus = Get-CimInstance Win32_VideoController
$dg = Get-CimInstance -Namespace root\Microsoft\Windows\DeviceGuard -ClassName Win32_DeviceGuard
$tpm = Get-Tpm -ErrorAction SilentlyContinue
$tpmPresent = if ($null -ne $tpm) { [bool]$tpm.TpmPresent } else {
  $null -ne (Get-CimInstance Win32_PnPEntity -ErrorAction SilentlyContinue | Where-Object { $_.Name -match 'Trusted Platform Module 2\.0' -and $_.Status -eq 'OK' })
}
$sb = try { Confirm-SecureBootUEFI } catch {
  ((Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\SecureBoot\State' -ErrorAction SilentlyContinue).UEFISecureBootEnabled -eq 1)
}
$ubr = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').UBR
$hags = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers').HwSchMode
$schemeRaw = (powercfg /getactivescheme)
$scheme = $schemeRaw -replace '.*GUID:\s*([0-9a-fA-F-]+).*','$1'
$hidHighPoll = $null -ne (Get-CimInstance Win32_PnPEntity -ErrorAction SilentlyContinue | Where-Object {
  $_.Name -match 'Viper V3 Pro|DeathAdder V3|PRO X SUPERLIGHT 2|8K|8000Hz|Wooting'
})
$acDefs = @(
  @{ kind='riot_vanguard'; svc='vgk' },
  @{ kind='faceit_ac'; svc='FACEIT' },
  @{ kind='ea_javelin'; svc='EAAntiCheatService' },
  @{ kind='easy_anti_cheat'; svc='EasyAntiCheat_EOS' },
  @{ kind='battl_eye'; svc='BEService' },
  @{ kind='ricochet'; svc='atvi-randgrid_sr' }
)
$acs = foreach ($d in $acDefs) {
  $s = Get-Service -Name $d.svc -ErrorAction SilentlyContinue
  @{ kind=$d.kind; installed=($null -ne $s); service_running=($null -ne $s -and $s.Status -eq 'Running') }
}
$rebarOn = $null
$nvsmi = Get-Command nvidia-smi.exe -ErrorAction SilentlyContinue
if ($null -ne $nvsmi) {
  $memOut = (& $nvsmi.Source -q -d MEMORY 2>$null | Out-String)
  if ($memOut -match 'BAR1 Memory Usage[\s\S]*?Total\s*:\s*(\d+)\s*MiB') {
    $rebarOn = ([int]$Matches[1] -gt 256)
  }
}
$gpuList = foreach ($g in $gpus) {
  if ($g.PNPDeviceID -like 'PCI\*') {
    $msiKey = "HKLM:\SYSTEM\CurrentControlSet\Enum\$($g.PNPDeviceID)\Device Parameters\Interrupt Management\MessageSignaledInterruptProperties"
    $msiVal = (Get-ItemProperty $msiKey -ErrorAction SilentlyContinue).MSISupported
    @{
      name = [string]$g.Name
      pnp = [string]$g.PNPDeviceID
      driver = [string]$g.DriverVersion
      msi = ($msiVal -eq 1)
      rebar = $rebarOn
      vram_mb = [uint64]([math]::Round(($g.AdapterRAM / 1MB)))
    }
  }
}
$usbs = Get-CimInstance Win32_USBController | Where-Object { $_.PNPDeviceID -like 'PCI\*' } | ForEach-Object {
  $msiKey = "HKLM:\SYSTEM\CurrentControlSet\Enum\$($_.PNPDeviceID)\Device Parameters\Interrupt Management\MessageSignaledInterruptProperties"
  $msiVal = (Get-ItemProperty $msiKey -ErrorAction SilentlyContinue).MSISupported
  @{ name=[string]$_.Name; pnp=[string]$_.PNPDeviceID; msi=($msiVal -eq 1) }
}
$nics = Get-CimInstance Win32_NetworkAdapter | Where-Object { $_.PNPDeviceID -like 'PCI\*' -and $_.NetEnabled -eq $true } | ForEach-Object {
  $msiKey = "HKLM:\SYSTEM\CurrentControlSet\Enum\$($_.PNPDeviceID)\Device Parameters\Interrupt Management\MessageSignaledInterruptProperties"
  $msiVal = (Get-ItemProperty $msiKey -ErrorAction SilentlyContinue).MSISupported
  @{ name=[string]$_.Name; pnp=[string]$_.PNPDeviceID; msi=($msiVal -eq 1); wireless=($_.Name -match 'Wi-Fi|Wireless|802\.11') }
}
[pscustomobject]@{
  hostname = $env:COMPUTERNAME
  os_caption = [string]$os.Caption
  build = [uint32]$os.BuildNumber
  ubr = [uint32]$ubr
  is_admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
  power_scheme = [string]$scheme
  game_bar = ($null -ne (Get-AppxPackage -Name Microsoft.XboxGamingOverlay -ErrorAction SilentlyContinue))
  amd_vcache_svc = ($null -ne (Get-Service -Name amd3dvcacheSvc -ErrorAction SilentlyContinue))
  cpu_mfg = [string]$cpu.Manufacturer
  cpu_name = [string]$cpu.Name
  cores = [uint32]$cpu.NumberOfCores
  logical = [uint32]$cpu.NumberOfLogicalProcessors
  virt = [bool]$cpu.VirtualizationFirmwareEnabled
  mb_vendor = [string]$board.Manufacturer
  mb_model = [string]$board.Product
  bios_vendor = [string]$bios.Manufacturer
  bios_ver = [string]$bios.SMBIOSBIOSVersion
  secure_boot = [bool]$sb
  tpm_present = [bool]$tpmPresent
  high_poll_hid = [bool]$hidHighPoll
  vbs = ($dg.VirtualizationBasedSecurityStatus -eq 2)
  hvci = ($dg.SecurityServicesRunning -contains 2)
  mem_speed = if ($mem) { [uint32]($mem | Measure-Object ConfiguredClockSpeed -Maximum).Maximum } else { $null }
  mem_rated = if ($mem) { [uint32]($mem | Measure-Object Speed -Maximum).Maximum } else { $null }
  is_laptop = ($null -ne $batt)
  hags = ($hags -eq 2)
  gpus = @($gpuList)
  usbs = @($usbs)
  nics = @($nics)
  anti_cheats = @($acs)
} | ConvertTo-Json -Depth 6 -Compress
"#;

    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .map_err(|e| FingerprintError::ProbeFailed(e.to_string()))?;

    if !out.status.success() {
        return Err(FingerprintError::ProbeFailed(
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ));
    }

    let raw: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| FingerprintError::ProbeFailed(format!("json decode: {e}")))?;

    let mut cpu_groups = collect_windows_cpu_sets();
    let cpu_vendor = match raw["cpu_mfg"].as_str().unwrap_or_default() {
        s if s.contains("AMD") => CpuVendor::Amd,
        s if s.contains("Intel") => CpuVendor::Intel,
        _ => CpuVendor::Unknown,
    };
    let cpu_brand = raw["cpu_name"].as_str().unwrap_or("Unknown CPU").trim().to_string();
    let topology_class = classify_cpu_topology(cpu_vendor, &cpu_brand, &cpu_groups);
    for g in &mut cpu_groups {
        g.is_vcache_ccd =
            topology_class == CpuTopologyClass::DualCcdX3d && g.last_level_cache_group == 0;
    }

    let gpus = raw["gpus"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|g| {
            let name = g["name"].as_str().unwrap_or_default().to_string();
            let pnp = g["pnp"].as_str().unwrap_or_default().to_string();
            let vendor = if pnp.contains("VEN_10DE") || name.to_ascii_uppercase().contains("NVIDIA") {
                GpuVendor::Nvidia
            } else if pnp.contains("VEN_1002") || name.to_ascii_uppercase().contains("AMD") {
                GpuVendor::Amd
            } else if pnp.contains("VEN_8086") || name.to_ascii_uppercase().contains("INTEL") {
                GpuVendor::Intel
            } else {
                GpuVendor::Unknown
            };
            GpuDevice {
                vendor,
                name,
                pnp_device_id: pnp,
                driver_version: g["driver"].as_str().unwrap_or_default().to_string(),
                msi_enabled: g["msi"].as_bool().unwrap_or(false),
                msi_limit: None,
                interrupt_affinity_mask: None,
                rebar_enabled: g["rebar"].as_bool(),
                hags_enabled: raw["hags"].as_bool(),
                vram_mb: g["vram_mb"].as_u64().unwrap_or(0),
            }
        })
        .collect();

    let usb_controllers = raw["usbs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|u| UsbControllerInfo {
            name: u["name"].as_str().unwrap_or_default().to_string(),
            pnp_device_id: u["pnp"].as_str().unwrap_or_default().to_string(),
            root_origin: UsbRootOrigin::Unknown,
            msi_enabled: u["msi"].as_bool().unwrap_or(false),
            interrupt_affinity_mask: None,
            attached_high_polling_hid: raw["high_poll_hid"].as_bool().unwrap_or(false),
            shared_with_bandwidth_devices: false,
        })
        .collect();

    let network_adapters = raw["nics"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|n| NetworkAdapterInfo {
            name: n["name"].as_str().unwrap_or_default().to_string(),
            pnp_device_id: n["pnp"].as_str().unwrap_or_default().to_string(),
            is_wireless: n["wireless"].as_bool().unwrap_or(false),
            msi_enabled: n["msi"].as_bool().unwrap_or(false),
            rss_enabled: None,
            eee_enabled: None,
            interrupt_moderation: None,
        })
        .collect();

    let anti_cheats = raw["anti_cheats"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| {
            let kind: AntiCheatKind = serde_json::from_value(a["kind"].clone()).ok()?;
            Some(AntiCheatStatus {
                kind,
                installed: a["installed"].as_bool().unwrap_or(false),
                service_running: a["service_running"].as_bool().unwrap_or(false),
            })
        })
        .collect();

    let edition = raw["os_caption"].as_str().unwrap_or("Windows 11").to_string();
    let is_ltsc = edition.to_ascii_uppercase().contains("LTSC");

    Ok(HardwareFingerprint {
        schema_version: 1,
        hostname: raw["hostname"].as_str().unwrap_or("WINDOWS-PC").to_string(),
        os: OsInfo {
            edition,
            build_number: raw["build"].as_u64().unwrap_or(0) as u32,
            ubr: raw["ubr"].as_u64().unwrap_or(0) as u32,
            is_ltsc,
            is_admin: raw["is_admin"].as_bool().unwrap_or(false),
            active_power_scheme_guid: raw["power_scheme"].as_str().map(str::to_string),
            game_bar_installed: raw["game_bar"].as_bool().unwrap_or(false),
            amd_3d_vcache_service_present: raw["amd_vcache_svc"].as_bool().unwrap_or(false),
        },
        cpu: CpuInfo {
            vendor: cpu_vendor,
            brand: cpu_brand,
            physical_cores: raw["cores"].as_u64().unwrap_or(0) as u32,
            logical_processors: raw["logical"].as_u64().unwrap_or(0) as u32,
            topology_class,
            cpu_set_groups: cpu_groups,
            virtualization_enabled: raw["virt"].as_bool().unwrap_or(false),
        },
        gpus,
        usb_controllers,
        network_adapters,
        uefi: UefiPosture {
            motherboard_vendor: raw["mb_vendor"].as_str().unwrap_or_default().to_string(),
            motherboard_model: raw["mb_model"].as_str().unwrap_or_default().to_string(),
            bios_vendor: detect_bios_vendor(raw["bios_vendor"].as_str().unwrap_or_default()),
            bios_version: raw["bios_ver"].as_str().unwrap_or_default().to_string(),
            secure_boot_enabled: raw["secure_boot"].as_bool().unwrap_or(false),
            tpm_2_0_present: raw["tpm_present"].as_bool().unwrap_or(false),
            vbs_running: raw["vbs"].as_bool().unwrap_or(false),
            hvci_running: raw["hvci"].as_bool().unwrap_or(false),
            memory_speed_mhz: raw["mem_speed"].as_u64().map(|v| v as u32),
            memory_rated_xmp_mhz: raw["mem_rated"].as_u64().map(|v| v as u32),
            is_laptop_or_oem_battery: raw["is_laptop"].as_bool().unwrap_or(false),
        },
        anti_cheats,
    })
}

#[cfg(windows)]
fn collect_windows_cpu_sets() -> Vec<CpuSetGroup> {
    use std::collections::BTreeMap;
    use windows_sys::Win32::System::SystemInformation::{
        GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION,
    };

    let mut returned_len: u32 = 0;
    unsafe {
        GetSystemCpuSetInformation(
            std::ptr::null_mut(),
            0,
            &mut returned_len,
            std::ptr::null_mut(),
            0,
        );
    }
    if returned_len == 0 {
        return Vec::new();
    }

    let mut buffer = vec![0u8; returned_len as usize];
    let ok = unsafe {
        GetSystemCpuSetInformation(
            buffer.as_mut_ptr() as *mut SYSTEM_CPU_SET_INFORMATION,
            returned_len,
            &mut returned_len,
            std::ptr::null_mut(),
            0,
        )
    };
    if ok == 0 {
        return Vec::new();
    }

    let mut grouped: BTreeMap<(u8, u8), Vec<u32>> = BTreeMap::new();
    let mut offset = 0usize;
    while offset + std::mem::size_of::<SYSTEM_CPU_SET_INFORMATION>() <= returned_len as usize {
        let info = unsafe {
            &*(buffer.as_ptr().add(offset) as *const SYSTEM_CPU_SET_INFORMATION)
        };
        if info.Size == 0 {
            break;
        }
        let cpu = unsafe { info.Anonymous.CpuSet };
        grouped
            .entry((cpu.EfficiencyClass, cpu.LastLevelCacheIndex))
            .or_default()
            .push(cpu.Id);
        offset += info.Size as usize;
    }

    grouped
        .into_iter()
        .enumerate()
        .map(|(idx, ((eff, llc), ids))| CpuSetGroup {
            id: idx as u32,
            efficiency_class: eff,
            last_level_cache_group: llc,
            logical_processors: ids,
            is_vcache_ccd: false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_dual_ccd_x3d_and_intel_hybrid_accurately() {
        let dual_groups = vec![
            CpuSetGroup {
                id: 0,
                efficiency_class: 0,
                last_level_cache_group: 0,
                logical_processors: vec![0, 1, 2, 3],
                is_vcache_ccd: true,
            },
            CpuSetGroup {
                id: 1,
                efficiency_class: 0,
                last_level_cache_group: 1,
                logical_processors: vec![4, 5, 6, 7],
                is_vcache_ccd: false,
            },
        ];
        assert_eq!(
            classify_cpu_topology(CpuVendor::Amd, "AMD Ryzen 9 9950X3D", &dual_groups),
            CpuTopologyClass::DualCcdX3d
        );
        assert_eq!(
            classify_cpu_topology(CpuVendor::Amd, "AMD Ryzen 7 9800X3D", &dual_groups[..1]),
            CpuTopologyClass::SingleCcdX3d
        );

        let hybrid = vec![
            CpuSetGroup {
                id: 0,
                efficiency_class: 1,
                last_level_cache_group: 0,
                logical_processors: vec![0, 1],
                is_vcache_ccd: false,
            },
            CpuSetGroup {
                id: 1,
                efficiency_class: 0,
                last_level_cache_group: 0,
                logical_processors: vec![2, 3],
                is_vcache_ccd: false,
            },
        ];
        assert_eq!(
            classify_cpu_topology(CpuVendor::Intel, "Intel Core Ultra 9 285K", &hybrid),
            CpuTopologyClass::IntelHybridPE
        );
    }
}
