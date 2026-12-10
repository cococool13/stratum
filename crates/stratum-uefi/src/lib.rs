use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use stratum_types::*;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum UefiError {
    #[error("AMI SCEWIN blocked: active anti-cheat service(s) running: {0:?}. Stop anti-cheat or use Pre-Boot UEFI fallback.")]
    ActiveAntiCheatConflict(Vec<AntiCheatKind>),
    #[error("AMI SCEWIN unavailable on BIOS vendor {0:?}; use Pre-Boot UEFI fallback")]
    UnsupportedBiosVendor(BiosVendor),
    #[error("laptop/OEM battery platform detected: direct NVRAM flashing blocked without explicit override due to missing physical Clear-CMOS jumper")]
    LaptopNoClearCmosWarning,
    #[error("setup question '{0}' not found in exported nvram.txt")]
    QuestionNotFound(String),
    #[error("option '{1}' not available for setup question '{0}'")]
    OptionNotFound(String, String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UefiAuditItem {
    pub area: String,
    pub observed: String,
    pub recommended: String,
    pub direct_scewin_supported: bool,
    pub manual_bios_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScewinOption {
    pub token: String,
    pub label: String,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScewinQuestion {
    pub setup_question: String,
    pub token: String,
    pub options: Vec<ScewinOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScewinPatchPlan {
    pub backup_sha256: String,
    pub changes: Vec<ScewinDiff>,
    pub patched_nvram_text: String,
    pub post_write_cleanup_steps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScewinDiff {
    pub setup_question: String,
    pub from_option: String,
    pub to_option: String,
}

/// Layer 1: Always-safe Read-Only Hardware & UEFI Auditor.
pub fn audit_uefi_readonly(fp: &HardwareFingerprint) -> Vec<UefiAuditItem> {
    let mut items = Vec::new();
    let is_ami = fp.uefi.bios_vendor == BiosVendor::AmiAptio && !fp.uefi.is_laptop_or_oem_battery;

    if let (Some(cur), Some(rated)) = (fp.uefi.memory_speed_mhz, fp.uefi.memory_rated_xmp_mhz)
        && cur + 200 < rated
    {
        items.push(UefiAuditItem {
            area: "Memory XMP / EXPO".into(),
            observed: format!("{cur} MT/s (JEDEC)"),
            recommended: format!("{rated} MT/s (XMP/EXPO Enabled)"),
            direct_scewin_supported: false,
            manual_bios_path: "BIOS -> AI Tweaker / OC -> EXPO / XMP Profile 1".into(),
        });
    }

    for gpu in &fp.gpus {
        if gpu.rebar_enabled == Some(false) {
            items.push(UefiAuditItem {
                area: format!("Resizable BAR ({})", gpu.name),
                observed: "Disabled (256 MB BAR)".into(),
                recommended: "Enabled (Above 4G Decoding + Re-Size BAR)".into(),
                direct_scewin_supported: is_ami,
                manual_bios_path: "BIOS -> Advanced -> PCI Subsystem Settings -> Above 4G Decoding & Re-Size BAR".into(),
            });
        }
    }

    if !fp.uefi.secure_boot_enabled
        && fp
            .anti_cheats
            .iter()
            .any(|a| a.installed && a.kind.requires_secure_boot_and_tpm())
    {
        items.push(UefiAuditItem {
            area: "Secure Boot (Anti-Cheat Prerequisite)".into(),
            observed: "Disabled".into(),
            recommended: "Enabled (Standard UEFI Keys)".into(),
            direct_scewin_supported: false,
            manual_bios_path: "BIOS -> Boot -> Secure Boot -> OS Type: Windows UEFI Mode".into(),
        });
    }

    items
}

/// Layer 2 pre-flight gate for AMI SCEWIN direct NVRAM writes.
pub fn verify_scewin_preflight(
    fp: &HardwareFingerprint,
    allow_laptop_override: bool,
) -> Result<(), UefiError> {
    if fp.uefi.bios_vendor != BiosVendor::AmiAptio {
        return Err(UefiError::UnsupportedBiosVendor(fp.uefi.bios_vendor));
    }
    if fp.uefi.is_laptop_or_oem_battery && !allow_laptop_override {
        return Err(UefiError::LaptopNoClearCmosWarning);
    }
    let running_ac: Vec<AntiCheatKind> = fp
        .anti_cheats
        .iter()
        .filter(|a| a.service_running && a.kind.blocks_scewin_driver())
        .map(|a| a.kind)
        .collect();
    if !running_ac.is_empty() {
        return Err(UefiError::ActiveAntiCheatConflict(running_ac));
    }
    Ok(())
}

/// Parses an exported AMI SCEWIN `nvram.txt` file into structured setup questions.
pub fn parse_scewin_nvram(nvram_text: &str) -> Vec<ScewinQuestion> {
    let mut questions = Vec::new();
    let mut current: Option<ScewinQuestion> = None;

    for raw_line in nvram_text.lines() {
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix("Setup Question") {
            if let Some(q) = current.take() {
                questions.push(q);
            }
            let name = rest
                .split_once('=')
                .map(|(_, rhs)| rhs.trim().to_string())
                .unwrap_or_default();
            current = Some(ScewinQuestion {
                setup_question: name,
                token: String::new(),
                options: Vec::new(),
            });
        } else if let Some(q) = current.as_mut() {
            if let Some(rest) = line.strip_prefix("Token") {
                if let Some((_, rhs)) = rest.split_once('=') {
                    q.token = rhs.split("//").next().unwrap_or("").trim().to_string();
                }
            } else if line.contains('[') && line.contains(']') {
                let is_option_line = line.starts_with("Options") || line.starts_with('*') || line.starts_with('[');
                if is_option_line {
                    let body = line
                        .strip_prefix("Options")
                        .and_then(|s| s.split_once('='))
                        .map(|(_, rhs)| rhs.trim())
                        .unwrap_or(line);
                    let selected = body.starts_with('*');
                    let clean = body.trim_start_matches('*').trim();
                    if let (Some(l), Some(r)) = (clean.find('['), clean.find(']'))
                        && l < r
                    {
                        let tok = clean[l + 1..r].trim().to_string();
                        let label = clean[r + 1..]
                            .split("//")
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        q.options.push(ScewinOption {
                            token: tok,
                            label,
                            selected,
                        });
                    }
                }
            }
        }
    }
    if let Some(q) = current {
        questions.push(q);
    }
    questions
}

/// Compiles a deterministic, backup-hashed SCEWIN patch plan with mandatory amifldrv64.sys cleanup.
pub fn build_scewin_patch_plan(
    nvram_text: &str,
    edits: &[(&str, &str)],
) -> Result<ScewinPatchPlan, UefiError> {
    let backup_sha256 = hex::encode(Sha256::digest(nvram_text.as_bytes()));
    let parsed = parse_scewin_nvram(nvram_text);
    let mut changes = Vec::new();
    let mut lines: Vec<String> = nvram_text.lines().map(str::to_string).collect();

    for (question_name, desired_label) in edits {
        let q = parsed
            .iter()
            .find(|q| q.setup_question.eq_ignore_ascii_case(question_name))
            .ok_or_else(|| UefiError::QuestionNotFound((*question_name).to_string()))?;

        let target_opt = q
            .options
            .iter()
            .find(|o| o.label.eq_ignore_ascii_case(desired_label))
            .ok_or_else(|| {
                UefiError::OptionNotFound(
                    (*question_name).to_string(),
                    (*desired_label).to_string(),
                )
            })?;

        let current_label = q
            .options
            .iter()
            .find(|o| o.selected)
            .map(|o| o.label.clone())
            .unwrap_or_else(|| "Unknown".into());

        if !current_label.eq_ignore_ascii_case(desired_label) {
            // Rewrite `*` selection marker inside the matching Setup Question block.
            let mut in_block = false;
            for line in &mut lines {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("Setup Question") {
                    in_block = rest
                        .split_once('=')
                        .is_some_and(|(_, rhs)| rhs.trim().eq_ignore_ascii_case(question_name));
                    continue;
                }
                if in_block && trimmed.contains('[') && trimmed.contains(']') {
                    let has_target_tok = trimmed.contains(&format!("[{}]", target_opt.token));
                    if has_target_tok {
                        if !trimmed.starts_with('*') && !trimmed.contains("=*") {
                            if let Some(eq_idx) = line.find('=') {
                                let (head, tail) = line.split_at(eq_idx + 1);
                                *line = format!("{head}*{tail}");
                            } else {
                                *line = format!("*{}", line.trim_start());
                            }
                        }
                    } else {
                        *line = line.replace("=*", "=").replacen('*', "", 1);
                    }
                }
            }

            changes.push(ScewinDiff {
                setup_question: (*question_name).to_string(),
                from_option: current_label,
                to_option: target_opt.label.clone(),
            });
        }
    }

    Ok(ScewinPatchPlan {
        backup_sha256,
        changes,
        patched_nvram_text: lines.join("\r\n") + "\r\n",
        post_write_cleanup_steps: vec![
            "sc.exe stop amifldrv64".into(),
            "sc.exe delete amifldrv64".into(),
            "Remove temporary amifldrv64.sys from staging directory".into(),
            "Prompt mandatory full reboot before launching any kernel anti-cheat".into(),
        ],
    })
}

/// Layer 3: Exports a Pre-Boot UEFI guidance script (zero Windows kernel driver loaded).
pub fn export_preboot_uefi_guide(fp: &HardwareFingerprint, changes: &[(&str, &str, &str)]) -> String {
    let mut out = format!(
        "# Stratum Pre-Boot UEFI Configuration Sheet\n# Board: {} {} (BIOS: {:?} {})\n# Zero Windows kernel driver loaded — safe for HVCI & all anti-cheats.\n\n",
        fp.uefi.motherboard_vendor,
        fp.uefi.motherboard_model,
        fp.uefi.bios_vendor,
        fp.uefi.bios_version
    );
    for (setting, target, note) in changes {
        out.push_str(&format!("- {setting} => {target}\n  Path/Note: {note}\n"));
    }
    out
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const SAMPLE_NVRAM: &str = "\
Setup Question\t= Global C-state Control
Token\t=012A\t// Do NOT change this line
Options\t=*[00]Auto\t// Move \"*\" to the desired Option
         [01]Enabled
         [02]Disabled
";

    #[test]
    fn parses_and_patches_scewin_nvram_with_sha256_backup() {
        let plan = build_scewin_patch_plan(
            SAMPLE_NVRAM,
            &[("Global C-state Control", "Disabled")],
        )
        .expect("build patch plan");
        assert_eq!(plan.backup_sha256.len(), 64);
        assert_eq!(plan.changes.len(), 1);
        assert_eq!(plan.changes[0].from_option, "Auto");
        assert_eq!(plan.changes[0].to_option, "Disabled");
        assert!(plan.patched_nvram_text.contains("*[02]Disabled"));
        assert!(!plan.patched_nvram_text.contains("*[00]Auto"));
        assert!(plan
            .post_write_cleanup_steps
            .iter()
            .any(|s| s.contains("sc.exe delete amifldrv64")));
    }
}
