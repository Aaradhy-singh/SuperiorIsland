param(
    [string]$ExePath = ""
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($ExePath)) {
    $repoRoot = Split-Path -Parent $PSScriptRoot
    $ExePath = Join-Path $repoRoot "target\release\superior-island.exe"
}
if (-not (Test-Path $ExePath)) {
    throw "Release executable not found: $ExePath"
}

$existing = Get-Process "superior-island" -ErrorAction SilentlyContinue
if ($existing) {
    $existing | Stop-Process -Force
    Start-Sleep -Milliseconds 500
}

Add-Type -TypeDefinition @"
using System.Runtime.InteropServices;
public static class CursorHelper {
    [DllImport("user32.dll")]
    public static extern bool SetCursorPos(int X, int Y);
}
"@

# Place cursor away from top-edge island so it remains collapsed throughout sampling.
[void][CursorHelper]::SetCursorPos(640, 520)

$cores = [Environment]::ProcessorCount
$proc = Start-Process -FilePath $ExePath -PassThru
Start-Sleep -Seconds 10

$proc.Refresh()
if ($proc.HasExited) {
    throw "Target process exited prematurely with code $($proc.ExitCode)"
}

$prevCpu = $proc.TotalProcessorTime.TotalSeconds
$prevWall = [DateTime]::UtcNow
$cpuSamples = New-Object System.Collections.Generic.List[double]
$wsSamplesMb = New-Object System.Collections.Generic.List[double]

for ($i = 1; $i -le 60; $i++) {
    Start-Sleep -Seconds 1
    [void][CursorHelper]::SetCursorPos(640, 520)
    $proc.Refresh()
    if ($proc.HasExited) {
        throw "Target process exited during sampling at second $i"
    }
    $nowWall = [DateTime]::UtcNow
    $nowCpu = $proc.TotalProcessorTime.TotalSeconds
    $dtWall = ($nowWall - $prevWall).TotalSeconds
    $dtCpu = $nowCpu - $prevCpu
    $cpuPct = if ($dtWall -gt 0.0) { ($dtCpu / ($dtWall * $cores)) * 100.0 } else { 0.0 }
    if ($cpuPct -lt 0.0) { $cpuPct = 0.0 }
    $cpuSamples.Add($cpuPct)
    $wsSamplesMb.Add($proc.WorkingSet64 / 1MB)
    $prevCpu = $nowCpu
    $prevWall = $nowWall
}

try {
    if (-not $proc.HasExited) {
        $proc.Kill()
        $proc.WaitForExit(3000) | Out-Null
    }
} catch {}

$avgCpu = ($cpuSamples | Measure-Object -Average).Average
$peakCpu = ($cpuSamples | Measure-Object -Maximum).Maximum
$sortedWs = $wsSamplesMb | Sort-Object
$mid = [int]($sortedWs.Count / 2)
$medianWs = if ($sortedWs.Count % 2 -eq 0) { ($sortedWs[$mid - 1] + $sortedWs[$mid]) / 2.0 } else { $sortedWs[$mid] }
$peakWs = ($wsSamplesMb | Measure-Object -Maximum).Maximum
$sha256 = (Get-FileHash $ExePath -Algorithm SHA256).Hash

Write-Output ("EXE={0} BYTES={1} SHA256={2}" -f $ExePath, (Get-Item $ExePath).Length, $sha256)
Write-Output ("CORES={0} SAMPLES=60 WARMUP_SEC=10" -f $cores)
Write-Output ("AVG_CPU_PCT={0:F4} PEAK_CPU_PCT={1:F4} MEDIAN_WS_MB={2:F3} PEAK_WS_MB={3:F3}" -f $avgCpu, $peakCpu, $medianWs, $peakWs)
