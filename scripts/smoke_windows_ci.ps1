# Run the exact built ZIP and shipping-AppId Setup in an ordinary Windows desktop session.
[CmdletBinding(DefaultParameterSetName='Runner')]
param(
    [Parameter(Mandatory,ParameterSetName='Runner')][string] $Python,
    [Parameter(Mandatory,ParameterSetName='Runner')][string] $BuildFolder,
    [Parameter(Mandatory,ParameterSetName='Runner')][string] $LegacySource,
    [Parameter(Mandatory,ParameterSetName='Worker')][string] $WorkerConfig
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

function Get-IntegrityRid {
    $groups = (& whoami.exe /groups /fo csv /nh) -join ' '
    $sid = [regex]::Match($groups, '\bS-1-16-(\d+)\b')
    if (-not $sid.Success) { throw 'Could not determine the Windows token integrity level.' }
    return [int] $sid.Groups[1].Value
}

function Show-DesktopContext {
    param([string] $Label)
    $interactive = [Environment]::UserInteractive
    $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
    $integrity = Get-IntegrityRid
    $runtimeKeys = @(
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
        'HKCU:\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    )
    $runtimes = @($runtimeKeys | ForEach-Object {
        $ver = Get-ItemPropertyValue -LiteralPath $_ -Name pv -ErrorAction SilentlyContinue
        if ($ver -match '^\d+\.\d+\.\d+\.\d+$') { $ver }
    } | Sort-Object -Unique)
    $runtimeText = if ($runtimes.Count) { $runtimes -join ', ' } else { 'not registered in standard keys' }
    Write-Host "$Label Windows desktop: integrity RID=$integrity; interactive=$interactive; session=$session; WebView2=$runtimeText"
    return ($interactive -and $session -gt 0 -and $integrity -ge 8192 -and $integrity -lt 12288)
}

function Invoke-ExactPackageSmoke {
    param([object] $Settings)
    if (-not (Show-DesktopContext 'Smoke')) {
        throw 'Package UI acceptance requires an interactive, non-elevated Windows desktop.'
    }
    Set-Location -LiteralPath $Settings.Repository
    # The limited task does not inherit the build shell's toolcache PATH.
    $nodeDirectory = Split-Path -Parent $Settings.Node
    $env:Path = "$nodeDirectory;$env:Path"
    $env:PYTHONUTF8 = '1'
    & $Settings.Node --version

    $archive = Join-Path $Settings.BuildFolder 'LocalProjectManager-windows-x64.zip'
    $setup = Join-Path $Settings.BuildFolder 'LocalProjectManager-Setup.exe'
    $portableReport = Join-Path $Settings.BuildFolder 'smoke.json'
    $setupReport = Join-Path $Settings.BuildFolder 'setup-smoke.json'
    # Invoke both checks on the same bytes, with no AppId override and output only after success.
    $portable = & $Settings.Python -m scripts.smoke_windows $archive (Join-Path $Settings.Scratch 'portable') --legacy-source $Settings.LegacySource
    $portable | Set-Content -Encoding utf8NoBOM -LiteralPath $portableReport
    $installed = & $Settings.Python -m scripts.smoke_installer $setup $archive (Join-Path $Settings.Scratch 'setup')
    $installed | Set-Content -Encoding utf8NoBOM -LiteralPath $setupReport
    Get-Content -LiteralPath $portableReport,$setupReport
}

if ($PSCmdlet.ParameterSetName -eq 'Worker') {
    $settings = Get-Content -Raw -LiteralPath $WorkerConfig | ConvertFrom-Json
    $result = Join-Path $settings.Scratch 'result.txt'
    $log = Join-Path $settings.Scratch 'smoke-run.log'
    $status = 1
    try {
        Invoke-ExactPackageSmoke $settings *> $log
        $status = 0
    } catch {
        $_ | Out-String | Add-Content -LiteralPath $log
    } finally {
        Set-Content -LiteralPath $result -Value $status -Encoding ascii
    }
    exit $status
}

if ($env:GITHUB_ACTIONS -ne 'true' -or -not $env:RUNNER_TEMP) {
    throw 'This wrapper is only for an isolated GitHub Actions Windows runner.'
}
$taskName = 'PanDian-RC2-Smoke-' + [Guid]::NewGuid().ToString('N')
$scratch = Join-Path $env:RUNNER_TEMP $taskName
New-Item -ItemType Directory -Path $scratch | Out-Null
$settings = @{
    Repository = (Get-Location).ProviderPath
    Python = (Resolve-Path -LiteralPath $Python).ProviderPath
    Node = (Get-Command node.exe -CommandType Application -ErrorAction Stop).Source
    BuildFolder = (Resolve-Path -LiteralPath $BuildFolder).ProviderPath
    LegacySource = (Resolve-Path -LiteralPath $LegacySource).ProviderPath
    Scratch = $scratch
}

if (Show-DesktopContext 'Runner') {
    Invoke-ExactPackageSmoke $settings
    return
}

$configPath = Join-Path $scratch 'config.json'
$settings | ConvertTo-Json | Set-Content -LiteralPath $configPath -Encoding utf8NoBOM
$exe = (Get-Process -Id $PID).Path
$arguments = '-NoLogo -NoProfile -NonInteractive -File "{0}" -WorkerConfig "{1}"' -f $PSCommandPath, $configPath
$action = New-ScheduledTaskAction -Execute $exe -Argument $arguments -WorkingDirectory $settings.Repository
$userSid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$principal = New-ScheduledTaskPrincipal -UserId $userSid -LogonType Interactive -RunLevel Limited
$limits = New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan -Minutes 9)
$registered = $false
try {
    Register-ScheduledTask -TaskName $taskName -Action $action -Principal $principal -Settings $limits | Out-Null
    $registered = $true
    Start-ScheduledTask -TaskName $taskName
    $result = Join-Path $scratch 'result.txt'
    $log = Join-Path $scratch 'smoke-run.log'
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    while (-not (Test-Path -LiteralPath $result) -and $deadline.Elapsed.TotalMinutes -lt 10) {
        Start-Sleep -Seconds 1
    }
    if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log }
    if (-not (Test-Path -LiteralPath $result)) {
        $info = Get-ScheduledTaskInfo -TaskName $taskName
        throw "The limited desktop smoke did not finish; Task Scheduler result=$($info.LastTaskResult)."
    }
    if ((Get-Content -Raw -LiteralPath $result).Trim() -ne '0') {
        throw 'The limited desktop smoke failed; see the diagnostic output above.'
    }
} finally {
    if ($registered) {
        Stop-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
        Unregister-ScheduledTask -TaskName $taskName -Confirm:$false
    }
}
