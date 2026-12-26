# Makes a custom Windows from Microsoft's own ISO: a new installer, or a second Windows on this PC
# that starts from a virtual disk. Stratum runs this. Every step that can fail stops the work, and
# nothing outside the work folder and the finished files is changed until the last step.
param(
  [Parameter(Mandatory)][ValidateSet('iso', 'second', 'reset', 'remove')][string]$Make,
  [Parameter(Mandatory)][string]$Work,
  [string]$Iso,
  [string]$Out,
  [string]$Edition,
  [string]$Stratum,
  [string]$Apps = '',
  [int]$SizeGB = 80,
  [switch]$Drivers,
  [switch]$Quiet,
  [switch]$Lean
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
function Say($text) { [Console]::Out.WriteLine($text); [Console]::Out.Flush() }
function Need($what) { if ($LASTEXITCODE -ne 0) { throw "$what failed (exit code $LASTEXITCODE)" } }
function NeedDism($what) { if ($LASTEXITCODE -ne 0 -and $LASTEXITCODE -ne 3010) { throw "$what failed (exit code $LASTEXITCODE)" } }

$homeDir = Split-Path $Work
$answers = Join-Path $Work 'autounattend.xml'
$choices = Join-Path $Work 'choices.txt'
$big = Join-Path $Work 'big'
$note = Join-Path $Work 'big.txt'
$record = Join-Path $homeDir 'second.json'
$toolsDir = Join-Path $homeDir 'tools'

# Makes a folder that only administrators and Windows can touch, wherever it is.
function Own($folder) {
  New-Item -ItemType Directory $folder | Out-Null
  icacls.exe $folder /inheritance:r /grant:r '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-18:(OI)(CI)F' | Out-Null
  Need "Protecting $folder"
}

# Clears the big working files, including those of a build that was cut off.
function Tidy {
  $folders = @($big)
  if (Test-Path $note) { $folders += Get-Content $note }
  foreach ($folder in $folders | Select-Object -Unique | Where-Object { $_ -and (Test-Path $_) }) {
    Get-WindowsImage -Mounted | Where-Object { $_.Path -like "$folder\*" } | ForEach-Object { Dismount-WindowsImage -Path $_.Path -Discard -ErrorAction SilentlyContinue | Out-Null }
    Remove-Item $folder -Recurse -Force -ErrorAction SilentlyContinue
  }
  Remove-Item $note -Force -ErrorAction SilentlyContinue
}

# Finds room for the big working files: next to Stratum if they fit, or else on the emptiest drive.
function Room($need) {
  Tidy
  $own = (Split-Path $Work -Qualifier).TrimEnd(':')
  $drives = @(Get-Volume | Where-Object { $_.DriveLetter -and $_.DriveType -eq 'Fixed' -and $_.FileSystem -eq 'NTFS' } | Sort-Object SizeRemaining -Descending)
  $pick = @($drives | Where-Object { $_.DriveLetter -eq $own -and $_.SizeRemaining -ge $need }) + $drives | Select-Object -First 1
  if ($pick.SizeRemaining -lt $need) {
    throw "This needs $([int]($need / 1GB)) GB free on one drive. $($pick.DriveLetter): has the most, with $([int]($pick.SizeRemaining / 1GB)) GB."
  }
  if ($pick.DriveLetter -ne $own) {
    # A name nobody can prepare in advance, because anyone can write to the root of a data drive.
    $script:big = "$($pick.DriveLetter):\Stratum work $([guid]::NewGuid().ToString('N'))"
    $script:big | Set-Content $note -Encoding Unicode
  }
  Own $script:big
}

function DiskPart($lines) {
  $script = Join-Path $Work 'diskpart.txt'
  # The disk tool can't read Unicode, and every path given to it is plain ASCII.
  $lines | Set-Content $script -Encoding ASCII
  $said = diskpart.exe /s $script
  $code = $LASTEXITCODE
  Remove-Item $script -Force
  if ($code -ne 0) { throw "Windows' disk tool failed: $(($said | Where-Object { $_.Trim() } | Select-Object -Last 1).Trim())" }
}

# Runs a block with the default account's registry open.
function DefaultAccount($root, [scriptblock]$body) {
  reg.exe load HKLM\StratumImage "$root\Users\Default\NTUSER.DAT" | Out-Null
  Need 'Opening the default account'
  try { & $body } finally {
    [GC]::Collect()
    reg.exe unload HKLM\StratumImage | Out-Null
    Need 'Closing the default account'
  }
}

# Puts the choices into a Windows that isn't running, whether it's an open image or a virtual disk.
function Customize($root) {
  $names = $Apps -split ',' | Where-Object { $_ }
  if ($names) {
    foreach ($app in Get-AppxProvisionedPackage -Path $root | Where-Object { $names -contains $_.DisplayName }) {
      Say "Removing $($app.DisplayName)"
      Remove-AppxProvisionedPackage -Path $root -PackageName $app.PackageName | Out-Null
    }
  }
  # Load NTUSER.DAT at most once even when both Quiet and Lean are selected.
  if ($Quiet -or $Lean) {
    DefaultAccount $root {
      if ($Quiet) {
        Say 'Turning off suggested apps for new accounts'
        $key = 'HKLM\StratumImage\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'
        foreach ($name in 'SilentInstalledAppsEnabled', 'PreInstalledAppsEnabled', 'OemPreInstalledAppsEnabled') {
          reg.exe add $key /v $name /t REG_DWORD /d 0 /f | Out-Null
          Need 'Changing the default account'
        }
      }
      if ($Lean) {
        Say 'Removing OneDrive setup'
        reg.exe query 'HKLM\StratumImage\Software\Microsoft\Windows\CurrentVersion\Run' /v OneDriveSetup | Out-Null
        if ($LASTEXITCODE -eq 0) {
          reg.exe delete 'HKLM\StratumImage\Software\Microsoft\Windows\CurrentVersion\Run' /v OneDriveSetup /f | Out-Null
          Need 'Removing OneDrive setup'
        }
      }
    }
  }
  if ($Lean) {
    # Batch all feature disables into a single DISM transaction instead of opening DISM per feature.
    $feats = @(Get-WindowsOptionalFeature -Path $root | Where-Object {
      $_.State -eq 'Enabled' -and $_.FeatureName -in 'Recall', 'WorkFolders-Client', 'Printing-XPSServices-Features', 'MicrosoftWindowsPowerShellV2Root'
    } | ForEach-Object FeatureName)
    if ($feats.Count -gt 0) {
      Say "Turning off $($feats -join ', ')"
      $fArgs = @('/English', "/Image:$root", '/Disable-Feature', '/NoRestart') + ($feats | ForEach-Object { "/FeatureName:$_" })
      & dism.exe @fArgs | Out-Null
      NeedDism 'Turning off optional features'
    }
    # Batch all capability removals into a single DISM transaction.
    $caps = @(Get-WindowsCapability -Path $root | Where-Object {
      $_.State -eq 'Installed' -and $_.Name -match '^(App\.StepsRecorder|Browser\.InternetExplorer|MathRecognizer|Media\.WindowsMediaPlayer|Microsoft\.Windows\.WordPad)~'
    } | ForEach-Object Name)
    if ($caps.Count -gt 0) {
      $short = $caps | ForEach-Object { ($_ -split '~')[0] }
      Say "Removing $($short -join ', ')"
      $cArgs = @('/English', "/Image:$root", '/Remove-Capability') + ($caps | ForEach-Object { "/CapabilityName:$_" })
      & dism.exe @cArgs | Out-Null
      NeedDism 'Removing capabilities'
    }
    Say 'Cleaning up old Windows files'
    dism.exe /English "/Image:$root" /Cleanup-Image /StartComponentCleanup /ResetBase | Out-Null
    NeedDism 'Cleaning up old Windows files'
  }
  if ($Drivers) {
    Say "Adding this PC's drivers"
    $own = Join-Path $big 'drivers'
    New-Item -ItemType Directory -Force $own | Out-Null
    Export-WindowsDriver -Online -Destination $own | Out-Null
    if (Get-ChildItem $own -Recurse -Filter *.inf) { Add-WindowsDriver -Path $root -Driver $own -Recurse | Out-Null }
  }
  Say 'Adding Stratum'
  $home_ = Join-Path $root 'Program Files\Stratum'
  New-Item -ItemType Directory -Force $home_ | Out-Null
  Copy-Item $Stratum (Join-Path $home_ 'stratum.exe')
  Copy-Item $choices (Join-Path $home_ 'choices.txt')
}

function Architecture($wim, $index) {
  if ((Get-WindowsImage -ImagePath $wim -Index $index).Architecture -eq 12) { 'arm64' } else { 'amd64' }
}

# Opens the ISO, finds the edition and hands both to the block.
function FromIso([scriptblock]$body) {
  $disk = Mount-DiskImage -ImagePath $Iso -Access ReadOnly -PassThru
  try {
    $from = "$(($disk | Get-Volume).DriveLetter):"
    if (-not (Test-Path "$from\sources")) { throw 'That file is not a Windows installer.' }
    $source = @("$from\sources\install.wim", "$from\sources\install.esd") | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $source) { throw 'That ISO has no Windows image in it.' }
    $all = @(Get-WindowsImage -ImagePath $source)
    $pick = $all | Where-Object ImageName -eq $Edition | Select-Object -First 1
    if (-not $pick -and $all.Count -eq 1) { $pick = $all[0] }
    if (-not $pick) { throw "That ISO doesn't have $Edition. It has: $($all.ImageName -join ', ')." }
    & $body $from $source $pick
  } finally {
    Dismount-DiskImage -ImagePath $Iso | Out-Null
  }
}

function Oscdimg {
  $want = '2000160B2C5044691B2F9A0AC308E5207F273D4880A572457AF16D05886BA861'
  New-Item -ItemType Directory -Force $toolsDir | Out-Null
  $tool = Join-Path $toolsDir 'oscdimg.exe'
  if ((Test-Path $tool) -and (Get-FileHash $tool -Algorithm SHA256).Hash -eq $want) {
    return $tool
  }
  # Microsoft doesn't sign this copy, so only this exact file may run.
  Say "Getting Microsoft's ISO tool"
  curl.exe -fsSL --proto '=https' -o $tool 'https://msdl.microsoft.com/download/symbols/oscdimg.exe/688CABB065000/oscdimg.exe'
  Need "Downloading Microsoft's ISO tool"
  if ((Get-FileHash $tool -Algorithm SHA256).Hash -ne $want) {
    Remove-Item $tool -Force -ErrorAction SilentlyContinue
    throw "The download of Microsoft's ISO tool was damaged. Try again."
  }
  $tool
}

function MakeIso {
  Room 25GB
  $files = Join-Path $big 'iso'
  $mount = Join-Path $big 'mount'
  $wim = Join-Path $files 'sources\install.wim'
  New-Item -ItemType Directory $files, $mount | Out-Null

  $tool = Oscdimg

  Say 'Copying Windows files'
  FromIso {
    param($from, $source, $pick)
    robocopy "$from\" $files /E /MT:16 /XF install.wim install.esd /R:1 /W:1 /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { throw 'Copying from the ISO failed.' }
    Say "Unpacking $($pick.ImageName)"
    Export-WindowsImage -SourceImagePath $source -SourceIndex $pick.ImageIndex -DestinationImagePath $wim -CheckIntegrity | Out-Null
  }
  $arch = Architecture $wim 1
  Get-ChildItem $files -Recurse -File | Where-Object IsReadOnly | ForEach-Object { $_.IsReadOnly = $false }

  Say 'Opening the Windows image'
  Mount-WindowsImage -ImagePath $wim -Index 1 -Path $mount | Out-Null
  $done = $false
  try { Customize $mount; $done = $true } finally {
    if ($done) { Say 'Saving the Windows image'; Dismount-WindowsImage -Path $mount -Save -CheckIntegrity | Out-Null }
    else { Dismount-WindowsImage -Path $mount -Discard | Out-Null }
  }
  (Get-Content $answers -Raw).Replace('amd64', $arch) | Set-Content (Join-Path $files 'autounattend.xml') -Encoding UTF8

  Say 'Writing the ISO'
  Push-Location $files
  try {
    # Relative paths, because this option can't hold a path with spaces.
    $boot = if (Test-Path 'boot\etfsboot.com') { '2#p0,e,bboot\etfsboot.com#pEF,e,befi\microsoft\boot\efisys.bin' }
            else { '1#pEF,e,befi\microsoft\boot\efisys.bin' }
    & $tool -m -o -u2 -udfver102 "-bootdata:$boot" . $Out | Out-Null
    Need 'Writing the ISO'
  } finally { Pop-Location }
}

# The drive for the virtual disks: the emptiest one Windows can start them from.
function PickDrive {
  $shell = New-Object -ComObject Shell.Application
  $all = @(Get-Volume | Where-Object { $_.DriveLetter -and $_.DriveType -eq 'Fixed' -and $_.FileSystem -eq 'NTFS' })
  $open = @($all | Where-Object {
    $shell.NameSpace("$($_.DriveLetter):").Self.ExtendedProperty('System.Volume.BitLockerProtection') -notin 1, 3, 5, 6
  })
  if (-not $open) { throw "Windows can't start a virtual disk from a drive encrypted with BitLocker, and every drive here is." }
  $best = $open | Sort-Object SizeRemaining -Descending | Select-Object -First 1
  # The disk grows as it fills, but Windows refuses to start it unless its full size would fit.
  if ($best.SizeRemaining -lt ($SizeGB + 20) * 1GB) {
    throw "A second Windows needs $($SizeGB + 20) GB free on a drive without BitLocker. $($best.DriveLetter): has the most, with $([int]($best.SizeRemaining / 1GB)) GB."
  }
  "$($best.DriveLetter):"
}

function Letter($vhd) {
  $disk = Get-DiskImage -ImagePath $vhd | Get-Disk
  $find = { $disk | Get-Partition | Where-Object GptType -eq '{ebd0a0a2-b9e5-4433-87c0-68b6b72699c7}' | Select-Object -First 1 }
  $part = & $find
  # Windows can be set not to give new disks a letter.
  if ($part -and -not $part.DriveLetter) { $part | Add-PartitionAccessPath -AssignDriveLetter; $part = & $find }
  $letter = $part.DriveLetter
  if (-not $letter) { throw 'Windows gave the virtual disk no drive letter.' }
  "${letter}:"
}

function Entries { @([regex]::Matches((bcdedit.exe /enum osloader /v | Out-String), '\{[0-9a-f-]{36}\}') | ForEach-Object Value | Select-Object -Unique) }

function Record { if (Test-Path $record) { Get-Content $record -Raw | ConvertFrom-Json } else { throw 'There is no second Windows on this PC.' } }

function Child($base, $child) {
  if (Test-Path $child) { Remove-Item $child -Force }
  DiskPart "create vdisk file=`"$child`" parent=`"$base`""
}

function MakeSecond {
  if (Test-Path $record) { throw 'There is already a second Windows. Remove it first.' }
  if ($env:firmware_type -ne 'UEFI') { throw 'A second Windows needs a PC that starts in UEFI mode.' }
  $drive = PickDrive
  $folder = "$drive\Stratum Windows"
  $base = "$folder\base.vhdx"
  $child = "$folder\windows.vhdx"
  if (Test-Path $folder) { throw "$folder already exists. Move or delete it first." }
  Room 5GB
  Own $folder
  $made = $null
  try {
    Say "Making a virtual disk on $drive"
    DiskPart "create vdisk file=`"$base`" maximum=$($SizeGB * 1024) type=expandable", 'attach vdisk', 'convert gpt',
      'create partition primary', 'format quick fs=ntfs label="Stratum Windows"', 'assign'
    $root = Letter $base
    FromIso {
      param($from, $source, $pick)
      Say "Unpacking $($pick.ImageName)"
      Expand-WindowsImage -ImagePath $source -Index $pick.ImageIndex -ApplyPath "$root\" | Out-Null
      $script:arch = Architecture $source $pick.ImageIndex
    }
    Customize "$root\"
    New-Item -ItemType Directory -Force "$root\Windows\Panther" | Out-Null
    (Get-Content $answers -Raw).Replace('amd64', $script:arch) | Set-Content "$root\Windows\Panther\unattend.xml" -Encoding UTF8
    DiskPart "select vdisk file=`"$base`"", 'detach vdisk'

    Say 'Keeping a clean copy to go back to'
    Child $base $child
    DiskPart "select vdisk file=`"$child`"", 'attach vdisk'
    $root = Letter $child
    Say 'Adding it to the start menu for choosing a Windows'
    $before = Entries
    bcdboot.exe "$root\Windows" /d /addlast | Out-Null
    Need 'Adding the start entry'
    $made = @(Entries | Where-Object { $before -notcontains $_ })[0]
    if (-not $made) { throw 'Windows added no start entry.' }
    bcdedit.exe /set $made description 'Stratum Windows' | Out-Null
    Need 'Naming the start entry'
    DiskPart "select vdisk file=`"$child`"", 'detach vdisk'
    @{ entry = $made; folder = $folder; base = $base; child = $child; gb = $SizeGB } | ConvertTo-Json | Set-Content $record -Encoding ASCII
  } catch {
    $why = $_
    if ($made) { bcdedit.exe /delete $made | Out-Null }
    foreach ($vhd in $child, $base) { if (Test-Path $vhd) { Dismount-DiskImage -ImagePath $vhd -ErrorAction SilentlyContinue | Out-Null } }
    Remove-Item $folder -Recurse -Force -ErrorAction SilentlyContinue
    throw $why
  }
}

function ResetSecond {
  $r = Record
  Say 'Going back to the clean copy'
  Child $r.base $r.child
}

function RemoveSecond {
  $r = Record
  if ((Entries) -contains $r.entry) {
    Say 'Removing the start entry'
    bcdedit.exe /delete $r.entry | Out-Null
    Need 'Removing the start entry'
  }
  Say 'Deleting its files'
  Remove-Item $r.child, $r.base -Force -ErrorAction SilentlyContinue
  if ((Test-Path $r.child) -or (Test-Path $r.base)) { throw "Its files are in use. Restart into your main Windows, then try again." }
  if (-not (Get-ChildItem $r.folder -Force -ErrorAction SilentlyContinue)) { Remove-Item $r.folder -Force -ErrorAction SilentlyContinue }
  Remove-Item $record -Force
}

try {
  switch ($Make) {
    'iso' { MakeIso }
    'second' { MakeSecond }
    'reset' { ResetSecond }
    'remove' { RemoveSecond }
  }
} catch {
  Say "FAILED $($_.Exception.Message)"
  exit 1
} finally {
  Tidy
  Remove-Item $answers, $choices -Force -ErrorAction SilentlyContinue
}
