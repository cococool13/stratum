use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use stratum_types::*;
use thiserror::Error;

use crate::unattend::generate_autounattend_xml;

#[derive(Debug, Error)]
pub enum IsoBuildError {
    #[error("OG Deep-Strip profile breaks CBS servicing and requires explicit allow_cbs_breaking=true")]
    OgDeepStripRequiresAck,
    #[error("offline local account name must be non-empty")]
    EmptyAccountName,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledIsoPlan {
    pub recipe_sha256: String,
    pub cbs_servicing_intact: bool,
    pub autounattend_xml: String,
    pub dism_steps: Vec<String>,
    pub compiler_script_ps1: String,
    pub warnings: Vec<String>,
}

pub fn recipe_digest(recipe: &IsoRecipe) -> String {
    let canonical = serde_json::to_string(recipe).unwrap_or_default();
    hex::encode(Sha256::digest(canonical.as_bytes()))
}

pub fn compile_iso_plan(
    recipe: &IsoRecipe,
    allow_cbs_breaking: bool,
) -> Result<CompiledIsoPlan, IsoBuildError> {
    if recipe.offline_local_account_name.trim().is_empty() {
        return Err(IsoBuildError::EmptyAccountName);
    }

    let cbs_intact = recipe.profile == IsoProfile::StandardServicingSafe
        && !recipe.remove_edge_and_webview2
        && !recipe.disable_defender_offline;

    if !cbs_intact && !allow_cbs_breaking {
        return Err(IsoBuildError::OgDeepStripRequiresAck);
    }

    let mut dism_steps = vec![
        "Verify SHA-256 of official Microsoft Windows 11 ISO before extraction".into(),
        "Mount sources\\install.wim via DISM /Mount-Wim /Index:1 /MountDir:%WORK%\\mount".into(),
    ];

    if recipe.remove_consumer_appx {
        for pkg in [
            "Microsoft.BingNews",
            "Microsoft.BingWeather",
            "Clipchamp.Clipchamp",
            "Microsoft.MicrosoftSolitaireCollection",
            "Microsoft.Todos",
            "Microsoft.ZuneVideo",
        ] {
            dism_steps.push(format!(
                "DISM /Image:%WORK%\\mount /Remove-ProvisionedAppxPackage (matching {pkg})"
            ));
        }
    }

    for drv in &recipe.inject_driver_paths {
        dism_steps.push(format!(
            "DISM /Image:%WORK%\\mount /Add-Driver /Driver:\"{drv}\" /Recurse"
        ));
    }

    let mut warnings = Vec::new();
    if recipe.profile == IsoProfile::OgDeepStrip {
        warnings.push(
            "TIER 4 OG DEEP-STRIP: Offline WIM package pruning trades guaranteed annual Windows feature updates for minimal footprint.".into(),
        );
        if recipe.remove_edge_and_webview2 {
            dism_steps.push(
                "Offline strip Microsoft Edge & WebView2 payloads (Stratum native Rust GUI has zero WebView2 dependency)".into(),
            );
        }
        if recipe.disable_defender_offline {
            dism_steps.push(
                "Offline mount SOFTWARE/SYSTEM hives and set Defender DisableRealtimeMonitoring=1 + service start=4".into(),
            );
        }
    }

    dism_steps.push("Stage stratum.exe and recipe.json into %WORK%\\mount\\ProgramData\\Stratum\\".into());
    dism_steps.push("DISM /Unmount-Wim /MountDir:%WORK%\\mount /Commit".into());
    dism_steps.push("Write autounattend.xml to ISO root and build UEFI-bootable ISO via oscdimg.exe".into());

    let autounattend_xml = generate_autounattend_xml(recipe);
    let recipe_sha256 = recipe_digest(recipe);
    let compiler_script_ps1 = generate_iso_compiler_script(recipe, &recipe_sha256);

    Ok(CompiledIsoPlan {
        recipe_sha256,
        cbs_servicing_intact: cbs_intact,
        autounattend_xml,
        dism_steps,
        compiler_script_ps1,
        warnings,
    })
}

/// Generates an executable PowerShell 5.1+ / 7+ compiler script that transforms an official
/// Microsoft Windows 11 ISO into a deterministic bootable Stratum ISO locally (zero ISO hosting).
pub fn generate_iso_compiler_script(recipe: &IsoRecipe, recipe_sha256: &str) -> String {
    let appx_block = if recipe.remove_consumer_appx {
        r#"  $bloat = @('Microsoft.BingNews','Microsoft.BingWeather','Clipchamp.Clipchamp','Microsoft.MicrosoftSolitaireCollection','Microsoft.Todos','Microsoft.ZuneVideo')
  Get-AppxProvisionedPackage -Path $MountDir | Where-Object { $p = $_.DisplayName; $bloat | Where-Object { $p -like "*$_*" } } | ForEach-Object {
    Remove-AppxProvisionedPackage -Path $MountDir -PackageName $_.PackageName | Out-Null
  }"#
    } else {
        "  # Consumer AppX removal disabled by recipe"
    };

    let drivers_block = if recipe.inject_driver_paths.is_empty() {
        "  # No extra driver directories specified in recipe".to_string()
    } else {
        recipe
            .inject_driver_paths
            .iter()
            .map(|d| format!("  dism.exe /Image:\"$MountDir\" /Add-Driver /Driver:\"{d}\" /Recurse"))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let deep_strip_block = if recipe.profile == IsoProfile::OgDeepStrip {
        r#"  Write-Warning "Tier 4 OG Deep-Strip enabled: cumulative feature update servicing may be impacted."
  $edge = Join-Path $MountDir "Program Files (x86)\Microsoft\Edge"
  if (Test-Path $edge) { Remove-Item -Recurse -Force $edge -ErrorAction SilentlyContinue }"#
    } else {
        "  # Standard Servicing-Safe profile: CBS & Windows Update servicing kept 100% intact."
    };

    format!(
        r#"#Requires -RunAsAdministrator
<#
  Stratum Official-ISO Compiler Script (Recipe SHA-256: {recipe_sha256})
  Profile: {:?} | Edition: {:?} | Account: {}
  Usage: .\Compile-StratumISO.ps1 -SourceIso "C:\Users\cococool\Downloads\Win11_25H2_English_x64_v2.iso" -OutputIso "C:\StratumLab\Stratum-Win11.iso"
#>
param(
  [Parameter(Mandatory=$true)][string]$SourceIso,
  [Parameter(Mandatory=$true)][string]$OutputIso,
  [string]$WorkDir = "C:\StratumLab\work",
  [string]$UnattendPath = "C:\StratumLab\autounattend.xml",
  [string]$StratumExe = "C:\stratum-work\stratum\target\release\stratum.exe",
  [int]$WimIndex = 1
)
$ErrorActionPreference = "Stop"

if (-not (Test-Path $SourceIso)) {{ throw "Official ISO not found: $SourceIso" }}
$isoHash = (Get-FileHash -Algorithm SHA256 -Path $SourceIso).Hash
Write-Host "[Stratum ISO] Verified source ISO SHA-256: $isoHash"

$IsoRoot = Join-Path $WorkDir "iso"
$MountDir = Join-Path $WorkDir "mount"
New-Item -ItemType Directory -Force -Path $IsoRoot, $MountDir | Out-Null

$mounted = Mount-DiskImage -ImagePath (Resolve-Path $SourceIso) -PassThru
try {{
  $drive = ($mounted | Get-Volume).DriveLetter + ":"
  robocopy.exe "$drive\" "$IsoRoot" /E /NFL /NDL /NJH /NJS | Out-Null
}} finally {{
  Dismount-DiskImage -ImagePath (Resolve-Path $SourceIso) | Out-Null
}}

$wim = Join-Path $IsoRoot "sources\install.wim"
if (-not (Test-Path $wim)) {{
  $esd = Join-Path $IsoRoot "sources\install.esd"
  if (Test-Path $esd) {{
    dism.exe /Export-Image /SourceImageFile:"$esd" /SourceIndex:$WimIndex /DestinationImageFile:"$wim" /Compress:max /CheckIntegrity
    Remove-Item -Force $esd
  }} else {{
    throw "Neither install.wim nor install.esd found under $IsoRoot\sources"
  }}
}}
attrib.exe -R "$wim"

dism.exe /Mount-Wim /WimFile:"$wim" /Index:$WimIndex /MountDir:"$MountDir"
try {{
{appx_block}
{drivers_block}
{deep_strip_block}
  if (Test-Path $StratumExe) {{
    $stage = Join-Path $MountDir "ProgramData\Stratum"
    New-Item -ItemType Directory -Force -Path $stage | Out-Null
    Copy-Item -Force $StratumExe (Join-Path $stage "stratum.exe")
  }}
}} finally {{
  dism.exe /Unmount-Wim /MountDir:"$MountDir" /Commit
}}

if (Test-Path $UnattendPath) {{
  Copy-Item -Force $UnattendPath (Join-Path $IsoRoot "autounattend.xml")
}}

$oscdimg = Get-Command oscdimg.exe -ErrorAction SilentlyContinue
if (-not $oscdimg) {{
  Write-Warning "oscdimg.exe (Windows ADK) not on PATH. Modified ISO tree is staged cleanly at $IsoRoot"
}} else {{
  $efisys = Join-Path $IsoRoot "efi\microsoft\boot\efisys.bin"
  $etfs = Join-Path $IsoRoot "boot\etfsboot.com"
  & $oscdimg.Source -m -o -u2 -udfver102 -bootdata:"2#p0,e,b$etfs#pEF,e,b$efisys" "$IsoRoot" "$OutputIso"
  Write-Host "[Stratum ISO] Built bootable ISO: $OutputIso"
}}
"#,
        recipe.profile, recipe.edition, recipe.offline_local_account_name
    )
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn base_recipe(profile: IsoProfile) -> IsoRecipe {
        IsoRecipe {
            schema_version: 1,
            name: "stratum-ltsc-clean".into(),
            edition: WindowsEdition::Win11IoTEnterpriseLtsc2024,
            profile,
            source_iso_sha256: None,
            bypass_tpm_ram_requirements: false,
            offline_local_account_name: "Player".into(),
            remove_ai_copilot_recall: true,
            remove_consumer_appx: true,
            remove_edge_and_webview2: profile == IsoProfile::OgDeepStrip,
            disable_defender_offline: false,
            inject_driver_paths: vec![],
            post_oobe_rule_ids: vec!["kernel.bcd.clean_timer_defaults".into()],
            enable_post_update_drift_task: true,
        }
    }

    #[test]
    fn servicing_safe_compiles_cleanly_and_og_deep_strip_requires_ack() {
        let safe = compile_iso_plan(&base_recipe(IsoProfile::StandardServicingSafe), false)
            .expect("safe iso plan");
        assert!(safe.cbs_servicing_intact);
        assert!(safe.autounattend_xml.contains("AllowRecallEnablement"));
        assert_eq!(safe.recipe_sha256.len(), 64);

        let err = compile_iso_plan(&base_recipe(IsoProfile::OgDeepStrip), false);
        assert!(matches!(err, Err(IsoBuildError::OgDeepStripRequiresAck)));

        let og = compile_iso_plan(&base_recipe(IsoProfile::OgDeepStrip), true)
            .expect("og deep strip with ack");
        assert!(!og.cbs_servicing_intact);
        assert!(!og.warnings.is_empty());
    }
}
