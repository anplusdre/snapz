# Installs Snapz for the current user and starts it at every logon, elevated (no UAC prompt),
# so PrtSc also works while an elevated window (e.g. an admin terminal) has focus.
# Run from an elevated PowerShell:  powershell -ExecutionPolicy Bypass -File install.ps1
# Uninstall: Unregister-ScheduledTask Snapz -Confirm:$false; snapz.exe --stop; delete the folder and the Start menu entry.
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Snapz'
$exe = Join-Path $dir 'snapz.exe'
$built = Join-Path $PSScriptRoot 'target\release\snapz.exe'

$old = Get-Process snapz -ErrorAction SilentlyContinue
if ($old) {
    $old | Stop-Process -Force
    $old | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue # the exe stays locked until it has exited
}
New-Item -ItemType Directory -Force $dir | Out-Null
if (Test-Path $built) { Copy-Item $built $exe -Force }

$me = "$env:USERDOMAIN\$env:USERNAME"
Register-ScheduledTask -TaskName 'Snapz' -Force `
    -Action (New-ScheduledTaskAction -Execute $exe -Argument '--daemon' -WorkingDirectory $dir) `
    -Trigger (New-ScheduledTaskTrigger -AtLogOn -User $me) `
    -Principal (New-ScheduledTaskPrincipal -UserId $me -LogonType Interactive -RunLevel Highest) `
    -Settings (New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew) | Out-Null

$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Snapz.lnk'
$s = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
$s.TargetPath = $exe
$s.WorkingDirectory = $dir
$s.Description = 'Snapz: PrtSc to snip'
$s.Save()

Start-ScheduledTask -TaskName 'Snapz'
"Snapz installed. Press PrtSc to snip."
