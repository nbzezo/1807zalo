param(
    [Parameter(Mandatory=$true)][int]$TargetProcessId,
    [ValidateRange(2, 300)][int]$Seconds = 30
)
$ErrorActionPreference = "Stop"
$initial = Get-Process -Id $TargetProcessId
$started = $initial.StartTime
$cpu = $initial.TotalProcessorTime.TotalSeconds
$timer = [System.Diagnostics.Stopwatch]::StartNew()
$memory = @()
for ($sample = 0; $sample -lt $Seconds; $sample++) {
    Start-Sleep -Seconds 1
    $current = Get-Process -Id $TargetProcessId
    if ($current.StartTime -ne $started) { throw "Tiến trình đã thay đổi trong khi đo" }
    $memory += $current.WorkingSet64
}
$elapsed = $timer.Elapsed.TotalSeconds
[pscustomobject]@{
    ProcessId = $TargetProcessId
    Seconds = $elapsed
    CpuPercentOneCore = 100 * ($current.TotalProcessorTime.TotalSeconds - $cpu) / $elapsed
    AverageWorkingSetMB = ($memory | Measure-Object -Average).Average / 1MB
    PeakSampledWorkingSetMB = ($memory | Measure-Object -Maximum).Maximum / 1MB
} | ConvertTo-Json
