# Explore 100% de l'app mobile sur le telephone branche, en tache detachee
# (ecrit sa progression dans release/explore/run.log).
#   powershell -ExecutionPolicy Bypass -File tools/phone-explore.ps1
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root "release\explore"
New-Item -ItemType Directory -Force -Path $out | Out-Null
$log = Join-Path $out "run.log"
if (Test-Path $log) { Remove-Item $log -Force }

Write-Host "== reveil / keyguard =="
adb shell svc power stayon true | Out-Null
1..3 | ForEach-Object {
  adb shell input keyevent 224 | Out-Null
  Start-Sleep -Milliseconds 400
  adb shell input keyevent 82 | Out-Null
  adb shell wm dismiss-keyguard | Out-Null
}

Write-Host "== lancement de l'app =="
adb shell am start --ez webview_debug true -n com.novatool.mashflow/.MainActivity | Out-Null
Start-Sleep -Seconds 3

$appPid = (adb shell pidof com.novatool.mashflow) -replace "\s", ""
if (-not $appPid) { Write-Host "app non demarree"; exit 1 }
adb forward tcp:9222 "localabstract:webview_devtools_remote_$appPid" | Out-Null
Start-Sleep -Milliseconds 400

$node = (Get-Command node).Source
$script = Join-Path $PSScriptRoot "phone-explore.mjs"
Write-Host "== exploration en tache detachee (log : $log) =="
$proc = Start-Process -FilePath $node -ArgumentList @($script, "http://127.0.0.1:9222", $out, "14") `
  -RedirectStandardOutput $log -RedirectStandardError "$log.err" -PassThru -WindowStyle Hidden
Write-Host "pid = $($proc.Id)"
$proc.Id | Set-Content (Join-Path $out "pid.txt")
