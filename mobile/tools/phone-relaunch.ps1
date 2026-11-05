# Relance l'app sur le telephone branche AVEC le pont de debogage WebView (CDP),
# puis indique si la socket devtools a bien ete creee.
#   powershell -ExecutionPolicy Bypass -File tools/phone-relaunch.ps1
$ErrorActionPreference = "Continue"
$pkg = "com.novatool.mashflow"

Write-Host "== arret =="
adb shell am force-stop $pkg
Start-Sleep -Milliseconds 800

Write-Host "== lancement avec webview_debug =="
adb shell am start --ez webview_debug true -n "$pkg/.MainActivity"
Start-Sleep -Seconds 6

Write-Host "== sockets devtools =="
$sockets = adb shell "cat /proc/net/unix" 2>$null | Select-String -Pattern "devtools_remote"
if ($sockets) { $sockets | ForEach-Object { "  " + $_.Line.Trim() } } else { "  (aucune)" }

Write-Host "== pid =="
adb shell "ps -A | grep novatool" 2>$null | ForEach-Object { "  " + $_.Trim() }
