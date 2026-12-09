# Lock-USB.ps1 - re-applies the block. Runs as SYSTEM from the relock task.
$key = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\RemovableStorageDevices\{53f5630d-b6bf-11d0-94f2-00a0c91efb8b}'
if (-not (Test-Path $key)) { New-Item -Path $key -Force | Out-Null }
New-ItemProperty -Path $key -Name 'Deny_Read'  -Value 1 -PropertyType DWord -Force | Out-Null
New-ItemProperty -Path $key -Name 'Deny_Write' -Value 1 -PropertyType DWord -Force | Out-Null
Unregister-ScheduledTask -TaskName 'USBBlock-Relock' -Confirm:$false -ErrorAction SilentlyContinue
