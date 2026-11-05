# Diagnostic reseau PC <-> telephone pour le mode PC.
#   powershell -ExecutionPolicy Bypass -File tools/phone-lan.ps1
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$port = 8788

Write-Host "== profils pare-feu =="
Get-NetFirewallProfile | Select-Object Name, Enabled, DefaultInboundAction | Format-Table -AutoSize | Out-String | Write-Host
Write-Host "== regle MashFlow =="
& cmd /c "netsh advfirewall firewall show rule name=`"MashFlow Mobile bridge $port`"" 2>&1 | Select-String "Nom|Name|Profil|Profile|Action|Activ" | ForEach-Object { Write-Host "   $($_.Line)" }

Write-Host "== IP du PC =="
Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -notlike "127.*" } | Select-Object IPAddress, InterfaceAlias, PrefixLength | Format-Table -AutoSize | Out-String | Write-Host

Write-Host "== bridge en cours =="
$bridge = Get-Process python -ErrorAction SilentlyContinue
Write-Host ("   python : {0}" -f (($bridge | Measure-Object).Count))

Write-Host "== IP du telephone =="
adb shell ip -f inet addr show wlan0 2>&1 | Select-Object -First 4 | ForEach-Object { Write-Host "   $_" }
adb shell ip -f inet addr show rmnet_data0 2>&1 | Select-Object -First 3 | ForEach-Object { Write-Host "   (mobile) $_" }

Write-Host "== route par defaut du telephone =="
adb shell ip route 2>&1 | Select-Object -First 4 | ForEach-Object { Write-Host "   $_" }
