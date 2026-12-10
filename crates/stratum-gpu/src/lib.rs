use serde::{Deserialize, Serialize};
use stratum_types::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrippedDriverPlan {
    pub vendor: GpuVendor,
    pub keep_components: Vec<String>,
    pub excluded_bloat_components: Vec<String>,
    pub disable_telemetry_tasks: Vec<String>,
    pub clean_install_recommended: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShaderCachePaths {
    pub paths: Vec<String>,
    pub advisory: String,
}

pub fn build_stripped_driver_plan(
    vendor: GpuVendor,
    include_audio_hdmi: bool,
    include_physx: bool,
) -> StrippedDriverPlan {
    match vendor {
        GpuVendor::Nvidia => {
            let mut keep = vec!["Display.Driver".into(), "NVI2".into(), "EULA.txt".into(), "setup.exe".into(), "setup.cfg".into()];
            if include_physx {
                keep.push("PhysX".into());
            }
            if include_audio_hdmi {
                keep.push("HDAudio".into());
            }
            StrippedDriverPlan {
                vendor,
                keep_components: keep,
                excluded_bloat_components: vec![
                    "Display.NvApp".into(),
                    "NvTelemetry".into(),
                    "NvBackend".into(),
                    "NvContainer.Telemetry".into(),
                    "ShadowPlay".into(),
                    "NvCamera".into(),
                    "FrameViewSdk".into(),
                    "PPC".into(),
                ],
                disable_telemetry_tasks: vec![
                    "NvTmRep_CrashReport1".into(),
                    "NvTmRep_CrashReport2".into(),
                    "NvTmRep_CrashReport3".into(),
                    "NvTmRep_CrashReport4".into(),
                    "NvTmMon".into(),
                ],
                clean_install_recommended: true,
            }
        }
        GpuVendor::Amd => StrippedDriverPlan {
            vendor,
            keep_components: vec!["Packages\\Drivers\\Display".into(), "Driver-Only / Minimal Install".into()],
            excluded_bloat_components: vec![
                "AMD User Experience Program (AUEPMaster)".into(),
                "AMD Crash Defender Telemetry".into(),
                "Radeon ReLive Overlay".into(),
            ],
            disable_telemetry_tasks: vec!["AMDRyzenMasterSDKTask".into(), "StartCN".into()],
            clean_install_recommended: true,
        },
        _ => StrippedDriverPlan {
            vendor,
            keep_components: vec!["Core Display Driver".into()],
            excluded_bloat_components: vec![],
            disable_telemetry_tasks: vec![],
            clean_install_recommended: false,
        },
    }
}

pub fn shader_cache_cleanup_paths(vendor: GpuVendor) -> ShaderCachePaths {
    let mut paths = vec![r"%LOCALAPPDATA%\D3DSCache".into()];
    match vendor {
        GpuVendor::Nvidia => {
            paths.push(r"%LOCALAPPDATA%\NVIDIA\DXCache".into());
            paths.push(r"%LOCALAPPDATA%\NVIDIA\GLCache".into());
            paths.push(r"%LOCALAPPDATA%\NVIDIA Corporation\NV_Cache".into());
        }
        GpuVendor::Amd => {
            paths.push(r"%LOCALAPPDATA%\AMD\DxCache".into());
            paths.push(r"%LOCALAPPDATA%\AMD\DxcCache".into());
            paths.push(r"%LOCALAPPDATA%\AMD\GLCache".into());
        }
        _ => {}
    }
    ShaderCachePaths {
        paths,
        advisory: "Only sweep shader caches after a GPU driver change or diagnosed compilation stutter; clearing unnecessarily forces one-time shader recompilation.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvidia_stripped_plan_keeps_driver_and_excludes_telemetry() {
        let plan = build_stripped_driver_plan(GpuVendor::Nvidia, false, true);
        assert!(plan.keep_components.contains(&"Display.Driver".to_string()));
        assert!(plan.keep_components.contains(&"PhysX".to_string()));
        assert!(plan
            .excluded_bloat_components
            .contains(&"NvTelemetry".to_string()));
    }
}
