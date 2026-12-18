# Installs .NET Framework 4.8 if this PC has nothing as new as 4.6.2, which the Syncro agent needs.
# TRX_NET_OFFLINE = full path where the offline installer may be on the USB drive.
$ErrorActionPreference = 'Stop'
function Get-NetRelease {
    $key = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full' -ErrorAction SilentlyContinue
    if ($key -and $key.Release) { [int]$key.Release } else { 0 }
}
$needed = 394802 # .NET Framework 4.6.2
if ((Get-NetRelease) -ge $needed) {
    Write-Output '.NET Framework 4.6.2 or newer is already installed.'
    exit 0
}
$folder = $null
try {
    $installer = $env:TRX_NET_OFFLINE
    if (Test-Path -LiteralPath $installer) {
        Write-Output 'Using the .NET Framework installer on the USB drive.'
    } else {
        Write-Output 'Downloading .NET Framework 4.8 from Microsoft...'
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        $folder = Join-Path $env:TEMP ('trxnow-net-' + [guid]::NewGuid())
        New-Item -ItemType Directory $folder | Out-Null
        $installer = Join-Path $folder 'ndp48-web.exe'
        Invoke-WebRequest -Uri 'https://go.microsoft.com/fwlink/?LinkId=2085155' -OutFile $installer -UseBasicParsing -TimeoutSec 300
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $installer
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') {
        throw 'The .NET Framework installer is not signed by Microsoft, so it was not run.'
    }
    Write-Output 'Installing .NET Framework 4.8. This can take several minutes...'
    $code = (Start-Process -FilePath $installer -ArgumentList '/q', '/norestart' -Wait -PassThru).ExitCode
    if ($code -notin 0, 1641, 3010) { throw ".NET Framework setup failed with code $code." }
    if ((Get-NetRelease) -lt $needed) { throw '.NET Framework setup finished, but 4.6.2 or newer was not found. Restart the PC and try again.' }
    Write-Output '.NET Framework 4.8 installed.'
    if ($code -ne 0) { Write-Output 'WARNING: Restart this PC to finish the .NET Framework installation.' }
} finally {
    if ($folder) { Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue }
}
