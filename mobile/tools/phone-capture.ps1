# Déverrouille (si verrou simple), lance MashFlow, capture le rendu réel de la page via CDP.
#   powershell -ExecutionPolicy Bypass -File tools/phone-capture.ps1
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot

Write-Host "== reveil / keyguard =="
1..3 | ForEach-Object {
  adb shell input keyevent 224 | Out-Null
  Start-Sleep -Milliseconds 500
  adb shell input keyevent 82 | Out-Null
  adb shell wm dismiss-keyguard | Out-Null
}
adb shell input swipe 540 1900 540 600 160 | Out-Null
Start-Sleep -Milliseconds 600
& cmd /c 'adb shell dumpsys window | findstr /C:"mCurrentFocus"'

Write-Host "== lancement =="
adb shell am start --ez webview_debug true -n com.novatool.mashflow/.MainActivity | Out-Null
Start-Sleep -Seconds 3

$appPid = (adb shell pidof com.novatool.mashflow) -replace "\s", ""
if (-not $appPid) { Write-Host "app non demarree"; exit 1 }
adb forward tcp:9222 "localabstract:webview_devtools_remote_$appPid" | Out-Null
Start-Sleep -Milliseconds 400

Write-Host "== capture du rendu de la page (CDP) =="
node (Join-Path $PSScriptRoot "phone-capture.mjs") "http://127.0.0.1:9222" (Join-Path $root "release\app-screenshot.png")
$code = $LASTEXITCODE

if (Test-Path (Join-Path $root "release\app-screenshot.png")) {
  Write-Host "== analyse de la capture =="
  python (Join-Path $PSScriptRoot "screen_report.py") (Join-Path $root "release\app-screenshot.png")
}

adb forward --remove tcp:9222 | Out-Null
exit $code
