# Unlock-USB.ps1 - UAC-gated, time-limited unlock.
# Standard users get a UAC prompt asking for an administrator's credentials.
param([int]$Minutes = 15)

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
           ).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

if (-not $isAdmin) {
    try {
        Start-Process powershell.exe -Verb RunAs -WindowStyle Hidden -ArgumentList `
            "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" -Minutes $Minutes"
    } catch { }   # UAC cancelled or wrong credentials: stay locked
    exit
}

Add-Type -AssemblyName System.Windows.Forms
$dir = Join-Path $env:ProgramData 'USBBlock'
$key = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\RemovableStorageDevices\{53f5630d-b6bf-11d0-94f2-00a0c91efb8b}'

if (-not (Test-Path $key)) { New-Item -Path $key -Force | Out-Null }
New-ItemProperty -Path $key -Name 'Deny_Read'  -Value 0 -PropertyType DWord -Force | Out-Null
New-ItemProperty -Path $key -Name 'Deny_Write' -Value 0 -PropertyType DWord -Force | Out-Null

# Schedule the automatic re-lock (runs as SYSTEM, also catches up after a reboot)
$action    = New-ScheduledTaskAction -Execute 'powershell.exe' `
             -Argument "-NoProfile -ExecutionPolicy Bypass -File `"$dir\Lock-USB.ps1`""
$trigger   = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes($Minutes)
# Make sure the USB storage driver itself is enabled (3 = load on demand)
Set-ItemProperty -Path 'HKLM:\SYSTEM\CurrentControlSet\Services\USBSTOR' -Name 'Start' -Value 3
$principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
$settings  = New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
Register-ScheduledTask -TaskName 'USBBlock-Relock' -Action $action -Trigger $trigger `
    -Principal $principal -Settings $settings -Force | Out-Null

[System.Windows.Forms.MessageBox]::Show(
    "USB storage is unlocked for $Minutes minutes.`n`nUnplug and re-insert the drive if it was already connected.`nAccess re-locks automatically.",
    'USB Unlocked', 'OK', 'Information') | Out-Null
