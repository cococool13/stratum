use stratum_types::*;

pub fn entries() -> Vec<MythEntry> {
    vec![
        MythEntry {
            id: "myth.bcdedit.force_hpet".into(),
            popular_claim: "Forcing bcdedit /set useplatformclock true improves hit-reg and lowers input lag.".into(),
            common_commands_or_keys: vec!["bcdedit /set useplatformclock true".into()],
            verdict: MythVerdict::ActivelyHarmful,
            kernel_truth: "Forces QueryPerformanceCounter away from CPU invariant TSC onto slow motherboard HPET registers, raising syscall latency and worsening 1% lows.".into(),
            found_in_tools: vec!["Legacy YouTube/Discord batch packs".into(), "Old paid tweaker packs".into()],
            evidence: vec![EvidenceRef {
                kind: EvidenceSourceKind::MicrosoftDocumentation,
                reference: "Acquiring high-resolution time stamps (TSC vs HPET)".into(),
                sha256: None,
                summary: "Invariant TSC is orders of magnitude faster than external HPET MMIO reads.".into(),
            }],
        },
        MythEntry {
            id: "myth.netsh.disable_tcp_autotuning".into(),
            popular_claim: "Disabling TCP Window Auto-Tuning reduces ping and fixes bufferbloat.".into(),
            common_commands_or_keys: vec!["netsh int tcp set global autotuninglevel=disabled".into()],
            verdict: MythVerdict::ActivelyHarmful,
            kernel_truth: "Caps TCP receive windows to tiny legacy buffers, crippling Steam/fiber download speeds while doing nothing for UDP games or router bufferbloat.".into(),
            found_in_tools: vec!["Legacy gaming network scripts".into(), "TCP Optimizer presets".into()],
            evidence: vec![EvidenceRef {
                kind: EvidenceSourceKind::MicrosoftDocumentation,
                reference: "Windows TCP Receive Window Auto-Tuning".into(),
                sha256: None,
                summary: "Bufferbloat lives in router queues (SQM/CAKE); disabling autotuning throttles throughput.".into(),
            }],
        },
        MythEntry {
            id: "myth.network.nagle_for_udp_shooters".into(),
            popular_claim: "Setting TcpNoDelay=1 and TcpAckFrequency=1 cuts ping in Valorant, CS2, Fortnite, and Apex.".into(),
            common_commands_or_keys: vec!["TcpNoDelay=1".into(), "TcpAckFrequency=1".into()],
            verdict: MythVerdict::PurePlacebo,
            kernel_truth: "Competitive FPS netcode uses UDP (which has no Nagle algorithm), and modern TCP games already set socket option TCP_NODELAY.".into(),
            found_in_tools: vec!["Most paid & free gaming tweak packs".into()],
            evidence: vec![EvidenceRef {
                kind: EvidenceSourceKind::MicrosoftDocumentation,
                reference: "RFC 896 Nagle Algorithm & Winsock TCP_NODELAY".into(),
                sha256: None,
                summary: "Applies strictly to TCP sockets that did not opt out via TCP_NODELAY.".into(),
            }],
        },
        MythEntry {
            id: "myth.network.disable_rss".into(),
            popular_claim: "Disabling Receive Side Scaling (RSS) frees CPU cores for gaming.".into(),
            common_commands_or_keys: vec!["netsh int tcp set global rss=disabled".into()],
            verdict: MythVerdict::ActivelyHarmful,
            kernel_truth: "Forces every network packet interrupt onto Core 0, creating DPC spikes and stutters under high packet rates.".into(),
            found_in_tools: vec!["Misguided latency batch scripts".into()],
            evidence: vec![EvidenceRef {
                kind: EvidenceSourceKind::MicrosoftDocumentation,
                reference: "NDIS Receive Side Scaling (RSS)".into(),
                sha256: None,
                summary: "RSS distributes NIC processing across multiple CPUs to prevent Core 0 saturation.".into(),
            }],
        },
        MythEntry {
            id: "myth.x3d.blind_disable_gamebar_and_parking".into(),
            popular_claim: "Always delete Xbox Game Bar and force Ultimate Performance / Core Parking 100% on every gaming PC.".into(),
            common_commands_or_keys: vec![
                "powercfg -setacvalueindex SCHEME_CURRENT SUB_PROCESSOR CPMINCORES 100".into(),
                "Remove-AppxPackage Microsoft.XboxGamingOverlay".into(),
            ],
            verdict: MythVerdict::ContextuallyDestructive,
            kernel_truth: "On dual-CCD AMD Ryzen X3D processors (7950X3D/9950X3D), amd3dvcacheSvc relies on Balanced core parking + Game Bar foreground triggers to isolate games onto the 3D V-Cache CCD0.".into(),
            found_in_tools: vec!["Static one-size-fits-all custom ISOs & tweak apps".into()],
            evidence: vec![EvidenceRef {
                kind: EvidenceSourceKind::OpenSourceAudit,
                reference: "AMD Ryzen 9 X3D Chipset Driver Architecture".into(),
                sha256: None,
                summary: "Breaking Game Bar or forcing 100% unpark causes cross-CCD Infinity Fabric hops.".into(),
            }],
        },
        MythEntry {
            id: "myth.scheduler.win32priorityseparation_magic_hex".into(),
            popular_claim: "Setting Win32PrioritySeparation to magic hex 26/28/2A doubles FPS and eliminates input lag.".into(),
            common_commands_or_keys: vec![r"HKLM\SYSTEM\CurrentControlSet\Control\PriorityControl\Win32PrioritySeparation".into()],
            verdict: MythVerdict::MeasurementNoise,
            kernel_truth: "Controls foreground thread quantum length and boost. On modern multi-core Win11 with Thread Director / Game Mode, measured FPS and click-to-photon deltas fall inside noise.".into(),
            found_in_tools: vec!["Paid tweakers".into(), "Twitter/YouTube latency guides".into()],
            evidence: vec![EvidenceRef {
                kind: EvidenceSourceKind::PresentMonBenchmark,
                reference: "CapFrameX & PresentMon quantum benchmarks on multi-core Windows 11".into(),
                sha256: None,
                summary: "Changes quantum cadence without measurable FPS gain unless CPU-oversubscribed.".into(),
            }],
        },
        MythEntry {
            id: "myth.idle.process_count_equals_fps".into(),
            popular_claim: "Cutting Windows from 150 processes to 35 sleeping processes automatically adds massive FPS.".into(),
            common_commands_or_keys: vec!["Blind bulk sc config <service> start=disabled".into()],
            verdict: MythVerdict::PurePlacebo,
            kernel_truth: "Sleeping processes with 0% CPU and 0 DPC/ISR interrupts do not cause frame drops. Only active wakeups, DPC/ISR stalls, and preemptions on game cores affect frame pacing.".into(),
            found_in_tools: vec!["Custom ISO marketing screenshots".into(), "Paid optimizers".into()],
            evidence: vec![EvidenceRef {
                kind: EvidenceSourceKind::EtwWpaTrace,
                reference: "ETW CSwitch & DPC/ISR execution time attribution".into(),
                sha256: None,
                summary: "Idle sleeping processes consume zero scheduler slices or interrupt time.".into(),
            }],
        },
    ]
}
