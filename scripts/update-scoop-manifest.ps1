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
    [switch]$CheckOnly,
    [switch]$AllowPlaceholderHash
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Read-ChecksumsMap {
    param([string]$Path)

    if (-not (Test-Path -LiteralPath $Path)) {
        throw "SHA256SUMS.txt not found at $Path"
    }
    $map = @{}
    foreach ($rawLine in (Get-Content -LiteralPath $Path)) {
        $line = $rawLine.Trim()
        if ([string]::IsNullOrWhiteSpace($line)) {
            continue
        }
        $m = [regex]::Match($line, '^([0-9a-fA-F]{64})\s+\*?(.+)$')
        if (-not $m.Success) {
            throw "Malformed checksum line in ${Path}: '$line'"
        }
        $map[$m.Groups[2].Value.Trim()] = $m.Groups[1].Value.ToLowerInvariant()
    }
    return $map
}

function Assert-ManifestSchema {
    param(
        $Manifest,
        [string]$ExpectedVersion = "",
        [switch]$AllowPlaceholderHash,
        [string]$ChecksumsPath = "",
        [switch]$RequireChecksumMatch
    )

    foreach ($field in @("version", "description", "homepage", "license", "architecture", "installer", "uninstaller", "bin", "shortcuts", "checkver", "autoupdate")) {
        if ($null -eq $Manifest.PSObject.Properties[$field]) {
            throw "Scoop manifest is missing required field '$field'"
        }
    }
    if ($Manifest.version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') {
        throw "Invalid semver in Scoop manifest: '$($Manifest.version)'"
    }
    if (-not [string]::IsNullOrWhiteSpace($ExpectedVersion) -and $Manifest.version -ne $ExpectedVersion) {
        throw "Scoop manifest version '$($Manifest.version)' does not match expected version '$ExpectedVersion'"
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
        if ($h -match '^0{64}$' -and -not $AllowPlaceholderHash) {
            throw "Scoop manifest hash is an all-zero placeholder; pass -AllowPlaceholderHash only for checked-in template validation"
        }
    }

    $autoupdate = $Manifest.autoupdate
    if ($null -eq $autoupdate.PSObject.Properties["architecture"] -or $null -eq $autoupdate.architecture.'64bit') {
        throw "Scoop manifest missing autoupdate.architecture.64bit"
    }
    $autoUrls = @($autoupdate.architecture.'64bit'.url)
    if ($autoUrls.Count -ne 2) {
        throw "Scoop manifest autoupdate.architecture.64bit must have 2 URLs (got $($autoUrls.Count))"
    }
    $expectedAutoInstaller = 'https://github.com/Alan79529/whisper-flow/releases/download/v$version/WhisperFlow_$version_x64-setup.exe#/setup.exe'
    $expectedAutoDoctor = 'https://github.com/Alan79529/whisper-flow/releases/download/v$version/whisper-flow-doctor.exe'
    if ($autoUrls[0] -ne $expectedAutoInstaller) {
        throw "Scoop manifest autoupdate url[0] mismatch: expected '$expectedAutoInstaller', got '$($autoUrls[0])'"
    }
    if ($autoUrls[1] -ne $expectedAutoDoctor) {
        throw "Scoop manifest autoupdate url[1] mismatch: expected '$expectedAutoDoctor', got '$($autoUrls[1])'"
    }
    if ($null -eq $autoupdate.PSObject.Properties["hash"]) {
        throw "Scoop manifest missing autoupdate.hash"
    }
    $expectedHashUrl = '$baseurl/SHA256SUMS.txt'
    if ($autoupdate.hash.url -ne $expectedHashUrl) {
        throw "Scoop manifest autoupdate.hash.url mismatch: expected '$expectedHashUrl', got '$($autoupdate.hash.url)'"
    }
    $hashRegex = [string]$autoupdate.hash.regex
    if ([string]::IsNullOrWhiteSpace($hashRegex) -or ($hashRegex -notlike '*$sha256*') -or ($hashRegex -notlike '*$basename*')) {
        throw "Scoop manifest autoupdate.hash.regex must be non-empty and contain `$sha256 and `$basename (got '$hashRegex')"
    }

    if ($RequireChecksumMatch) {
        $checksums = Read-ChecksumsMap -Path $ChecksumsPath
        $installerName = "WhisperFlow_$($Manifest.version)_x64-setup.exe"
        $doctorName = "whisper-flow-doctor.exe"
        foreach ($name in @($installerName, $doctorName)) {
            if (-not $checksums.ContainsKey($name)) {
                throw "SHA256SUMS.txt is missing required entry '$name'"
            }
        }
        if ($hashes[0] -ne $checksums[$installerName]) {
            throw "Scoop manifest hash[0] mismatch for ${installerName}: expected '$($checksums[$installerName])', got '$($hashes[0])'"
        }
        if ($hashes[1] -ne $checksums[$doctorName]) {
            throw "Scoop manifest hash[1] mismatch for ${doctorName}: expected '$($checksums[$doctorName])', got '$($hashes[1])'"
        }
    }
}

if (-not (Test-Path -LiteralPath $ManifestPath)) {
    throw "Scoop manifest not found at $ManifestPath"
}

$manifest = Get-Content -Raw -LiteralPath $ManifestPath | ConvertFrom-Json
$expectedVersion = ""
if (-not [string]::IsNullOrWhiteSpace($Version)) {
    $expectedVersion = $Version.Trim().TrimStart('v')
}

if ($CheckOnly) {
    $requireChecksumMatch = $PSBoundParameters.ContainsKey('ChecksumsPath')
    Assert-ManifestSchema -Manifest $manifest -ExpectedVersion $expectedVersion -AllowPlaceholderHash:$AllowPlaceholderHash -ChecksumsPath $ChecksumsPath -RequireChecksumMatch:$requireChecksumMatch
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

$checksums = Read-ChecksumsMap -Path $ChecksumsPath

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

Assert-ManifestSchema -Manifest $manifest -ExpectedVersion $cleanVersion

$jsonOut = ($manifest | ConvertTo-Json -Depth 10) -replace "`r`n", "`n"
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$resolvedTarget = (Resolve-Path -LiteralPath $ManifestPath).Path
[System.IO.File]::WriteAllText($resolvedTarget, ($jsonOut + "`n"), $utf8NoBom)
Write-Host "[scoop] Updated $ManifestPath to v$cleanVersion with verified SHA256SUMS"
