# Invoked only after a healthy ASUS binding and verified recovery backup.
# No forced PnP removal, wildcard registry deletion, or boot-policy changes.
$ErrorActionPreference = 'Stop'
function Get-DgxPackageKind($provider,$leaf,$body) {
    if ($provider -ne 'code34') { return '' }
    if ($body -notmatch '(?im)^\s*Provider\s*=\s*"code34"\s*$') { return '' }
    if ($leaf -eq 'xonar_dgx.inf' -and
        $body -match '(?im)^\s*Class\s*=\s*MEDIA\s*$' -and
        $body -match 'PCI\\VEN_13F6&DEV_8788&SUBSYS_85211043' -and
        $body -match '(?im)^\s*AddService\s*=\s*xonar_dgx_probe\s*,') { return 'driver' }
    if ($leaf -eq 'dgx_apo.inf' -and
        $body -match '(?im)^\s*Class\s*=\s*SoftwareComponent\s*$' -and
        $body -match 'SWC\\VEN_CODE34&CID_DGXAPO') { return 'component' }
    return ''
}
function Test-RecordedInf($kind,$hash,$recorded) {
    return ($recorded.ContainsKey($kind) -and $recorded[$kind].ContainsKey($hash))
}
# END PURE FUNCTIONS
function Compare-RegistryTree($a,$b) {
    if ($null -eq $a -or $null -eq $b) { return $false }
    $an = @($a.GetValueNames() | Sort-Object)
    $bn = @($b.GetValueNames() | Sort-Object)
    if ($an.Count -ne $bn.Count -or ($an -join '|') -ne ($bn -join '|')) { return $false }
    foreach ($n in $an) {
        if ($a.GetValueKind($n) -ne $b.GetValueKind($n)) { return $false }
        $v1 = $a.GetValue($n,$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        $v2 = $b.GetValue($n,$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        if ($v1 -is [array] -or $v2 -is [array] -or $v1 -cne $v2) { return $false }
    }
    $an = @($a.GetSubKeyNames() | Sort-Object)
    $bn = @($b.GetSubKeyNames() | Sort-Object)
    if ($an.Count -ne $bn.Count -or ($an -join '|') -ne ($bn -join '|')) { return $false }
    foreach ($n in $an) {
        $x = $a.OpenSubKey($n)
        $y = $b.OpenSubKey($n)
        try { if (-not (Compare-RegistryTree $x $y)) { return $false } }
        finally { if ($x) { $x.Dispose() }; if ($y) { $y.Dispose() } }
    }
    return $true
}

function Assert-Asus {
    $dgx = @(Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -like 'PCI\VEN_13F6&DEV_8788&SUBSYS_85211043*' })
    if ($dgx.Count -ne 1) { throw 'Exact DGX parent not found; cleanup refused.' }
    $script:parentId = $dgx[0].InstanceId
    $svc = (Get-PnpDeviceProperty -InstanceId $script:parentId -KeyName DEVPKEY_Device_Service).Data
    $problem = (Get-PnpDeviceProperty -InstanceId $script:parentId -KeyName DEVPKEY_Device_ProblemCode).Data
    if ($svc -ne 'cmudaxp' -or $problem -ne 0) { throw 'Healthy ASUS binding required; cleanup refused.' }
}
function Invoke-PnpCleanup([string[]]$arguments) {
    & pnputil.exe @arguments
    $code = $LASTEXITCODE
    if ($code -in @(3010,1641)) {
        Write-Host 'PnP cleanup pending: restart, then rerun the same cleanup command.'
        exit 3010
    }
    if ($code -ne 0) { throw "PnP cleanup failed ($code); recovery and certificate trust retained." }
}
function Test-PinnedSigner($path,$expected) {
    $sig = Get-AuthenticodeSignature -LiteralPath $path
    return ($sig.SignerCertificate -and $sig.SignerCertificate.Thumbprint -eq $expected -and
        $sig.SignerCertificate.Subject -match '^CN=DGX isolated laboratory [0-9]+$' -and
        $sig.SignerCertificate.Subject -eq $sig.SignerCertificate.Issuer -and
        $sig.Status -in @('Valid','NotTrusted'))
}
function Get-DgxInventory {
    @(Get-WindowsDriver -Online -ErrorAction Stop | Where-Object {
        $_.OriginalFileName -and
        ([IO.Path]::GetFileName($_.OriginalFileName) -in @('xonar_dgx.inf','dgx_apo.inf'))
    })
}
function Get-VerifiedCandidates {
    foreach ($d in @(Get-DgxInventory)) {
        $leaf = [IO.Path]::GetFileName($d.OriginalFileName)
        if ($d.Driver -notmatch '^oem[0-9]+\.inf$') { throw 'Unexpected published INF name.' }
        $inf = [IO.Path]::GetFullPath($d.OriginalFileName)
        if (-not $inf.StartsWith($script:storePath,[StringComparison]::OrdinalIgnoreCase)) { throw "Unexpected DriverStore path: $inf" }
        $published = Join-Path (Join-Path $env:SystemRoot 'INF') $d.Driver
        $hash = (Get-FileHash -LiteralPath $inf -Algorithm SHA256).Hash
        if ((Get-FileHash -LiteralPath $published -Algorithm SHA256).Hash -ne $hash) { throw "Published INF identity changed: $($d.Driver)" }
        $body = Get-Content -LiteralPath $inf -Raw
        $kind = Get-DgxPackageKind $d.ProviderName $leaf $body
        if (-not $kind -or -not (Test-RecordedInf $kind $hash $script:recorded)) {
            throw "Unverified DGX candidate $($d.Driver); no blind deletion. Check recovery manifests."
        }
        $catMatch = [regex]::Match($body,'(?im)^\s*CatalogFile\s*=\s*"?([a-z0-9_.-]+\.cat)"?\s*(?:;[^\r\n]*)?$')
        if (-not $catMatch.Success) { throw "Unverified catalog name for $($d.Driver)" }
        $folder = Split-Path -Parent $inf
        $cat = Join-Path $folder $catMatch.Groups[1].Value
        $sig = Get-AuthenticodeSignature -LiteralPath $cat
        if (-not $sig.SignerCertificate) { throw "No catalog signer for $($d.Driver)" }
        $thumb = $sig.SignerCertificate.Thumbprint
        if (-not $script:pinned.ContainsKey($thumb) -or -not (Test-PinnedSigner $cat $thumb)) {
            throw "Unverified DGX signer for $($d.Driver): $thumb. Package retained."
        }
        [pscustomobject]@{ Name=$d.Driver; Kind=$kind; Hash=$hash; Folder=$folder; Thumb=$thumb }
    }
}
function Remove-VerifiedGlobals($candidates) {
    $reg = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine,[Microsoft.Win32.RegistryView]::Registry64)
    try {
        foreach ($id in @('{B71D4A28-7C95-4B5F-9A2E-D1C60F8843AB}','{87A9FA55-136B-4E77-9333-27D397AA6106}')) {
            $globalPaths = @("SOFTWARE\Classes\CLSID\$id","SOFTWARE\Classes\AudioEngine\AudioProcessingObjects\$id")
            $localPaths = @("Classes\CLSID\$id","AudioEngine\AudioProcessingObjects\$id")
            $found = @()
            for ($i=0; $i -lt 2; $i++) {
                $g = $reg.OpenSubKey($globalPaths[$i])
                if ($null -ne $g) { $g.Dispose(); $found += $i }
            }
            if ($found.Count -eq 0) { continue }
            $classPath = 'SYSTEM\CurrentControlSet\Control\Class\{5c4c3332-344d-483c-8739-259e934c9cc8}'
            $class = $reg.OpenSubKey($classPath)
            $verified = $false
            if ($null -ne $class) {
                try {
                    foreach ($sub in $class.GetSubKeyNames()) {
                        if ($sub -notmatch '^[0-9]{4}$') { continue }
                        $base = "$classPath\$sub"
                        $com = $reg.OpenSubKey("$base\$($localPaths[0])\InProcServer32")
                        if ($null -eq $com) { continue }
                        try { $dll = [string]$com.GetValue('') } finally { $com.Dispose() }
                        $matching = @($candidates | Where-Object { $_.Kind -eq 'component' -and $dll -eq (Join-Path $_.Folder 'DgxApo.dll') })
                        if ($matching.Count -ne 1 -or -not (Test-PinnedSigner $dll $matching[0].Thumb)) { continue }
                        $equal = $true
                        foreach ($i in $found) {
                            $g = $reg.OpenSubKey($globalPaths[$i])
                            $l = $reg.OpenSubKey("$base\$($localPaths[$i])")
                            try { if (-not (Compare-RegistryTree $g $l)) { $equal = $false } }
                            finally { if ($g) {$g.Dispose()}; if ($l) {$l.Dispose()} }
                        }
                        if ($equal) { $verified = $true; break }
                    }
                } finally { $class.Dispose() }
            }
            if (-not $verified) { throw "Unverified orphan global DGX registration $id; no registry deletion, retain trust." }
            foreach ($i in $found) { $reg.DeleteSubKeyTree($globalPaths[$i],$false) }
            Write-Host "Verified global APO registration removed: $id"
        }
    } finally { $reg.Dispose() }
}
function Get-DgxChildren {
    foreach ($node in @(Get-PnpDevice -ErrorAction Stop | Where-Object { $_.Class -eq 'SoftwareComponent' })) {
        $ids = (Get-PnpDeviceProperty -InstanceId $node.InstanceId -KeyName DEVPKEY_Device_HardwareIds -ErrorAction SilentlyContinue).Data
        if ($ids -notcontains 'SWC\VEN_CODE34&CID_DGXAPO') { continue }
        $parent = (Get-PnpDeviceProperty -InstanceId $node.InstanceId -KeyName DEVPKEY_Device_Parent -ErrorAction SilentlyContinue).Data
        if ($parent -ne $script:parentId) { throw "Unverified DGX component parent: $($node.InstanceId)" }
        $node
    }
}
$thumb = $env:DGX_CLEANUP_CURRENT_THUMB
if ($thumb -notmatch '^[0-9A-Fa-f]{40}$') { throw 'Missing pinned lab signer.' }
$mode = $env:DGX_CLEANUP_MODE
if ($mode -notin @('rollback','migration','uninstall')) { throw 'Invalid cleanup mode.' }
if ((Get-CimInstance Win32_OperatingSystem).BuildNumber -ne '19045' -or -not [Environment]::Is64BitOperatingSystem) { throw 'Windows 10 22H2 x64 required.' }
Assert-Asus
$script:storePath = (Join-Path $env:SystemRoot 'System32\DriverStore\FileRepository') + '\'
$script:pinned = @{}
foreach ($t in @($thumb,'D39F25DE7382542A5EA6F6AD50607B415764827D','E923FD99D5040E0F461B3A0157D5D7720E5119BA','E7008D978F6F5C07344F1FEDF0AA70C00D14F552')) { $script:pinned[$t] = $true }
$script:recorded = @{ driver=@{}; component=@{} }
$recovery = Join-Path $env:ProgramData 'XonarDgxRust\Recovery'
foreach ($dir in @(Get-ChildItem -LiteralPath $recovery -Directory -ErrorAction Stop)) {
    $manifest = Join-Path $dir.FullName 'manifest.txt'
    if (-not (Test-Path -LiteralPath $manifest -PathType Leaf)) { continue }
    foreach ($line in @(Get-Content -LiteralPath $manifest)) {
        if ($line -match '^lab_cert_thumbprint=([0-9A-Fa-f]{40})$') { $script:pinned[$Matches[1]] = $true }
    }
    foreach ($kind in @('driver','component')) {
        $file = Join-Path $dir.FullName ($kind + '-staged.inf')
        if (Test-Path -LiteralPath $file -PathType Leaf) {
            $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
            $script:recorded[$kind][$hash] = $true
        }
    }
}
# Inventory and validate everything before any mutation. Old OEM numbers can
# be reused, so match package content and signer instead of manifest numbers.
$candidates = @(Get-VerifiedCandidates)
$children = @(Get-DgxChildren)
Remove-VerifiedGlobals $candidates
foreach ($node in $children) {
    Assert-Asus
    Invoke-PnpCleanup @('/remove-device',$node.InstanceId)
}
# Remove components first; no forced removal if an application holds a package.
foreach ($d in @($candidates | Sort-Object Kind,Name)) {
    Assert-Asus
    $published = Join-Path (Join-Path $env:SystemRoot 'INF') $d.Name
    if (-not (Test-Path -LiteralPath $published -PathType Leaf)) { continue }
    if ((Get-FileHash -LiteralPath $published -Algorithm SHA256).Hash -ne $d.Hash) { throw "INF number reused: $($d.Name)" }
    Invoke-PnpCleanup @('/delete-driver',$d.Name,'/uninstall')
    Write-Host "Removed verified $($d.Kind): $($d.Name)"
}
Assert-Asus
$remaining = @(Get-DgxInventory)
if ($remaining.Count -ne 0) { throw ('DGX packages remain: ' + ($remaining.Driver -join ', ')) }
if (@(Get-DgxChildren).Count -ne 0) { throw 'DGX APO device nodes remain; cleanup incomplete.' }
Remove-VerifiedGlobals @()
# PnP owns the service registration; do not delete it by hand. A service
# marked for deletion can persist until reboot, notably while audiodg holds it.
$service = @(Get-CimInstance Win32_SystemDriver -Filter "Name='xonar_dgx_probe'")
$serviceKey = 'HKLM:\SYSTEM\CurrentControlSet\Services\xonar_dgx_probe'
if ($service.Count -ne 0 -or (Test-Path -LiteralPath $serviceKey)) {
    if (@($service | Where-Object { $_.Started -or $_.State -eq 'Running' }).Count -ne 0) {
        throw 'DGX kernel service still running; cleanup incomplete, trust retained.'
    }
    Write-Host 'DGX service registration remains after package removal. Restart and rerun cleanup; certificate trust retained.'
    exit 3010
}
$settings = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine,[Microsoft.Win32.RegistryView]::Registry64)
try {
    $audio = $settings.OpenSubKey('SOFTWARE\code34\XonarDgxRust',$true)
    if ($null -ne $audio) {
        try {
            foreach ($name in @('MakeupGainDb','HeadphoneMode','EqBands','DirectStereo','MicGainCode','MicSource','DacBalanceCode','LiveDspSettings','HeadphoneCorrectionV1','DirectionalRoomV1','ExpansionPolicyV1','HeadphoneOutput','MeterToken')) { $audio.DeleteValue($name,$false) }
        } finally { $audio.Dispose() }
    }
} finally { $settings.Dispose() }
if ($mode -ne 'rollback') {
    # Never revoke a signer still used by another package. Inspect the complete
    # third-party inventory, not merely the packages targeted above.
    $used = @{}
    foreach ($d in @(Get-WindowsDriver -Online -ErrorAction Stop)) {
        if (-not $d.OriginalFileName) { throw 'Driver-store inventory incomplete; trust retained.' }
        foreach ($cat in @(Get-ChildItem -LiteralPath (Split-Path -Parent $d.OriginalFileName) -Filter '*.cat' -File -ErrorAction Stop)) {
            $sig = Get-AuthenticodeSignature -LiteralPath $cat.FullName
            if ($sig.SignerCertificate) { $used[$sig.SignerCertificate.Thumbprint] = $true }
        }
    }
    foreach ($t in $script:pinned.Keys) {
        if ($mode -eq 'migration' -and $t -eq $thumb) { continue }
        foreach ($store in @('TrustedPublisher','Root')) {
            $path = "Cert:\LocalMachine\$store\$t"
            if (-not (Test-Path -LiteralPath $path)) { continue }
            if ($used.ContainsKey($t)) { throw "DGX signer $t still used; trust retained." }
            $cert = Get-Item -LiteralPath $path
            if ($cert.Subject -notmatch '^CN=DGX isolated laboratory [0-9]+$' -or $cert.Subject -ne $cert.Issuer -or $cert.HasPrivateKey) { throw "Unexpected certificate $t; trust retained." }
            Remove-Item -LiteralPath $path -ErrorAction Stop
            if (Test-Path -LiteralPath $path) { throw "Certificate removal failed: $t" }
        }
    }
}
Write-Host 'CLEANUP VERIFIED: ASUS healthy; no DGX driver or APO packages, DGX component nodes, kernel service or known global APO registration remain. Recovery backups preserved.'
