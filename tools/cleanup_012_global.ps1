# Cleanup only the manually copied global keys from the exact 0.1.12 lab build.
# One-time migration only. Remove the two old diagnostic keys only when
# their entire contents match the currently bound old DGX component.
# Never add global registrations or change audio protection.
$ErrorActionPreference = 'Stop'
$id = '{B71D4A28-7C95-4B5F-9A2E-D1C60F8843AB}'
$root = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine,[Microsoft.Win32.RegistryView]::Registry64)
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
try {
    $relativePaths = @("Classes\CLSID\$id","AudioEngine\AudioProcessingObjects\$id")
    $globalPaths = @("SOFTWARE\Classes\CLSID\$id","SOFTWARE\Classes\AudioEngine\AudioProcessingObjects\$id")
    $present = @()
    for ($i=0; $i -lt 2; $i++) {
        $g = $root.OpenSubKey($globalPaths[$i])
        if ($null -ne $g) { $g.Dispose(); $present += $i }
    }
    if ($present.Count -eq 0) { Write-Output 'No old global diagnostic keys found.'; return }
    $parent = @(Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -like 'PCI\VEN_13F6&DEV_8788&SUBSYS_85211043*' })
    if ($parent.Count -ne 1 -or (Get-PnpDeviceProperty -InstanceId $parent[0].InstanceId -KeyName DEVPKEY_Device_Service).Data -ne 'xonar_dgx_probe') { throw 'The previously installed experimental DGX must still be active. No keys removed.' }
    $children = @(foreach ($node in (Get-PnpDevice -PresentOnly -Class SoftwareComponent)) {
        $ids = (Get-PnpDeviceProperty -InstanceId $node.InstanceId -KeyName DEVPKEY_Device_HardwareIds -ErrorAction SilentlyContinue).Data
        $p = (Get-PnpDeviceProperty -InstanceId $node.InstanceId -KeyName DEVPKEY_Device_Parent -ErrorAction SilentlyContinue).Data
        if ($node.Status -eq 'OK' -and $ids -contains 'SWC\VEN_CODE34&CID_DGXAPO' -and $p -eq $parent[0].InstanceId) { $node }
    })
    if ($children.Count -ne 1) { throw 'Old DGX APO child not verified. No keys removed.' }
    $relative = (Get-PnpDeviceProperty -InstanceId $children[0].InstanceId -KeyName DEVPKEY_Device_Driver).Data
    if ($relative -notmatch '^\{5c4c3332-344d-483c-8739-259e934c9cc8\}\\[0-9]{4}$') { throw 'Invalid component key. No keys removed.' }
    $base = "SYSTEM\CurrentControlSet\Control\Class\$relative"
    $local = $root.OpenSubKey("$base\Classes\CLSID\$id\InProcServer32")
    if ($null -eq $local) { throw 'Old local registration not present. No keys removed.' }
    try { $dll = [string]$local.GetValue('') } finally { $local.Dispose() }
    $store = [IO.Path]::Combine($env:SystemRoot,'System32','DriverStore','FileRepository') + '\'
    if (-not [IO.Path]::IsPathRooted($dll)) { throw 'Invalid old DLL path.' }
    $dll = [IO.Path]::GetFullPath($dll)
    if (-not $dll.StartsWith($store,[StringComparison]::OrdinalIgnoreCase) -or [IO.Path]::GetFileName($dll) -ne 'DgxApo.dll' -or [IO.Path]::GetFileName([IO.Path]::GetDirectoryName($dll)) -notmatch '^dgx_apo\.inf_amd64_[0-9a-f]+$') { throw 'Unrecognized old DLL path.' }
    $sig = Get-AuthenticodeSignature -LiteralPath $dll
    if ($sig.Status -ne 'Valid' -or -not $sig.SignerCertificate -or $sig.SignerCertificate.Thumbprint -ne 'E7008D978F6F5C07344F1FEDF0AA70C00D14F552') { throw 'Old lab signature not verified.' }
    foreach ($i in $present) {
        $g = $root.OpenSubKey($globalPaths[$i])
        $l = $root.OpenSubKey("$base\$($relativePaths[$i])")
        try { if (-not (Compare-RegistryTree $g $l)) { throw 'Old global registration differs from local registration. No keys removed.' } }
        finally { if ($g) { $g.Dispose() }; if ($l) { $l.Dispose() } }
    }
    foreach ($i in $present) { $root.DeleteSubKeyTree($globalPaths[$i],$false) }
    Write-Output 'Old diagnostic global registration removed. No other keys changed.'
} finally { $root.Dispose() }
