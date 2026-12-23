# Run by the installer, elevated: starts Snapz at every logon, elevated and without a UAC prompt,
# so PrtSc also works while an admin window has focus. Then starts it now.
param([Parameter(Mandatory)][string]$Exe, [switch]$DryRun)
$ErrorActionPreference = 'Stop'

# The person at the desktop, who may not be the admin that approved the UAC prompt.
$session = (Get-Process -Id $PID).SessionId
$shell = Get-CimInstance Win32_Process -Filter "Name='explorer.exe' AND SessionId=$session" | Select-Object -First 1
$sid = if ($shell) { (Invoke-CimMethod $shell -MethodName GetOwnerSid).Sid }
if (-not $sid) { $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value }
$user = (New-Object Security.Principal.SecurityIdentifier $sid).Translate([Security.Principal.NTAccount]).Value

$task = New-ScheduledTask `
    -Action (New-ScheduledTaskAction -Execute "`"$Exe`"" -Argument '--daemon' -WorkingDirectory (Split-Path $Exe)) `
    -Trigger (New-ScheduledTaskTrigger -AtLogOn -User $user) `
    -Principal (New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest) `
    -Settings (New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew)
if ($DryRun) { return $task }
Register-ScheduledTask -TaskName 'Snapz' -InputObject $task -Force | Out-Null
Start-ScheduledTask -TaskName 'Snapz'
