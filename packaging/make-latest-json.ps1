<#
.SYNOPSIS
  Writes the manifest the app's updater reads (latest.json) for a release.

.DESCRIPTION
  GitHub does not produce this file. The updater looks for it at
  https://github.com/<repo>/releases/latest/download/latest.json, compares its
  version with the running one and, if it is newer, downloads the MSI and
  checks it against the signature.
#>
param(
    # The signed installer; its .sig file must sit next to it.
    [Parameter(Mandatory)] [string] $Msi,
    # The release tag, such as v0.2.0.
    [Parameter(Mandatory)] [string] $Tag,
    # owner/name on GitHub.
    [Parameter(Mandatory)] [string] $Repo,
    [Parameter(Mandatory)] [string] $Out,
    [string] $Notes = ''
)

$ErrorActionPreference = 'Stop'

$signaturePath = "$Msi.sig"
if (-not (Test-Path -LiteralPath $Msi)) { throw "Missing installer: $Msi" }
if (-not (Test-Path -LiteralPath $signaturePath)) { throw "Missing signature: $signaturePath" }

$version = $Tag.TrimStart('v')
$file = Split-Path -Leaf $Msi
if ($file -match '\s') { throw "The installer name has spaces, which GitHub rewrites: $file" }

$manifest = [ordered]@{
    version  = $version
    notes    = $Notes
    pub_date = [DateTime]::UtcNow.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'")
    platforms = [ordered]@{
        'windows-x86_64' = [ordered]@{
            url       = "https://github.com/$Repo/releases/download/$Tag/$file"
            signature = (Get-Content -LiteralPath $signaturePath -Raw).Trim()
            format    = 'wix'
        }
    }
}

# UTF-8 without a byte order mark, which the updater's JSON parser rejects.
$json = $manifest | ConvertTo-Json -Depth 5
[System.IO.File]::WriteAllText($Out, $json, (New-Object System.Text.UTF8Encoding($false)))
