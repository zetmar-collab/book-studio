$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$env:Path = "$env:USERPROFILE\.cargo\bin;" + $env:Path
$env:CARGO_TARGET_DIR = Join-Path $root "src-tauri\target"

npm run tauri build
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$exe = Join-Path $env:CARGO_TARGET_DIR "release\book-studio.exe"
if (-not (Test-Path $exe)) {
  throw "Nie znaleziono pliku aplikacji: $exe"
}

# Inno Setup bywa zainstalowany dla użytkownika albo dla wszystkich — szukamy w obu miejscach.
$candidates = @(
  (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
  (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
  (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe")
)
$iscc = $candidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) {
  $command = Get-Command ISCC.exe -ErrorAction SilentlyContinue
  if ($command) { $iscc = $command.Source }
}
if (-not $iscc) { throw "Nie znaleziono Inno Setup 6 (ISCC.exe)." }

& $iscc "/DExePath=$exe" (Join-Path $PSScriptRoot "bookstudio.iss")
exit $LASTEXITCODE
