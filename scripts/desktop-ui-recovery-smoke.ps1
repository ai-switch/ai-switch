#Requires -Version 5.1
<#
.SYNOPSIS
    Isolated desktop UI recovery smoke harness (debug/validation only).

.DESCRIPTION
    Provides fail-closed helpers for selecting ONLY an isolated dev instance's
    WebView2 process for fault injection. It never kills by process name, and
    refuses any candidate whose PID, creation time, parent chain or profile
    path does not match the isolated session exactly.

    -PrepareOnly creates a unique session directory + sentinel but does NOT
    launch any app or touch any process. Actual fault injection (-RunDirectory
    -Scenario) is deliberately not automated here: it requires a verified,
    running isolated dev instance and is performed manually per the plan.

.PARAMETER PrepareOnly
    Create a unique isolated session directory under the repo's .codex-run and
    write a sentinel. No processes are started or stopped.

.PARAMETER SessionRoot
    Repo-relative session root. Defaults to .codex-run/desktop-ui-recovery.
#>
param(
    [switch]$PrepareOnly,
    [string]$SessionRoot = ".codex-run/desktop-ui-recovery",
    [string]$RunDirectory,
    [string]$Scenario
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Get-RepoRoot {
    $dir = $PSScriptRoot
    while ($dir -and -not (Test-Path (Join-Path $dir "src-tauri/Cargo.toml"))) {
        $dir = Split-Path -Parent $dir
    }
    if (-not $dir) { throw "Cannot locate repository root." }
    return $dir
}

<#
.SYNOPSIS
    Fail-closed selection of a single WebView2 process belonging to an isolated
    session. Every supplied attribute must match; anything ambiguous returns
    $null and MUST NOT be terminated.
#>
function Select-RecoveryWebViewProcess {
    param(
        [Parameter(Mandatory = $true)] [AllowEmptyCollection()] [object[]]$Processes,
        [Parameter(Mandatory = $true)] [int]$ExpectedPid,
        [Parameter(Mandatory = $true)] [datetime]$CreatedAfter,
        [Parameter(Mandatory = $true)] [datetime]$CreatedBefore,
        [Parameter(Mandatory = $true)] [AllowEmptyCollection()] [int[]]$ParentPidChain,
        [Parameter(Mandatory = $true)] [AllowEmptyString()] [string]$ProfilePathFragment
    )

    if (-not $Processes -or $Processes.Count -eq 0) { return $null }
    if ($ExpectedPid -le 0) { return $null }
    if ($CreatedBefore -le $CreatedAfter) { return $null }
    if (-not $ParentPidChain -or $ParentPidChain.Count -eq 0) { return $null }
    if ([string]::IsNullOrWhiteSpace($ProfilePathFragment)) { return $null }

    $candidates = @()
    foreach ($proc in $Processes) {
        if ([int]$proc.Id -ne $ExpectedPid) { continue }

        $created = $null
        try { $created = [datetime]$proc.StartTime } catch { continue }
        if ($created -lt $CreatedAfter -or $created -gt $CreatedBefore) { continue }

        # Resolve the parent chain from the supplied process table only — never
        # from a live system lookup — so selection stays deterministic/testable.
        $cursor = $proc
        $chainOk = $true
        for ($i = 0; $i -lt $ParentPidChain.Count; $i++) {
            $parentId = [int]$cursor.Parent.Id
            if ($parentId -ne [int]$ParentPidChain[$i]) { $chainOk = $false; break }
            $next = $Processes | Where-Object { [int]$_.Id -eq $parentId } | Select-Object -First 1
            if (-not $next) { $chainOk = $false; break }
            $cursor = $next
        }
        if (-not $chainOk) { continue }

        $commandLine = ""
        try { $commandLine = [string]$proc.CommandLine } catch { continue }
        if ($commandLine.IndexOf($ProfilePathFragment, [System.StringComparison]::OrdinalIgnoreCase) -lt 0) { continue }

        $candidates += $proc
    }

    # Exactly one candidate or refuse.
    if ($candidates.Count -ne 1) { return $null }
    return $candidates[0]
}

function New-IsolatedRecoverySession {
    param([string]$RootRelative)
    $repo = Get-RepoRoot
    $root = Join-Path $repo $RootRelative
    $id = [guid]::NewGuid().ToString("N")
    $session = Join-Path $root $id
    New-Item -ItemType Directory -Path $session -Force | Out-Null
    $sentinel = Join-Path $session ".recovery-smoke-sentinel"
    Set-Content -LiteralPath $sentinel -Value "isolated-smoke-session" -Encoding UTF8
    return [pscustomobject]@{ Id = $id; Directory = $session; Sentinel = $sentinel }
}

if ($PrepareOnly) {
    $session = New-IsolatedRecoverySession -RootRelative $SessionRoot
    Write-Output ("PREPARED session={0} dir={1}" -f $session.Id, $session.Directory)
    Write-Output "No processes were started or stopped."
    return
}

if ($RunDirectory -or $Scenario) {
    Write-Error "Automated fault injection is intentionally disabled. Start an isolated dev instance manually and follow docs/validation/2026-12-09-desktop-webview-recovery.md. Use -PrepareOnly to create a safe session."
    exit 2
}

Write-Output "desktop-ui-recovery-smoke.ps1 loaded. Use -PrepareOnly or dot-source Select-RecoveryWebViewProcess in tests."
