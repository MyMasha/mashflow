param(
    [switch]$Installer
)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

# Never close a running MashFlow instance: rename locked binaries with a unique timestamp
# so Windows allows linking the new target\release\MashFlow.exe alongside any running instance.
$stamp = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
Get-ChildItem "target\release\MashFlow.running*.exe" -ErrorAction SilentlyContinue | ForEach-Object {
    Remove-Item $_.FullName -Force -ErrorAction SilentlyContinue
}
Get-ChildItem "target\release\deps\MashFlow*.running*.exe" -ErrorAction SilentlyContinue | ForEach-Object {
    Remove-Item $_.FullName -Force -ErrorAction SilentlyContinue
}
if (Test-Path "target\release\MashFlow.exe") {
    Move-Item "target\release\MashFlow.exe" "target\release\MashFlow.running-$stamp.exe" -Force -ErrorAction SilentlyContinue
}
if (Test-Path "target\release\deps\MashFlow.exe") {
    Move-Item "target\release\deps\MashFlow.exe" "target\release\deps\MashFlow.running-$stamp.exe" -Force -ErrorAction SilentlyContinue
}

cargo build --release -p canvas-desktop
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

Get-ChildItem "target\release\MashFlow.running*.exe" -ErrorAction SilentlyContinue | ForEach-Object {
    Remove-Item $_.FullName -Force -ErrorAction SilentlyContinue
}
Get-ChildItem "target\release\deps\MashFlow*.running*.exe" -ErrorAction SilentlyContinue | ForEach-Object {
    Remove-Item $_.FullName -Force -ErrorAction SilentlyContinue
}

$installedDir = Join-Path $env:LOCALAPPDATA "Programs\MashFlow"
if (Test-Path $installedDir) {
    Get-ChildItem (Join-Path $installedDir "MashFlow.running*.exe") -ErrorAction SilentlyContinue | ForEach-Object {
        Remove-Item $_.FullName -Force -ErrorAction SilentlyContinue
    }
    $installedExe = Join-Path $installedDir "MashFlow.exe"
    $installedRunning = Join-Path $installedDir "MashFlow.running-$stamp.exe"
    if (Test-Path $installedExe) {
        Move-Item $installedExe $installedRunning -Force -ErrorAction SilentlyContinue
    }
    Copy-Item "target\release\MashFlow.exe" $installedExe -Force -ErrorAction SilentlyContinue
    Remove-Item $installedRunning -Force -ErrorAction SilentlyContinue
}

if ($Installer) {
    $iscc = "C:\Users\rawsq\AppData\Local\Programs\Inno Setup 6\ISCC.exe"
    if (Test-Path $iscc) {
        & $iscc "installer\MashFlow.iss"
    }
}
