param(
    [switch]$CheckPixels,
    [string]$Executable = (Join-Path $PSScriptRoot '../target/release/relay.exe')
)

$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$checks = [ordered]@{
    '--smoke' = 'GPUI painted the ConPTY smoke marker'
    '--workspace-smoke' = 'GPUI workspace smoke completed'
}

foreach ($check in $checks.GetEnumerator()) {
    $start = [Diagnostics.ProcessStartInfo]::new($exe, $check.Key)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    if ($CheckPixels -and $check.Key -eq '--workspace-smoke') {
        $start.EnvironmentVariables['RELAY_PIXEL_SMOKE'] = '1'
    }
    $process = [Diagnostics.Process]::Start($start)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        # Allow the 180s workspace watchdog to report the last paint and shut down.
        $timeoutMs = if ($check.Key -eq '--workspace-smoke') { 200000 } else { 30000 }
        if (-not $process.WaitForExit($timeoutMs)) {
            $process.Kill()
            $process.WaitForExit()
            Write-Output $stdout.Result
            if ($stderr.Result) { Write-Output $stderr.Result }
            throw "$($check.Key) timed out"
        }
        Write-Output $stdout.Result
        if ($stderr.Result) { Write-Output $stderr.Result }
        if ($process.ExitCode -ne 0) {
            throw "$($check.Key) exited with code $($process.ExitCode)"
        }
        if (-not $stdout.Result.Contains($check.Value)) {
            # Keep the failing assertion visible even when CI truncates the paint log.
            $detail = $stderr.Result.Trim()
            if (!$detail) {
                $detail = ($stdout.Result.Trim() -split '\r?\n')[-1]
            }
            throw "$($check.Key) exited before reporting success. Last diagnostic: $detail"
        }
        if ($CheckPixels -and $check.Key -eq '--workspace-smoke' -and
            !$stdout.Result.Contains('GPUI screen pixels passed')) {
            throw 'Relay did not complete the on-screen checks'
        }
    } finally {
        $process.Dispose()
    }
}
