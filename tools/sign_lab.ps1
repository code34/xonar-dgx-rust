# Run only on an ephemeral CI runner. No target-machine boot configuration
# or certificate trust is changed by the resulting package.
param([Parameter(Mandatory=$true)][string]$Source,
      [Parameter(Mandatory=$true)][string]$Destination,
      [Parameter(Mandatory=$true)][string]$Inf2Cat,
      [Parameter(Mandatory=$true)][string]$SignTool)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS -or $env:GITHUB_ACTIONS -ne 'true') { throw 'CI runner only' }
if (Test-Path $Destination) { throw 'Destination already exists' }
Copy-Item -Recurse $Source $Destination
$root = (Resolve-Path $Destination).Path
Write-Host 'Creating ephemeral software signing key'
$cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject "CN=DGX isolated laboratory $env:GITHUB_RUN_ID" -CertStoreLocation Cert:\CurrentUser\My -Provider 'Microsoft Software Key Storage Provider' -KeyExportPolicy NonExportable -HashAlgorithm SHA256 -KeyAlgorithm RSA -KeyLength 3072 -NotAfter (Get-Date).AddDays(30)
$thumb = $cert.Thumbprint
$cer = Join-Path $root 'DGX-LAB.cer'
try {
    Export-Certificate -Cert $cert -FilePath $cer | Out-Null
    # Trust is temporary and limited to the disposable runner for verification.
    # CurrentUser Root can display a confirmation dialog in a noninteractive
    # runner. Use the disposable runner's machine root via certutil -f.
    Write-Host "Temporarily trusting CI certificate $thumb on this runner only"
    & certutil.exe -f -addstore Root $cer
    if ($LASTEXITCODE -ne 0) { throw 'CI root-store import failed' }
    function Invoke-Tool($exe, [string[]]$arguments) {
        Write-Host "Running $(Split-Path $exe -Leaf): $($arguments -join ' ')"
        & $exe @arguments
        if ($LASTEXITCODE -ne 0) { throw "Tool failed: $exe ($LASTEXITCODE)" }
    }
    function Sign-File($file) {
        Invoke-Tool $SignTool @('sign','/fd','SHA256','/s','My','/sha1',$thumb,$file)
        Write-Host "Checking Authenticode: $file"
        $signature = Get-AuthenticodeSignature -LiteralPath $file
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $thumb) {
            throw "Unexpected signature: $file ($($signature.Status))"
        }
    }
    $sets = @(
        @{ Folder='driver'; Inf='xonar_dgx.inf'; Image='xonar_dgx_probe.sys'; Cat='xonar_dgx_apo_probe.cat' },
        @{ Folder='component'; Inf='dgx_apo.inf'; Image='DgxApo.dll'; Cat='dgx_apo.cat' }
    )
    foreach ($set in $sets) {
        $folder = Join-Path $root $set.Folder
        $image = Join-Path $folder $set.Image
        $catalog = Join-Path $folder $set.Cat
        Remove-Item -LiteralPath $catalog
        Sign-File $image
        Invoke-Tool $Inf2Cat @("/driver:$folder",'/os:10_X64','/verbose')
        Sign-File $catalog
        foreach ($member in @($set.Inf,$set.Image)) {
            Invoke-Tool $SignTool @('verify','/pa','/v','/c',$catalog,(Join-Path $folder $member))
        }
    }
    $env:DGX_LAB_CERT_THUMBPRINT = $thumb
    foreach ($panel in @('crates/dgx-installer/src/gui.ps1','crates/dgx-installer/src/control.ps1','crates/dgx-installer/src/native_apo.ps1','crates/dgx-installer/src/legacy_apo_cleanup.ps1')) {
        $tokens = $null; $errors = $null
        [System.Management.Automation.Language.Parser]::ParseFile((Join-Path $PWD $panel), [ref]$tokens, [ref]$errors) | Out-Null
        if ($errors.Count -ne 0) { $errors | ForEach-Object { Write-Host "$($_.Extent.StartLineNumber): $($_.Message)" }; throw "PowerShell parse errors in $panel" }
    }
    # Compile the embedded C# interop with Windows PowerShell, without
    # executing the UI or touching a device on this runner.
    $control = Get-Content -Raw -LiteralPath 'crates/dgx-installer/src/control.ps1'
    $match = [regex]::Match($control, "(?ms)^Add-Type -TypeDefinition @'\r?\n(.*?)\r?\n'@")
    if (-not $match.Success) { throw 'Codec C# source missing' }
    $interop = Join-Path $env:RUNNER_TEMP 'DgxCodecControl.cs'
    $match.Groups[1].Value | Set-Content -Encoding UTF8 -LiteralPath $interop
    & powershell.exe -NoProfile -NonInteractive -Command "Add-Type -Path '$interop' -ErrorAction Stop; if (-not [DgxCodecControl].GetMethod('Apply')) { throw 'Missing codec API' }"
    if ($LASTEXITCODE -ne 0) { throw 'Windows PowerShell C# interop compile failed' }
    cargo build --release -p dgx-installer --features lab-install
    if ($LASTEXITCODE -ne 0) { throw 'Lab installer build failed' }
    $exe = Join-Path $root 'XonarDgxInstaller.exe'
    Copy-Item target/release/XonarDgxInstaller.exe $exe
    Sign-File $exe
    Sign-File (Join-Path $root 'diagnostics/DgxLive.exe')
    # Check that normal install routes remain locked, even in the lab binary.
    foreach ($route in @('install','install-integrated')) {
        $out = & $exe $route 'nonexistent' 2>&1
        if ($LASTEXITCODE -ne 1 -or ($out -join ' ') -notmatch 'Installation disabled') {
            throw "Ordinary installation route not locked: $route"
        }
    }
    @"
LABORATORY ONLY. Not Microsoft-signed and not a production release.
Build $env:GITHUB_SHA
Certificate thumbprint: $thumb
Certificate valid until: $($cert.NotAfter.ToString('yyyy-MM-dd HH:mm:ss zzz'))
No private key is exported. Do not install on daily-use Windows.
An independent Windows 10 22H2 x64 test installation with physical DGX,
recoverable disk image and functioning recovery media is required.
No automatic trust or boot policy changes on extraction. Optional operator-invoked scripts are documented in INSTALLATION-WINDOWS.md.
Normal install commands stay disabled. Read INSTALLATION-WINDOWS.md first.

Quick reference (elevated PowerShell on isolated test Windows only):
  bcdedit.exe /set testsigning on
  Restart if Test Mode was just enabled; stop if policy refuses.
  Uninstall any previous build from its own package and certificate first.
  .\XonarDgxInstaller.exe lab-check
  .\XonarDgxInstaller.exe backup
  Copy the ASUS recovery backup and WinRE script to external media.
  .\install_lab_cert.ps1 -ExpectedThumbprint $thumb -IsolatedTestSystem
  .\XonarDgxInstaller.exe install-lab . --isolated-test-system
  Stop on error. Restart on code 3010, then:
  .\XonarDgxInstaller.exe activate-apo-lab
  .\XonarDgxInstaller.exe apo-status
  .\XonarDgxInstaller.exe control
  Start with Front Panel headphone playback at low volume, 48 kHz.

Uninstall from this exact installed package:
  .\uninstall_lab.ps1 -ExpectedThumbprint $thumb
  Alternative (also exit Test Mode after ASUS is restored):
  .\uninstall_lab.ps1 -ExpectedThumbprint $thumb -ExitTestMode
  On 3010 restart and repeat; on failure use recovery, never force removal.

Verify the ZIP hash and this certificate against the GitHub build log.
Physical Front Panel playback was operator-confirmed for corrected 0.1.29;
this statement does not independently qualify subsequent packages or other outputs.
"@ | Set-Content -Encoding utf8 (Join-Path $root 'README.txt')
    Copy-Item docs/LAB-TEST.md,docs/INSTALLATION-WINDOWS.md,docs/INSTALLER-RECOVERY.md $root
    Copy-Item tools/install_lab_cert.ps1,tools/uninstall_lab.ps1,tools/cleanup_012_global.ps1 $root
    foreach ($script in @('install_lab_cert.ps1','uninstall_lab.ps1','cleanup_012_global.ps1')) {
        $tokens = $null; $errors = $null
        [System.Management.Automation.Language.Parser]::ParseFile((Join-Path $root $script), [ref]$tokens, [ref]$errors) | Out-Null
        if ($errors.Count -ne 0) { throw "PowerShell parse errors in $script" }
    }
    Get-ChildItem $root -Recurse -File | Sort-Object FullName | ForEach-Object {
        "$((Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash)  $($_.FullName.Substring($root.Length+1))"
    } | Set-Content -Encoding ascii (Join-Path $root 'SHA256SUMS.txt')
} finally {
    & certutil.exe -delstore Root $thumb
    if ($LASTEXITCODE -ne 0) { Write-Warning "CI certificate cleanup failed" }
    Remove-Item "Cert:\CurrentUser\My\$thumb" -ErrorAction SilentlyContinue
    Remove-Item Env:\DGX_LAB_CERT_THUMBPRINT -ErrorAction SilentlyContinue
}

# Expected install refusal exit codes must not leak into the CI step result.
exit 0
