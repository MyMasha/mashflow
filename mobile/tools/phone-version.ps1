# Version de l'APK REELLEMENT installee sur le telephone branche, lue via
# l'API package du systeme (lecture seule).
#   powershell -ExecutionPolicy Bypass -File tools/phone-version.ps1
$ErrorActionPreference = "Continue"
$pkg = "com.novatool.mashflow"

$dump = & adb shell "dumpsys package $pkg" 2>&1
$line = $dump | Select-String -Pattern "versionName=" | Select-Object -First 1
$code = $dump | Select-String -Pattern "versionCode=" | Select-Object -First 1
if ($line) {
  Write-Host ("installe : " + $line.Line.Trim()) -ForegroundColor Green
} else {
  Write-Host "installe : (package absent du telephone)" -ForegroundColor Yellow
}
if ($code) { Write-Host ("code     : " + $code.Line.Trim()) }
