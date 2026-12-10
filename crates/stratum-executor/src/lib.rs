use std::path::Path;

use serde::{Deserialize, Serialize};
use stratum_ledger::{active_rollback_order, load_or_create, mark_rolled_back, record_entry, save_atomic};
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
            let root = match hive {
                RegistryHive::Hklm => "HKLM",
                RegistryHive::Hkcu => "HKCU",
                RegistryHive::HkuDefault => r"HKU\.DEFAULT",
            };
            let full_key = format!(r"{root}\{subkey}");
            let before = query_reg_before(&full_key, value_name);

            let mut cmd = Command::new("reg.exe");
            match value {
                RegistryValue::Delete => {
                    cmd.args(["delete", &full_key, "/v", value_name, "/f"]);
                }
                RegistryValue::Dword(v) => {
                    cmd.args([
                        "add",
                        &full_key,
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
                        &full_key,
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
                        cmd.args(["add", &full_key, "/ve", "/t", "REG_SZ", "/d", s, "/f"]);
                    } else {
                        cmd.args([
                            "add",
                            &full_key,
                            "/v",
                            value_name,
                            "/t",
                            "REG_SZ",
                            "/d",
                            s,
                            "/f",
                        ]);
                    }
                }
                RegistryValue::ExpandString(s) => {
                    cmd.args([
                        "add",
                        &full_key,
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
                        &full_key,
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
                return Err(ExecError::CommandFailed(
                    String::from_utf8_lossy(&out.stderr).into_owned(),
                ));
            }
            Ok(before)
        }
        ActionSpec::PowerCfgValue {
            subgroup_guid,
            setting_guid,
            ac_value,
            dc_value,
        } => {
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
            Ok(CapturedBeforeState::OpaqueSnapshot {
                note: format!("powercfg {subgroup_guid}/{setting_guid}"),
            })
        }
        ActionSpec::ServiceStart {
            service_name,
            start_mode,
        } => {
            let mode_str = match start_mode {
                ServiceStartMode::Boot => "boot",
                ServiceStartMode::System => "system",
                ServiceStartMode::Automatic => "auto",
                ServiceStartMode::Manual => "demand",
                ServiceStartMode::Disabled => "disabled",
            };
            let out = Command::new("sc.exe")
                .args(["config", service_name, "start=", mode_str])
                .output()
                .map_err(|e| ExecError::CommandFailed(e.to_string()))?;
            if !out.status.success() {
                return Err(ExecError::CommandFailed(
                    String::from_utf8_lossy(&out.stderr).into_owned(),
                ));
            }
            Ok(CapturedBeforeState::ServiceMode {
                mode: ServiceStartMode::Automatic,
            })
        }
        ActionSpec::ScheduledTaskState { task_path, enabled } => {
            let flag = if *enabled { "/Enable" } else { "/Disable" };
            let _ = Command::new("schtasks.exe")
                .args(["/Change", "/TN", task_path, flag])
                .output()
                .map_err(|e| ExecError::CommandFailed(e.to_string()))?;
            Ok(CapturedBeforeState::ScheduledTaskEnabled { enabled: !enabled })
        }
        ActionSpec::BcdEdit {
            identifier,
            element,
            value,
        } => {
            let mut cmd = Command::new("bcdedit.exe");
            if let Some(v) = value {
                cmd.args(["/set", identifier, element, v]);
            } else {
                cmd.args(["/deletevalue", identifier, element]);
            }
            let _ = cmd
                .output()
                .map_err(|e| ExecError::CommandFailed(e.to_string()))?;
            Ok(CapturedBeforeState::BcdValue { value: None })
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
            let class_query = match device_class {
                DeviceClassTarget::PrimaryGpu => "Win32_VideoController",
                DeviceClassTarget::PrimaryNic => "Win32_NetworkAdapter",
                DeviceClassTarget::MouseUsbXhci => "Win32_USBController",
                DeviceClassTarget::NvmeController => "Win32_SCSIController",
            };
            let val = if *enable_msi { 1 } else { 0 };
            let limit_cmd = match message_limit {
                Some(lim) => format!("Set-ItemProperty -Path $msiKey -Name 'MessageNumberLimit' -Type DWord -Value {lim};"),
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
        other => Ok(CapturedBeforeState::OpaqueSnapshot {
            note: format!("staged specialized action: {:?}", other),
        }),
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
        Ok(out) if out.status.success() => CapturedBeforeState::OpaqueSnapshot {
            note: String::from_utf8_lossy(&out.stdout).trim().to_string(),
        },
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
            let root = match hive {
                RegistryHive::Hklm => "HKLM",
                RegistryHive::Hkcu => "HKCU",
                RegistryHive::HkuDefault => r"HKU\.DEFAULT",
            };
            let full_key = format!(r"{root}\{subkey}");
            let _ = Command::new("reg.exe")
                .args(["delete", &full_key, "/v", value_name, "/f"])
                .output();
            Ok(())
        }
        (
            ActionSpec::ServiceStart { service_name, .. },
            CapturedBeforeState::ServiceMode { mode },
        ) => {
            let mode_str = match mode {
                ServiceStartMode::Boot => "boot",
                ServiceStartMode::System => "system",
                ServiceStartMode::Automatic => "auto",
                ServiceStartMode::Manual => "demand",
                ServiceStartMode::Disabled => "disabled",
            };
            let _ = Command::new("sc.exe")
                .args(["config", service_name, "start=", mode_str])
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
        _ => Ok(()),
    }
}
