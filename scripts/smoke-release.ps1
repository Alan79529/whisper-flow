<#
.SYNOPSIS
    Real-artifact Windows release smoke verification for WhisperFlow.
.DESCRIPTION
    Verifies version consistency, SHA256SUMS.txt integrity, silent NSIS installation
    into an isolated temp directory, installed payload files, whisper-flow-doctor.exe
    structured JSON output, clean desktop binary launch & shutdown with zero orphan
    processes, and clean temp uninstallation.
#>
[CmdletBinding()]
param(
    [string]$ArtifactsDir = "release-artifacts",
    [string]$Version = "",
    [switch]$StageFromTarget,
    [switch]$KeepTemp,
    [switch]$AllowOverwriteExistingInstall
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Resolve-RepoRoot {
    return (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
}

function Assert-VersionParity {
    param(
        [string]$RepoRoot,
        [string]$RequestedVersion
    )

    $pkgPath = Join-Path $RepoRoot "package.json"
    $tauriPath = Join-Path $RepoRoot "src-tauri\tauri.conf.json"
    $cargoPath = Join-Path $RepoRoot "src-tauri\Cargo.toml"
    $typesPath = Join-Path $RepoRoot "src\types.ts"
    $scoopPath = Join-Path $RepoRoot "bucket\whisper-flow.json"

    $pkgVersion = (Get-Content -Raw $pkgPath | ConvertFrom-Json).version.Trim()
    $tauriVersion = (Get-Content -Raw $tauriPath | ConvertFrom-Json).version.Trim()
    $scoopVersion = (Get-Content -Raw $scoopPath | ConvertFrom-Json).version.Trim()

    $cargoRaw = Get-Content -Raw $cargoPath
    $pkgSection = [regex]::Match($cargoRaw, '(?ms)^\[package\]\s*(.*?)(?=^\[|\z)')
    if (-not $pkgSection.Success) {
        throw "Could not find [package] section in $cargoPath"
    }
    $cargoMatch = [regex]::Match($pkgSection.Groups[1].Value, '(?m)^version\s*=\s*"([^"]+)"')
    if (-not $cargoMatch.Success) {
        throw "Could not parse package version in $cargoPath"
    }
    $cargoVersion = $cargoMatch.Groups[1].Value.Trim()

    $typesRaw = Get-Content -Raw $typesPath
    $typesMatch = [regex]::Match($typesRaw, 'export\s+const\s+APP_VERSION\s*=\s*"([^"]+)"')
    if (-not $typesMatch.Success) {
        throw "Could not parse APP_VERSION in $typesPath"
    }
    $typesVersion = $typesMatch.Groups[1].Value.Trim()

    if (($pkgVersion -ne $cargoVersion) -or ($pkgVersion -ne $tauriVersion) -or ($pkgVersion -ne $typesVersion) -or ($pkgVersion -ne $scoopVersion)) {
        throw "Version mismatch: package.json=$pkgVersion, Cargo.toml=$cargoVersion, tauri.conf.json=$tauriVersion, src/types.ts=$typesVersion, bucket/whisper-flow.json=$scoopVersion"
    }
    if (-not [string]::IsNullOrWhiteSpace($RequestedVersion) -and $RequestedVersion.Trim() -ne $pkgVersion) {
        throw "Requested -Version '$RequestedVersion' does not match repo manifest version '$pkgVersion'."
    }
    return $pkgVersion
}

function Get-RegistryPropertyValue {
    param(
        $Properties,
        [string]$Name
    )
    if ($null -eq $Properties) {
        return $null
    }
    $prop = $Properties.PSObject.Properties[$Name]
    if ($null -eq $prop) {
        return $null
    }
    return $prop.Value
}

function Test-PathIsUnderTemp {
    param([string]$Path)

    if ([string]::IsNullOrWhiteSpace($Path)) {
        return $false
    }
    try {
        $tempRoot = [System.IO.Path]::GetFullPath($env:TEMP).TrimEnd('\', '/') + '\'
        $full = [System.IO.Path]::GetFullPath($Path.Trim().Trim('"')).TrimEnd('\', '/') + '\'
        return $full.StartsWith($tempRoot, [System.StringComparison]::OrdinalIgnoreCase)
    } catch {
        return $false
    }
}

function Get-InstallLocationFromUninstallEntry {
    param($Entry)

    $installLocation = [string](Get-RegistryPropertyValue -Properties $Entry -Name "InstallLocation")
    if (-not [string]::IsNullOrWhiteSpace($installLocation)) {
        return $installLocation.Trim().Trim('"')
    }
    $uninstallString = [string](Get-RegistryPropertyValue -Properties $Entry -Name "UninstallString")
    if ([string]::IsNullOrWhiteSpace($uninstallString)) {
        return ""
    }
    $trimmed = $uninstallString.Trim()
    if ($trimmed.StartsWith('"')) {
        $endQuote = $trimmed.IndexOf('"', 1)
        if ($endQuote -gt 1) {
            return (Split-Path -Parent $trimmed.Substring(1, $endQuote - 1))
        }
    }
    $exeMatch = [regex]::Match($trimmed, '^(.*?uninstall\.exe)', 'IgnoreCase')
    if ($exeMatch.Success) {
        return (Split-Path -Parent $exeMatch.Groups[1].Value.Trim().Trim('"'))
    }
    return ""
}

function Assert-SmokePreflight {
    param([switch]$AllowOverwriteExistingInstall)

    $running = @(Get-Process -Name "whisper-flow" -ErrorAction SilentlyContinue)
    if ($running.Count -gt 0) {
        $pids = ($running | ForEach-Object { $_.Id }) -join ", "
        throw "WhisperFlow is already running (PID $pids). Close the running instance first so the single-instance plugin does not cause a false startup failure."
    }

    $uninstallRoot = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall"
    $entries = @()
    $directKey = Join-Path $uninstallRoot "WhisperFlow"
    if (Test-Path -LiteralPath $directKey) {
        $entries += Get-ItemProperty -LiteralPath $directKey
    }
    if (Test-Path -LiteralPath $uninstallRoot) {
        foreach ($key in @(Get-ChildItem -LiteralPath $uninstallRoot -ErrorAction SilentlyContinue)) {
            $props = Get-ItemProperty -LiteralPath $key.PSPath -ErrorAction SilentlyContinue
            $displayName = [string](Get-RegistryPropertyValue -Properties $props -Name "DisplayName")
            if ($displayName -eq "WhisperFlow") {
                $entries += $props
            }
        }
    }

    foreach ($entry in $entries) {
        $location = Get-InstallLocationFromUninstallEntry -Entry $entry
        $isTempInstall = Test-PathIsUnderTemp -Path $location
        if (-not $isTempInstall -and -not $AllowOverwriteExistingInstall) {
            $shown = if ([string]::IsNullOrWhiteSpace($location)) { "(unknown location)" } else { $location }
            throw "An existing WhisperFlow installation was found at $shown. Refusing to clobber the real installation and shortcuts. Uninstall it first, or re-run with -AllowOverwriteExistingInstall if you intentionally want to overwrite it."
        }
    }
}

function Read-ChecksumsMap {
    param([string]$ChecksumsPath)

    if (-not (Test-Path -LiteralPath $ChecksumsPath)) {
        throw "SHA256SUMS.txt not found at $ChecksumsPath"
    }
    $map = @{}
    foreach ($rawLine in (Get-Content -LiteralPath $ChecksumsPath)) {
        $line = $rawLine.Trim()
        if ([string]::IsNullOrWhiteSpace($line)) {
            continue
        }
        $m = [regex]::Match($line, '^([0-9a-fA-F]{64})\s+\*?(.+)$')
        if (-not $m.Success) {
            throw "Malformed line in SHA256SUMS.txt: '$line'"
        }
        $map[$m.Groups[2].Value.Trim()] = $m.Groups[1].Value.ToLowerInvariant()
    }
    return $map
}

function Invoke-DoctorCheck {
    param(
        [string]$DoctorExe,
        [string]$ExpectedVersion,
        [string]$IsolatedLocalAppData,
        [string]$Label
    )

    Write-Host "[smoke] Running $Label --json --skip-sha256 --locale en ..."
    $prevLocalAppData = $env:LOCALAPPDATA
    $prevHttpProxy = $env:HTTP_PROXY
    $prevHttpsProxy = $env:HTTPS_PROXY
    $prevAllProxy = $env:ALL_PROXY
    $prevNoProxy = $env:NO_PROXY
    $prevHttpProxyLower = $env:http_proxy
    $prevHttpsProxyLower = $env:https_proxy
    $prevAllProxyLower = $env:all_proxy
    $prevNoProxyLower = $env:no_proxy
    try {
        $env:LOCALAPPDATA = $IsolatedLocalAppData
        $env:HTTP_PROXY = ""
        $env:HTTPS_PROXY = ""
        $env:ALL_PROXY = ""
        $env:NO_PROXY = "127.0.0.1,localhost"
        $env:http_proxy = ""
        $env:https_proxy = ""
        $env:all_proxy = ""
        $env:no_proxy = "127.0.0.1,localhost"

        $stdoutLines = & $DoctorExe --json --skip-sha256 --locale en
        $exitCode = $LASTEXITCODE
    } finally {
        $env:LOCALAPPDATA = $prevLocalAppData
        $env:HTTP_PROXY = $prevHttpProxy
        $env:HTTPS_PROXY = $prevHttpsProxy
        $env:ALL_PROXY = $prevAllProxy
        $env:NO_PROXY = $prevNoProxy
        $env:http_proxy = $prevHttpProxyLower
        $env:https_proxy = $prevHttpsProxyLower
        $env:all_proxy = $prevAllProxyLower
        $env:no_proxy = $prevNoProxyLower
    }

    if ($exitCode -notin @(0, 1)) {
        throw "$Label exited with unexpected code $exitCode (expected 0 or 1)"
    }

    $jsonText = ($stdoutLines -join "`n").Trim()
    if ([string]::IsNullOrWhiteSpace($jsonText)) {
        throw "$Label produced empty stdout"
    }
    $report = $jsonText | ConvertFrom-Json

    if ($report.version -ne $ExpectedVersion) {
        throw "$Label version mismatch: expected '$ExpectedVersion', got '$($report.version)'"
    }
    if ($report.locale -ne "en") {
        throw "$Label locale mismatch: expected 'en', got '$($report.locale)'"
    }
    if ($report.overall -notin @("pass", "warn", "fail")) {
        throw "$Label invalid overall status: '$($report.overall)'"
    }

    $expectedIds = @(
        "microphone",
        "proxy_port",
        "gpu_vram",
        "model_integrity",
        "asr_kora_health",
        "storage_health"
    )
    $actualIds = @($report.checks | ForEach-Object { $_.id })
    if (($actualIds -join ",") -ne ($expectedIds -join ",")) {
        throw "$Label check IDs mismatch: got [$($actualIds -join ', ')]"
    }

    $sum = [int]$report.pass_count + [int]$report.warn_count + [int]$report.fail_count
    if ($sum -ne $expectedIds.Count) {
        throw "$Label counts do not sum to $($expectedIds.Count) (pass=$($report.pass_count), warn=$($report.warn_count), fail=$($report.fail_count))"
    }

    $expectedExit = if ([int]$report.fail_count -gt 0) { 1 } else { 0 }
    if ($exitCode -ne $expectedExit) {
        throw "$Label exit code ($exitCode) does not match fail_count ($($report.fail_count))"
    }

    foreach ($check in @($report.checks)) {
        if ($check.id -eq "microphone") {
            continue
        }
        if ($check.status -eq "fail") {
            throw "$Label check '$($check.id)' must not fail (got '$($check.status)': $($check.summary))"
        }
    }

    $storageCheck = $report.checks | Where-Object { $_.id -eq "storage_health" } | Select-Object -First 1
    if (-not $storageCheck -or $storageCheck.status -ne "pass") {
        throw "$Label storage_health check must pass in isolated temp directory (got '$($storageCheck.status)')"
    }

    Write-Host "[smoke] $Label JSON valid (overall=$($report.overall), pass=$($report.pass_count), warn=$($report.warn_count), fail=$($report.fail_count), exit=$exitCode)"
}

$repoRoot = Resolve-RepoRoot
$resolvedVersion = Assert-VersionParity -RepoRoot $repoRoot -RequestedVersion $Version
Write-Host "[smoke] Version parity verified: v$resolvedVersion"
Assert-SmokePreflight -AllowOverwriteExistingInstall:$AllowOverwriteExistingInstall

$artifactsFull = if ([System.IO.Path]::IsPathRooted($ArtifactsDir)) {
    $ArtifactsDir
} else {
    Join-Path $repoRoot $ArtifactsDir
}

$installerName = "WhisperFlow_${resolvedVersion}_x64-setup.exe"
$doctorName = "whisper-flow-doctor.exe"

if ($StageFromTarget) {
    Write-Host "[smoke] Staging artifacts from src-tauri\target\release into $artifactsFull ..."
    New-Item -ItemType Directory -Force -Path $artifactsFull | Out-Null
    $nsisSrc = Join-Path $repoRoot "src-tauri\target\release\bundle\nsis\$installerName"
    $doctorSrc = Join-Path $repoRoot "src-tauri\target\release\$doctorName"
    if (-not (Test-Path -LiteralPath $nsisSrc)) {
        throw "Built NSIS installer not found at $nsisSrc. Run 'npx --yes @tauri-apps/cli@2 build --bundles nsis' first."
    }
    if (-not (Test-Path -LiteralPath $doctorSrc)) {
        throw "Built doctor CLI not found at $doctorSrc. Run 'cargo build --release --manifest-path src-tauri/Cargo.toml --bin whisper-flow-doctor' first."
    }
    Copy-Item -LiteralPath $nsisSrc -Destination (Join-Path $artifactsFull $installerName) -Force
    Copy-Item -LiteralPath $doctorSrc -Destination (Join-Path $artifactsFull $doctorName) -Force

    $lines = foreach ($name in @($installerName, $doctorName)) {
        $h = (Get-FileHash -LiteralPath (Join-Path $artifactsFull $name) -Algorithm SHA256).Hash.ToLowerInvariant()
        "$h  $name"
    }
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText(
        (Join-Path $artifactsFull "SHA256SUMS.txt"),
        (($lines -join "`n") + "`n"),
        $utf8NoBom
    )
}

$installerPath = Join-Path $artifactsFull $installerName
$doctorPath = Join-Path $artifactsFull $doctorName
$checksumsPath = Join-Path $artifactsFull "SHA256SUMS.txt"

$checksums = Read-ChecksumsMap -ChecksumsPath $checksumsPath
foreach ($requiredFile in @($installerName, $doctorName)) {
    $filePath = Join-Path $artifactsFull $requiredFile
    if (-not (Test-Path -LiteralPath $filePath)) {
        throw "Release artifact missing: $filePath"
    }
    if (-not $checksums.ContainsKey($requiredFile)) {
        throw "SHA256SUMS.txt is missing entry for '$requiredFile'"
    }
    $actualHash = (Get-FileHash -LiteralPath $filePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualHash -ne $checksums[$requiredFile]) {
        throw "SHA256 mismatch for $requiredFile! Expected $($checksums[$requiredFile]), got $actualHash"
    }
    Write-Host "[smoke] SHA256 verified: $requiredFile ($actualHash)"
}

$runId = [guid]::NewGuid().ToString("N")
$tempInstall = Join-Path $env:TEMP "wf-smoke-install-$runId"
$tempData = Join-Path $env:TEMP "wf-smoke-data-$runId"
New-Item -ItemType Directory -Force -Path $tempInstall | Out-Null
New-Item -ItemType Directory -Force -Path $tempData | Out-Null

$hadError = $true
try {
    # 1. Verify standalone whisper-flow-doctor.exe release asset
    Invoke-DoctorCheck -DoctorExe $doctorPath -ExpectedVersion $resolvedVersion -IsolatedLocalAppData $tempData -Label "standalone whisper-flow-doctor.exe"

    # 2. Silent install NSIS package into isolated directory
    Write-Host "[smoke] Silently installing $installerName into $tempInstall ..."
    $installProc = Start-Process -FilePath $installerPath -ArgumentList @("/S", "/D=$tempInstall") -PassThru
    if (-not $installProc.WaitForExit(120000)) {
        try { $installProc.Kill() } catch { }
        throw "Silent NSIS installer timed out after 120 seconds"
    }
    if ($installProc.ExitCode -ne 0) {
        throw "Silent NSIS installer failed with exit code $($installProc.ExitCode)"
    }

    # 3. Verify installed payload files
    $installedApp = Join-Path $tempInstall "whisper-flow.exe"
    $installedDoctor = Join-Path $tempInstall "whisper-flow-doctor.exe"
    $installedUninst = Join-Path $tempInstall "uninstall.exe"

    foreach ($payload in @($installedApp, $installedDoctor, $installedUninst)) {
        if (-not (Test-Path -LiteralPath $payload)) {
            throw "Installed payload file missing: $payload"
        }
        $len = (Get-Item -LiteralPath $payload).Length
        if ($len -le 0) {
            throw "Installed payload file is empty: $payload"
        }
        Write-Host "[smoke] Installed payload OK: $(Split-Path -Leaf $payload) ($len bytes)"
    }

    # 4. Verify installed whisper-flow-doctor.exe inside temp install dir
    Invoke-DoctorCheck -DoctorExe $installedDoctor -ExpectedVersion $resolvedVersion -IsolatedLocalAppData $tempData -Label "installed whisper-flow-doctor.exe"

    # 5. Seed isolated settings (auto_start_engine = false) so smoke launch never spawns a GPU server
    $wfDataDir = Join-Path $tempData "WhisperFlow"
    New-Item -ItemType Directory -Force -Path $wfDataDir | Out-Null
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText(
        (Join-Path $wfDataDir "settings.json"),
        '{"auto_start_engine":false,"locale":"en"}',
        $utf8NoBom
    )

    # 6. Launch installed desktop binary and verify it stays alive cleanly, then terminate with zero orphans
    Write-Host "[smoke] Launching installed whisper-flow.exe for startup stability check ..."
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $installedApp
    $psi.WorkingDirectory = $tempInstall
    $psi.UseShellExecute = $false
    $psi.EnvironmentVariables["LOCALAPPDATA"] = $tempData
    $psi.EnvironmentVariables["HTTP_PROXY"] = ""
    $psi.EnvironmentVariables["HTTPS_PROXY"] = ""
    $psi.EnvironmentVariables["ALL_PROXY"] = ""
    $psi.EnvironmentVariables["NO_PROXY"] = "127.0.0.1,localhost"
    $psi.EnvironmentVariables["http_proxy"] = ""
    $psi.EnvironmentVariables["https_proxy"] = ""
    $psi.EnvironmentVariables["all_proxy"] = ""
    $psi.EnvironmentVariables["no_proxy"] = "127.0.0.1,localhost"

    $appProc = [System.Diagnostics.Process]::Start($psi)
    if (-not $appProc) {
        throw "Failed to start $installedApp"
    }
    try {
        Start-Sleep -Seconds 3
        $appProc.Refresh()
        if ($appProc.HasExited) {
            throw "Installed whisper-flow.exe crashed immediately on startup (exit code $($appProc.ExitCode))"
        }
        Write-Host "[smoke] Installed whisper-flow.exe launched cleanly (PID=$($appProc.Id), still alive after 3s)"
    } finally {
        if (-not $appProc.HasExited) {
            & taskkill.exe /PID $appProc.Id /T /F 2>$null | Out-Null
            $null = $appProc.WaitForExit(5000)
        }
    }

    Start-Sleep -Milliseconds 600
    $normalizedPrefix = $tempInstall.TrimEnd('\').ToLowerInvariant() + '\'
    $orphans = @(Get-CimInstance Win32_Process | Where-Object {
        $_.ExecutablePath -and $_.ExecutablePath.ToLowerInvariant().StartsWith($normalizedPrefix)
    })
    if ($orphans.Count -gt 0) {
        $orphanDesc = ($orphans | ForEach-Object { "$($_.Name) (PID=$($_.ProcessId))" }) -join ", "
        throw "Orphan process(es) still running from temp install directory: $orphanDesc"
    }
    Write-Host "[smoke] Zero orphan processes verified"
    $hadError = $false
} finally {
    if (-not $KeepTemp) {
        $cleanupError = $null
        $uninst = Join-Path $tempInstall "uninstall.exe"
        if (Test-Path -LiteralPath $uninst) {
            $uPsi = New-Object System.Diagnostics.ProcessStartInfo
            $uPsi.FileName = $uninst
            $uPsi.Arguments = "/S /DELETEAPPDATA"
            $uPsi.WorkingDirectory = $tempInstall
            $uPsi.UseShellExecute = $false
            $uPsi.EnvironmentVariables["LOCALAPPDATA"] = $tempData
            $uProc = [System.Diagnostics.Process]::Start($uPsi)
            if (-not $uProc) {
                $cleanupError = "Failed to start silent uninstaller at $uninst"
            } elseif (-not $uProc.WaitForExit(60000)) {
                try { $uProc.Kill() } catch { }
                $cleanupError = "Silent uninstaller timed out after 60 seconds"
            } elseif ($uProc.ExitCode -ne 0) {
                $cleanupError = "Silent uninstaller returned exit code $($uProc.ExitCode)"
            }
            Start-Sleep -Seconds 1
        }
        Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $tempInstall
        Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $tempData
        if (Test-Path -LiteralPath $tempInstall) {
            $cleanupError = "Cleanup failed: temp install directory still exists at $tempInstall"
        }
        if ($cleanupError) {
            if (-not $hadError) {
                throw $cleanupError
            }
            Write-Warning $cleanupError
        } else {
            Write-Host "[smoke] Temp installation and isolated data cleaned up"
        }
    }
}

Write-Host "[smoke] ALL REAL-ARTIFACT SMOKE CHECKS PASSED (v$resolvedVersion)"
