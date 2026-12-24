# Peak memory of a program. Example: powershell -File bench/measure.ps1 -Exe target/release/examples/valley.exe -Dir .
param([string]$Exe, [string]$Dir, [string]$Arguments)
$p = if ($Arguments) { Start-Process -FilePath $Exe -ArgumentList $Arguments -WorkingDirectory $Dir -PassThru -RedirectStandardOutput "$PSScriptRoot\out.txt" -RedirectStandardError "$PSScriptRoot\err.txt" } else { Start-Process -FilePath $Exe -WorkingDirectory $Dir -PassThru -RedirectStandardOutput "$PSScriptRoot\out.txt" -RedirectStandardError "$PSScriptRoot\err.txt" }
$ram = 0; $commit = 0; $clock = [Diagnostics.Stopwatch]::StartNew()
while (-not $p.HasExited -and $clock.Elapsed.TotalSeconds -lt 90) {
  $p.Refresh()
  if (-not $p.HasExited) { $ram = [math]::Max($ram, $p.WorkingSet64); $commit = [math]::Max($commit, $p.PrivateMemorySize64) }
  Start-Sleep -Milliseconds 40
}
if (-not $p.HasExited) { $p.Kill() }
"peak RAM {0:N0} MB, peak commit {1:N0} MB, ran {2:N1} s" -f ($ram/1MB), ($commit/1MB), $clock.Elapsed.TotalSeconds
Get-Content "$PSScriptRoot\out.txt", "$PSScriptRoot\err.txt" | Select-String -Pattern "error|window frames|^done|warn" | Select-Object -First 5
