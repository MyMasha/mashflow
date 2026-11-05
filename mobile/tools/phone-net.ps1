# Capture les requetes reseau en echec de l'app sur le telephone.
#   powershell -ExecutionPolicy Bypass -File tools/phone-net.ps1
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot

adb shell svc power stayon true | Out-Null
adb shell input keyevent KEYCODE_WAKEUP | Out-Null
adb shell am start --ez webview_debug true -n com.novatool.mashflow/.MainActivity | Out-Null
Start-Sleep -Seconds 2

$appPid = (adb shell pidof com.novatool.mashflow) -replace "\s", ""
if (-not $appPid) { Write-Host "app non demarree"; exit 1 }
Write-Host "pid = $appPid"
adb forward tcp:9222 "localabstract:webview_devtools_remote_$appPid" | Out-Null
Start-Sleep -Milliseconds 400

node (Join-Path $PSScriptRoot "phone-net.mjs") "http://127.0.0.1:9222"
$code = $LASTEXITCODE
adb forward --remove tcp:9222 | Out-Null
exit $code
