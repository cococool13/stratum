# Builds a Windows installer from Microsoft's own ISO. Stratum runs this; every step that can fail
# stops the build, and nothing outside the work folder and the finished ISO is changed.
param(
  [Parameter(Mandatory)][string]$Iso,
  [Parameter(Mandatory)][string]$Out,
  [Parameter(Mandatory)][string]$Edition,
  [Parameter(Mandatory)][string]$Work,
  [Parameter(Mandatory)][string]$Stratum,
  [string]$Apps = '',
  [switch]$Drivers,
  [switch]$Quiet
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
function Say($text) { [Console]::Out.WriteLine($text); [Console]::Out.Flush() }
function Need($what) { if ($LASTEXITCODE -ne 0) { throw "$what failed (exit code $LASTEXITCODE)" } }

$answers = Join-Path $Work 'autounattend.xml'
$files = Join-Path $Work 'iso'
$mount = Join-Path $Work 'mount'
$wim = Join-Path $files 'sources\install.wim'
$free = (Get-PSDrive -Name (Split-Path $Work -Qualifier).TrimEnd(':')).Free
if ($free -lt 25GB) { throw "Building needs 25 GB free on $(Split-Path $Work -Qualifier). There is $([int]($free / 1GB)) GB." }

# A build that was cut off can leave its image mounted.
Get-WindowsImage -Mounted | Where-Object Path -eq $mount | ForEach-Object { Dismount-WindowsImage -Path $mount -Discard | Out-Null }
Remove-Item $files, $mount -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $files, $mount | Out-Null

try {
  Say 'Copying Windows files'
  $disk = Mount-DiskImage -ImagePath $Iso -Access ReadOnly -PassThru
  try {
    $from = "$(($disk | Get-Volume).DriveLetter):"
    if (-not (Test-Path "$from\sources")) { throw 'That file is not a Windows installer.' }
    robocopy "$from\" $files /E /XF install.wim install.esd /R:1 /W:1 /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { throw 'Copying from the ISO failed.' }
    $source = @("$from\sources\install.wim", "$from\sources\install.esd") | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $source) { throw 'That ISO has no Windows image in it.' }
    $all = @(Get-WindowsImage -ImagePath $source)
    $pick = $all | Where-Object ImageName -eq $Edition | Select-Object -First 1
    if (-not $pick) { throw "That ISO doesn't have $Edition. It has: $($all.ImageName -join ', ')." }
    Say "Unpacking $Edition"
    Export-WindowsImage -SourceImagePath $source -SourceIndex $pick.ImageIndex -DestinationImagePath $wim -CheckIntegrity | Out-Null
  } finally {
    Dismount-DiskImage -ImagePath $Iso | Out-Null
  }
  $arch = if ((Get-WindowsImage -ImagePath $wim -Index 1).Architecture -eq 12) { 'arm64' } else { 'amd64' }
  Get-ChildItem $files -Recurse -File | Where-Object IsReadOnly | ForEach-Object { $_.IsReadOnly = $false }

  Say 'Opening the Windows image'
  Mount-WindowsImage -ImagePath $wim -Index 1 -Path $mount | Out-Null
  $done = $false
  try {
    $names = $Apps -split ',' | Where-Object { $_ }
    foreach ($app in Get-AppxProvisionedPackage -Path $mount | Where-Object { $names -contains $_.DisplayName }) {
      Say "Removing $($app.DisplayName)"
      Remove-AppxProvisionedPackage -Path $mount -PackageName $app.PackageName | Out-Null
    }
    if ($Quiet) {
      # New accounts start from this file, so suggested apps never get the chance to install.
      Say 'Turning off suggested apps for new accounts'
      reg.exe load HKLM\StratumImage "$mount\Users\Default\NTUSER.DAT" | Out-Null
      Need 'Opening the default account'
      try {
        $key = 'HKLM\StratumImage\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'
        foreach ($name in 'SilentInstalledAppsEnabled', 'PreInstalledAppsEnabled', 'OemPreInstalledAppsEnabled') {
          reg.exe add $key /v $name /t REG_DWORD /d 0 /f | Out-Null
          Need 'Changing the default account'
        }
      } finally {
        reg.exe unload HKLM\StratumImage | Out-Null
        Need 'Closing the default account'
      }
    }
    if ($Drivers) {
      Say "Adding this PC's drivers"
      $own = Join-Path $Work 'drivers'
      New-Item -ItemType Directory -Force $own | Out-Null
      Export-WindowsDriver -Online -Destination $own | Out-Null
      Add-WindowsDriver -Path $mount -Driver $own -Recurse | Out-Null
    }
    Say 'Adding Stratum'
    $home_ = Join-Path $mount 'Program Files\Stratum'
    New-Item -ItemType Directory -Force $home_ | Out-Null
    Copy-Item $Stratum (Join-Path $home_ 'stratum.exe')
    $done = $true
  } finally {
    if ($done) { Say 'Saving the Windows image'; Dismount-WindowsImage -Path $mount -Save -CheckIntegrity | Out-Null }
    else { Dismount-WindowsImage -Path $mount -Discard | Out-Null }
  }
  (Get-Content $answers -Raw).Replace('amd64', $arch) | Set-Content (Join-Path $files 'autounattend.xml') -Encoding UTF8

  Say 'Finding the ISO tool'
  $places = @(
    "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\Microsoft.OSCDIMG*\oscdimg.exe",
    "$env:ProgramFiles\WinGet\Packages\Microsoft.OSCDIMG*\oscdimg.exe",
    "${env:ProgramFiles(x86)}\Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\*\Oscdimg\oscdimg.exe"
  )
  $tool = Get-Item $places -ErrorAction SilentlyContinue | Select-Object -First 1
  if (-not $tool) {
    winget install --id Microsoft.OSCDIMG --exact --source winget --accept-source-agreements --accept-package-agreements --disable-interactivity | Out-Null
    $tool = Get-Item $places -ErrorAction SilentlyContinue | Select-Object -First 1
  }
  if (-not $tool) { throw "Microsoft's ISO tool isn't installed. Run: winget install Microsoft.OSCDIMG" }
  $signed = Get-AuthenticodeSignature $tool.FullName
  if ($signed.Status -ne 'Valid' -or $signed.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') {
    throw "$($tool.FullName) isn't signed by Microsoft."
  }

  Say 'Writing the ISO'
  Push-Location $files
  try {
    # Relative paths, because this option can't hold a path with spaces.
    $boot = if (Test-Path 'boot\etfsboot.com') { '2#p0,e,bboot\etfsboot.com#pEF,e,befi\microsoft\boot\efisys.bin' }
            else { '1#pEF,e,befi\microsoft\boot\efisys.bin' }
    & $tool.FullName -m -o -u2 -udfver102 "-bootdata:$boot" . $Out 2>&1 | Out-Null
    Need 'Writing the ISO'
  } finally { Pop-Location }
  Say "Done: $Out"
} catch {
  Say "FAILED $($_.Exception.Message)"
  exit 1
} finally {
  Remove-Item $files, $mount, (Join-Path $Work 'drivers') -Recurse -Force -ErrorAction SilentlyContinue
}
