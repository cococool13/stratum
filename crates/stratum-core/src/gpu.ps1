# Installs only the graphics driver out of a maker's full package, the way Windows Update would,
# and can go back to the driver that was there before. Stratum runs this.
param(
  [Parameter(Mandatory)][ValidateSet('find', 'install', 'undo')][string]$Do,
  [Parameter(Mandatory)][string]$Work,
  [string]$Package,
  [string]$Device,
  [switch]$Extras
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
function Say($text) { [Console]::Out.WriteLine($text); [Console]::Out.Flush() }

$makers = @{
  'VEN_10DE' = @{ id = 'VEN_10DE'; name = 'NVIDIA'; signer = 'O=NVIDIA Corporation'; file = '^\d{3}\.\d{2}-(desktop|notebook)-.*\.exe$'; inside = 'Display.Driver', 'HDAudio' }
  'VEN_1002' = @{ id = 'VEN_1002'; name = 'AMD'; signer = 'O="?Advanced Micro Devices'; file = 'whql-amd-software.*\.exe$|amd-software-adrenalin.*\.exe$'; inside = 'Packages/Drivers/Display', 'Packages/Drivers/HDAudio' }
}
$record = Join-Path (Split-Path $Work) 'gpu.json'
$files = Join-Path $Work 'driver'

function Maker {
  $key = $makers.Keys | Where-Object { $Device -like "*$_*" } | Select-Object -First 1
  if (-not $key) { throw 'This works with NVIDIA and AMD graphics cards.' }
  $makers[$key]
}
function Prop($id, $name) { (Get-PnpDeviceProperty -InstanceId $id -KeyName $name -ErrorAction SilentlyContinue).Data }
function Now { @{ inf = [string](Prop $Device 'DEVPKEY_Device_DriverInfPath'); version = [string](Prop $Device 'DEVPKEY_Device_DriverVersion') } }

function Find {
  $m = Maker
  $folder = (New-Object -ComObject Shell.Application).NameSpace('shell:Downloads').Self.Path
  $new = Get-ChildItem -LiteralPath $folder -File | Where-Object Name -match $m.file | Sort-Object LastWriteTime -Descending | Select-Object -First 1
  # The maker's registered add-ons, except the driver itself and the parts it needs.
  $extras = @(ExtraPackages | ForEach-Object { $_.DisplayName })
  Say "RESULT $(ConvertTo-Json -Compress @{ package = [string]$new.FullName; extras = $extras; undo = (Test-Path $record) })"
}

function ExtraPackages {
  Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue |
    Where-Object { $_.PSChildName -match '_(Display\.NvApp|Display\.GFExperience|Display\.Update|NvTelemetry\w*|FrameViewSdk|ShadowPlay)$' -and $_.DisplayName }
}

function Unpack($m) {
  Say "Checking that $($m.name) made this file"
  $signed = Get-AuthenticodeSignature -LiteralPath $Package
  if ($signed.Status -ne 'Valid' -or $signed.SignerCertificate.Subject -notmatch $m.signer) {
    throw "$(Split-Path $Package -Leaf) isn't signed by $($m.name), or the download is damaged."
  }
  $size = (Get-Item -LiteralPath $Package).Length
  $free = (Get-PSDrive -Name (Split-Path $Work -Qualifier).TrimEnd(':')).Free
  if ($free -lt $size * 5) { throw "This needs $([int][math]::Ceiling($size * 5 / 1GB)) GB free on $(Split-Path $Work -Qualifier)." }

  Say 'Unpacking only the driver'
  Remove-Item $files -Recurse -Force -ErrorAction SilentlyContinue
  New-Item -ItemType Directory -Force $files | Out-Null
  # Scan in 64 KB windows for the 7-Zip header (typically in the first 512 KB) instead of decoding 16 MB into UTF-16.
  $archive = Join-Path $Work 'driver.7z'
  $from = [IO.File]::OpenRead($Package)
  try {
    $enc = [Text.Encoding]::GetEncoding(28591)
    $magic = "7z$([char]0xBC)$([char]0xAF)'$([char]0x1C)$([char]0)"
    $buf = [byte[]]::new(65536)
    $at = -1L
    $offset = 0L
    while ($offset -lt 16MB) {
      $read = $from.Read($buf, 0, $buf.Length)
      if ($read -le 0) { break }
      $pos = $enc.GetString($buf, 0, $read).IndexOf($magic, [StringComparison]::Ordinal)
      if ($pos -ge 0) { $at = $offset + $pos; break }
      if ($read -lt $buf.Length) { break }
      $offset += $read - 8
      [void]$from.Seek($offset, 'Begin')
    }
    if ($at -lt 0) { throw "Stratum doesn't know this kind of package." }
    [void]$from.Seek($at, 'Begin')
    $to = [IO.File]::Create($archive)
    try { $from.CopyTo($to, 4MB) } finally { $to.Dispose() }
  } finally { $from.Dispose() }
  $all = @(& "$env:SystemRoot\System32\tar.exe" -tf $archive)
  $want = @($m.inside | Where-Object { $part = $_; $all | Where-Object { $_ -eq $part -or $_.StartsWith("$part/") } | Select-Object -First 1 })
  if (-not $want) { throw 'There is no graphics driver in this package.' }
  & "$env:SystemRoot\System32\tar.exe" -xf $archive -C $files @want | Out-Null
  if ($LASTEXITCODE -ne 0) { throw 'Unpacking the driver failed.' }
  Remove-Item $archive -Force
}

# Read each .inf once instead of re-reading every .inf per hardware ID.
function Pick($id) {
  $infs = @(Get-ChildItem $files -Recurse -Filter *.inf | ForEach-Object { @{ path = $_.FullName; text = [IO.File]::ReadAllText($_.FullName) } })
  foreach ($hardware in Prop $id 'DEVPKEY_Device_HardwareIds') {
    $exact = [regex]::Escape($hardware) + '(?![&\w])'
    $hit = $infs | Where-Object { $_.text -imatch $exact } | Select-Object -First 1
    if ($hit) { return $hit.path }
  }
}

function Add($inf) {
  $said = pnputil.exe /add-driver $inf /install
  # 3010 asks for a restart, and 259 means Windows already has something as good.
  if ($LASTEXITCODE -notin 0, 259, 3010) { throw "Windows refused the driver: $(($said | Where-Object { $_ })[-1])" }
  $LASTEXITCODE -eq 3010
}

function Install {
  $m = Maker
  $before = Now
  Unpack $m
  $inf = Pick $Device
  if (-not $inf) { throw 'This package has no driver for your graphics card.' }
  Say 'Installing the driver. The screen goes black for a moment'
  $restart = Add $inf
  $after = Now
  # The card's sound output, for a TV or a monitor with speakers.
  $sound = Get-PnpDevice -Class MEDIA -PresentOnly -ErrorAction SilentlyContinue | Where-Object InstanceId -like "HDAUDIO\*$($m.id)*" | Select-Object -First 1
  if ($sound -and ($audio = Pick $sound.InstanceId)) { Say 'Installing sound over HDMI'; $restart = (Add $audio) -or $restart }
  if ($after.inf -ne $before.inf) {
    @{ device = $Device; new = $after; old = $before } | ConvertTo-Json | Set-Content $record -Encoding ASCII
  }
  $gone = @()
  if ($Extras) {
    foreach ($app in ExtraPackages) {
      # Only the maker's own uninstaller, exactly as it registered itself.
      if ($app.UninstallString -match '^"?([^"]*RunDll32\.EXE)"?\s+"?([^",]*\\NVI2\.DLL)"?,(UninstallPackage \S+)$') {
        Say "Removing $($app.DisplayName)"
        $run = Start-Process $Matches[1] "`"$($Matches[2])`",$($Matches[3]) -silent -n" -Wait -PassThru
        if ($run.ExitCode -in 0, 1) { $gone += $app.DisplayName }
      }
    }
  }
  Say 'Clearing old shader caches'
  Remove-Item "$env:LOCALAPPDATA\D3DSCache\*", "$env:LOCALAPPDATA\NVIDIA\DXCache\*", "$env:LOCALAPPDATA\NVIDIA\GLCache\*",
    "$env:LOCALAPPDATA\AMD\DxCache\*", "$env:LOCALAPPDATA\AMD\DxcCache\*", "$env:LOCALAPPDATA\AMD\GLCache\*" -Recurse -Force -ErrorAction SilentlyContinue
  Say "RESULT $(ConvertTo-Json -Compress @{ old = $before.version; new = $after.version; restart = $restart; removed = $gone })"
}

function Undo {
  if (-not (Test-Path $record)) { throw 'There is no earlier driver to go back to.' }
  $r = Get-Content $record -Raw | ConvertFrom-Json
  $script:Device = $r.device
  Say "Going back to $($r.old.version). The screen goes black for a moment"
  pnputil.exe /delete-driver $r.new.inf /uninstall /force | Out-Null
  $code = $LASTEXITCODE
  pnputil.exe /scan-devices | Out-Null
  $now = Now
  if ($now.inf -eq $r.new.inf) { throw "Windows kept the new driver (exit code $code)." }
  Remove-Item $record -Force
  Say "RESULT $(ConvertTo-Json -Compress @{ old = $r.new.version; new = $now.version; restart = $code -eq 3010; removed = @() })"
}

try { switch ($Do) { 'find' { Find } 'install' { Install } 'undo' { Undo } } } catch {
  Say "FAILED $($_.Exception.Message)"
  exit 1
} finally {
  Remove-Item $files, (Join-Path $Work 'driver.7z') -Recurse -Force -ErrorAction SilentlyContinue
}
