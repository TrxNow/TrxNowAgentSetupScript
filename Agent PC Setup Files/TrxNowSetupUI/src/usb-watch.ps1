# Watch-USB.ps1 - runs hidden in the user's session.
# Tray icon with an admin-gated "Unlock USB storage" option, plus a toast when removable media appears.
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()
$key = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\RemovableStorageDevices\{53f5630d-b6bf-11d0-94f2-00a0c91efb8b}'
$script:unlockPath = Join-Path $env:ProgramData 'USBBlock\Unlock-USB.ps1'
$appId = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
[void][Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime]
function Show-Toast([string]$Title, [string]$Message) {
    $xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent('ToastText02')
    $text = $xml.GetElementsByTagName('text')
    [void]$text.Item(0).AppendChild($xml.CreateTextNode($Title))
    [void]$text.Item(1).AppendChild($xml.CreateTextNode($Message))
    $toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
    [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($appId).Show($toast)
}
function Get-Media {
    Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=2' |
        Where-Object { $_.Size } |
        ForEach-Object { "$($_.DeviceID)|$($_.Size)|$($_.VolumeSerialNumber)" }
}
function Test-Blocked {
    try { (Get-ItemProperty -Path $key -Name 'Deny_Read' -ErrorAction Stop).Deny_Read -eq 1 }
    catch { $false }
}
function Start-Unlock {
    # Unlock-USB.ps1 re-launches itself elevated. Standard users get a UAC prompt asking for an administrator's credentials.
    try {
        Start-Process -FilePath 'powershell.exe' -WindowStyle Hidden -ArgumentList @(
            '-NoProfile', '-ExecutionPolicy', 'Bypass', '-WindowStyle', 'Hidden',
            '-File', ('"{0}"' -f $script:unlockPath))
    } catch { }
}
function Update-Tray {
    if (Test-Blocked) {
        $script:tray.Text = 'TrxNow USB Lock: blocked'
        $script:statusItem.Text = 'TrxNow USB Lock: blocked'
        $script:unlockItem.Enabled = $true
    } else {
        $script:tray.Text = 'TrxNow USB Lock: unlocked'
        $script:statusItem.Text = 'TrxNow USB Lock: unlocked (re-locks automatically)'
        $script:unlockItem.Enabled = $false
    }
}
function Invoke-MediaCheck {
    $now = @(Get-Media)
    foreach ($m in $now) {
        if (-not $script:seen.ContainsKey($m)) {
            $script:seen[$m] = $true
            if (Test-Blocked) {
                Show-Toast 'USB storage blocked' 'USB drives are blocked on this PC. Contact IT if you need access.'
            }
        }
    }
    # forget drives that were removed so re-inserting triggers again
    foreach ($k in @($script:seen.Keys)) { if ($now -notcontains $k) { $script:seen.Remove($k) } }
}
$script:seen = @{}
foreach ($m in @(Get-Media)) { $script:seen[$m] = $true } # ignore drives already present at logon
# Tray icon + right-click menu
$script:tray = New-Object System.Windows.Forms.NotifyIcon
$script:tray.Icon = [System.Drawing.SystemIcons]::Shield
$script:tray.Text = 'TrxNow USB Lock'
$menu = New-Object System.Windows.Forms.ContextMenuStrip
$script:statusItem = New-Object System.Windows.Forms.ToolStripMenuItem 'TrxNow USB Lock'
$script:statusItem.Enabled = $false
$script:unlockItem = New-Object System.Windows.Forms.ToolStripMenuItem 'Unlock USB storage (admin password)...'
$script:unlockItem.Add_Click({ Start-Unlock })
[void]$menu.Items.Add($script:statusItem)
[void]$menu.Items.Add((New-Object System.Windows.Forms.ToolStripSeparator))
[void]$menu.Items.Add($script:unlockItem)
$script:tray.ContextMenuStrip = $menu
$script:tray.Add_DoubleClick({ if (Test-Blocked) { Start-Unlock } })
# Poll every 2 seconds: refresh tray state and watch for new drives
$script:timer = New-Object System.Windows.Forms.Timer
$script:timer.Interval = 2000
$script:timer.Add_Tick({ try { Update-Tray; Invoke-MediaCheck } catch { } })
Update-Tray
$script:tray.Visible = $true
$script:timer.Start()
try { [System.Windows.Forms.Application]::Run() }
finally {
    $script:timer.Stop()
    $script:tray.Visible = $false
    $script:tray.Dispose()
}
