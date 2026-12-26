param(
    [switch]$Rebuild,
    [switch]$NoRelaunch,
    [switch]$LaunchUi
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$installDir = Join-Path $env:LOCALAPPDATA "Programs\Clippy"
$releaseDir = Join-Path $repoRoot "target\release"
$iconSrc = Join-Path $repoRoot "apps\ui\src-tauri\icons\icon.ico"
$version = "0.1.15"
$cargoToml = Get-Content (Join-Path $repoRoot "Cargo.toml") -Raw -ErrorAction SilentlyContinue
if ($cargoToml -match 'version\s*=\s*"([^"]+)"') {
    $version = $Matches[1]
}

if ($Rebuild) {
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    Push-Location (Join-Path $repoRoot "apps\ui")
    bun run build | Out-Null
    if ($LASTEXITCODE -ne 0) { Pop-Location; throw "UI build failed" }
    Pop-Location

    Push-Location $repoRoot
    cargo build --release -p clippy-daemon
    if ($LASTEXITCODE -ne 0) { Pop-Location; throw "clippy-background release build failed" }
    cargo build --release -p clippy-ui --features custom-protocol
    if ($LASTEXITCODE -ne 0) { Pop-Location; throw "clippy-ui release build failed" }
    Pop-Location
}

$uiSrc = Join-Path $releaseDir "clippy-ui.exe"
$bgSrc = Join-Path $releaseDir "clippy-background.exe"
if (-not (Test-Path $uiSrc) -or -not (Test-Path $bgSrc)) {
    throw "Release binaries not found in $releaseDir. Run with -Rebuild first."
}

$uiWasRunning = $null -ne (Get-Process -Name "clippy-ui" -ErrorAction SilentlyContinue)

# Gracefully stop running Clippy processes (with IPC auth token) and wait until file locks release
try {
    $tokFile = Join-Path $env:APPDATA "Clippy\Clippy\data\ipc.token"
    $headers = @{}
    if (Test-Path $tokFile) {
        $tok = (Get-Content $tokFile -Raw).Trim()
        if ($tok.Length -ge 32) { $headers["X-Clippy-Token"] = $tok }
    }
    Invoke-RestMethod -Uri "http://127.0.0.1:47821/command" -Method Post -Headers $headers -Body '{"type":"shutdown"}' -ContentType "application/json" -TimeoutSec 2 | Out-Null
} catch {}

for ($i = 0; $i -lt 15; $i++) {
    $running = Get-Process -Name "clippy-ui","clippy-background","clippy-daemon" -ErrorAction SilentlyContinue
    if (-not $running) { break }
    if ($i -ge 3) {
        $running | Stop-Process -Force -ErrorAction SilentlyContinue
    }
    Start-Sleep -Milliseconds 200
}
Start-Sleep -Milliseconds 250

# Copy standalone binaries + icon into %LOCALAPPDATA%\Programs\Clippy
New-Item -ItemType Directory -Force -Path $installDir | Out-Null
Copy-Item $uiSrc (Join-Path $installDir "clippy-ui.exe") -Force
Copy-Item $bgSrc (Join-Path $installDir "clippy-background.exe") -Force
if (Test-Path $iconSrc) {
    Copy-Item $iconSrc (Join-Path $installDir "icon.ico") -Force
}
$ffCmd = Get-Command ffmpeg -ErrorAction SilentlyContinue
$ffDst = Join-Path $installDir "ffmpeg.exe"
if ($ffCmd -and (Test-Path $ffCmd.Source)) {
    if (-not (Test-Path $ffDst) -or (Get-Item $ffDst).Length -ne (Get-Item $ffCmd.Source).Length) {
        Copy-Item $ffCmd.Source $ffDst -Force
    }
}

# Remove old clippy-daemon.exe binary if upgrading from an earlier build
$legacyDaemon = Join-Path $installDir "clippy-daemon.exe"
if (Test-Path $legacyDaemon) {
    Remove-Item $legacyDaemon -Force -ErrorAction SilentlyContinue
}

$installedUi = Join-Path $installDir "clippy-ui.exe"
$installedBg = Join-Path $installDir "clippy-background.exe"
$installedIcon = Join-Path $installDir "icon.ico"

# Create/refresh Desktop & Start Menu shortcuts (no elevation needed)
$wsh = New-Object -ComObject WScript.Shell
$shortcutTargets = @(
    (Join-Path ([Environment]::GetFolderPath("Desktop")) "Clippy.lnk"),
    (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Clippy.lnk")
)
foreach ($lnk in $shortcutTargets) {
    $s = $wsh.CreateShortcut($lnk)
    $s.TargetPath = $installedUi
    $s.WorkingDirectory = $installDir
    if (Test-Path $installedIcon) {
        $s.IconLocation = $installedIcon
    }
    $s.Description = "Clippy - Clipping done simply."
    $s.Save()
}

# Register per-user startup entry for Clippy Background + Apps & Features metadata
Set-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "Clippy" -Value "`"$installedBg`""

$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Clippy"
New-Item -Path $uninstallKey -Force | Out-Null
Set-ItemProperty -Path $uninstallKey -Name "DisplayName" -Value "Clippy"
Set-ItemProperty -Path $uninstallKey -Name "DisplayVersion" -Value $version
Set-ItemProperty -Path $uninstallKey -Name "Publisher" -Value "Grav"
Set-ItemProperty -Path $uninstallKey -Name "InstallLocation" -Value $installDir
Set-ItemProperty -Path $uninstallKey -Name "DisplayIcon" -Value $installedIcon
Set-ItemProperty -Path $uninstallKey -Name "NoModify" -Value 1 -Type DWord
Set-ItemProperty -Path $uninstallKey -Name "NoRepair" -Value 1 -Type DWord

Write-Host "Clippy v$version (Publisher: Grav) silently installed to $installDir"

if (-not $NoRelaunch) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = "explorer.exe"
    $psi.Arguments = "`"$installedBg`""
    $psi.UseShellExecute = $true
    [System.Diagnostics.Process]::Start($psi) | Out-Null

    if ($LaunchUi -or $uiWasRunning) {
        Start-Sleep -Milliseconds 400
        $psiUi = New-Object System.Diagnostics.ProcessStartInfo
        $psiUi.FileName = "explorer.exe"
        $psiUi.Arguments = "`"$installedUi`""
        $psiUi.UseShellExecute = $true
        [System.Diagnostics.Process]::Start($psiUi) | Out-Null
    }
}
