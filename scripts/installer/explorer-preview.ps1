param([Parameter(Mandatory = $true)][string]$Directory)

& (Join-Path $PSScriptRoot 'lpm.exe') scan --preview -- $Directory
Read-Host 'Press Enter to close' | Out-Null
