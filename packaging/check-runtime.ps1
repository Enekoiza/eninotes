# Fails if an installed program needs the Visual C++ runtime, which a clean
# Windows does not have and the installer does not carry.
param(
    [string[]]$Programs = @(
        'target/release/eninotes-desktop.exe',
        'target/release/eninotes-mcp.exe'
    )
)
$ErrorActionPreference = 'Stop'

foreach ($program in $Programs) {
    $bytes = [IO.File]::ReadAllBytes((Resolve-Path $program))
    $text = [Text.Encoding]::ASCII.GetString($bytes)
    if ($text -match 'VCRUNTIME\d+(_\d+)?\.dll') {
        throw "$program needs $($Matches[0])"
    }
    Write-Output "$program needs no Visual C++ runtime"
}
