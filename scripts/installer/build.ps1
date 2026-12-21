[CmdletBinding()]
param(
    [string]$Payload = 'build/desktop-fix/payload',
    [string]$Output = 'build/desktop-fix',
    [string]$Compiler = 'build/setup/inno/ISCC.exe',
    [string]$AppId = 'LocalProjectManager.Desktop',
    [string]$AppName,
    [string]$EnvironmentKey = 'Environment'
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
Push-Location $root
try {
    $payloadPath = (Resolve-Path -LiteralPath $Payload).Path
    $compilerPath = (Resolve-Path -LiteralPath $Compiler).Path
    $outputPath = (New-Item -ItemType Directory -Force -Path $Output).FullName
    foreach ($file in 'LocalProjectManager.exe', 'lpm.exe', 'LpmWindow.exe', 'build-info.json') {
        if (-not (Test-Path -LiteralPath (Join-Path $payloadPath $file) -PathType Leaf)) {
            throw "Missing installer payload: $file"
        }
    }
    $version = (Get-Content -Raw -LiteralPath (Join-Path $payloadPath 'build-info.json') | ConvertFrom-Json).version
    if ($version -notmatch '^\d+\.\d+\.\d+(?:[a-zA-Z0-9.+-]*)$') {
        throw 'The payload must specify a valid version in build-info.json.'
    }
    $fileVersion = [regex]::Match($version, '^\d+\.\d+\.\d+').Value + '.0'
    $defines = @("/DPayload=$payloadPath", "/DOutputPath=$outputPath", "/DAppId=$AppId",
        "/DEnvironmentKey=$EnvironmentKey", "/DAppVersion=$version", "/DFileVersion=$fileVersion")
    if ($AppName) {
        $defines += "/DAppName=$AppName"
    }
    & $compilerPath @defines (Join-Path $PSScriptRoot 'local-project-manager.iss')
    if ($LASTEXITCODE -ne 0) {
        throw "Inno Setup exited with code $LASTEXITCODE."
    }
    $setup = Join-Path $outputPath 'LocalProjectManager-Setup.exe'
    $hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
    Set-Content -LiteralPath "$setup.sha256" -Encoding ascii -Value "$hash  LocalProjectManager-Setup.exe"
    Write-Output $setup
} finally {
    Pop-Location
}
