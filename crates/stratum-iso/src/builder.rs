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

    Ok(CompiledIsoPlan {
        recipe_sha256: recipe_digest(recipe),
        cbs_servicing_intact: cbs_intact,
        autounattend_xml: generate_autounattend_xml(recipe),
        dism_steps,
        warnings,
    })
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
