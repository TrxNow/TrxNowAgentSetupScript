# Builds the setup UI, code signs it and copies it next to the "Agent PC Setup Files" folder (the USB drive root or the repository root).
# To sign with a particular certificate: .\build.ps1 -Thumbprint <thumbprint>
# To also publish it as a GitHub release (the app checks releases for updates): .\build.ps1 -Publish
param([string]$Thumbprint, [switch]$Publish, [switch]$NoSign)
$ErrorActionPreference = 'Stop'
Remove-Item Env:TRX_TEST_BUILD -ErrorAction SilentlyContinue
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP 'trxnow-setup-target'
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
# Cargo reads .cargo\config.toml (the static C runtime) from the current folder, not from the
# manifest's folder, so build from here wherever the script was started.
Push-Location $PSScriptRoot
try {
    # Signing changes the built file in place (cargo keeps a hard link to it), so never reuse an old build.
    & $cargo clean --release -p trxnow-setup
    & $cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'Build failed.' }
} finally {
    Pop-Location
}
$built = Join-Path $env:CARGO_TARGET_DIR 'release\trxnow-setup.exe'

# A company certificate (issued by someone else, with "Trx" in its name) wins over the self-signed one.
# -NoSign builds without signing.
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
if ($cert -and -not $NoSign) {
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
    Write-Warning 'The app is NOT signed (no code-signing certificate found, or -NoSign was used).'
}

# This folder sits in "Agent PC Setup Files"; the exe goes next to that folder (the USB drive root, or the repository root).
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
Copy-Item $built (Join-Path $root 'START HERE - TrxNow Setup.exe') -Force
Write-Host "Copied to $root"

if ($Publish) {
    $version = (Select-String -Path (Join-Path $PSScriptRoot 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
    $tag = "v$version"
    $repo = 'TrxNow/TrxNowAgentSetupScript'
    $asset = Join-Path $env:TEMP 'TrxNow-Setup.exe'
    Copy-Item $built $asset -Force
    $ErrorActionPreference = 'Continue'
    gh release view $tag --repo $repo 2>&1 | Out-Null
    $exists = ($LASTEXITCODE -eq 0)
    if ($exists) { gh release upload $tag $asset --clobber --repo $repo }
    else { gh release create $tag $asset --repo $repo --title "TrxNow Agent PC Setup $version" --notes "Version $version" }
    if ($LASTEXITCODE -ne 0) { throw 'Publishing the release failed. The repository needs at least one commit before it can have releases.' }
    Write-Host "Published $tag to $repo"
}
