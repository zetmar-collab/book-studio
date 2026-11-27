# Buduje pakiet MSIX dla Microsoft Store.
#
#   powershell -ExecutionPolicy Bypass -File msix\build_msix.ps1
#   npm run msix
#
# Wersja pochodzi z src-tauri\tauri.conf.json (jedno źródło prawdy) i jest wpisywana do manifestu.
# Wynik: msix_out\BookStudio-<wersja>.msix — NIEPODPISANY (Store podpisuje pakiet sam przy publikacji).
param([switch]$SkipBuild)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$env:Path = "$env:USERPROFILE\.cargo\bin;" + $env:Path
$env:CARGO_TARGET_DIR = Join-Path $root "src-tauri\target"

# --- 1. Wersja z tauri.conf.json -> manifest (podmiana tekstu, żeby zachować formatowanie pliku)
$version = (Get-Content (Join-Path $root "src-tauri\tauri.conf.json") -Raw -Encoding UTF8 | ConvertFrom-Json).version
$manifestPath = Join-Path $PSScriptRoot "AppxManifest.xml"
$text = [IO.File]::ReadAllText($manifestPath, [Text.Encoding]::UTF8)
$rx = New-Object Text.RegularExpressions.Regex('(<Identity\b[^>]*?\bVersion=")\d+\.\d+\.\d+\.\d+(")', [Text.RegularExpressions.RegexOptions]::Singleline)
$text = $rx.Replace($text, "`${1}$version.0`$2", 1)
[IO.File]::WriteAllText($manifestPath, $text, (New-Object Text.UTF8Encoding($false)))
Write-Host "Wersja pakietu: $version.0"

# --- 2. Grafiki i build aplikacji
Write-Host "`n[1/3] Kafelki i ikony..."
python -I (Join-Path $PSScriptRoot "make_assets.py")
if ($LASTEXITCODE -ne 0) { throw "Nie udało się wygenerować grafik" }

if (-not $SkipBuild) {
  Write-Host "`n[2/3] Buduję aplikację (tauri build)..."
  npm run tauri build
  if ($LASTEXITCODE -ne 0) { throw "tauri build nie powiódł się" }
}
$exe = Join-Path $env:CARGO_TARGET_DIR "release\book-studio.exe"
if (-not (Test-Path $exe)) { throw "Brak $exe" }

# --- 3. Układ pakietu i makeappx
Write-Host "`n[3/3] Pakuję do MSIX..."
$layout = Join-Path $root "msix_out\layout"
if (Test-Path $layout) { Remove-Item -Recurse -Force $layout }
New-Item -ItemType Directory -Force -Path $layout | Out-Null
Copy-Item -Force $exe (Join-Path $layout "book-studio.exe")
Copy-Item -Force $manifestPath (Join-Path $layout "AppxManifest.xml")
Copy-Item -Recurse -Force (Join-Path $PSScriptRoot "Assets") (Join-Path $layout "Assets")
Copy-Item -Force (Join-Path $root "LICENSE") (Join-Path $layout "LICENSE.txt")
Copy-Item -Force (Join-Path $root "THIRD_PARTY_NOTICES.md") (Join-Path $layout "THIRD_PARTY_NOTICES.md")

$makeappx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
  Sort-Object FullName -Descending | Select-Object -First 1
if (-not $makeappx) { throw "Nie znaleziono makeappx.exe — zainstaluj Windows SDK" }

$msix = Join-Path $root "msix_out\BookStudio-$version.msix"
& $makeappx.FullName pack /d $layout /p $msix /o
if ($LASTEXITCODE -ne 0) { throw "makeappx nie powiódł się" }

Write-Host "`nGotowe: $msix" -ForegroundColor Green
Write-Host "Pakiet jest niepodpisany — wyślij go do Partner Center (Store podpisze go sam)."
