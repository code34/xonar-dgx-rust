# Explicitly invoked on a separate, recoverable DGX lab OS only.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][ValidatePattern('^[0-9A-Fa-f]{40}$')][string]$ExpectedThumbprint,
    [Parameter(Mandatory=$true)][switch]$IsolatedTestSystem
)
$ErrorActionPreference = 'Stop'
if (-not $IsolatedTestSystem) { throw 'Independent recoverable test OS required' }
if (-not [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Run PowerShell as Administrator' }
$root = $PSScriptRoot
$cer = Join-Path $root 'DGX-LAB.cer'
$exe = Join-Path $root 'XonarDgxInstaller.exe'
$thumb = $ExpectedThumbprint.ToUpperInvariant()
$cert = [Security.Cryptography.X509Certificates.X509Certificate2]::new($cer)
if ($cert.Thumbprint -ne $thumb -or $cert.HasPrivateKey -or $cert.Subject -notmatch '^CN=DGX isolated laboratory [0-9]+$' -or $cert.Subject -ne $cert.Issuer -or (Get-Date) -lt $cert.NotBefore -or (Get-Date) -gt $cert.NotAfter) { throw 'Unexpected or expired lab certificate' }
$files = @('XonarDgxInstaller.exe','driver\xonar_dgx_probe.sys','driver\xonar_dgx_apo_probe.cat','component\DgxApo.dll','component\dgx_apo.cat','diagnostics\DgxLive.exe')
foreach ($file in $files) {
    $sig = Get-AuthenticodeSignature -LiteralPath (Join-Path $root $file)
    if ($sig.Status -eq 'HashMismatch' -or -not $sig.SignerCertificate -or $sig.SignerCertificate.Thumbprint -ne $thumb) { throw "Unexpected signer: $file" }
}
$os = Get-CimInstance Win32_OperatingSystem
if ($os.BuildNumber -ne '19045' -or -not [Environment]::Is64BitOperatingSystem) { throw 'Only Windows 10 22H2 x64 is targeted' }
$added = @()
try {
    foreach ($store in @('Root','TrustedPublisher')) {
        $path = "Cert:\LocalMachine\$store\$thumb"
        if (-not (Test-Path -LiteralPath $path)) {
            Import-Certificate -FilePath $cer -CertStoreLocation "Cert:\LocalMachine\$store" | Out-Null
            $added += $path
        }
        if (-not (Test-Path -LiteralPath $path)) { throw "Certificate missing from $store" }
    }
    foreach ($file in $files) {
        $sig = Get-AuthenticodeSignature -LiteralPath (Join-Path $root $file)
        if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Thumbprint -ne $thumb) { throw "Signature verification failed: $file ($($sig.Status))" }
    }
    & $exe lab-check
    if ($LASTEXITCODE -ne 0) { throw 'Lab check failed' }
    & $exe cleanup-residues
    if ($LASTEXITCODE -eq 3010) { throw 'Previous DGX cleanup pending; restart and rerun certificate preparation.' }
    if ($LASTEXITCODE -ne 0) { throw 'ASUS backup or previous DGX cleanup failed' }
    & $exe preflight $root
    if ($LASTEXITCODE -ne 0) { throw 'Preflight failed' }
} catch {
    foreach ($path in $added) { Remove-Item -LiteralPath $path -ErrorAction Continue }
    throw
}
Write-Host 'Certificate trust and preflight OK. Driver not installed.'
