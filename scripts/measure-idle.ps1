param(
    [string]$ExePath = "",
    [int]$Samples = 60,
    [int]$WarmupSeconds = 30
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

function Get-Median([System.Collections.Generic.List[double]]$Values) {
    $sorted = $Values | Sort-Object
    $mid = [int]($sorted.Count / 2)
    if ($sorted.Count % 2 -eq 0) {
        return ($sorted[$mid - 1] + $sorted[$mid]) / 2.0
    }
    return $sorted[$mid]
}

# Place cursor away from top-edge island so it remains collapsed throughout sampling.
[void][CursorHelper]::SetCursorPos(640, 520)

$cores = [Environment]::ProcessorCount
$proc = Start-Process -FilePath $ExePath -PassThru
Start-Sleep -Seconds $WarmupSeconds

$proc.Refresh()
if ($proc.HasExited) {
    throw "Target process exited prematurely with code $($proc.ExitCode)"
}

$gpuCounterPattern = "\GPU Engine(pid_$($proc.Id)*)\Utilization Percentage"
$gpuSamples = New-Object System.Collections.Generic.List[double]
$gpuErrorReason = $null

$prevCpu = $proc.TotalProcessorTime.TotalSeconds
$prevWall = [DateTime]::UtcNow
$cpuSamples = New-Object System.Collections.Generic.List[double]
$wsSamplesMb = New-Object System.Collections.Generic.List[double]
$privSamplesMb = New-Object System.Collections.Generic.List[double]
$peakCommitMb = $proc.PeakPagedMemorySize64 / 1MB

for ($i = 1; $i -le $Samples; $i++) {
    $iterStart = [DateTime]::UtcNow
    $gpuSampleValue = $null
    if (-not $gpuErrorReason) {
        try {
            $counterData = Get-Counter $gpuCounterPattern -ErrorAction Stop
            $gpuSampleValue = ($counterData.CounterSamples | Measure-Object -Property CookedValue -Sum).Sum
        } catch {
            $gpuErrorReason = $_.Exception.Message -replace "[\r\n]+", " "
        }
    }
    $elapsedMs = ([DateTime]::UtcNow - $iterStart).TotalMilliseconds
    if ($elapsedMs -lt 980.0) {
        Start-Sleep -Milliseconds ([int][Math]::Ceiling(1000.0 - $elapsedMs))
    }

    [void][CursorHelper]::SetCursorPos(640, 520)
    $proc.Refresh()
    if ($proc.HasExited) {
        throw "Target process exited during sampling at sample $i"
    }

    $nowWall = [DateTime]::UtcNow
    $nowCpu = $proc.TotalProcessorTime.TotalSeconds
    $dtWall = ($nowWall - $prevWall).TotalSeconds
    $dtCpu = $nowCpu - $prevCpu
    $cpuPct = if ($dtWall -gt 0.0) { ($dtCpu / ($dtWall * $cores)) * 100.0 } else { 0.0 }
    if ($cpuPct -lt 0.0) { $cpuPct = 0.0 }
    $cpuSamples.Add($cpuPct)
    $wsSamplesMb.Add($proc.WorkingSet64 / 1MB)
    $privSamplesMb.Add($proc.PrivateMemorySize64 / 1MB)
    $curPeakCommitMb = $proc.PeakPagedMemorySize64 / 1MB
    if ($curPeakCommitMb -gt $peakCommitMb) {
        $peakCommitMb = $curPeakCommitMb
    }
    if ($null -ne $gpuSampleValue) {
        $gpuSamples.Add($gpuSampleValue)
    }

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
$medianWs = Get-Median $wsSamplesMb
$peakWs = ($wsSamplesMb | Measure-Object -Maximum).Maximum
$medianPriv = Get-Median $privSamplesMb
$peakPriv = ($privSamplesMb | Measure-Object -Maximum).Maximum
$sha256 = (Get-FileHash $ExePath -Algorithm SHA256).Hash

$gpuOut = if ($gpuSamples.Count -eq $Samples -and -not $gpuErrorReason) {
    $avgGpu = ($gpuSamples | Measure-Object -Average).Average
    $peakGpu = ($gpuSamples | Measure-Object -Maximum).Maximum
    ("AVG_GPU_PCT={0:F4} PEAK_GPU_PCT={1:F4}" -f $avgGpu, $peakGpu)
} elseif (-not $gpuErrorReason) {
    "AVG_GPU_PCT=not_measured PEAK_GPU_PCT=not_measured GPU_REASON=insufficient_samples"
} else {
    ("AVG_GPU_PCT=not_measured PEAK_GPU_PCT=not_measured GPU_REASON={0}" -f $gpuErrorReason)
}

Write-Output ("EXE={0} BYTES={1} SHA256={2}" -f $ExePath, (Get-Item $ExePath).Length, $sha256)
Write-Output ("CORES={0} SAMPLES={1} WARMUP_SEC={2}" -f $cores, $Samples, $WarmupSeconds)
Write-Output ("AVG_CPU_PCT={0:F4} PEAK_CPU_PCT={1:F4} MEDIAN_PRIVATE_MB={2:F3} PEAK_PRIVATE_MB={3:F3} PEAK_COMMIT_MB={4:F3} MEDIAN_WS_TRIM_AFFECTED_MB={5:F3} PEAK_WS_TRIM_AFFECTED_MB={6:F3} {7}" -f $avgCpu, $peakCpu, $medianPriv, $peakPriv, $peakCommitMb, $medianWs, $peakWs, $gpuOut)
