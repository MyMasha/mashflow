# Lance toute la vérification du projet MashFlow-Mobile.
#   powershell -ExecutionPolicy Bypass -File tools/run-tests.ps1
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$fail = 0
function Step($name, [scriptblock]$action) {
  Write-Host ""
  Write-Host "=== $name ===" -ForegroundColor Cyan
  & $action
  if ($LASTEXITCODE -ne 0) {
    Write-Host "ECHEC: $name (exit $LASTEXITCODE)" -ForegroundColor Red
    $script:fail = 1
  } else {
    Write-Host "OK: $name" -ForegroundColor Green
  }
}

Step "Syntaxe JS (node --check)" {
  $errors = 0
  Get-ChildItem -Path "app/js","tests","agent" -Recurse -File -Include *.js,*.mjs | ForEach-Object {
    $path = $_.FullName
    node --check "$path" 2>&1 | Out-Null
    if ($LASTEXITCODE -ne 0) {
      $errors++
      Write-Host "  KO $path" -ForegroundColor Red
      node --check "$path" 2>&1 | Select-Object -First 5 | ForEach-Object { Write-Host "     $_" }
    }
  }
  if ($errors -gt 0) { $global:LASTEXITCODE = 1 } else { $global:LASTEXITCODE = 0 }
}

Step "Tests unitaires + e2e (node --test)" {
  $suites = @("tests/lib.test.mjs", "tests/test_agent.mjs", "tests/e2e.mjs")
  if (Test-Path "node_modules\jsdom") {
    $suites += "tests/dom.test.mjs"
  } else {
    Write-Host "  (tests DOM ignores : jsdom absent -> npm install)" -ForegroundColor Yellow
  }
  node --test $suites
}

Step "Syntaxe Python" {
  python -m compileall -q bridge tests
}

Step "Tests d'integration du bridge (unittest)" {
  python -m unittest discover -s tests -p "test_*.py" -v
}

Step "Selftest du bridge (capture ecran + store)" {
  python bridge/bridge.py --selftest
}

Write-Host ""
if ($fail -eq 0) {
  Write-Host "TOUT EST VERT" -ForegroundColor Green
  exit 0
} else {
  Write-Host "DES TESTS ONT ECHOUE" -ForegroundColor Red
  exit 1
}
