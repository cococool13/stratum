use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CpuVendor {
    Amd,
    Intel,
    Arm,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CpuTopologyClass {
    SingleCcdX3d,
    DualCcdX3d,
    IntelHybridPE,
    UniformSmp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuSetGroup {
    pub id: u32,
    pub efficiency_class: u8,
    pub last_level_cache_group: u8,
    pub logical_processors: Vec<u32>,
    pub is_vcache_ccd: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuInfo {
    pub vendor: CpuVendor,
    pub brand: String,
    pub physical_cores: u32,
    pub logical_processors: u32,
    pub topology_class: CpuTopologyClass,
    pub cpu_set_groups: Vec<CpuSetGroup>,
    pub virtualization_enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuDevice {
    pub vendor: GpuVendor,
    pub name: String,
    pub pnp_device_id: String,
    pub driver_version: String,
    pub msi_enabled: bool,
    pub msi_limit: Option<u32>,
    pub interrupt_affinity_mask: Option<u64>,
    pub rebar_enabled: Option<bool>,
    pub hags_enabled: Option<bool>,
    pub vram_mb: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsbRootOrigin {
    CpuDirect,
    Chipset,
    AddInCard,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbControllerInfo {
    pub name: String,
    pub pnp_device_id: String,
    pub root_origin: UsbRootOrigin,
    pub msi_enabled: bool,
    pub interrupt_affinity_mask: Option<u64>,
    pub attached_high_polling_hid: bool,
    pub shared_with_bandwidth_devices: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkAdapterInfo {
    pub name: String,
    pub pnp_device_id: String,
    pub is_wireless: bool,
    pub msi_enabled: bool,
    pub rss_enabled: Option<bool>,
    pub eee_enabled: Option<bool>,
    pub interrupt_moderation: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BiosVendor {
    AmiAptio,
    Insyde,
    Phoenix,
    AppleOrVm,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UefiPosture {
    pub motherboard_vendor: String,
    pub motherboard_model: String,
    pub bios_vendor: BiosVendor,
    pub bios_version: String,
    pub secure_boot_enabled: bool,
    pub tpm_2_0_present: bool,
    pub vbs_running: bool,
    pub hvci_running: bool,
    pub memory_speed_mhz: Option<u32>,
    pub memory_rated_xmp_mhz: Option<u32>,
    pub is_laptop_or_oem_battery: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AntiCheatKind {
    RiotVanguard,
    FaceitAc,
    EaJavelin,
    EasyAntiCheat,
    BattlEye,
    Ricochet,
}

impl AntiCheatKind {
    pub const fn requires_secure_boot_and_tpm(self) -> bool {
        matches!(self, Self::RiotVanguard | Self::FaceitAc | Self::EaJavelin)
    }

    pub const fn requires_hvci_on_win11(self) -> bool {
        matches!(self, Self::RiotVanguard | Self::FaceitAc)
    }

    pub const fn blocks_scewin_driver(self) -> bool {
        matches!(
            self,
            Self::RiotVanguard | Self::FaceitAc | Self::EaJavelin | Self::EasyAntiCheat
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AntiCheatStatus {
    pub kind: AntiCheatKind,
    pub installed: bool,
    pub service_running: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsInfo {
    pub edition: String,
    pub build_number: u32,
    pub ubr: u32,
    pub is_ltsc: bool,
    pub is_admin: bool,
    pub active_power_scheme_guid: Option<String>,
    pub game_bar_installed: bool,
    pub amd_3d_vcache_service_present: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareFingerprint {
    pub schema_version: u32,
    pub hostname: String,
    pub os: OsInfo,
    pub cpu: CpuInfo,
    pub gpus: Vec<GpuDevice>,
    pub usb_controllers: Vec<UsbControllerInfo>,
    pub network_adapters: Vec<NetworkAdapterInfo>,
    pub uefi: UefiPosture,
    pub anti_cheats: Vec<AntiCheatStatus>,
}
