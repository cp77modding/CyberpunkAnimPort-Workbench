# Builds the app: the screens, then the Rust, then copies the exe to the repo root.
#   .\build.ps1          release build
#   .\build.ps1 -Debug   debug build (faster to compile)
param([switch]$Debug)
$ErrorActionPreference = 'Continue'   # cargo and npm print progress to stderr; failures are read from $LASTEXITCODE
$root = $PSScriptRoot
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { $env:PATH = "$cargoBin;$env:PATH" }
foreach ($t in 'cargo', 'npm') {
    if (-not (Get-Command $t -ErrorAction SilentlyContinue)) { throw "$t not found: install Rust (rustup) and Node.js" }
}

Push-Location (Join-Path $root 'app\frontend')
try {
    if (-not (Test-Path node_modules)) { npm install --no-audit --no-fund; if ($LASTEXITCODE) { throw 'npm install failed' } }
    npm run build; if ($LASTEXITCODE) { throw 'frontend build failed' }
} finally { Pop-Location }

Push-Location (Join-Path $root 'app\src-tauri')
try {
    if ($Debug) { cargo build } else { cargo build --release }
    if ($LASTEXITCODE) { throw 'cargo build failed' }
} finally { Pop-Location }

$kind = if ($Debug) { 'debug' } else { 'release' }
$exe = Join-Path $root "app\src-tauri\target\$kind\cyberpunk-animport.exe"
# a running app locks its exe: the copy fails and the old build stays, so stop rather than report it built
Copy-Item $exe (Join-Path $root 'CyberpunkAnimPort.exe') -Force -ErrorAction Stop
Write-Host "built: $(Join-Path $root 'CyberpunkAnimPort.exe')"
