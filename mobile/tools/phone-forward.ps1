# ---------------------------------------------------------------------------
#  Ouvre (ou rafraichit) le pont CDP vers le WebView de MashFlow sur le telephone.
#
#    powershell -File tools/phone-forward.ps1            # port 9222
#    powershell -File tools/phone-forward.ps1 -Port 9333
#
#  Le nom de la socket devtools depend du build :
#    - APK debuggable            -> webview_devtools_remote_<pid>
#    - APK release + extra debug -> <package>_devtools_remote
#  On teste les deux, puis on verifie que /json/list repond.
# ---------------------------------------------------------------------------
param(
  [int]$Port = 9222,
  [string]$Package = "com.novatool.mashflow",
  [switch]$Quiet
)

$ErrorActionPreference = "Continue"

function Write-Step($msg) { if (-not $Quiet) { Write-Host "== $msg" -ForegroundColor Cyan } }

$devices = (adb devices) 2>$null | Select-String -Pattern "\sdevice$"
if (-not $devices) { Write-Host "ERREUR: aucun telephone detecte (adb devices)" -ForegroundColor Red; exit 1 }

$pidText = (adb shell pidof $Package) 2>$null
$appPid = ($pidText -join "").Trim()
if (-not $appPid) { Write-Host "ERREUR: $Package n'est pas lance" -ForegroundColor Red; exit 1 }

Write-Step "pid $Package = $appPid"

$sockets = @(
  "webview_devtools_remote_$appPid",
  $Package.Replace('.', '_') + "_devtools_remote",
  "webview_devtools_remote",
  $Package + "_devtools_remote"
)

$ok = $false
foreach ($sock in $sockets) {
  adb forward --remove tcp:$Port 2>$null | Out-Null
  $fwd = (adb forward "tcp:$Port" "localabstract:$sock") 2>&1
  if ($LASTEXITCODE -ne 0) { if (-not $Quiet) { Write-Host "  $sock -> indisponible" } ; continue }
  try {
    $res = Invoke-WebRequest -UseBasicParsing -TimeoutSec 4 "http://127.0.0.1:$Port/json/list"
    if ($res.StatusCode -eq 200 -and $res.Content -match "webSocketDebuggerUrl") {
      Write-Host "pont CDP pret : http://127.0.0.1:$Port  ($sock)" -ForegroundColor Green
      if (-not $Quiet) { Write-Host $res.Content }
      $ok = $true
      break
    }
  } catch {
    if (-not $Quiet) { Write-Host "  $sock -> pas de reponse HTTP" }
  }
}

if (-not $ok) {
  Write-Host "ERREUR: aucune socket devtools exploitable." -ForegroundColor Red
  Write-Host "  Le WebView debugging n'est pas actif : reconstruire avec -Debuggable," -ForegroundColor Yellow
  Write-Host "  ou relancer l'app avec tools/phone-relaunch.ps1 (extra webview_debug)." -ForegroundColor Yellow
  exit 1
}
