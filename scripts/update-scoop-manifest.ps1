<#
.SYNOPSIS
    Validates or updates bucket/whisper-flow.json Scoop manifest from SHA256SUMS.txt.
.DESCRIPTION
    Reproducibly syncs release version, GitHub Release asset URLs, and 64-hex SHA256
    checksums into bucket/whisper-flow.json. Use -CheckOnly in CI to verify manifest
    JSON syntax and required Scoop structure without modifying the file.
#>
[CmdletBinding()]
param(
    [string]$Version = "",
    [string]$ChecksumsPath = "release-artifacts/SHA256SUMS.txt",
    [string]$ManifestPath = "bucket/whisper-flow.json",
    [switch]$CheckOnly
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Assert-ManifestSchema {
    param($Manifest)

    foreach ($field in @("version", "description", "homepage", "license", "architecture", "installer", "uninstaller", "bin", "shortcuts", "checkver", "autoupdate")) {
        if ($null -eq $Manifest.PSObject.Properties[$field]) {
            throw "Scoop manifest is missing required field '$field'"
        }
    }
    if ($Manifest.version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') {
        throw "Invalid semver in Scoop manifest: '$($Manifest.version)'"
    }
    $arch = $Manifest.architecture.'64bit'
    if ($null -eq $arch) {
        throw "Scoop manifest missing architecture.64bit"
    }
    $urls = @($arch.url)
    $hashes = @($arch.hash)
    if ($urls.Count -ne 2 -or $hashes.Count -ne 2) {
        throw "Scoop manifest architecture.64bit must have 2 URLs and 2 hashes (got $($urls.Count) URLs, $($hashes.Count) hashes)"
    }
    $expectedInstaller = "https://github.com/Alan79529/whisper-flow/releases/download/v$($Manifest.version)/WhisperFlow_$($Manifest.version)_x64-setup.exe#/setup.exe"
    $expectedDoctor = "https://github.com/Alan79529/whisper-flow/releases/download/v$($Manifest.version)/whisper-flow-doctor.exe"
    if ($urls[0] -ne $expectedInstaller) {
        throw "Scoop manifest url[0] mismatch: expected '$expectedInstaller', got '$($urls[0])'"
    }
    if ($urls[1] -ne $expectedDoctor) {
        throw "Scoop manifest url[1] mismatch: expected '$expectedDoctor', got '$($urls[1])'"
    }
    foreach ($h in $hashes) {
        if ($h -notmatch '^[0-9a-f]{64}$') {
            throw "Scoop manifest hash must be 64 lowercase hex chars (got '$h')"
        }
    }
}

if (-not (Test-Path -LiteralPath $ManifestPath)) {
    throw "Scoop manifest not found at $ManifestPath"
}

$manifest = Get-Content -Raw -LiteralPath $ManifestPath | ConvertFrom-Json

if ($CheckOnly) {
    Assert-ManifestSchema -Manifest $manifest
    Write-Host "[scoop] Manifest schema valid: $ManifestPath (v$($manifest.version))"
    exit 0
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    throw "-Version is required when updating Scoop manifest (or pass -CheckOnly)"
}
$cleanVersion = $Version.Trim().TrimStart('v')
if ($cleanVersion -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') {
    throw "Invalid -Version '$Version' (expected semver like 0.2.0)"
}
if (-not (Test-Path -LiteralPath $ChecksumsPath)) {
    throw "SHA256SUMS.txt not found at $ChecksumsPath"
}

$checksums = @{}
foreach ($rawLine in (Get-Content -LiteralPath $ChecksumsPath)) {
    $line = $rawLine.Trim()
    if ([string]::IsNullOrWhiteSpace($line)) {
        continue
    }
    $m = [regex]::Match($line, '^([0-9a-fA-F]{64})\s+\*?(.+)$')
    if (-not $m.Success) {
        throw "Malformed checksum line in ${ChecksumsPath}: '$line'"
    }
    $checksums[$m.Groups[2].Value.Trim()] = $m.Groups[1].Value.ToLowerInvariant()
}

$installerName = "WhisperFlow_${cleanVersion}_x64-setup.exe"
$doctorName = "whisper-flow-doctor.exe"
foreach ($name in @($installerName, $doctorName)) {
    if (-not $checksums.ContainsKey($name)) {
        throw "SHA256SUMS.txt is missing required entry '$name'"
    }
}

$manifest.version = $cleanVersion
$manifest.architecture.'64bit'.url = @(
    "https://github.com/Alan79529/whisper-flow/releases/download/v${cleanVersion}/${installerName}#/setup.exe",
    "https://github.com/Alan79529/whisper-flow/releases/download/v${cleanVersion}/${doctorName}"
)
$manifest.architecture.'64bit'.hash = @(
    $checksums[$installerName],
    $checksums[$doctorName]
)

Assert-ManifestSchema -Manifest $manifest

$jsonOut = ($manifest | ConvertTo-Json -Depth 10) -replace "`r`n", "`n"
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$resolvedTarget = (Resolve-Path -LiteralPath $ManifestPath).Path
[System.IO.File]::WriteAllText($resolvedTarget, ($jsonOut + "`n"), $utf8NoBom)
Write-Host "[scoop] Updated $ManifestPath to v$cleanVersion with verified SHA256SUMS"
