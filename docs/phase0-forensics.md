# Phase 0 Clean-Room Forensic Pass (REA + Open-Source Leaders)

## 1. REA Shipped-Binary Inspection: `AtlasManager.exe` (AtlasOS v0.6.2)

- **Artifact:** `AtlasManager.exe` (28,520,448 bytes, PE32+ x86_64)
- **SHA-256:** `26c1152dafaa5e500fbfc27f0e4305c4ad94c46ab0d847dfb6cb72b9fef35d81`
- **REA Evidence IDs:**
  - Hardening: `ev_889d2cd46fb1f4d60bf4d818f6bcdd5bbf5cf0bcf2280d4b8d9087cc528661c0`
  - Certificates: `ev_c56303f0555df731b2686e6dd5b641bfeacccdef32884a9f130fcabafb37607e`
  - Rust metadata: `ev_8134fc4982ea83c7ab8a9f826a0a0b5cf09b53341d32914910cfee1487226aa2` (parent `ev_22ba54b6bee3c443e6c500435ff6e109d634bcdc3a930e18c39ad7a15d6e98c7`)
  - PE import hash (pefile MD5): `9d655e6063e27dbb2e25760d40e36b43`
- **Observed binary facts:**
  - `dynamic_base=enabled`, `high_entropy_va=enabled`, `nx_compat=enabled`, `guard_cf=disabled`, `authenticode_present=disabled`, no `.dep-v0` `cargo-auditable` SBOM.
  - Links 33 DLLs (`d3d11.dll`, `dxgi.dll`, `dcomp.dll`, `dwrite.dll`, `dwmapi.dll`, `user32.dll`, `kernel32.dll`, `advapi32.dll`, `shell32.dll`, `netapi32.dll`, `wtsapi32.dll`).
  - **Zero** ETW (`StartTraceW`/`OpenTraceW`/`ProcessTrace`), **zero** `setupapi.dll`/`cfgmgr32.dll` PCIe/USB topology imports, **zero** `GetSystemCpuSetInformation`/`SetProcessDefaultCpuSets`, **zero** `virtdisk.dll` VHDX imports, **zero** `powrprof.dll` imports.
  - **Architectural conclusion:** Even the highest-craft open-source OS tool in 2026 acts solely as a GPUI front-end orchestrating static PowerShell scripts (`.atlaspkg`) with zero native hardware topology awareness or closed-loop ETW/PresentMon verification.

## 2. Clean-Room Source Audit Summary (`AtlasOS 0.6.2`, `CTT WinUtil`, `ReviOS`, `Schneegans`)

### Verified High-Leverage Techniques Adopted into `stratum-catalog`
1. **24H2/25H2/26H2 AI & Screen-Capture Policy Surface** (`Atlas`): `WTDS\Components\CaptureThreatWindow=0`, `ConsentStore\generativeAI=Deny`, `WindowsAI\{DisableAIDataAnalysis,AllowRecallEnablement=0,DisableClickToDo=1,DisableSettingsAgent=1}`, `WindowsNotepad\DisableAIFeatures=1`, `Policies\Paint\{DisableCocreator,DisableImageCreator,DisableGenerativeFill}=1`.
2. **OEM Firmware Bloatware Blocking (WPBT + Co-Installers)** (`ReviOS` + `Schneegans` + `WinUtil`): `Session Manager\DisableWpbtExecution=1` (blocks motherboard BIOS injecting Armoury Crate/vendor bloat at boot) + `Device Metadata\PreventDeviceMetadataFromNetwork=1` + `Device Installer\DisableCoInstallers=1` (blocks peripheral bloat auto-installs).
3. **Balanced-Derived NVMe & Throttle State Power Policy** (`Atlas`): NVMe NOPPME (`fc7372b6-ab2d-43ee-8797-15e9841f2cca=0`) and Processor Allow Throttle States (`3b04d4fd-1cc7-4f23-ab1c-d1337819c4bb=0`) without destroying Modern Standby or Dual-CCD X3D Balanced parking.
4. **EU DMA Native Edge Uninstall + WebView2 Split** (`Schneegans` + `ReviOS`): `IntegratedServicesRegionPolicySet.json` GUID `{1bca278a-5d11-4acf-ad2f-f9ab6d7f93a6}` + `EdgeUpdate` GUID split (`Install{56EB18F8-...}=0`, `Install{F3017226-...}=1`).
5. **CrossDeviceResume Suppression** (`ReviOS`): `DisableCrossDeviceResume=1` + `IsResumeAllowed=0` without breaking Explorer shell.
6. **Anti-Cheat-Safe Per-Process Mitigation Carveouts** (`Atlas` + `ReviOS`): Preserving CFG on `vgc.exe`/`vgtray.exe`/`valorant-win64-shipping.exe` whenever global CPU mitigations are adjusted.
7. **System-Drive Root ACL Hardening** (`Schneegans`): Removing Authenticated Users root write permission on `C:\`.

### Verified Competitor Bugs, Myths & Hazards Documented & Rejected in `stratum-catalog`
- **AtlasOS (`disable-pnp.ps1:34-47`):** Disables HPET, System Timer, RTC, SMBus, and Composite Bus Enumerator via `Disable-PnpDevice` (debunked myth/regression risk). Opt-in `FSOGameBar` lacks dual-CCD X3D guard.
- **WinUtil (`config/tweaks.json` & `Invoke-WinUtilISOScript.ps1`):** `WPFToggleStandbyFix` writes HKCU instead of HKLM (no-op); `WPFToggleStickyKeys` writes `REG_DWORD` instead of `REG_SZ`; `Standard` preset runs `DISM /ResetBase` (destroys update rollback); `WPFTweaksDisableIPv6` sets `DisabledComponents=255` (disables `::1` loopback); Win11 Creator raw-deletes Task XML files without unregistering `TaskCache` and points `WUServer` to `localhost:8080`.
- **ReviOS (`ifeo.yml`, `explorer.yml`, `FINALIZE.cmd`, `search.yml`, `kernel.yml`):** Sets `lsass.exe`, `sihost.exe`, `fontdrvhost.exe` to Idle CPU priority (`CpuPriorityClass=1`); forces `explorer.exe` onto discrete GPU (`GpuPreference=2`); uses broken `wevtutil /q:false` instead of `/e:false`; ships 3 inverted/malformed registry values (`AllowCortana=1`, `EnableAccountNotifications=1`, malformed `HKCR\ms-gamebar`); enables Intel TSX by default (CVE-2019-11135).
- **ReviOS `revert.yml` empirical field breakages:** `bbr2` breaks WebSockets; global `SvcHostSplitThresholdInKB` breaks `XboxGipSvc`; disabling `VulnerableDriverBlocklistEnable` breaks THE FINALS; disabling `bam` breaks Efficiency Mode; disabling `DPS` breaks Task Manager network telemetry.

## 3. Pending Bare-Metal Windows Binary Dissection (Awaiting Linked Windows PC)

Once the Windows 11 PC link completes, REA will additionally inspect pristine Windows 11 kernel & driver binaries (`ntoskrnl.exe`, `dxgkrnl.sys`, `USBXHCI.SYS`, `nvlddmkm.sys`/`amdkmdag.sys`, `amd3dvcacheSvc`) directly from the host / official ISO WIM to extend cryptographic Evidence IDs to kernel-level knobs.
