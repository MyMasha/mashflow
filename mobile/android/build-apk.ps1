# ---------------------------------------------------------------------------
#  MashFlow Mobile — construction de l'APK sans Gradle
#  aapt2 -> javac -> d8 -> zipalign -> apksigner, avec le SDK Android local.
#
#    powershell -ExecutionPolicy Bypass -File android/build-apk.ps1
#    powershell -File android/build-apk.ps1 -Install          # + adb install
#    powershell -File android/build-apk.ps1 -Install -Launch  # + lancement
#
#  AUTO-UPDATE : à chaque build, le script écrit (ou réécrit) le fichier
#  « version-X.Y.Z » à la racine du dépôt. C'est CE NOM DE FICHIER que lit
#  l'app sur le téléphone (app/js/lib/updater.js) pour savoir si une mise à
#  jour existe : version du fichier > versionName de l'APK installé.
#
#    -Bump              incrémente automatiquement la version (1.0.1 -> 1.0.2)
#    -VersionName 1.2.0 fixe la version explicitement
#    -Debuggable        APK débuggable (active le pont CDP des outils de test)
#    -VersionFileDir    dossier où écrire le(s) fichier(s) « version-… »
# ---------------------------------------------------------------------------
param(
  [switch]$Install,
  [switch]$Launch,
  [switch]$Bump,
  [switch]$Debuggable,
  [string]$VersionName = "",
  [int]$VersionCode = 0,
  [string]$VersionFileDir = ""
)

# "Continue" volontairement : javac / d8 / apksigner écrivent leurs notes sur stderr,
# et PowerShell 5.1 transformerait ces messages en exceptions. Chaque appel natif est
# de toute façon suivi d'un contrôle explicite de $LASTEXITCODE -> Fail.
$ErrorActionPreference = "Continue"
$project = Split-Path -Parent $PSScriptRoot
$androidDir = $PSScriptRoot
$build = Join-Path $androidDir "build"
$releaseDir = Join-Path $project "release"

function Fail($msg) { Write-Host "ERREUR: $msg" -ForegroundColor Red; exit 1 }
function Step($msg) { Write-Host ""; Write-Host "== $msg" -ForegroundColor Cyan }

# ------------------------------------------------------- version (auto-update) ---
# La racine du dépôt est le parent de mobile/ ; c'est là que vit « version-X.Y.Z ».
if (-not $VersionFileDir) { $VersionFileDir = Split-Path -Parent $project }

# version la plus haute déjà publiée (les deux emplacements lus par updater.js)
$known = @()
foreach ($dir in @($VersionFileDir, $project)) {
  if (Test-Path $dir) {
    $known += Get-ChildItem $dir -File -Filter "version-*" -ErrorAction SilentlyContinue |
              ForEach-Object { if ($_.Name -match '^version-(\d+)\.(\d+)\.(\d+)$') { "$($Matches[1]).$($Matches[2]).$($Matches[3])" } }
  }
}
$highest = $known | Sort-Object { [version]$_ } -Descending | Select-Object -First 1

if ($Bump) {
  if (-not $highest) { $highest = "1.0.0" }
  $v = [version]$highest
  $VersionName = "{0}.{1}.{2}" -f $v.Major, $v.Minor, ($v.Build + 1)
  Write-Host "Bump : $highest -> $VersionName" -ForegroundColor Yellow
}
if (-not $VersionName) { $VersionName = if ($highest) { $highest } else { "1.0.0" } }
if ($VersionName -notmatch '^\d+\.\d+\.\d+$') { Fail "VersionName invalide : '$VersionName' (attendu X.Y.Z)" }
if (-not $VersionCode -or $VersionCode -lt 1) {
  # versionCode dérivé de la version : monotonique, jamais oublié
  $p = $VersionName.Split(".")
  $VersionCode = [int]$p[0] * 10000 + [int]$p[1] * 100 + [int]$p[2]
}

$apkName = "MashFlow-Mobile-$VersionName.apk"
Write-Host "version    : $VersionName (code $VersionCode)" -ForegroundColor Yellow

# ---------------------------------------------------------------- toolchain ---
$sdk = "$env:LOCALAPPDATA\Android\Sdk"
$bt = Get-ChildItem (Join-Path $sdk "build-tools") -Directory -ErrorAction SilentlyContinue |
      Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
if (-not $bt) { Fail "build-tools introuvables dans $sdk" }
$platform = Get-ChildItem (Join-Path $sdk "platforms") -Directory -ErrorAction SilentlyContinue |
            Sort-Object Name -Descending | Select-Object -First 1
if (-not $platform) { Fail "aucune platform Android dans $sdk\platforms" }

$aapt2     = Join-Path $bt.FullName "aapt2.exe"
$zipalign  = Join-Path $bt.FullName "zipalign.exe"
$d8        = Join-Path $bt.FullName "d8.bat"
$apksigner = Join-Path $bt.FullName "apksigner.bat"
$androidJar = Join-Path $platform.FullName "android.jar"

$jdk = "$env:ProgramFiles\Android\Android Studio\jbr"
if (-not (Test-Path (Join-Path $jdk "bin\javac.exe"))) { Fail "JDK introuvable ($jdk) — installe Android Studio ou un JDK 17+" }
$javac   = Join-Path $jdk "bin\javac.exe"
$keytool = Join-Path $jdk "bin\keytool.exe"
$env:JAVA_HOME = $jdk
$env:PATH = "$jdk\bin;$env:PATH"

Write-Host "SDK        : $sdk"
Write-Host "build-tools: $($bt.Name)"
Write-Host "platform   : $($platform.Name)"
Write-Host "JDK        : $jdk"

# ------------------------------------------------------------------- prepare ---
Step "Preparation des sources"
if (Test-Path $build) { Remove-Item $build -Recurse -Force }
New-Item -ItemType Directory -Path $build | Out-Null
New-Item -ItemType Directory -Path (Join-Path $build "assets") | Out-Null
New-Item -ItemType Directory -Path (Join-Path $build "gen") | Out-Null
New-Item -ItemType Directory -Path (Join-Path $build "classes") | Out-Null
New-Item -ItemType Directory -Path (Join-Path $build "dex") | Out-Null

# ------------------------------------------------------- manifeste de build ---
# aapt2 link --version-code/--version-name NE remplacent PAS les attributs déjà
# déclarés dans le manifeste : ils ne servent que de valeur par défaut, et le
# manifeste gagne. Sans cette réécriture l'APK s'appelait
# « MashFlow-Mobile-1.0.2.apk » tout en contenant versionName 1.0.1 : l'app se
# croyait donc toujours à l'ancienne version, le fichier « version-X.Y.Z » du
# dépôt restait supérieur, et l'auto-update proposait la même mise à jour en
# boucle. Le manifeste patché vit dans build/ (jamais dans le dépôt).
$manifestSrc = Join-Path $androidDir "AndroidManifest.xml"
$manifestOut = Join-Path $build "AndroidManifest.xml"
$manifestXml = [System.IO.File]::ReadAllText($manifestSrc, [System.Text.Encoding]::UTF8)
$manifestXml = [regex]::Replace($manifestXml, 'android:versionCode="[^"]*"', ('android:versionCode="{0}"' -f $VersionCode))
$manifestXml = [regex]::Replace($manifestXml, 'android:versionName="[^"]*"', ('android:versionName="{0}"' -f $VersionName))
if ($Debuggable) {
  if ($manifestXml -match 'android:debuggable="[^"]*"') {
    $manifestXml = [regex]::Replace($manifestXml, 'android:debuggable="[^"]*"', 'android:debuggable="true"')
  } else {
    $manifestXml = [regex]::Replace($manifestXml, '<application', '<application android:debuggable="true"', 1)
  }
}
[System.IO.File]::WriteAllText($manifestOut, $manifestXml, (New-Object System.Text.UTF8Encoding($false)))
$check = [System.IO.File]::ReadAllText($manifestOut, [System.Text.Encoding]::UTF8)
if ($check -notmatch ('android:versionName="{0}"' -f [regex]::Escape($VersionName))) {
  Fail "le manifeste de build n'a pas recu versionName=$VersionName"
}
if ($check -notmatch ('android:versionCode="{0}"' -f $VersionCode)) {
  Fail "le manifeste de build n'a pas recu versionCode=$VersionCode"
}
if ($Debuggable) { Write-Host "debug      : debuggable=true (pont CDP actif)" -ForegroundColor Yellow }
New-Item -ItemType Directory -Path $releaseDir -Force | Out-Null

# la PWA embarquée
$appSrc = Join-Path $project "app"
robocopy $appSrc (Join-Path $build "assets") /E /NFL /NDL /NP /NJS /R:1 /W:1 | Out-Null
Copy-Item (Join-Path $project "app\assets\android-chrome-512x512.png") (Join-Path $androidDir "res\drawable\ic_launcher.png") -Force
Write-Host ("assets embarqués : {0} fichiers" -f (Get-ChildItem (Join-Path $build "assets") -Recurse -File | Measure-Object).Count)

# ---------------------------------------------------------------- resources ---
Step "aapt2 compile (ressources)"
& $aapt2 compile --dir (Join-Path $androidDir "res") -o (Join-Path $build "res.zip")
if ($LASTEXITCODE -ne 0) { Fail "aapt2 compile" }

Step "aapt2 link (manifeste + assets)"
& $aapt2 link `
  -o (Join-Path $build "base.apk") `
  -I $androidJar `
  --manifest $manifestOut `
  -R (Join-Path $build "res.zip") `
  -A (Join-Path $build "assets") `
  --java (Join-Path $build "gen") `
  --min-sdk-version 24 --target-sdk-version 34 `
  --version-code $VersionCode --version-name $VersionName `
  --auto-add-overlay
if ($LASTEXITCODE -ne 0) { Fail "aapt2 link" }

# ---------------------------------------------------------------------- java ---
Step "javac (Java -> bytecode)"
$sources = @()
$sources += Get-ChildItem (Join-Path $androidDir "src") -Recurse -Filter *.java | ForEach-Object { $_.FullName }
$sources += Get-ChildItem (Join-Path $build "gen") -Recurse -Filter *.java | ForEach-Object { $_.FullName }
& $javac --release 11 -encoding UTF-8 -classpath $androidJar -d (Join-Path $build "classes") $sources
if ($LASTEXITCODE -ne 0) { Fail "javac" }

Step "d8 (bytecode -> dex)"
$classes = Get-ChildItem (Join-Path $build "classes") -Recurse -Filter *.class | ForEach-Object { $_.FullName }
& $d8 --lib $androidJar --min-api 24 --release --output (Join-Path $build "dex") $classes
if ($LASTEXITCODE -ne 0) { Fail "d8" }

Step "Injection de classes.dex dans l'APK"
Add-Type -AssemblyName System.IO.Compression.FileSystem
Add-Type -AssemblyName System.IO.Compression
$dex = Join-Path $build "dex\classes.dex"
if (-not (Test-Path $dex)) { Fail "classes.dex absent" }
$unsigned = Join-Path $build "unsigned.apk"
Copy-Item (Join-Path $build "base.apk") $unsigned -Force
$zip = [System.IO.Compression.ZipFile]::Open($unsigned, 'Update')
[System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $dex, "classes.dex", 'Optimal') | Out-Null
$zip.Dispose()

# NOTE aapt2 / Windows : les entrées d'assets sont écrites avec des antislashs
# ("assets/css\app.css"). Réécrire l'archive pour les normaliser casse
# resources.arsc (Android 11+ exige qu'il reste "stored" et aligné sur 4 octets).
# On laisse donc l'APK tel quel : AssetServer essaie "css/app.css" puis
# "css\app.css", ce qui couvre les deux conventions.
Write-Host "  (chemins d'assets laissés tels quels — AssetServer gère les deux conventions)"

# ----------------------------------------------------------------- alignment ---
Step "zipalign"
$aligned = Join-Path $build "aligned.apk"
& $zipalign -p -f 4 $unsigned $aligned
if ($LASTEXITCODE -ne 0) { Fail "zipalign" }

# --------------------------------------------------------------------- sign ---
Step "Signature"
$keystore = if ($env:MASHFLOW_KEYSTORE_PATH) { $env:MASHFLOW_KEYSTORE_PATH } else { Join-Path $androidDir "debug.keystore" }
$ksPass   = if ($env:MASHFLOW_KEYSTORE_PASS) { $env:MASHFLOW_KEYSTORE_PASS } else { "mashflow" }
$keyPass  = if ($env:MASHFLOW_KEY_PASS)      { $env:MASHFLOW_KEY_PASS }      else { $ksPass }
$keyAlias = if ($env:MASHFLOW_KEY_ALIAS)     { $env:MASHFLOW_KEY_ALIAS }     else { "mashflow" }
if (-not (Test-Path $keystore)) {
  Write-Host "keystore absent -> generation ($keystore)"
  & $keytool -genkeypair -keystore $keystore -alias $keyAlias -storepass $ksPass -keypass $keyPass `
    -keyalg RSA -keysize 2048 -validity 10950 -dname "CN=MashFlow Debug, O=MashFlow, C=FR"
  if ($LASTEXITCODE -ne 0) { Fail "keytool" }
}
$apk = Join-Path $releaseDir $apkName
& $apksigner sign --ks $keystore --ks-pass "pass:$ksPass" --key-pass "pass:$keyPass" `
  --ks-key-alias $keyAlias --min-sdk-version 24 --out $apk $aligned
if ($LASTEXITCODE -ne 0) { Fail "apksigner sign" }

$verifyOut = & $apksigner verify --print-certs $apk 2>&1
$verifyCode = $LASTEXITCODE
$verifyOut | Select-Object -First 4 | ForEach-Object { Write-Host $_ }
if ($verifyCode -ne 0) { Fail "apksigner verify" }

$size = [math]::Round((Get-Item $apk).Length / 1KB, 0)
Write-Host ""
Write-Host "APK pret : $apk ($size KB)" -ForegroundColor Green

# ------------------------------------------------------- fichier de version ---
# Contrat de l'auto-updater : le NOM du fichier porte la version, son contenu
# n'est jamais lu. UN SEUL emplacement : la racine du dépôt. Un doublon dans
# mobile/ rendrait la version publiée ambiguë (le test le refuse), et le repli
# de updater.js sur le dossier mobile/ ne sert qu'aux anciens dépôts.
Step "Fichier de version (déclencheur de l'auto-update)"
$versionFileName = "version-$VersionName"
$versionBody = @(
  "MashFlow Mobile $VersionName"
  "versionCode : $VersionCode"
  "APK        : mobile/release/$apkName"
  "construit   : $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')"
  ""
  "C'est le NOM de ce fichier qui pilote la mise à jour, pas son contenu."
) -join "`r`n"
$target = Join-Path $VersionFileDir $versionFileName
Set-Content -Path $target -Value $versionBody -Encoding UTF8 -NoNewline
Write-Host "  $target"
# Nettoyage d'un éventuel doublon laissé par un build précédent.
Get-ChildItem $project -File -Filter "version-*" -ErrorAction SilentlyContinue | ForEach-Object {
  Remove-Item $_.FullName -Force
  Write-Host "  doublon retire : $($_.Name)" -ForegroundColor DarkYellow
}

# ------------------------------------------------------------------ install ---
if ($Install) {
  Step "adb install"
  $devices = (adb devices | Select-String "device$") 
  if (-not $devices) { Fail "aucun telephone detecte (adb devices)" }
  adb install -r -d "$apk"
  if ($LASTEXITCODE -ne 0) { Fail "adb install" }
  Write-Host "APK installe sur le telephone" -ForegroundColor Green
  if ($Launch) {
    Step "Lancement"
    adb shell am start -n com.novatool.mashflow/.MainActivity
  }
}
