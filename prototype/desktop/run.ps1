param([switch]$BuildOnly, [switch]$NoBuild, [switch]$Offline)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$python = Join-Path $repo '.venv/Scripts/python.exe'
$work = (New-Item -ItemType Directory -Path (Join-Path $repo 'build/d06') -Force).FullName
$env:CARGO_HOME = (New-Item -ItemType Directory -Path (Join-Path $work 'cargo') -Force).FullName
$env:CARGO_TARGET_DIR = (New-Item -ItemType Directory -Path (Join-Path $work 'target') -Force).FullName
$env:npm_config_cache = (New-Item -ItemType Directory -Path (Join-Path $work 'npm') -Force).FullName
$env:TEMP = (New-Item -ItemType Directory -Path (Join-Path $work 'temp') -Force).FullName
$env:TMP = $env:TEMP

Push-Location $PSScriptRoot
try {
    if (-not $NoBuild) {
        if (!(Test-Path 'node_modules/typescript/bin/tsc')) {
            $npmArgs = @('ci', '--registry=https://registry.npmjs.org', '--ignore-scripts', '--no-audit', '--no-fund')
            if ($Offline) { $npmArgs += '--offline' }
            & npm.cmd @npmArgs
            if ($LASTEXITCODE) { throw 'TypeScript 依赖安装失败。' }
        }
        & npm.cmd run build
        if ($LASTEXITCODE) { throw 'TypeScript 编译失败。' }
        $cargoArgs = @('build', '--locked', '-j', '4', '--manifest-path', 'src-tauri/Cargo.toml')
        if ($Offline) { $cargoArgs += '--offline' }
        & cargo @cargoArgs
        if ($LASTEXITCODE) { throw 'Tauri 原型编译失败。' }
    }

    if (-not $BuildOnly) {
        $session = Join-Path $work ('fixture-' + [guid]::NewGuid().ToString('N'))
        $env:PYTHONPATH = $repo
        & $python fixture.py $session
        if ($LASTEXITCODE) { throw '隔离样本创建失败。' }
        & (Join-Path $env:CARGO_TARGET_DIR 'debug/lpm-desktop-prototype.exe') $session
        if ($LASTEXITCODE) { throw '原型运行失败，请检查上面的运行日志和 WebView2 Runtime。' }
    }
} finally {
    Pop-Location
}
