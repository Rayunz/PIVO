param([int]$Jobs = 6)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    # Use runtime feature detection for AVX2 and BMI2 on Windows x64.
    $env:CARGO_ENCODED_RUSTFLAGS = @('-C','target-cpu=x86-64',"--remap-path-prefix=$HOME=build", "--remap-path-prefix=$PWD=pivo") -join [char]31
    $env:CARGO_PROFILE_RELEASE_DEBUG = '0'
    $env:CARGO_PROFILE_RELEASE_LTO = 'fat'
    $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '1'
    $version = (Get-Content -Raw pivo/package.json | ConvertFrom-Json).version
    $env:WHISKEY_BUILD_ID = "pivo-$version-win64"
    # Cargo runs build scripts in the crate folder. Relative names keep the
    # local checkout path out of Opus assertion messages in the release.
    $env:LARP_OPUS_SRC = '../../third-party/opus-1.5.2'
    cargo build --release --locked -p larp --target x86_64-pc-windows-msvc -j $Jobs
    if ($LASTEXITCODE) { throw 'Engine build failed' }
} finally { Pop-Location }
