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

## 3. Bare-Metal `COHENPC` Read-Only Forensics (Observed 2026-12-10)

- **Host:** `COHENPC`, Windows 11 Pro 26H2 (`26300.9974`), `i9-13900K` (8 P-cores SMT + 16 E-cores = 32 logical), `64 GiB DDR5-6400`, `ASUS ROG MAXIMUS Z790 DARK HERO` (AMI Aptio V BIOS `2202`), `RTX 4060 Ti` (`nvlddmkm.sys` `32.0.16.2147`), `Intel I226-V`, `Razer Viper V3 Pro`, `1,751.55 GB` free on `C:`.
- **Kernel & driver SHA-256 baseline:**
  - `ntoskrnl.exe` (`10.0.26100.9974`, 13,172,176 B): `F6F275F67C7EF44FC2DF2D828658FB31EAFFD41018AC5A0FD9440E08D9912C30`
  - `dxgkrnl.sys` (`10.0.26100.9974`, 5,320,064 B): `1B852557D70F11541A8452C9FD058EB841557B66712DE47BA5A7D0B531D4DDAA`
  - `USBXHCI.SYS` (`10.0.26100.8972`, 810,336 B): `EB7DB378D5D74194940D338306A64AFCDFE11EA5A95437F1270814283FAD7FDD`
  - `nvlddmkm.sys` (`32.0.16.2147`, 102,285,544 B): `65D6A3F5D8AF3955A3E7026FE650343C9C3101B94C14224164A9D27AF6E03774`
- **Observed `Avallon Tweaking Utility` facts (correcting web assumptions):**
  - `Avallon Tweaking Utility.exe` is **222,936,992 bytes (222.9 MB)** (vs. Stratum's **1.6 MB** native Rust PE binary) and **is** Authenticode-signed (`Valid`, SHA-256 `F40F44D781ADF999443F5F7184C1FFECC07CCF76DC5D910593165D1164CF113B`).
  - `Avallon's Power Plan` (`22222222-2222-2222-2222-222222222222`) sets `IDLEDISABLE=1`, `PERFCHECK=5000 ms` (vs. 30 ms Balanced), `CPMINCORES=100%`, `PERFEPP=5%/5%/0%`, `HeteroPolicy=2`, `PCIe ASPM=0`, `USB Selective Suspend=0`, `NVMe NOPPME=0`, and `NVMe APST/Idle=0`.
- **Real bottlenecks Stratum immediately diagnosed on `COHENPC` (`docs/cohenpc-fingerprint.json`):**
  1. `DIAG_REBAR_OFF`: RTX 4060 Ti largest BAR range is 32 MiB (no >256 MiB Large Memory Range), despite AMI Aptio V Z790 Dark Hero support.
  2. `DIAG_USB_HIGH_POLL_CONTENTION`: Razer Viper V3 Pro, MonsGeek Keyboard, and Xbox 360 Controller all share the Z790 PCH chipset xHCI controller (`PCI\VEN_8086&DEV_7A60`) while a second Maple Ridge xHCI controller (`PCI\VEN_8086&DEV_1138`) sits unused for mouse input.
  3. Intel I226-V runs with Interrupt Moderation `Disabled` (`ITR=0`) and unconfirmed RSS (`Get-NetAdapterRss` returned empty).
  4. `Avallon's Power Plan` raises `PERFCHECK` to `5,000 ms` and disables C-states (`IDLEDISABLE=1`) on a 24-core/32-thread hybrid i9-13900K.
- **Stratum standalone Windows binary REA audit (`stratum.exe`, 1.6 MB):**
  - Hardening (`ev_2b6a99ba...`): `dynamic_base=enabled`, `high_entropy_va=enabled`, `nx_compat=enabled`.
  - Imports (`ev_ff230e67...`, imphash `5abb8374c054c76df49d5eeb44b59c05`): natively links `GetSystemCpuSetInformation` in `kernel32.dll` with zero Electron/WebView2/GUI bloat.

