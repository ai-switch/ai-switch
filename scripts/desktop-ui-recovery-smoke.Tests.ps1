#Requires -Version 5.1
<#
    Safety tests for the isolated recovery smoke selection helper.
    Uses fake process tables only — no real process is started or stopped.
    Compatible with the installed Pester 3.4.0 (legacy Should syntax).
#>

$scriptFile = Join-Path $PSScriptRoot "desktop-ui-recovery-smoke.ps1"
. $scriptFile

Describe "Select-RecoveryWebViewProcess" {
    $after = [datetime]"2026-01-01T00:00:00"
    $before = [datetime]"2027-01-01T00:00:00"
    $profile = "isolated-profile-UUID-1234"

    function FakeProc($id, $start, $parentId, $commandLine) {
        return [pscustomobject]@{
            Id = $id
            StartTime = $start
            Parent = [pscustomobject]@{ Id = $parentId }
            CommandLine = $commandLine
        }
    }

    It "selects the single exact-PID process with matching time, parent and profile" {
        $parent = FakeProc 100 $after 1 "parent"
        $target = FakeProc 4242 ([datetime]"2026-06-01T12:00:00") 100 "--user-data-dir=$profile extra"
        $result = Select-RecoveryWebViewProcess -Processes @($parent, $target) -ExpectedPid 4242 -CreatedAfter $after -CreatedBefore $before -ParentPidChain @(100) -ProfilePathFragment $profile
        $result.Id | Should Be 4242
    }

    It "refuses a process with a foreign profile even when PID/time/parent match" {
        $proc = FakeProc 4242 ([datetime]"2026-06-01T12:00:00") 100 "--user-data-dir=installed-default-profile"
        $result = Select-RecoveryWebViewProcess -Processes @($proc) -ExpectedPid 4242 -CreatedAfter $after -CreatedBefore $before -ParentPidChain @(100) -ProfilePathFragment $profile
        $result | Should BeNullOrEmpty
    }

    It "refuses a process whose creation time is outside the session window" {
        $proc = FakeProc 4242 ([datetime]"2028-06-01T12:00:00") 100 "--user-data-dir=$profile"
        $result = Select-RecoveryWebViewProcess -Processes @($proc) -ExpectedPid 4242 -CreatedAfter $after -CreatedBefore $before -ParentPidChain @(100) -ProfilePathFragment $profile
        $result | Should BeNullOrEmpty
    }

    It "refuses a process whose parent chain does not match" {
        $proc = FakeProc 4242 ([datetime]"2026-06-01T12:00:00") 999 "--user-data-dir=$profile"
        $result = Select-RecoveryWebViewProcess -Processes @($proc) -ExpectedPid 4242 -CreatedAfter $after -CreatedBefore $before -ParentPidChain @(100) -ProfilePathFragment $profile
        $result | Should BeNullOrEmpty
    }

    It "refuses when two candidates share the expected PID" {
        $a = FakeProc 4242 ([datetime]"2026-06-01T12:00:00") 100 "--user-data-dir=$profile"
        $b = FakeProc 4242 ([datetime]"2026-06-01T12:00:01") 100 "--user-data-dir=$profile"
        $result = Select-RecoveryWebViewProcess -Processes @($a, $b) -ExpectedPid 4242 -CreatedAfter $after -CreatedBefore $before -ParentPidChain @(100) -ProfilePathFragment $profile
        $result | Should BeNullOrEmpty
    }

    It "refuses empty tables and invalid parameters without terminating anything" {
        $result = Select-RecoveryWebViewProcess -Processes @() -ExpectedPid 0 -CreatedAfter $after -CreatedBefore $after -ParentPidChain @() -ProfilePathFragment ""
        $result | Should BeNullOrEmpty
    }
}

Describe "New-IsolatedRecoverySession" {
    It "creates a sentinel under the repo session root" {
        $session = New-IsolatedRecoverySession -RootRelative ".codex-run/desktop-ui-recovery"
        $session.Id | Should Not BeNullOrEmpty
        (Test-Path -LiteralPath $session.Directory) | Should Be $true
        (Test-Path -LiteralPath $session.Sentinel) | Should Be $true
    }
}
