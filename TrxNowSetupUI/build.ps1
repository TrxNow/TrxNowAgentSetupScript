# Builds the setup UI, code signs it and copies it to the root of the USB drive.
# To sign with a particular certificate: .\build.ps1 -Thumbprint <thumbprint>
param([string]$Thumbprint)
$ErrorActionPreference = 'Stop'
Remove-Item Env:TRX_TEST_BUILD -ErrorAction SilentlyContinue
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP 'trxnow-setup-target'
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
& $cargo build --release --manifest-path (Join-Path $PSScriptRoot 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'Build failed.' }
$built = Join-Path $env:CARGO_TARGET_DIR 'release\trxnow-setup.exe'

# A company certificate (issued by someone else, with "Trx" in its name) wins over the self-signed one.
$certs = @(Get-ChildItem Cert:\CurrentUser\My, Cert:\LocalMachine\My -CodeSigningCert |
    Where-Object { $_.HasPrivateKey -and $_.NotAfter -gt (Get-Date) })
if ($Thumbprint) {
    $cert = $certs | Where-Object Thumbprint -eq $Thumbprint | Select-Object -First 1
    if (-not $cert) { throw "No usable code-signing certificate with thumbprint $Thumbprint." }
} else {
    $cert = $certs | Where-Object { $_.Subject -match 'Trx' } |
        Sort-Object @{ Expression = { $_.Subject -eq $_.Issuer } }, @{ Expression = 'NotAfter'; Descending = $true } |
        Select-Object -First 1
}
if ($cert) {
    # The timestamp keeps the signature valid after the certificate expires.
    # signtool comes with the Windows SDK that the C++ build tools install.
    $signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
        Sort-Object FullName | Select-Object -Last 1
    if (-not $signtool) { throw 'signtool.exe was not found. Install the Windows SDK.' }
    $store = @()
    if ($cert.PSParentPath -like '*LocalMachine*') { $store = @('/sm') }
    & $signtool.FullName sign @store /sha1 $cert.Thumbprint /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 $built
    if ($LASTEXITCODE -ne 0) { throw 'Signing failed.' }
    Write-Host "Signed with $($cert.Subject)"
} else {
    Write-Warning 'No code-signing certificate found. The app is NOT signed.'
}

$root = [System.IO.Path]::GetPathRoot($PSScriptRoot)
Copy-Item $built (Join-Path $root 'START HERE - TrxNow Setup.exe') -Force
Write-Host "Copied to $root"
