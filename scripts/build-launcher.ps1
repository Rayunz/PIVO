param([int]$Jobs = 4)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    node pivo/node_modules/typescript/bin/tsc --noEmit -p pivo
    if ($LASTEXITCODE) { throw 'TypeScript check failed' }
    node pivo/node_modules/vite/bin/vite.js build pivo
    if ($LASTEXITCODE) { throw 'Frontend build failed' }
    $version = (Get-Content -Raw pivo/package.json | ConvertFrom-Json).version
    $env:PIVO_BUILD_ID = "pivo-$version-win64"
    $env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$HOME=build", "--remap-path-prefix=$PWD=pivo") -join [char]31
    cargo build --release --locked --manifest-path pivo/src-tauri/Cargo.toml -j $Jobs
    if ($LASTEXITCODE) { throw 'Launcher build failed' }
} finally { Pop-Location }
