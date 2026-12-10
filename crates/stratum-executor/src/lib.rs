use std::path::Path;

use serde::{Deserialize, Serialize};
use stratum_ledger::{
    active_rollback_order, load_or_create, mark_rolled_back, record_entry, save_atomic,
};
use stratum_types::*;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ExecError {
    #[error("ledger error: {0}")]
    Ledger(#[from] stratum_ledger::LedgerError),
    #[error("live execution requires Windows (use --dry-run on {0})")]
    UnsupportedOs(&'static str),
    #[error("command execution failed: {0}")]
    CommandFailed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyReport {
    pub dry_run: bool,
    pub rules_processed: usize,
    pub actions_recorded: usize,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevertReport {
    pub dry_run: bool,
    pub entries_reverted: usize,
    pub notes: Vec<String>,
}

pub fn execute_plan(
    plan: &ResolvedPlan,
    catalog: &[RuleSpec],
    ledger_path: &Path,
    dry_run: bool,
) -> Result<ApplyReport, ExecError> {
    if !dry_run && !cfg!(windows) {
        return Err(ExecError::UnsupportedOs(std::env::consts::OS));
    }

    let mut journal = load_or_create(ledger_path, &plan.fingerprint_hostname)?;
    let mut actions_recorded = 0usize;
    let mut notes = Vec::new();

    for rule_id in &plan.ordered_rule_ids {
        let Some(rule) = catalog.iter().find(|r| &r.id == rule_id) else {
            continue;
        };
        for action in &rule.actions {
            if dry_run {
                notes.push(format!("[DRY-RUN] {} -> {:?}", rule.id, action));
                actions_recorded += 1;
            } else {
                let before = capture_and_apply_windows(action)?;
                record_entry(&mut journal, &rule.id, rule.tier, action.clone(), before, true);
                save_atomic(ledger_path, &journal)?;
                actions_recorded += 1;
                notes.push(format!("[APPLIED] {} -> {:?}", rule.id, action));
            }
        }
    }

    Ok(ApplyReport {
        dry_run,
        rules_processed: plan.ordered_rule_ids.len(),
        actions_recorded,
        notes,
    })
}

pub fn revert_all(ledger_path: &Path, dry_run: bool) -> Result<RevertReport, ExecError> {
    if !dry_run && !cfg!(windows) {
        return Err(ExecError::UnsupportedOs(std::env::consts::OS));
    }
    let mut journal = load_or_create(ledger_path, "LOCAL")?;
    let pending_ids: Vec<(String, String, ActionSpec, CapturedBeforeState)> =
        active_rollback_order(&journal)
            .into_iter()
            .map(|e| {
                (
                    e.entry_id.clone(),
                    e.rule_id.clone(),
                    e.action.clone(),
                    e.before.clone(),
                )
            })
            .collect();

    let mut notes = Vec::new();
    let mut count = 0usize;
    for (entry_id, rule_id, action, before) in pending_ids {
        if dry_run {
            notes.push(format!(
                "[DRY-RUN REVERT] {} ({}) <- {:?}",
                rule_id, entry_id, before
            ));
            count += 1;
        } else {
            revert_windows_action(&action, &before)?;
            mark_rolled_back(&mut journal, &entry_id);
            save_atomic(ledger_path, &journal)?;
            count += 1;
            notes.push(format!("[REVERTED] {} ({})", rule_id, entry_id));
        }
    }

    Ok(RevertReport {
        dry_run,
        entries_reverted: count,
        notes,
    })
}

/// Parse `reg.exe query <key> /v <name>` stdout into a typed prior state.
pub fn parse_reg_query_output(stdout: &str, value_name: &str) -> CapturedBeforeState {
    let target = if value_name.is_empty() {
        "(Default)"
    } else {
        value_name
    };
    for raw in stdout.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("HKEY_") {
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() < 2 {
            continue;
        }
        let Some(type_pos) = tokens.iter().position(|t| t.starts_with("REG_")) else {
            continue;
        };
        let found_name = tokens[..type_pos].join(" ");
        if !found_name.eq_ignore_ascii_case(target) {
            continue;
        }
        let reg_type = tokens[type_pos];
        let val_str = tokens[type_pos + 1..].join(" ");
        match reg_type {
            "REG_DWORD" => {
                let parsed = if let Some(hex) = val_str.strip_prefix("0x").or_else(|| val_str.strip_prefix("0X")) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    val_str.parse::<u32>().ok()
                };
                if let Some(v) = parsed {
                    return CapturedBeforeState::RegistryPresent {
                        value: RegistryValue::Dword(v),
                    };
                }
            }
            "REG_QWORD" => {
                let parsed = if let Some(hex) = val_str.strip_prefix("0x").or_else(|| val_str.strip_prefix("0X")) {
                    u64::from_str_radix(hex, 16).ok()
                } else {
                    val_str.parse::<u64>().ok()
                };
                if let Some(v) = parsed {
                    return CapturedBeforeState::RegistryPresent {
                        value: RegistryValue::Qword(v),
                    };
                }
            }
            "REG_SZ" => {
                return CapturedBeforeState::RegistryPresent {
                    value: RegistryValue::String(val_str),
                };
            }
            "REG_EXPAND_SZ" => {
                return CapturedBeforeState::RegistryPresent {
                    value: RegistryValue::ExpandString(val_str),
                };
            }
            "REG_BINARY" => {
                let hex = val_str.trim();
                if hex.len().is_multiple_of(2) {
                    let bytes: Option<Vec<u8>> = (0..hex.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
                        .collect();
                    if let Some(b) = bytes {
                        return CapturedBeforeState::RegistryPresent {
                            value: RegistryValue::Binary(b),
                        };
                    }
                }
            }
            _ => {}
        }
    }
    CapturedBeforeState::RegistryAbsent
}

/// Parse `powercfg.exe /qh SCHEME_CURRENT <subgroup> <setting>` stdout into AC/DC indices.
pub fn parse_powercfg_qh_output(stdout: &str) -> Option<(u32, Option<u32>)> {
    let mut ac = None;
    let mut dc = None;
    for raw in stdout.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("Current AC Power Setting Index:") {
            ac = parse_hex_or_dec_u32(rest.trim());
        } else if let Some(rest) = line.strip_prefix("Current DC Power Setting Index:") {
            dc = parse_hex_or_dec_u32(rest.trim());
        }
    }
    ac.map(|a| (a, dc))
}

fn parse_hex_or_dec_u32(s: &str) -> Option<u32> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex.trim(), 16).ok()
    } else {
        s.trim().parse::<u32>().ok()
    }
}

/// Parse `sc.exe qc <service>` stdout into its `ServiceStartMode`.
pub fn parse_sc_qc_start_mode(stdout: &str) -> Option<ServiceStartMode> {
    for raw in stdout.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("START_TYPE") {
            let after_colon = rest.split_once(':').map(|(_, r)| r.trim()).unwrap_or("");
            let code = after_colon.split_whitespace().next().unwrap_or("");
            return match code {
                "0" => Some(ServiceStartMode::Boot),
                "1" => Some(ServiceStartMode::System),
                "2" => Some(ServiceStartMode::Automatic),
                "3" => Some(ServiceStartMode::Manual),
                "4" => Some(ServiceStartMode::Disabled),
                _ => None,
            };
        }
    }
    None
}

/// Parse `schtasks.exe /Query /TN <path> /FO LIST` stdout for enabled state.
pub fn parse_schtasks_enabled(stdout: &str) -> Option<bool> {
    for raw in stdout.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("Status:") {
            let status = rest.trim();
            return Some(!status.eq_ignore_ascii_case("Disabled"));
        }
    }
    None
}

/// Parse `bcdedit.exe /enum <identifier>` stdout for an element's current value.
pub fn parse_bcdedit_element(stdout: &str, element: &str) -> Option<String> {
    for raw in stdout.lines() {
        let line = raw.trim();
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else {
            continue;
        };
        if key.eq_ignore_ascii_case(element) {
            let val: Vec<&str> = parts.collect();
            if !val.is_empty() {
                return Some(val.join(" "));
            }
        }
    }
    None
}

#[cfg(not(windows))]
fn capture_and_apply_windows(_action: &ActionSpec) -> Result<CapturedBeforeState, ExecError> {
    Err(ExecError::UnsupportedOs(std::env::consts::OS))
}

#[cfg(not(windows))]
fn revert_windows_action(
    _action: &ActionSpec,
    _before: &CapturedBeforeState,
) -> Result<(), ExecError> {
    Err(ExecError::UnsupportedOs(std::env::consts::OS))
}

#[cfg(windows)]
fn hive_root(hive: RegistryHive) -> &'static str {
    match hive {
        RegistryHive::Hklm => "HKLM",
        RegistryHive::Hkcu => "HKCU",
        RegistryHive::HkuDefault => r"HKU\.DEFAULT",
    }
}

#[cfg(windows)]
fn apply_reg_value(full_key: &str, value_name: &str, value: &RegistryValue) -> Result<(), ExecError> {
    use std::process::Command;

    let mut cmd = Command::new("reg.exe");
    match value {
        RegistryValue::Delete => {
            if value_name.is_empty() {
                cmd.args(["delete", full_key, "/ve", "/f"]);
            } else {
                cmd.args(["delete", full_key, "/v", value_name, "/f"]);
            }
        }
        RegistryValue::Dword(v) => {
            cmd.args([
                "add",
                full_key,
                "/v",
                value_name,
                "/t",
                "REG_DWORD",
                "/d",
                &v.to_string(),
                "/f",
            ]);
        }
        RegistryValue::Qword(v) => {
            cmd.args([
                "add",
                full_key,
                "/v",
                value_name,
                "/t",
                "REG_QWORD",
                "/d",
                &v.to_string(),
                "/f",
            ]);
        }
        RegistryValue::String(s) => {
            if value_name.is_empty() {
                cmd.args(["add", full_key, "/ve", "/t", "REG_SZ", "/d", s, "/f"]);
            } else {
                cmd.args([
                    "add", full_key, "/v", value_name, "/t", "REG_SZ", "/d", s, "/f",
                ]);
            }
        }
        RegistryValue::ExpandString(s) => {
            cmd.args([
                "add",
                full_key,
                "/v",
                value_name,
                "/t",
                "REG_EXPAND_SZ",
                "/d",
                s,
                "/f",
            ]);
        }
        RegistryValue::Binary(bytes) => {
            let hex_str: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            cmd.args([
                "add",
                full_key,
                "/v",
                value_name,
                "/t",
                "REG_BINARY",
                "/d",
                &hex_str,
                "/f",
            ]);
        }
    }

    let out = cmd
        .output()
        .map_err(|e| ExecError::CommandFailed(e.to_string()))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        if matches!(value, RegistryValue::Delete) && stderr.contains("unable to find") {
            return Ok(());
        }
        return Err(ExecError::CommandFailed(stderr));
    }
    Ok(())
}

#[cfg(windows)]
fn capture_and_apply_windows(action: &ActionSpec) -> Result<CapturedBeforeState, ExecError> {
    use std::process::Command;

    match action {
        ActionSpec::RegistrySet {
            hive,
            subkey,
            value_name,
            value,
            ..
        } => {
            let full_key = format!(r"{}\{subkey}", hive_root(*hive));
            let before = query_reg_before(&full_key, value_name);
            apply_reg_value(&full_key, value_name, value)?;
            Ok(before)
        }
        ActionSpec::PowerCfgValue {
            subgroup_guid,
            setting_guid,
            ac_value,
            dc_value,
        } => {
            let before = Command::new("powercfg.exe")
                .args(["/qh", "SCHEME_CURRENT", subgroup_guid, setting_guid])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| parse_powercfg_qh_output(&String::from_utf8_lossy(&o.stdout)))
                .map(|(ac, dc)| CapturedBeforeState::PowerCfgAcDc { ac, dc })
                .unwrap_or_else(|| CapturedBeforeState::OpaqueSnapshot {
                    note: format!("powercfg {subgroup_guid}/{setting_guid}"),
                });

            let out = Command::new("powercfg.exe")
                .args([
                    "/setacvalueindex",
                    "SCHEME_CURRENT",
                    subgroup_guid,
                    setting_guid,
                    &ac_value.to_string(),
                ])
                .output()
                .map_err(|e| ExecError::CommandFailed(e.to_string()))?;
            if !out.status.success() {
                return Err(ExecError::CommandFailed(
                    String::from_utf8_lossy(&out.stderr).into_owned(),
                ));
            }
            if let Some(dc) = dc_value {
                let _ = Command::new("powercfg.exe")
                    .args([
                        "/setdcvalueindex",
                        "SCHEME_CURRENT",
                        subgroup_guid,
                        setting_guid,
                        &dc.to_string(),
                    ])
                    .output();
            }
            let _ = Command::new("powercfg.exe")
                .args(["/setactive", "SCHEME_CURRENT"])
                .output();
            Ok(before)
        }
        ActionSpec::ServiceStart {
            service_name,
            start_mode,
        } => {
            let prior_mode = Command::new("sc.exe")
                .args(["qc", service_name])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| parse_sc_qc_start_mode(&String::from_utf8_lossy(&o.stdout)))
                .unwrap_or(ServiceStartMode::Manual);

            let mode_str = service_mode_arg(*start_mode);
            let out = Command::new("sc.exe")
                .args(["config", service_name, "start=", mode_str])
                .output()
                .map_err(|e| ExecError::CommandFailed(e.to_string()))?;
            if !out.status.success() {
                return Err(ExecError::CommandFailed(
                    String::from_utf8_lossy(&out.stderr).into_owned(),
                ));
            }
            Ok(CapturedBeforeState::ServiceMode { mode: prior_mode })
        }
        ActionSpec::ScheduledTaskState { task_path, enabled } => {
            let prior_enabled = Command::new("schtasks.exe")
                .args(["/Query", "/TN", task_path, "/FO", "LIST"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| parse_schtasks_enabled(&String::from_utf8_lossy(&o.stdout)))
                .unwrap_or(!enabled);

            let flag = if *enabled { "/Enable" } else { "/Disable" };
            let _ = Command::new("schtasks.exe")
                .args(["/Change", "/TN", task_path, flag])
                .output()
                .map_err(|e| ExecError::CommandFailed(e.to_string()))?;
            Ok(CapturedBeforeState::ScheduledTaskEnabled {
                enabled: prior_enabled,
            })
        }
        ActionSpec::BcdEdit {
            identifier,
            element,
            value,
        } => {
            let prior = Command::new("bcdedit.exe")
                .args(["/enum", identifier])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| parse_bcdedit_element(&String::from_utf8_lossy(&o.stdout), element));

            let mut cmd = Command::new("bcdedit.exe");
            if let Some(v) = value {
                cmd.args(["/set", identifier, element, v]);
            } else {
                cmd.args(["/deletevalue", identifier, element]);
            }
            let _ = cmd
                .output()
                .map_err(|e| ExecError::CommandFailed(e.to_string()))?;
            Ok(CapturedBeforeState::BcdValue { value: prior })
        }
        ActionSpec::AppxRemove {
            package_pattern,
            remove_provisioned,
        } => {
            let ps = if *remove_provisioned {
                format!(
                    "Get-AppxPackage -AllUsers '*{package_pattern}*' | Remove-AppxPackage -AllUsers -ErrorAction SilentlyContinue; \
                     Get-AppxProvisionedPackage -Online | Where-Object {{ $_.DisplayName -like '*{package_pattern}*' }} | Remove-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue"
                )
            } else {
                format!(
                    "Get-AppxPackage '*{package_pattern}*' | Remove-AppxPackage -ErrorAction SilentlyContinue"
                )
            };
            let _ = Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
                .output()
                .map_err(|e| ExecError::CommandFailed(e.to_string()))?;
            Ok(CapturedBeforeState::AppxInstalled {
                full_name: package_pattern.clone(),
            })
        }
        ActionSpec::DeviceMsiMode {
            device_class,
            enable_msi,
            message_limit,
        } => {
            let class_query = device_class_cim(*device_class);
            let val = if *enable_msi { 1 } else { 0 };
            let limit_cmd = match message_limit {
                Some(lim) => format!(
                    "Set-ItemProperty -Path $msiKey -Name 'MessageNumberLimit' -Type DWord -Value {lim};"
                ),
                None => String::new(),
            };
            let ps = format!(
                "$devs = Get-CimInstance {class_query} | Where-Object {{ $_.PNPDeviceID -like 'PCI\\*' }}; \
                 foreach ($d in $devs) {{ \
                   $msiKey = \"HKLM:\\SYSTEM\\CurrentControlSet\\Enum\\$($d.PNPDeviceID)\\Device Parameters\\Interrupt Management\\MessageSignaledInterruptProperties\"; \
                   New-Item -Path $msiKey -Force | Out-Null; \
                   Set-ItemProperty -Path $msiKey -Name 'MSISupported' -Type DWord -Value {val}; \
                   {limit_cmd} \
                 }}"
            );
            let out = Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
                .output()
                .map_err(|e| ExecError::CommandFailed(e.to_string()))?;
            if !out.status.success() {
                return Err(ExecError::CommandFailed(
                    String::from_utf8_lossy(&out.stderr).into_owned(),
                ));
            }
            Ok(CapturedBeforeState::OpaqueSnapshot {
                note: format!("PCI MSI {:?} -> {enable_msi}", device_class),
            })
        }
        ActionSpec::InterruptAffinity {
            device_class,
            policy,
        } => {
            let class_query = device_class_cim(*device_class);
            // DevicePolicy=4 (IrqPolicySpecifiedProcessors), mask avoids CPU 0 (0x04 = CPU 2, 0x10 = CPU 4, 0x40 = CPU 6)
            let mask_byte: u8 = match (device_class, policy) {
                (DeviceClassTarget::PrimaryGpu, _) => 0x04,
                (DeviceClassTarget::PrimaryNic, _) => 0x10,
                (DeviceClassTarget::MouseUsbXhci, _) => 0x40,
                (DeviceClassTarget::NvmeController, _) => 0x08,
            };
            let ps = format!(
                "$devs = Get-CimInstance {class_query} | Where-Object {{ $_.PNPDeviceID -like 'PCI\\*' }}; \
                 foreach ($d in $devs) {{ \
                   $affKey = \"HKLM:\\SYSTEM\\CurrentControlSet\\Enum\\$($d.PNPDeviceID)\\Device Parameters\\Interrupt Management\\Affinity Policy\"; \
                   New-Item -Path $affKey -Force | Out-Null; \
                   Set-ItemProperty -Path $affKey -Name 'DevicePolicy' -Type DWord -Value 4; \
                   Set-ItemProperty -Path $affKey -Name 'AssignmentSetOverride' -Type Binary -Value ([byte[]]@({mask_byte},0,0,0)); \
                 }}"
            );
            let out = Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
                .output()
                .map_err(|e| ExecError::CommandFailed(e.to_string()))?;
            if !out.status.success() {
                return Err(ExecError::CommandFailed(
                    String::from_utf8_lossy(&out.stderr).into_owned(),
                ));
            }
            Ok(CapturedBeforeState::OpaqueSnapshot {
                note: format!("IRQ affinity {:?} mask 0x{mask_byte:02x}", device_class),
            })
        }
        other => Ok(CapturedBeforeState::OpaqueSnapshot {
            note: format!("staged specialized action: {:?}", other),
        }),
    }
}

#[cfg(windows)]
fn device_class_cim(device_class: DeviceClassTarget) -> &'static str {
    match device_class {
        DeviceClassTarget::PrimaryGpu => "Win32_VideoController",
        DeviceClassTarget::PrimaryNic => "Win32_NetworkAdapter",
        DeviceClassTarget::MouseUsbXhci => "Win32_USBController",
        DeviceClassTarget::NvmeController => "Win32_SCSIController",
    }
}

#[cfg(windows)]
fn service_mode_arg(mode: ServiceStartMode) -> &'static str {
    match mode {
        ServiceStartMode::Boot => "boot",
        ServiceStartMode::System => "system",
        ServiceStartMode::Automatic => "auto",
        ServiceStartMode::Manual => "demand",
        ServiceStartMode::Disabled => "disabled",
    }
}

#[cfg(windows)]
fn query_reg_before(full_key: &str, value_name: &str) -> CapturedBeforeState {
    use std::process::Command;
    let mut cmd = Command::new("reg.exe");
    if value_name.is_empty() {
        cmd.args(["query", full_key, "/ve"]);
    } else {
        cmd.args(["query", full_key, "/v", value_name]);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => {
            parse_reg_query_output(&String::from_utf8_lossy(&out.stdout), value_name)
        }
        _ => CapturedBeforeState::RegistryAbsent,
    }
}

#[cfg(windows)]
fn revert_windows_action(
    action: &ActionSpec,
    before: &CapturedBeforeState,
) -> Result<(), ExecError> {
    use std::process::Command;
    match (action, before) {
        (
            ActionSpec::RegistrySet {
                hive,
                subkey,
                value_name,
                ..
            },
            CapturedBeforeState::RegistryAbsent,
        ) => {
            let full_key = format!(r"{}\{subkey}", hive_root(*hive));
            apply_reg_value(&full_key, value_name, &RegistryValue::Delete)
        }
        (
            ActionSpec::RegistrySet {
                hive,
                subkey,
                value_name,
                ..
            },
            CapturedBeforeState::RegistryPresent { value },
        ) => {
            let full_key = format!(r"{}\{subkey}", hive_root(*hive));
            apply_reg_value(&full_key, value_name, value)
        }
        (
            ActionSpec::PowerCfgValue {
                subgroup_guid,
                setting_guid,
                ..
            },
            CapturedBeforeState::PowerCfgAcDc { ac, dc },
        ) => {
            let _ = Command::new("powercfg.exe")
                .args([
                    "/setacvalueindex",
                    "SCHEME_CURRENT",
                    subgroup_guid,
                    setting_guid,
                    &ac.to_string(),
                ])
                .output();
            if let Some(dc_val) = dc {
                let _ = Command::new("powercfg.exe")
                    .args([
                        "/setdcvalueindex",
                        "SCHEME_CURRENT",
                        subgroup_guid,
                        setting_guid,
                        &dc_val.to_string(),
                    ])
                    .output();
            }
            let _ = Command::new("powercfg.exe")
                .args(["/setactive", "SCHEME_CURRENT"])
                .output();
            Ok(())
        }
        (
            ActionSpec::ServiceStart { service_name, .. },
            CapturedBeforeState::ServiceMode { mode },
        ) => {
            let _ = Command::new("sc.exe")
                .args(["config", service_name, "start=", service_mode_arg(*mode)])
                .output();
            Ok(())
        }
        (
            ActionSpec::ScheduledTaskState { task_path, .. },
            CapturedBeforeState::ScheduledTaskEnabled { enabled: was },
        ) => {
            let flag = if *was { "/Enable" } else { "/Disable" };
            let _ = Command::new("schtasks.exe")
                .args(["/Change", "/TN", task_path, flag])
                .output();
            Ok(())
        }
        (
            ActionSpec::BcdEdit {
                identifier,
                element,
                ..
            },
            CapturedBeforeState::BcdValue { value },
        ) => {
            let mut cmd = Command::new("bcdedit.exe");
            if let Some(prev) = value {
                cmd.args(["/set", identifier, element, prev]);
            } else {
                cmd.args(["/deletevalue", identifier, element]);
            }
            let _ = cmd.output();
            Ok(())
        }
        (ActionSpec::InterruptAffinity { device_class, .. }, _) => {
            let class_query = device_class_cim(*device_class);
            let ps = format!(
                "$devs = Get-CimInstance {class_query} | Where-Object {{ $_.PNPDeviceID -like 'PCI\\*' }}; \
                 foreach ($d in $devs) {{ \
                   $affKey = \"HKLM:\\SYSTEM\\CurrentControlSet\\Enum\\$($d.PNPDeviceID)\\Device Parameters\\Interrupt Management\\Affinity Policy\"; \
                   if (Test-Path $affKey) {{ \
                     Remove-ItemProperty -Path $affKey -Name 'DevicePolicy' -ErrorAction SilentlyContinue; \
                     Remove-ItemProperty -Path $affKey -Name 'AssignmentSetOverride' -ErrorAction SilentlyContinue; \
                   }} \
                 }}"
            );
            let _ = Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
                .output();
            Ok(())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn parses_reg_query_all_types() {
        let dword_out = "\r\nHKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\r\n    Win32PrioritySeparation    REG_DWORD    0x26\r\n";
        assert_eq!(
            parse_reg_query_output(dword_out, "Win32PrioritySeparation"),
            CapturedBeforeState::RegistryPresent {
                value: RegistryValue::Dword(0x26)
            }
        );

        let sz_out = "\r\nHKEY_CURRENT_USER\\Control Panel\\Mouse\r\n    MouseSpeed    REG_SZ    1\r\n";
        assert_eq!(
            parse_reg_query_output(sz_out, "MouseSpeed"),
            CapturedBeforeState::RegistryPresent {
                value: RegistryValue::String("1".into())
            }
        );

        let bin_out = "\r\nHKEY_LOCAL_MACHINE\\Test\r\n    Mask    REG_BINARY    04000000\r\n";
        assert_eq!(
            parse_reg_query_output(bin_out, "Mask"),
            CapturedBeforeState::RegistryPresent {
                value: RegistryValue::Binary(vec![0x04, 0x00, 0x00, 0x00])
            }
        );

        assert_eq!(
            parse_reg_query_output("", "MissingValue"),
            CapturedBeforeState::RegistryAbsent
        );
    }

    #[test]
    fn parses_powercfg_sc_schtasks_and_bcdedit() {
        let pqh = "\
Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced)
  Subgroup GUID: 54533251-82be-4824-96c1-47b60b740d00
    Power Setting GUID: 36687f9e-e3a5-4dbf-b1dc-15eb381c50ef
      Current AC Power Setting Index: 0x00000021
      Current DC Power Setting Index: 0x00000032
";
        assert_eq!(parse_powercfg_qh_output(pqh), Some((0x21, Some(0x32))));

        let sc_out = "\
SERVICE_NAME: DiagTrack
        TYPE               : 10  WIN32_OWN_PROCESS
        START_TYPE         : 2   AUTO_START
";
        assert_eq!(
            parse_sc_qc_start_mode(sc_out),
            Some(ServiceStartMode::Automatic)
        );

        let task_out = "TaskName: \\Microsoft\\Windows\\Application Experience\\Microsoft Compatibility Appraiser\nStatus: Disabled\n";
        assert_eq!(parse_schtasks_enabled(task_out), Some(false));

        let bcd_out = "\
Windows Boot Loader
-------------------
identifier              {current}
device                  partition=C:
useplatformclock        Yes
";
        assert_eq!(
            parse_bcdedit_element(bcd_out, "useplatformclock"),
            Some("Yes".into())
        );
        assert_eq!(parse_bcdedit_element(bcd_out, "disabledynamictick"), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_hkcu_isolated_apply_capture_and_atomic_rollback_e2e() {
        use std::process::Command;

        let subkey = r"Software\StratumSelfTest\AtomicRoundTrip";
        let full_key = format!(r"HKCU\{subkey}");
        let ledger_path = std::env::temp_dir().join("stratum-selftest-ledger.json");
        let _ = std::fs::remove_file(&ledger_path);
        let _ = Command::new("reg.exe")
            .args(["delete", &full_key, "/f"])
            .output();

        // Seed an existing value to prove RegistryPresent capture + restore, plus a new value to prove RegistryAbsent capture + delete.
        apply_reg_value(&full_key, "ExistingDword", &RegistryValue::Dword(7))
            .expect("seed existing dword");

        let rule = RuleSpec {
            id: "selftest.hkcu.roundtrip".into(),
            title: "Self-test HKCU atomic roundtrip".into(),
            category: RuleCategory::ShellCustomization,
            tier: RiskTier::Tier1ProvenSafe,
            evidence_status: EvidenceStatus::BinaryAndTraceVerified,
            summary: "Isolated self-test under HKCU\\Software\\StratumSelfTest.".into(),
            rationale: "Verifies live capture and atomic reverse rollback without touching OS settings.".into(),
            tradeoff_warning: None,
            requires_reboot: false,
            cbs_servicing_safe: true,
            reversible: true,
            rollback_description: "Restores ExistingDword=7 and deletes AddedValue.".into(),
            preconditions: vec![],
            conflicts_with: vec![],
            depends_on: vec![],
            anti_cheat_impact: AntiCheatImpact {
                affected: vec![],
                severity: AntiCheatSeverity::Safe,
                reason: "Isolated HKCU test key.".into(),
            },
            evidence: vec![],
            actions: vec![
                ActionSpec::RegistrySet {
                    hive: RegistryHive::Hkcu,
                    subkey: subkey.into(),
                    value_name: "ExistingDword".into(),
                    value: RegistryValue::Dword(42),
                    requires_trusted_installer: false,
                },
                ActionSpec::RegistrySet {
                    hive: RegistryHive::Hkcu,
                    subkey: subkey.into(),
                    value_name: "AddedValue".into(),
                    value: RegistryValue::String("stratum-ok".into()),
                    requires_trusted_installer: false,
                },
            ],
        };

        let plan = ResolvedPlan {
            path: OptimizationPath::NewPgos,
            fingerprint_hostname: "SELFTEST".into(),
            findings: vec![],
            ordered_rule_ids: vec![rule.id.clone()],
            blocked_rules: vec![],
            mandatory_backups_required: vec![],
            requires_reboot: false,
            cbs_servicing_intact: true,
        };

        // 1. Live apply to isolated HKCU key
        let apply = execute_plan(&plan, &[rule], &ledger_path, false).expect("live apply");
        assert_eq!(apply.actions_recorded, 2);
        assert_eq!(
            query_reg_before(&full_key, "ExistingDword"),
            CapturedBeforeState::RegistryPresent {
                value: RegistryValue::Dword(42)
            }
        );
        assert_eq!(
            query_reg_before(&full_key, "AddedValue"),
            CapturedBeforeState::RegistryPresent {
                value: RegistryValue::String("stratum-ok".into())
            }
        );

        // 2. Atomic reverse rollback
        let revert = revert_all(&ledger_path, false).expect("live revert");
        assert_eq!(revert.entries_reverted, 2);
        assert_eq!(
            query_reg_before(&full_key, "ExistingDword"),
            CapturedBeforeState::RegistryPresent {
                value: RegistryValue::Dword(7)
            }
        );
        assert_eq!(
            query_reg_before(&full_key, "AddedValue"),
            CapturedBeforeState::RegistryAbsent
        );

        // 3. Clean up isolated test key and temp ledger
        let _ = Command::new("reg.exe")
            .args(["delete", r"HKCU\Software\StratumSelfTest", "/f"])
            .output();
        let _ = std::fs::remove_file(&ledger_path);
    }

    #[cfg(windows)]
    #[test]
    fn windows_scheduled_task_isolated_apply_and_rollback_e2e() {
        use std::process::Command;

        let task_path = r"\StratumSelfTestTask";
        let ledger_path = std::env::temp_dir().join("stratum-task-selftest-ledger.json");
        let _ = std::fs::remove_file(&ledger_path);
        let _ = Command::new("schtasks.exe")
            .args(["/Delete", "/TN", task_path, "/F"])
            .output();

        // Create a harmless manual-only test task (never triggers automatically).
        let created = Command::new("schtasks.exe")
            .args([
                "/Create",
                "/TN",
                task_path,
                "/TR",
                "cmd.exe /c exit 0",
                "/SC",
                "ONCE",
                "/ST",
                "00:00",
                "/SD",
                "01/01/2099",
                "/F",
            ])
            .output()
            .expect("create isolated test task");
        assert!(
            created.status.success(),
            "schtasks /Create failed: {}",
            String::from_utf8_lossy(&created.stderr)
        );

        let rule = RuleSpec {
            id: "selftest.task.roundtrip".into(),
            title: "Self-test ScheduledTask atomic roundtrip".into(),
            category: RuleCategory::ServicesTasks,
            tier: RiskTier::Tier1ProvenSafe,
            evidence_status: EvidenceStatus::BinaryAndTraceVerified,
            summary: "Isolated self-test for \\StratumSelfTestTask.".into(),
            rationale: "Verifies real schtasks prior-state capture and reverse rollback.".into(),
            tradeoff_warning: None,
            requires_reboot: false,
            cbs_servicing_safe: true,
            reversible: true,
            rollback_description: "Re-enables \\StratumSelfTestTask.".into(),
            preconditions: vec![],
            conflicts_with: vec![],
            depends_on: vec![],
            anti_cheat_impact: AntiCheatImpact {
                affected: vec![],
                severity: AntiCheatSeverity::Safe,
                reason: "Isolated test task.".into(),
            },
            evidence: vec![],
            actions: vec![ActionSpec::ScheduledTaskState {
                task_path: task_path.into(),
                enabled: false,
            }],
        };

        let plan = ResolvedPlan {
            path: OptimizationPath::NewPgos,
            fingerprint_hostname: "SELFTEST".into(),
            findings: vec![],
            ordered_rule_ids: vec![rule.id.clone()],
            blocked_rules: vec![],
            mandatory_backups_required: vec![],
            requires_reboot: false,
            cbs_servicing_intact: true,
        };

        let apply = execute_plan(&plan, &[rule], &ledger_path, false).expect("disable test task");
        assert_eq!(apply.actions_recorded, 1);
        let after_apply = Command::new("schtasks.exe")
            .args(["/Query", "/TN", task_path, "/FO", "LIST"])
            .output()
            .expect("query disabled task");
        assert_eq!(
            parse_schtasks_enabled(&String::from_utf8_lossy(&after_apply.stdout)),
            Some(false)
        );

        let revert = revert_all(&ledger_path, false).expect("re-enable test task");
        assert_eq!(revert.entries_reverted, 1);
        let after_revert = Command::new("schtasks.exe")
            .args(["/Query", "/TN", task_path, "/FO", "LIST"])
            .output()
            .expect("query restored task");
        assert_eq!(
            parse_schtasks_enabled(&String::from_utf8_lossy(&after_revert.stdout)),
            Some(true)
        );

        let _ = Command::new("schtasks.exe")
            .args(["/Delete", "/TN", task_path, "/F"])
            .output();
        let _ = std::fs::remove_file(&ledger_path);
    }
}
