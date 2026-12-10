use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowsEdition {
    Win11Pro,
    Win11Home,
    Win11IoTEnterpriseLtsc2024,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IsoProfile {
    StandardServicingSafe,
    OgDeepStrip,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IsoRecipe {
    pub schema_version: u32,
    pub name: String,
    pub edition: WindowsEdition,
    pub profile: IsoProfile,
    pub source_iso_sha256: Option<String>,
    pub bypass_tpm_ram_requirements: bool,
    pub offline_local_account_name: String,
    pub remove_ai_copilot_recall: bool,
    pub remove_consumer_appx: bool,
    pub remove_edge_and_webview2: bool,
    pub disable_defender_offline: bool,
    pub inject_driver_paths: Vec<String>,
    pub post_oobe_rule_ids: Vec<String>,
    pub enable_post_update_drift_task: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VhdxLabPlan {
    pub parent_vhdx_path: String,
    pub child_diff_vhdx_path: String,
    pub size_gb: u32,
    pub boot_entry_label: String,
    pub anti_cheat_verified_gate: bool,
}
