<#
.SYNOPSIS
  Stratum Windows 11 Installer (SHA-256 verified, zero-admin user install).
.DESCRIPTION
  Downloads the latest official Stratum x86_64 Windows release from GitHub,
  verifies the ZIP archive against SHA256SUMS.txt, extracts stratum.exe and
  stratum-gui.exe into $InstallDir, and optionally adds it to user PATH.
.EXAMPLE
  irm https://stratum-os.pages.dev/install.ps1 | iex
#>
param(
  [string]$Version = "v0.1.1",
  [string]$InstallDir = "$env:LOCALAPPDATA\Stratum\bin",
  [switch]$NoPathModify
)

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Repo = "cococool13/stratum"
$VerNum = $Version.TrimStart("v")
$ArchiveName = "stratum-$VerNum-x86_64-pc-windows-msvc.zip"
$BaseUrl = "https://github.com/$Repo/releases/download/$Version"
$ArchiveUrl = "$BaseUrl/$ArchiveName"
$SumsUrl = "$BaseUrl/SHA256SUMS.txt"

$TmpDir = Join-Path $env:TEMP ("stratum-install-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

try {
  $ZipPath = Join-Path $TmpDir $ArchiveName
  $SumsPath = Join-Path $TmpDir "SHA256SUMS.txt"

  Write-Host "[Stratum] Downloading $ArchiveName ($Version)..."
  Invoke-WebRequest -UseBasicParsing -Uri $ArchiveUrl -OutFile $ZipPath
  Invoke-WebRequest -UseBasicParsing -Uri $SumsUrl -OutFile $SumsPath

  $ExpectedLine = Get-Content $SumsPath | Where-Object { $_ -match [regex]::Escape($ArchiveName) } | Select-Object -First 1
  if (-not $ExpectedLine) {
    throw "Archive $ArchiveName not listed in SHA256SUMS.txt"
  }
  $ExpectedHash = ($ExpectedLine.Trim() -split "\s+")[0].ToLowerInvariant()
  $ActualHash = (Get-FileHash -Algorithm SHA256 -Path $ZipPath).Hash.ToLowerInvariant()
  if ($ActualHash -ne $ExpectedHash) {
    throw "SHA-256 mismatch! Expected $ExpectedHash, got $ActualHash"
  }
  Write-Host "[Stratum] SHA-256 verified: $ActualHash"

  New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
  Expand-Archive -Path $ZipPath -DestinationPath $InstallDir -Force

  if (-not $NoPathModify) {
    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $Parts = @()
    if ($UserPath) { $Parts = $UserPath -split ";" | Where-Object { $_ } }
    if ($Parts -notcontains $InstallDir) {
      $NewPath = ($Parts + $InstallDir) -join ";"
      [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
      Write-Host "[Stratum] Added $InstallDir to user PATH (open a new terminal to use 'stratum' globally)."
    }
  }

  $ExePath = Join-Path $InstallDir "stratum.exe"
  $GuiPath = Join-Path $InstallDir "stratum-gui.exe"
  Write-Host "[Stratum] Installed:"
  Write-Host "  CLI + TUI : $ExePath"
  Write-Host "  Native GUI: $GuiPath"
  & $ExePath --version
  Write-Host "[Stratum] Try: stratum plan --path new --max-tier 2   |   stratum watch   |   stratum-gui"
} finally {
  Remove-Item -Recurse -Force $TmpDir -ErrorAction SilentlyContinue
}
