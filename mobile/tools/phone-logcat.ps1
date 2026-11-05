# Recupere les dernieres lignes de logcat concerneant l'app installee.
#   powershell -ExecutionPolicy Bypass -File tools/phone-logcat.ps1 [-Lines 400] [-Pattern "novatool|chromium|MashFlow"]
param(
  [int]$Lines = 400,
  [string]$Pattern = "novatool|chromium|webview|MashFlow|AndroidRuntime|DEBUG"
)
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root "release\logcat.log"
adb logcat -d -t $Lines -v time 2>&1 | Out-File -Encoding utf8 $out
Write-Host "logcat -> $out ($((Get-Item $out).Length) octets)"
Get-Content $out | Select-String -Pattern $Pattern | ForEach-Object { $_.Line } | Select-Object -Last 60
