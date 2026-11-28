# The checks to run before a commit: formatting, clippy (Rust's lint), the tests.
#   .\check.ps1          check only
#   .\check.ps1 -Fix     also rewrite the formatting and apply clippy's safe fixes
#   .\check.ps1 -E2e     also the end-to-end tests: a real scene ported and opened (no window), minutes
param([switch]$Fix, [switch]$E2e)
$ErrorActionPreference = 'Continue'   # cargo prints progress to stderr; failures are read from $LASTEXITCODE
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { $env:PATH = "$cargoBin;$env:PATH" }
$failed = @()

Push-Location (Join-Path $PSScriptRoot 'app\src-tauri')
try {
    # tauri's build step reads the built screens: build them once if missing
    if (-not (Test-Path '..\frontend\dist\index.html')) { & (Join-Path $PSScriptRoot 'build.ps1') -Debug }

    if ($Fix) { cargo fmt } else { cargo fmt --check }
    if ($LASTEXITCODE) { $failed += 'format (run .\check.ps1 -Fix)' }

    if ($Fix) { cargo clippy --fix --allow-dirty --allow-staged --all-targets -- -D warnings }
    else { cargo clippy --all-targets -- -D warnings }
    if ($LASTEXITCODE) { $failed += 'clippy' }

    cargo test
    if ($LASTEXITCODE) { $failed += 'tests' }

    if ($E2e) {
        cargo test -- --ignored e2e --nocapture --test-threads 1
        if ($LASTEXITCODE) { $failed += 'end-to-end tests' }
    }
} finally { Pop-Location }

if ($failed) { Write-Host "FAILED: $($failed -join ', ')" -ForegroundColor Red; exit 1 }
Write-Host 'all checks passed' -ForegroundColor Green
