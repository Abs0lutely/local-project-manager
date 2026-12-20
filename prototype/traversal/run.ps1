param([switch]$QualityOnly, [switch]$Offline, [ValidateRange(3, 25)][int]$Rounds = 5)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$work = (New-Item -ItemType Directory -Path (Join-Path $repo 'build/d07') -Force).FullName
$existingCache = Join-Path $repo 'build/d06/cargo'
$env:CARGO_HOME = if (Test-Path -LiteralPath $existingCache) { $existingCache } else {
    (New-Item -ItemType Directory -Path (Join-Path $work 'cargo') -Force).FullName
}
$env:CARGO_TARGET_DIR = (New-Item -ItemType Directory -Path (Join-Path $work 'target') -Force).FullName
$env:PYTHONUTF8 = '1'

Push-Location $repo
try {
    $cargoArgs = @('build', '--release', '--locked', '--manifest-path', 'prototype/traversal/Cargo.toml')
    if ($Offline) { $cargoArgs += '--offline' }
    & cargo @cargoArgs
    if ($LASTEXITCODE) { throw 'Rust 遍历原型编译失败。' }

    $pythonArgs = @('-m', 'prototype.traversal.compare', '--rounds', $Rounds)
    if ($QualityOnly) { $pythonArgs += '--quality-only' }
    & './.venv/Scripts/python.exe' @pythonArgs
    if ($LASTEXITCODE) { throw '目录事实与识别对照失败。' }
} finally {
    Pop-Location
}
