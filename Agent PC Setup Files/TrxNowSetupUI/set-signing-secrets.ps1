# Run once, on the PC that holds the code-signing certificate, so GitHub releases are signed.
# It sends the certificate AND ITS PRIVATE KEY to this repository's encrypted Actions secrets.
# Needs the GitHub CLI (gh), signed in with admin rights to the repository.
# To use a particular certificate: .\set-signing-secrets.ps1 -Thumbprint <thumbprint>
param([string]$Thumbprint)
$ErrorActionPreference = 'Stop'
$repo = 'TrxNow/TrxNowAgentSetupScript'

# The same choice build.ps1 makes, so local builds and releases carry the same signature.
$certs = @(Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
    Where-Object { $_.HasPrivateKey -and $_.NotAfter -gt (Get-Date) })
if ($Thumbprint) {
    $cert = $certs | Where-Object Thumbprint -eq $Thumbprint | Select-Object -First 1
} else {
    $cert = $certs | Where-Object { $_.Subject -match 'Trx' } |
        Sort-Object @{ Expression = { $_.Subject -eq $_.Issuer } }, @{ Expression = 'NotAfter'; Descending = $true } |
        Select-Object -First 1
}
if (-not $cert) { throw 'No usable code-signing certificate was found.' }

Write-Host "Certificate: $($cert.Subject)"
Write-Host "Thumbprint:  $($cert.Thumbprint)"
Write-Host "Expires:     $($cert.NotAfter)"
if ((Read-Host "Upload this certificate and its private key to $repo? (y/N)") -ne 'y') { return }

$bytes = New-Object byte[] 32
[Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
$password = [Convert]::ToBase64String($bytes)
$pfx = Join-Path $env:TEMP "codesign-$([guid]::NewGuid()).pfx"
try {
    $secure = ConvertTo-SecureString $password -AsPlainText -Force
    Export-PfxCertificate -Cert $cert -FilePath $pfx -Password $secure | Out-Null
    # Piped in, so neither value appears on a command line.
    [Convert]::ToBase64String([IO.File]::ReadAllBytes($pfx)) | gh secret set CODESIGN_PFX_BASE64 --repo $repo
    if ($LASTEXITCODE -ne 0) { throw 'Could not save CODESIGN_PFX_BASE64.' }
    $password | gh secret set CODESIGN_PFX_PASSWORD --repo $repo
    if ($LASTEXITCODE -ne 0) { throw 'Could not save CODESIGN_PFX_PASSWORD.' }
} finally {
    Remove-Item $pfx -Force -ErrorAction SilentlyContinue
}
Write-Host 'Done. The next release will be signed.'
