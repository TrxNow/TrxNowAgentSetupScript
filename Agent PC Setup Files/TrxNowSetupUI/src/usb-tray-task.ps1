# Starts the USB tray icon at every logon, in that user's session. TRX_USB_DIR = C:\ProgramData\USBBlock.
$dir = $env:TRX_USB_DIR
Stop-ScheduledTask -TaskName 'USBBlock-Notify' -ErrorAction SilentlyContinue
# Stop a running (older) watcher so the new one replaces it.
Get-CimInstance Win32_Process -Filter "Name='powershell.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $_.ProcessId -ne $PID -and $_.CommandLine -match 'Watch-USB\.ps1' } |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
$action    = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$dir\Watch-USB.ps1`""
$trigger   = New-ScheduledTaskTrigger -AtLogOn
$principal = New-ScheduledTaskPrincipal -GroupId 'BUILTIN\Users' -RunLevel Limited
$settings  = New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan -Seconds 0) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName 'USBBlock-Notify' -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null
try { Start-ScheduledTask -TaskName 'USBBlock-Notify' } catch { Write-Output 'The tray icon will appear at the next sign-in.' }
