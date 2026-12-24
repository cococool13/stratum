$ErrorActionPreference = 'SilentlyContinue'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$system = Get-CimInstance Win32_ComputerSystem
$windows = Get-CimInstance Win32_OperatingSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$memory = @(Get-CimInstance Win32_PhysicalMemory)
$board = Get-CimInstance Win32_BaseBoard
$bios = Get-CimInstance Win32_BIOS
$me = "$env:USERDOMAIN\$env:USERNAME"

function Device($d) { @{ name = [string]$d.Name; path = [string]$d.PNPDeviceID; driver = [string]$d.DriverVersion } }

# A mouse hangs off hubs, and the hubs off one controller on the PCI bus.
$mouse = @(foreach ($m in Get-PnpDevice -Class Mouse -PresentOnly) {
  $id = $m.InstanceId
  for ($i = 0; $i -lt 12 -and $id -and $id -notlike 'PCI\*'; $i++) {
    $id = (Get-PnpDeviceProperty -InstanceId $id -KeyName DEVPKEY_Device_Parent).Data
  }
  if ($id -like 'PCI\*') { $id }
}) | Select-Object -Unique

$rebar = $null
$smi = "$env:SystemRoot\System32\nvidia-smi.exe"
if (Test-Path $smi) {
  if ((& $smi -q -d MEMORY | Out-String) -match 'BAR1 Memory Usage[\s\S]*?Total\s*:\s*(\d+)\s*MiB') {
    $rebar = [int]$Matches[1] -gt 256
  }
}

# Only folders that hold installed games, never a whole drive.
$steam = (Get-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Valve\Steam').InstallPath
$games = @(
  if ($steam) {
    [regex]::Matches((Get-Content "$steam\steamapps\libraryfolders.vdf" -Raw), '"path"\s+"([^"]+)"') |
      ForEach-Object { Join-Path $_.Groups[1].Value.Replace('\\', '\') 'steamapps\common' }
  }
  Get-ChildItem "$env:ProgramData\Epic\EpicGamesLauncher\Data\Manifests\*.item" |
    ForEach-Object { (Get-Content $_ -Raw | ConvertFrom-Json).InstallLocation }
  "$env:SystemDrive\Riot Games"
) | Where-Object { $_ -and $_.Length -gt 3 -and (Test-Path -LiteralPath $_ -PathType Container) } | Select-Object -Unique

$locked = (New-Object -ComObject Shell.Application).NameSpace($env:SystemDrive).Self.ExtendedProperty('System.Volume.BitLockerProtection')

$services = @{ vanguard = 'vgk'; faceit = 'FACEIT'; javelin = 'EAAntiCheatService'; ricochet = 'atvi-randgrid_sr' }

ConvertTo-Json -Depth 5 -Compress ([ordered]@{
  windows = ([string]$windows.Caption) -replace '^Microsoft ', ''
  build = [int]$windows.BuildNumber
  cpu = (([string]$cpu.Name) -replace '\((R|TM)\)', '' -replace '\s+', ' ').Trim()
  laptop = $system.PCSystemType -eq 2 -or $null -ne (Get-CimInstance Win32_Battery)
  admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
  running_as = if ($system.UserName -and $system.UserName -ne $me) { $env:USERNAME } else { $null }
  gpus = @(Get-CimInstance Win32_VideoController | Where-Object PNPDeviceID -like 'PCI\*' | ForEach-Object { Device $_ })
  ethernet = @(Get-NetAdapter -Physical | Where-Object { $_.MediaType -eq '802.3' -and $_.PnPDeviceID -like 'PCI\*' } | ForEach-Object { @{ name = [string]$_.InterfaceDescription; path = [string]$_.PnPDeviceID } })
  storage = @(Get-CimInstance Win32_SCSIController | Where-Object { $_.PNPDeviceID -like 'PCI\*' -and $_.Service -eq 'stornvme' } | ForEach-Object { @{ name = [string]$_.Name; path = [string]$_.PNPDeviceID } })
  mouse_usb = @($mouse)
  memory = @{
    gb = [int][math]::Round(($memory | Measure-Object Capacity -Sum).Sum / 1GB)
    sticks = $memory.Count
    speed = [int]($memory | Measure-Object ConfiguredClockSpeed -Minimum).Minimum
    rated = [int]($memory | Measure-Object Speed -Minimum).Minimum
  }
  board = @{ maker = [string]$board.Manufacturer; model = [string]$board.Product; bios_maker = [string]$bios.Manufacturer; bios = [string]$bios.SMBIOSBIOSVersion }
  game_folders = @($games)
  rebar = $rebar
  bitlocker = $locked -in 1, 3, 5
  tamper_protection = [bool](Get-MpComputerStatus).IsTamperProtected
  secure_boot = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\SecureBoot\State').UEFISecureBootEnabled -eq 1
  game_bar = $null -ne (Get-AppxPackage Microsoft.XboxGamingOverlay)
  vcache_driver = $null -ne (Get-Service amd3dvcacheSvc)
  anti_cheats = @($services.Keys | Where-Object { Get-Service $services[$_] })
})
