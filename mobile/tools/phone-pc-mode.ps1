# Teste le MODE PC depuis le telephone : demarre le bridge sur le PC, bascule l'app
# du telephone sur http://<ip-lan>:8788, verifie streaming + conversations, restaure.
#   powershell -ExecutionPolicy Bypass -File tools/phone-pc-mode.ps1
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$port = 8788
$log = Join-Path $root "release\bridge-pc.log"

# 1. IP LAN de la machine
$route = Get-NetRoute -DestinationPrefix "0.0.0.0/0" -ErrorAction SilentlyContinue | Select-Object -First 1
$ip = ""
if ($route) {
  $ip = (Get-NetIPAddress -InterfaceIndex $route.ifIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue | Select-Object -First 1).IPAddress
}
if (-not $ip) { $ip = "127.0.0.1" }
$bridgeUrlLan = "http://${ip}:${port}"
$bridgeUrl = $bridgeUrlLan
Write-Host "IP LAN : $ip  ->  $bridgeUrlLan"

# 2. bridge en tache detachee
$python = (Get-Command python).Source
$bridge = Join-Path $root "bridge\bridge.py"
Get-Process python -ErrorAction SilentlyContinue | Where-Object { $_.StartTime -gt (Get-Date).AddMinutes(-30) } | Out-Null
$proc = Start-Process -FilePath $python -ArgumentList @($bridge, "--no-auth", "--port", "$port") `
  -RedirectStandardOutput $log -RedirectStandardError "$log.err" -PassThru -WindowStyle Hidden
Write-Host "bridge pid = $($proc.Id)"
Start-Sleep -Seconds 3

# 3. le bridge repond-il en local ?
$health = & cmd /c "curl -s -m 5 http://127.0.0.1:$port/api/health"
if (-not $health) { Write-Host "bridge ne repond pas (voir $log.err)"; Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue; exit 1 }
Write-Host "bridge local OK"

# 4. accès depuis le téléphone
#    Wi-Fi : il faut une règle de pare-feu entrante (admin). Sans admin, on passe
#    par le câble USB : adb reverse expose le port du PC sur 127.0.0.1 du téléphone.
& cmd /c "netsh advfirewall firewall show rule name=`"MashFlow Mobile bridge $port`" >nul 2>&1"
if ($LASTEXITCODE -eq 0) {
  Write-Host "pare-feu : regle presente (le Wi-Fi devrait fonctionner)"
} else {
  Write-Host "pare-feu : pas de regle entrante (admin requis) -> utilisation du tunnel USB (adb reverse)"
}
adb reverse --remove tcp:$port 2>&1 | Out-Null
adb reverse tcp:$port tcp:$port 2>&1 | Out-Null
if ($LASTEXITCODE -eq 0) {
  $bridgeUrl = "http://127.0.0.1:$port"
  Write-Host "tunnel USB actif : telephone 127.0.0.1:$port -> PC 127.0.0.1:$port"
  Write-Host "   (en Wi-Fi, utiliser $bridgeUrlLan une fois la regle de pare-feu ajoutee)"
} else {
  Write-Host "adb reverse impossible : on tente le LAN ($bridgeUrlLan)"
  $bridgeUrl = $bridgeUrlLan
}

# 5. app au premier plan + CDP
adb shell svc power stayon true | Out-Null
adb shell input keyevent KEYCODE_WAKEUP | Out-Null
adb shell am start --ez webview_debug true -n com.novatool.mashflow/.MainActivity | Out-Null
Start-Sleep -Seconds 2
$appPid = (adb shell pidof com.novatool.mashflow) -replace "\s", ""
if (-not $appPid) { Write-Host "app non demarree"; exit 1 }
adb forward tcp:9222 "localabstract:webview_devtools_remote_$appPid" | Out-Null
Start-Sleep -Milliseconds 400

Write-Host "== test du mode PC depuis le telephone =="
node (Join-Path $PSScriptRoot "phone-pc-mode.mjs") "http://127.0.0.1:9222" $bridgeUrl
$code = $LASTEXITCODE

adb forward --remove tcp:9222 | Out-Null
adb reverse --remove tcp:$port 2>&1 | Out-Null
Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
Write-Host "bridge arrete"
exit $code
