$ErrorActionPreference = 'Stop'
$logPath = Join-Path $env:TEMP ('flc-gate4-' + (Get-Date -Format yyyyMMdd-HHmmss) + '.csv')
Write-Host "RAM samples: $logPath (Ctrl+C to finish)"
$until = (Get-Date).AddMinutes(30)
while ((Get-Date) -lt $until) {
    $tree = @(Get-CimInstance Win32_Process -Property Name,ProcessId,ParentProcessId)
    $ids = @($tree | Where-Object Name -Like 'FLC-IC*.exe' | Select-Object -ExpandProperty ProcessId)
    $level = $ids
    while ($level.Count) {
        $level = @($tree | Where-Object { $_.ParentProcessId -in $level -and $_.ProcessId -notin $ids } | Select-Object -ExpandProperty ProcessId)
        $ids += $level
    }
    if ($ids.Count) {
        $processes = Get-Process -Id $ids -ErrorAction SilentlyContinue
        [pscustomobject]@{
            UTC = [datetime]::UtcNow.ToString('o')
            Count = @($processes).Count
            PrivateBytes = ($processes | Measure-Object PrivateMemorySize64 -Sum).Sum
            WorkingSet = ($processes | Measure-Object WorkingSet64 -Sum).Sum
        } | Export-Csv -NoTypeInformation -Append -Path $logPath
    }
    Start-Sleep -Milliseconds 200
}
