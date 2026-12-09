# Wipes every Canon UFRII printer, port and driver from this PC, then reinstalls the driver from the USB drive.
# Run by the setup app. TRX_CANON_DRIVERS = folder with the Canon driver (.inf files) on the USB drive.
# TRX_CANON_BACKUP = where the list of the printers that were removed is saved.
$ErrorActionPreference = 'Continue'
$src = $env:TRX_CANON_DRIVERS
$backup = $env:TRX_CANON_BACKUP
$canon = 'Canon|UFR'

function Say($text) { if ("$text".Trim()) { Write-Output ("$text").TrimEnd() } }

# Reads the driver names (the model lines) out of an .inf file.
function Get-InfModels($path) {
    $lines = @(Get-Content -LiteralPath $path -ErrorAction SilentlyContinue)
    $strings = @{}
    foreach ($line in $lines) {
        if ($line -match '^\s*([^;=\s][^=]*?)\s*=\s*"(.*)"\s*(;.*)?$') { $strings[$Matches[1].Trim()] = $Matches[2] }
    }
    foreach ($line in $lines) {
        if ($line -match '^\s*(?:"([^"]+)"|%([^%]+)%)\s*=\s*[^,\s]+\s*,') {
            $name = if ($Matches[1]) { $Matches[1] } else { $strings[$Matches[2]] }
            if ($name) { $name }
        }
    }
}

# Removes the Canon printer drivers the spooler knows about. Returns how many are left.
function Remove-CanonDrivers {
    $found = @(Get-PrinterDriver -ErrorAction SilentlyContinue | Where-Object { $_.Name -match $canon -or $_.Manufacturer -match 'Canon' })
    foreach ($driver in $found) {
        try {
            Remove-PrinterDriver -Name $driver.Name -PrinterEnvironment $driver.PrinterEnvironment -ErrorAction Stop
            Say "  Removed driver: $($driver.Name)"
        } catch {
            Say "  Could not remove driver $($driver.Name) yet: $($_.Exception.Message)"
        }
    }
    @(Get-PrinterDriver -ErrorAction SilentlyContinue | Where-Object { $_.Name -match $canon -or $_.Manufacturer -match 'Canon' }).Count
}

# ---- 1. Check the driver on the USB drive first, so nothing is removed if it is missing ----
Say '[1/6] Checking the Canon driver files...'
if (-not $src -or -not (Test-Path -LiteralPath $src -PathType Container)) {
    throw "Canon driver folder not found: $src. Copy the extracted Canon UFRII driver into the 'Canon UFRII Driver' folder on the USB drive. Nothing was removed."
}
$infs = @(Get-ChildItem -LiteralPath $src -Filter *.inf -Recurse -File -ErrorAction SilentlyContinue)
if ([Environment]::Is64BitOperatingSystem) {
    $infs = @($infs | Where-Object { $_.FullName.Substring($src.Length) -notmatch '(^|\\)(32bit|x86|win32|i386)(\\|$)' })
}
$infs = @($infs | Where-Object { Select-String -LiteralPath $_.FullName -Pattern $canon -Quiet })
if ($infs.Count -eq 0) {
    throw "No Canon driver (.inf) files found in $src. Extract the Canon UFRII driver download into that folder. Nothing was removed."
}
Say "Found $($infs.Count) driver file(s) to install."

# ---- 2. Remember the Canon printers, so they can be added back ----
Say '[2/6] Saving the current Canon printer list...'
$saved = @(foreach ($p in @(Get-Printer -ErrorAction SilentlyContinue | Where-Object { $_.DriverName -match $canon })) {
    $port = Get-PrinterPort -Name $p.PortName -ErrorAction SilentlyContinue
    [pscustomobject]@{
        Name = $p.Name; Driver = $p.DriverName; Port = $p.PortName; Address = $port.PrinterHostAddress
        Shared = [bool]$p.Shared; ShareName = $p.ShareName; Location = $p.Location; Comment = $p.Comment
    }
})
if ($backup) {
    New-Item -ItemType Directory -Path (Split-Path $backup) -Force | Out-Null
    ConvertTo-Json -InputObject @($saved) | Set-Content -LiteralPath $backup -Encoding UTF8
    Say "Printer list saved to $backup"
}
foreach ($s in $saved) { Say "  $($s.Name)  (port $($s.Port), driver $($s.Driver))" }
if ($saved.Count -eq 0) { Say '  No Canon printers are set up on this PC.' }

# ---- 3. Wipe printers, ports and drivers ----
Say '[3/6] Removing Canon printers, ports and drivers...'
foreach ($s in $saved) {
    try { Remove-Printer -Name $s.Name -ErrorAction Stop; Say "  Removed printer: $($s.Name)" }
    catch { Say "  Could not remove printer $($s.Name): $($_.Exception.Message)" }
}
foreach ($portName in @($saved | Where-Object { $_.Address } | ForEach-Object { $_.Port } | Sort-Object -Unique)) {
    if (@(Get-Printer -ErrorAction SilentlyContinue | Where-Object { $_.PortName -eq $portName }).Count -eq 0) {
        try { Remove-PrinterPort -Name $portName -ErrorAction Stop; Say "  Removed port: $portName" }
        catch { Say "  Could not remove port ${portName}: $($_.Exception.Message)" }
    }
}
$left = Remove-CanonDrivers
if ($left -gt 0) {
    # A stuck print job can keep a driver loaded. Clear the queue and try once more.
    Say '  Some drivers are in use. Clearing the print queue and trying again...'
    Stop-Service -Name Spooler -Force -ErrorAction SilentlyContinue
    Remove-Item -Path "$env:SystemRoot\System32\spool\PRINTERS\*" -Force -ErrorAction SilentlyContinue
    Start-Service -Name Spooler -ErrorAction SilentlyContinue
    $left = Remove-CanonDrivers
}
if ($left -gt 0) { Say "  WARNING: $left Canon driver(s) could not be removed. A restart may be needed." }

# ---- 4. Clear what is left in the Windows driver store and the installed programs ----
Say '[4/6] Removing Canon driver packages from Windows...'
$packages = @(Get-WindowsDriver -Online -All -ErrorAction SilentlyContinue | Where-Object { $_.ClassName -eq 'Printer' -and $_.ProviderName -match 'Canon' })
if ($packages.Count -eq 0) { Say '  No Canon driver packages in the driver store.' }
foreach ($package in $packages) {
    Say "  Deleting $($package.Driver) ($($package.OriginalFileName | Split-Path -Leaf))"
    & pnputil.exe /delete-driver $package.Driver /uninstall /force 2>&1 | ForEach-Object { Say "    $_" }
}
$uninstallKeys = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*'
foreach ($app in @(Get-ItemProperty -Path $uninstallKeys -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -match 'Canon' -and $_.DisplayName -match 'UFR|Driver' })) {
    if ($app.UninstallString -match '\{[0-9A-Fa-f-]{36}\}') {
        Say "  Uninstalling $($app.DisplayName)..."
        $run = Start-Process -FilePath msiexec.exe -ArgumentList "/x $($Matches[0]) /qn /norestart" -Wait -PassThru
        Say "    finished with code $($run.ExitCode)"
    } else {
        Say "  $($app.DisplayName) has no silent uninstaller. Remove it in Settings > Apps if it is still listed."
    }
}
Restart-Service -Name Spooler -Force -ErrorAction SilentlyContinue

# ---- 5. Install the driver from the USB drive ----
Say '[5/6] Installing the Canon driver from the USB drive...'
$names = @($saved | ForEach-Object { $_.Driver })
foreach ($inf in $infs) {
    Say "  Adding $($inf.Name)"
    & pnputil.exe /add-driver $inf.FullName /install 2>&1 | ForEach-Object { Say "    $_" }
    $names += @(Get-InfModels $inf.FullName | Where-Object { $_ -match 'UFR' })
}
foreach ($name in @($names | Where-Object { $_ } | Sort-Object -Unique)) {
    if (Get-PrinterDriver -Name $name -ErrorAction SilentlyContinue) { continue }
    try { Add-PrinterDriver -Name $name -ErrorAction Stop; Say "  Installed driver: $name" }
    catch { }
}
$installed = @(Get-PrinterDriver -ErrorAction SilentlyContinue | Where-Object { $_.Name -match $canon })
if ($installed.Count -eq 0) {
    throw 'The Canon driver files were added to Windows, but no Canon printer driver is active. Add the printer in Settings > Printers & scanners, or check that this is the UFRII driver for this version of Windows.'
}
foreach ($driver in $installed) { Say "  Driver ready: $($driver.Name)" }

# ---- 6. Put the printers back ----
Say '[6/6] Adding the printers back...'
$failed = 0
foreach ($s in $saved) {
    try {
        $driver = if (Get-PrinterDriver -Name $s.Driver -ErrorAction SilentlyContinue) { $s.Driver } else { $installed[0].Name }
        if ($s.Address -and -not (Get-PrinterPort -Name $s.Port -ErrorAction SilentlyContinue)) {
            Add-PrinterPort -Name $s.Port -PrinterHostAddress $s.Address -ErrorAction Stop
        }
        Add-Printer -Name $s.Name -DriverName $driver -PortName $s.Port -ErrorAction Stop
        if ($s.Location) { Set-Printer -Name $s.Name -Location $s.Location -ErrorAction SilentlyContinue }
        if ($s.Comment) { Set-Printer -Name $s.Name -Comment $s.Comment -ErrorAction SilentlyContinue }
        if ($s.Shared -and $s.ShareName) { Set-Printer -Name $s.Name -Shared $true -ShareName $s.ShareName -ErrorAction SilentlyContinue }
        Say "  Added printer: $($s.Name) (driver $driver, port $($s.Port))"
    } catch {
        $failed++
        Say "  Could not add printer $($s.Name): $($_.Exception.Message)"
        if (-not $s.Address) { Say '    It used a USB port. Unplug and replug the printer and Windows will add it.' }
    }
}
if ($failed -gt 0) { throw "$failed printer(s) could not be added back. The driver is installed; add them in Settings > Printers & scanners. The old list is in $backup" }
Say 'Canon UFRII reset complete. Printer settings are back to the driver defaults.'
