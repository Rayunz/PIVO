param(
    [Parameter(Mandatory)][string]$RuntimeDir,
    [string]$LauncherTarget = 'pivo/src-tauri/target',
    [string]$EngineTarget = 'target',
    [string]$Output = 'release'
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    $null = New-Item -ItemType Directory -Force -Path $Output
    $outputPath = (Resolve-Path $Output).Path
    $zipPath = Join-Path $outputPath 'PIVO-win64.zip'
    if (Test-Path $zipPath) { throw "Archive already exists at $zipPath" }
    $stage = Join-Path $outputPath ([guid]::NewGuid().ToString('N'))
    $folder = Join-Path $stage 'PIVO'
    $null = New-Item -ItemType Directory -Force -Path "$folder/licenses", "$folder/D3D12", "$folder/shader-replace"
    $runtime = @{
        'D3D12/D3D12Core.dll' = '70a6d47d335b4a15180544c01a35b84474522a369dc582d85fe057313a3aeaa0'
        'D3D12/LICENSE.txt' = 'c30b054818f141f016901bbb6260069bed3bdb0ee30bbad52f389258ec1a50af'
        'SDL3.dll' = '66844f10251cc1c10619ed5d8e4e3224f564900ee6d69ba87d63de782addaE40'
        'sdl3-license.txt' = '1c040b8271b37e5076359f8fd54240e371114112924d2df81ef87c7d6a1dfdfd'
    }
    foreach ($file in $runtime.Keys) {
        $source = Join-Path $RuntimeDir $file
        if ((Get-FileHash -LiteralPath $source).Hash -ne $runtime[$file]) { throw "Unrecognized runtime $file" }
        Copy-Item -LiteralPath $source -Destination "$folder/$file"
    }
    Copy-Item "$EngineTarget/x86_64-pc-windows-msvc/release/whiskey.exe" "$folder/pivo.exe"
    Copy-Item "$LauncherTarget/release/pivo-launcher.exe" "$folder/pivo-launcher.exe"
    $version = (Get-Content -Raw pivo/package.json | ConvertFrom-Json).version
    if ((Get-Content -Raw pivo/src-tauri/tauri.conf.json | ConvertFrom-Json).version -ne $version -or
        !(Select-String -Quiet -Path pivo/src-tauri/Cargo.toml -SimpleMatch "version = `"$version`"")) {
        throw 'Launcher versions do not match'
    }
    foreach ($name in 'pivo.exe','pivo-launcher.exe') {
        $bytes = [IO.File]::ReadAllBytes("$folder/$name")
        $text = [Text.Encoding]::ASCII.GetString($bytes)
        if ($text.Contains($PWD.Path) -or $text.Contains($HOME)) { throw "Build path embedded in $name" }
        if (!$text.Contains("BUILD-ID:pivo-$version-win64;") -or $text.Contains('WHISKEY-CPU:x86-64-v3;') -and $name -eq 'pivo.exe') {
            throw "Expected public build of $name"
        }
    }
    $shaders = Get-ChildItem target/shader-replace -File | Where-Object {
        $_.Name -match '^[0-9a-f]{16}\.(compute|vertex|pixel|mesh)\.(dxil|interface|views|cbvs|srvs|tsrvs|tuavs)$'
    }
    if ($shaders.Count -ne 193 -or @($shaders | Where-Object Extension -eq '.dxil').Count -ne 108) {
        throw 'Unexpected shader set'
    }
    $shaders | Copy-Item -Destination "$folder/shader-replace"
    $null = New-Item -ItemType Directory -Path "$folder/shader-replace/nvidia-od"
    Copy-Item 'target/shader-replace/nvidia-od/191ecaed66eea3b1.compute.dxil' "$folder/shader-replace/nvidia-od"
    Copy-Item LICENSE,README.md -Destination $folder
    Copy-Item crates/larp-gpu/src/overlay/Inter-OFL.txt "$folder/licenses/Inter-OFL.txt"
    Copy-Item pivo/src/fonts/OFL.txt "$folder/licenses/Archivo-OFL.txt"
    Copy-Item crates/larp-gpu/d3d12ma/LICENSE.txt "$folder/licenses/D3D12MA-LICENSE.txt"
    Copy-Item crates/larp-gpu/d3d12ma/NOTICES.txt "$folder/licenses/D3D12MA-NOTICES.txt"
    Copy-Item crates/larp-ultrawide/CREDITS.txt "$folder/licenses/VI-Ultrawide-CREDITS.txt"
    Copy-Item third-party/opus-1.5.2/COPYING "$folder/licenses/opus-COPYING.txt"
    Copy-Item third-party/libdeflate-1.27/COPYING "$folder/licenses/libdeflate-COPYING.txt"
    foreach ($notice in 'LICENSE-MIT','LICENSE-bcdec','LICENSE-gta6x','THIRD_PARTY_NOTICES.md') {
        $label = $notice.Replace('_','-').Replace('.md','')
        Copy-Item "third-party/fast-bcpack-0.2.0/$notice" "$folder/licenses/fast-bcpack-$label.txt"
    }
    [IO.File]::WriteAllText("$folder/pivo-portable.txt", 'portable')
    [IO.Compression.ZipFile]::CreateFromDirectory($folder, $zipPath, [IO.Compression.CompressionLevel]::Optimal, $true)
    Remove-Item -LiteralPath $stage -Recurse -Force
    $hash = (Get-FileHash -LiteralPath $zipPath).Hash.ToLowerInvariant()
    Set-Content -Path "$zipPath.sha256" -Value "$hash  PIVO-win64.zip" -Encoding ascii
    Write-Output $hash
} finally { Pop-Location }
