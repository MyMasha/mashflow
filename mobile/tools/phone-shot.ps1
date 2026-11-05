# Réveille l'écran du téléphone (en restant branché), lance MashFlow et capture.
#   powershell -ExecutionPolicy Bypass -File tools/phone-shot.ps1
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$shot = Join-Path $root "release\phone-shot.png"

adb shell svc power stayon true | Out-Null
adb shell settings put system screen_off_timeout 600000 | Out-Null
adb shell input keyevent KEYCODE_WAKEUP | Out-Null
Start-Sleep -Milliseconds 700
adb shell wm dismiss-keyguard | Out-Null
adb shell input swipe 540 1900 540 700 180 | Out-Null
Start-Sleep -Milliseconds 700
adb shell am start --ez webview_debug true -n com.novatool.mashflow/.MainActivity | Out-Null
Start-Sleep -Seconds 4

cmd /c "adb exec-out screencap -p > `"$shot`""
if (Test-Path $shot) {
  $bytes = [System.IO.File]::ReadAllBytes($shot)
  Write-Host ("capture : {0} octets" -f $bytes.Length)
}

# remise en état : on ne laisse pas "stayon" ni un timeout modifié derrière nous
adb shell svc power stayon false | Out-Null
adb shell settings put system screen_off_timeout 30000 | Out-Null
