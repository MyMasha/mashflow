# Verifie l'app MashFlow installee sur le telephone branche :
#  - lance l'app
#  - ouvre le debug WebView (CDP) et controle le DOM reellement rendu
#  - capture l'ecran dans release/phone-shot.png
#   powershell -ExecutionPolicy Bypass -File tools/phone-check.ps1
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$shot = Join-Path $root "release\phone-shot.png"

Write-Host "== appareils =="
adb devices

Write-Host "== reveil =="
adb shell input keyevent KEYCODE_WAKEUP
adb shell wm dismiss-keyguard
Start-Sleep -Milliseconds 700

Write-Host "== lancement =="
# singleTask : sans arrêt préalable l'intent est livré à l'instance déjà en
# cours, donc l'extra webview_debug n'est jamais lu et le CDP reste fermé
adb shell am force-stop com.novatool.mashflow | Out-Null
Start-Sleep -Milliseconds 600
adb shell am start --ez webview_debug true -n com.novatool.mashflow/.MainActivity
Start-Sleep -Seconds 5

Write-Host "== socket devtools du WebView =="
$appPid = (adb shell pidof com.novatool.mashflow) -replace "\s", ""
if (-not $appPid) { Write-Host "app non demarree"; exit 1 }
Write-Host "    pid = $appPid"
adb forward tcp:9222 "localabstract:webview_devtools_remote_$appPid"
Start-Sleep -Milliseconds 500

Write-Host "== controle du DOM dans le WebView =="
node (Join-Path $PSScriptRoot "phone-dom-check.mjs")
$domExit = $LASTEXITCODE

Write-Host "== capture d'ecran =="
cmd /c "adb exec-out screencap -p > `"$shot`""
if (Test-Path $shot) {
  $bytes = [System.IO.File]::ReadAllBytes($shot)
  Write-Host ("    {0} octets · PNG={1}" -f $bytes.Length, ($bytes[0] -eq 137))
}

adb forward --remove tcp:9222 | Out-Null
exit $domExit
