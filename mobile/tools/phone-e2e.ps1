# Verifie les 3 corrections sur le telephone branche (cle API persistante,
# saisie de la cle, auto-update par fichier version-X.Y.Z), via CDP.
#   powershell -ExecutionPolicy Bypass -File tools/phone-e2e.ps1
# Sort en code 1 si un controle echoue. Le script node fait tout le travail ;
# ce wrapper prepare l'ecran, relance l'app en mode debuggable et ouvre le forward.
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$pkg = "com.novatool.mashflow"

Write-Host "== reveil / keyguard =="
adb shell svc power stayon true | Out-Null
1..2 | ForEach-Object {
  adb shell input keyevent 224 | Out-Null
  Start-Sleep -Milliseconds 300
  adb shell wm dismiss-keyguard | Out-Null
}

# `singleTask` reutilise l'instance existante : sans force-stop, le drapeau
# webview_debug n'est jamais applique et CDP reste ferme.
Write-Host "== (re)lancement debuggable =="
adb shell am force-stop $pkg | Out-Null
Start-Sleep -Milliseconds 700
adb shell am start --ez webview_debug true -n "$pkg/.MainActivity" | Out-Null
Start-Sleep -Seconds 3

$appPid = (adb shell pidof $pkg) -replace "\s", ""
if (-not $appPid) { Write-Host "app non demarree" -ForegroundColor Red; exit 1 }
adb forward --remove tcp:9222 2>$null | Out-Null
adb forward tcp:9222 "localabstract:webview_devtools_remote_$appPid" | Out-Null
Write-Host "pid = $appPid"

$node = (Get-Command node).Source
& $node (Join-Path $PSScriptRoot "phone-e2e.mjs")
$code = $LASTEXITCODE

Write-Host ""
Write-Host "== capture d'ecran =="
$shot = Join-Path $root "release\e2e-settings.png"
adb exec-out screencap -p > $shot
Write-Host "capture : $shot"

exit $code
