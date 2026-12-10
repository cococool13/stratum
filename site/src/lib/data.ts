import catalogJson from "../data/catalog-export.json";
import mythsJson from "../data/myths-export.json";

export type Tier = "tier1_proven_safe" | "tier2_feature_tradeoff" | "tier3_security_anti_cheat_tradeoff" | "tier4_extreme_red";

export type Evidence = { kind: string; reference: string; sha256: string | null; summary: string };
export type Action = { kind: string } & Record<string, unknown>;
export type Precondition = { kind: string; value?: unknown };

export type Rule = {
  id: string;
  title: string;
  category: string;
  tier: Tier;
  evidence_status: string;
  summary: string;
  rationale: string;
  tradeoff_warning: string | null;
  requires_reboot: boolean;
  cbs_servicing_safe: boolean;
  reversible: boolean;
  rollback_description: string;
  preconditions: Precondition[];
  conflicts_with: string[];
  depends_on: string[];
  anti_cheat_impact: { affected: string[]; severity: string; reason: string };
  evidence: Evidence[];
  actions: Action[];
};

export type Myth = {
  id: string;
  popular_claim: string;
  common_commands_or_keys: string[];
  verdict: string;
  kernel_truth: string;
  found_in_tools: string[];
  evidence: Evidence[];
};

/** UI copy never carries an em dash. Source data does in a few titles; render it as a colon pair. */
export const clean = (s: string) => s.replace(/\s*—\s*/g, ": ").replace(/→/g, "to");

export const RULES = (catalogJson as unknown as Rule[]).map((r) => ({ ...r, title: clean(r.title), summary: clean(r.summary), rationale: clean(r.rationale) }));
export const MYTHS = (mythsJson as unknown as Myth[]).map((m) => ({ ...m, popular_claim: clean(m.popular_claim), kernel_truth: clean(m.kernel_truth) }));

export const TIERS: { id: Tier; n: 1 | 2 | 3 | 4; label: string; meaning: string }[] = [
  { id: "tier1_proven_safe", n: 1, label: "Tier 1", meaning: "Proven safe" },
  { id: "tier2_feature_tradeoff", n: 2, label: "Tier 2", meaning: "Feature trade-off" },
  { id: "tier3_security_anti_cheat_tradeoff", n: 3, label: "Tier 3", meaning: "Security or anti-cheat trade-off" },
  { id: "tier4_extreme_red", n: 4, label: "Tier 4", meaning: "Extreme. Breaks servicing or edits firmware" },
];
export const tierOf = (t: Tier) => TIERS.find((x) => x.id === t)!;

export const CATEGORY_LABEL: Record<string, string> = {
  debloat_ai_telemetry: "Debloat, AI, telemetry",
  gpu_display: "GPU and display",
  iso_image: "ISO image",
  kernel_scheduler: "Kernel and scheduler",
  network: "Network",
  power_management: "Power",
  security_tradeoff: "Security",
  services_tasks: "Services and tasks",
  shell_customization: "Shell",
  storage: "Storage",
  uefi_bios: "UEFI and BIOS",
  usb_input: "USB and input",
};
export const CATEGORIES = Object.keys(CATEGORY_LABEL).filter((c) => RULES.some((r) => r.category === c));

export const EVIDENCE_LABEL: Record<string, string> = {
  binary_and_trace_verified: "Binary and trace verified",
  customization_or_debloat: "Customization or debloat",
  hardware_conditional: "Hardware conditional",
};
export const EVIDENCE_KIND_LABEL: Record<string, string> = {
  etw_wpa_trace: "ETW / WPA trace",
  microsoft_documentation: "Microsoft documentation",
  open_source_audit: "Open-source audit",
  present_mon_benchmark: "PresentMon benchmark",
};
export const VERDICT_LABEL: Record<string, string> = {
  actively_harmful: "Actively harmful",
  contextually_destructive: "Contextually destructive",
  measurement_noise: "Measurement noise",
  pure_placebo: "Pure placebo",
};
export const ANTI_CHEAT_LABEL: Record<string, string> = {
  ea_javelin: "EA Javelin",
  easy_anti_cheat: "Easy Anti-Cheat",
  faceit_ac: "FACEIT AC",
  riot_vanguard: "Riot Vanguard",
};
export const SEVERITY_LABEL: Record<string, string> = {
  safe: "No anti-cheat impact",
  blocks_launch_if_installed: "Blocks game launch if installed",
  driver_conflict_while_running: "Driver conflict while running",
};

export const preconditionText = (p: Precondition) => {
  switch (p.kind) {
    case "requires_ami_bios":
      return "AMI firmware (SCEWIN readable)";
    case "requires_desktop":
      return "Desktop chassis";
    case "requires_not_laptop":
      return "Not a laptop";
    case "cpu_topology_in":
      return `CPU topology is ${(p.value as string[]).join(", ").replace(/_/g, " ")}`;
    case "cpu_topology_not_in":
      return `CPU topology is not ${(p.value as string[]).join(", ").replace(/_/g, " ")}`;
    case "min_build":
      return `Windows build ${p.value} or newer`;
    default:
      return p.kind.replace(/_/g, " ");
  }
};

const HIVE: Record<string, string> = { hklm: "HKLM", hkcu: "HKCU", hku: "HKU", hkcr: "HKCR" };

/** The exact Windows mutation an action performs, as the command or path an admin would recognise. */
export function mutationOf(a: Action): string {
  const s = (k: string) => String(a[k] ?? "");
  switch (a.kind) {
    case "registry_set": {
      const v = a.value as { type: string; value: unknown } | undefined;
      const ty = v ? ({ dword: "REG_DWORD", qword: "REG_QWORD", string: "REG_SZ" } as Record<string, string>)[v.type] ?? v.type : "";
      return `${HIVE[s("hive")] ?? s("hive").toUpperCase()}\\${s("subkey")}\n  ${s("value_name")} = ${ty} ${v ? JSON.stringify(v.value) : ""}${a.requires_trusted_installer ? "\n  (TrustedInstaller)" : ""}`;
    }
    case "bcd_edit":
      return a.value == null ? `bcdedit /deletevalue ${s("identifier")} ${s("element")}` : `bcdedit /set ${s("identifier")} ${s("element")} ${s("value")}`;
    case "service_start":
      return `sc config ${s("service_name")} start= ${s("start_mode") === "disabled" ? "disabled" : s("start_mode")}`;
    case "scheduled_task_state":
      return `schtasks /Change /TN "${s("task_path")}" ${a.enabled ? "/ENABLE" : "/DISABLE"}`;
    case "power_cfg_value":
      return `powercfg /setacvalueindex SCHEME_CURRENT ${s("subgroup_guid")} ${s("setting_guid")} ${s("ac_value")}${a.dc_value != null ? `\npowercfg /setdcvalueindex SCHEME_CURRENT ${s("subgroup_guid")} ${s("setting_guid")} ${s("dc_value")}` : ""}`;
    case "appx_remove":
      return `Get-AppxPackage -AllUsers *${s("package_pattern")}* | Remove-AppxPackage${a.remove_provisioned ? `\nRemove-AppxProvisionedPackage -Online (${s("package_pattern")})` : ""}`;
    case "device_msi_mode":
      return `PCI\\<${s("device_class").replace(/_/g, " ")}>\\Device Parameters\\Interrupt Management\\MessageSignaledInterruptProperties\n  MSISupported = REG_DWORD ${a.enable_msi ? 1 : 0}${a.message_limit != null ? `\n  MessageNumberLimit = REG_DWORD ${s("message_limit")}` : ""}`;
    case "interrupt_affinity":
      return `PCI\\<${s("device_class").replace(/_/g, " ")}>\\Device Parameters\\Interrupt Management\\Affinity Policy\n  DevicePolicy = ${s("policy").replace(/_/g, " ")}`;
    case "uefi_scewin_variable":
      return `SCEWIN_64.exe /i /ms "${s("setup_question")}" /qv "${s("desired_option")}"\n  fallback: ${s("preboot_fallback_note")}`;
    case "wim_offline_strip":
      return `DISM /Image:<mount> /Remove-Package (${s("component_group").replace(/_/g, " ")})${a.breaks_cbs_servicing ? "\n  breaks CBS servicing: no cumulative updates after this" : ""}`;
    case "gpu_driver_strip":
      return `Repack display driver${a.strip_telemetry ? ", minus telemetry" : ""}${a.strip_overlays ? ", minus overlays" : ""}`;
    default:
      return JSON.stringify(a);
  }
}

export const ACTION_LABEL: Record<string, string> = {
  registry_set: "Registry",
  bcd_edit: "Boot configuration",
  service_start: "Service",
  scheduled_task_state: "Scheduled task",
  power_cfg_value: "Power plan",
  appx_remove: "AppX package",
  device_msi_mode: "Device interrupts",
  interrupt_affinity: "Interrupt affinity",
  uefi_scewin_variable: "UEFI NVRAM (SCEWIN)",
  wim_offline_strip: "Offline WIM",
  gpu_driver_strip: "GPU driver package",
};

export const ruleById = (id: string) => RULES.find((r) => r.id === id);

export const COUNTS = {
  rules: RULES.length,
  myths: MYTHS.length,
  byTier: TIERS.map((t) => RULES.filter((r) => r.tier === t.id).length),
};
