# Starts whichever parts of Classroom Spy Pro are installed and confirms that they run:
# the Agent (a service, on monitored PCs) and the Console (a window, on the monitoring PC).
# With TRX_CHECK = 1 nothing is started; the last line printed is "ok|..." or "bad|...".
$ErrorActionPreference = 'Stop'
$check = $env:TRX_CHECK -eq '1'

# The technician can rename the service and its process, so the agent is found by its folder.
function Get-Agent {
    Get-CimInstance Win32_Service |
        Where-Object { $_.PathName -match '\\nlcspro\\|\\Classroom Spy Pro\\|csp_ctrlagentsvc' } |
        Select-Object -First 1
}
function Test-Console { [bool](Get-Process -Name csp_console -ErrorAction SilentlyContinue) }

$console = @($env:ProgramFiles, ${env:ProgramFiles(x86)}) | Where-Object { $_ } |
    ForEach-Object { Join-Path $_ 'Classroom Spy Pro\bin\csp_console.exe' } |
    Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
$agent = Get-Agent

if ($check) {
    if ($agent) {
        if ($agent.State -eq 'Running') { Write-Output 'ok|installed, agent running' }
        else { Write-Output "bad|installed, but the agent is $($agent.State.ToLower())" }
    } elseif ($console) { Write-Output 'ok|installed (Console only, no agent)' }
    else { Write-Output 'bad|installed, but there is no agent service' }
    exit 0
}

# The agent's service is created by its configuration window, which can outlive the installer.
if (-not $agent) {
    $limit = (Get-Date).AddSeconds($(if ($console) { 5 } else { 20 }))
    $longest = (Get-Date).AddMinutes(10)
    $told = $false
    while (-not $agent -and (Get-Date) -lt $longest) {
        if (Get-Process -Name csp_agtconfig -ErrorAction SilentlyContinue) {
            if (-not $told) { Write-Output 'Waiting for the Classroom Spy configuration window to be finished...'; $told = $true }
            $limit = (Get-Date).AddSeconds(20)
        } elseif ((Get-Date) -ge $limit) { break }
        Start-Sleep -Seconds 1
        $agent = Get-Agent
    }
}
if (-not $agent -and -not $console) { throw 'Classroom Spy was not found on this PC after the install.' }

if ($agent) {
    Set-Service -Name $agent.Name -StartupType Automatic
    if ($agent.State -ne 'Running') {
        Write-Output 'Starting the Classroom Spy agent...'
        Start-Service -Name $agent.Name
    }
    (Get-Service -Name $agent.Name).WaitForStatus('Running', [TimeSpan]::FromSeconds(30))
    Start-Sleep -Seconds 3 # a broken agent starts and then stops again
    if ((Get-Service -Name $agent.Name).Status -ne 'Running') { throw 'The Classroom Spy agent started but then stopped.' }
    Write-Output 'Confirmed: the Classroom Spy agent is running and starts with Windows.'
}
if ($console) {
    if (-not (Test-Console)) {
        Write-Output 'Opening the Classroom Spy Console...'
        # Through Explorer, so it does not inherit this program's administrator rights.
        Start-Process -FilePath "$env:windir\explorer.exe" -ArgumentList "`"$console`""
        for ($i = 0; $i -lt 30 -and -not (Test-Console); $i++) { Start-Sleep -Seconds 1 }
        Start-Sleep -Seconds 2
        if (-not (Test-Console)) { throw 'The Classroom Spy Console did not open.' }
    }
    Write-Output 'Confirmed: the Classroom Spy Console is open.'
    if (-not $agent) { Write-Output 'WARNING: Only the Console is installed. To monitor this PC, run the installer again and choose "Classroom Spy Agent".' }
}
