$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$ui = Join-Path $root "target\release\clippy-ui.exe"
if (-not (Test-Path $ui)) {
    Write-Host "Building Clippy standalone release..."
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    Set-Location (Join-Path $root "apps\ui")
    bun run build
    Set-Location $root
    cargo build --release -p clippy-daemon
    cargo build --release -p clippy-ui --features custom-protocol
}
Start-Process $ui
