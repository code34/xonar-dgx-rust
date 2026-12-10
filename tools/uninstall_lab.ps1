# Restore ASUS before removing the exact certificate for this package.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][ValidatePattern('^[0-9A-Fa-f]{40}$')][string]$ExpectedThumbprint,
    [switch]$ExitTestMode
)
$ErrorActionPreference = 'Stop'
if (-not [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Run PowerShell as Administrator' }
$thumb = $ExpectedThumbprint.ToUpperInvariant()
$cert = [Security.Cryptography.X509Certificates.X509Certificate2]::new((Join-Path $PSScriptRoot 'DGX-LAB.cer'))
$exe = Join-Path $PSScriptRoot 'XonarDgxInstaller.exe'
$sig = Get-AuthenticodeSignature -LiteralPath $exe
if ($cert.Thumbprint -ne $thumb -or $cert.Subject -notmatch '^CN=DGX isolated laboratory [0-9]+$' -or $sig.Status -ne 'Valid' -or -not $sig.SignerCertificate -or $sig.SignerCertificate.Thumbprint -ne $thumb) { throw 'Unexpected lab package identity' }
& $exe uninstall
if ($LASTEXITCODE -eq 3010) {
    Write-Host 'Restart required. Certificate and boot policy retained. Rerun this script after reboot.'
    exit 3010
}
if ($LASTEXITCODE -ne 0) { throw 'ASUS restoration failed; certificate and boot policy unchanged' }
$devices = @(Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -like 'PCI\VEN_13F6&DEV_8788&SUBSYS_85211043*' })
if ($devices.Count -ne 1) { throw 'Cannot confirm exact DGX device; trust retained' }
$svc = (Get-PnpDeviceProperty -InstanceId $devices[0].InstanceId -KeyName DEVPKEY_Device_Service).Data
$problem = (Get-PnpDeviceProperty -InstanceId $devices[0].InstanceId -KeyName DEVPKEY_Device_ProblemCode).Data
if ($svc -ne 'cmudaxp' -or $problem -ne 0) { throw 'ASUS binding not verified; trust retained' }
# Refuse to remove trust if any remaining third-party driver package uses
# this lab signer. A failure to inspect the driver store is fail-closed.
foreach ($driver in @(Get-WindowsDriver -Online)) {
    if (-not $driver.OriginalFileName) { throw 'Cannot identify driver-store package; trust retained' }
    $folder = Split-Path -Parent $driver.OriginalFileName
    foreach ($cat in @(Get-ChildItem -LiteralPath $folder -Filter '*.cat' -File -ErrorAction Stop)) {
        $signature = Get-AuthenticodeSignature -LiteralPath $cat.FullName
        if ($signature.SignerCertificate -and $signature.SignerCertificate.Thumbprint -eq $thumb) {
            throw "Lab certificate still used by $($driver.Driver); trust retained"
        }
    }
}
foreach ($store in @('TrustedPublisher','Root')) {
    $path = "Cert:\LocalMachine\$store\$thumb"
    if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
}
$settings = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine,[Microsoft.Win32.RegistryView]::Registry64)
try {
    $audio = $settings.OpenSubKey('SOFTWARE\code34\XonarDgxRust',$true)
    if ($null -ne $audio) {
        try {
            foreach ($name in @('MakeupGainDb','HeadphoneMode','EqBands','DirectStereo','MicGainCode','DacBalanceCode','LiveDspSettings','HeadphoneCorrectionV1','DirectionalRoomV1','ExpansionPolicyV1','HeadphoneOutput','MicSource','MeterToken')) { $audio.DeleteValue($name,$false) }
        } finally { $audio.Dispose() }
    }
} finally { $settings.Dispose() }
Write-Host 'ASUS binding verified; this package certificate and experimental audio settings removed.'
if ($ExitTestMode) {
    & bcdedit.exe /set testsigning off
    if ($LASTEXITCODE -ne 0) { throw 'ASUS restored; disabling test signing failed' }
    Write-Host 'Test signing disabled for next boot. Restart manually after checking audio.'
}
