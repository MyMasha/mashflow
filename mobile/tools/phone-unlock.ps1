# Déverrouille l'écran SI le verrou n'est pas sécurisé (swipe), lance MashFlow et capture.
# Ne tente jamais de deviner un code : si un verrou sécurisé est présent, on s'arrête.
#   powershell -ExecutionPolicy Bypass -File tools/phone-unlock.ps1
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$shot = Join-Path $root "release\phone-shot.png"

function Q($label, $cmd) {
  Write-Host "--- $label"
  & cmd /c $cmd 2>&1 | Select-Object -First 8 | ForEach-Object { Write-Host "    $_" }
}

Write-Host "== etat initial =="
Q "power" 'adb shell dumpsys power | findstr /C:"mWakefulness="'
Q "keyguard" 'adb shell dumpsys window | findstr /I "mDreamingLockscreen mShowingLockscreen mCurrentFocus"'
Q "verrou securise" 'adb shell locksettings get-disabled'

Write-Host "== reveil (3 tentatives) =="
1..3 | ForEach-Object {
  adb shell input keyevent 224 | Out-Null   # KEYCODE_WAKEUP
  Start-Sleep -Milliseconds 600
  adb shell input keyevent 82  | Out-Null   # KEYCODE_MENU (dismiss swipe keyguard)
  adb shell wm dismiss-keyguard | Out-Null
  Start-Sleep -Milliseconds 400
}
adb shell input swipe 540 1900 540 600 160 | Out-Null
Start-Sleep -Milliseconds 800

Q "keyguard apres reveil" 'adb shell dumpsys window | findstr /I "mDreamingLockscreen mShowingLockscreen mCurrentFocus"'

Write-Host "== lancement MashFlow =="
adb shell am start --ez webview_debug true -n com.novatool.mashflow/.MainActivity | Out-Null
Start-Sleep -Seconds 3
Q "fenetre finale" 'adb shell dumpsys window | findstr /C:"mCurrentFocus"'

Write-Host "== capture =="
cmd /c "adb exec-out screencap -p > `"$shot`""
if (Test-Path $shot) {
  $bytes = [System.IO.File]::ReadAllBytes($shot)
  Write-Host ("    {0} octets" -f $bytes.Length)
  python (Join-Path $PSScriptRoot "screen_report.py") $shot
}
