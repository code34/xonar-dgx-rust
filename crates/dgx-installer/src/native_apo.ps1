# Verify exact local DGX component; the explicitly test-signed Windows 10
# lab route may additionally register the project's two global COM keys.
# expectedInf, expectedThumb and action are supplied by the installer.
$ErrorActionPreference = 'Stop'
$id = '{B71D4A28-7C95-4B5F-9A2E-D1C60F8843AB}'
$legacy = '{87A9FA55-136B-4E77-9333-27D397AA6106}'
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
function Copy-RegistryTree($from,$to) {
    foreach ($n in $from.GetValueNames()) {
        $to.SetValue($n,$from.GetValue($n,$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames),$from.GetValueKind($n))
    }
    foreach ($n in $from.GetSubKeyNames()) {
        $a = $from.OpenSubKey($n)
        $b = $to.CreateSubKey($n)
        try { Copy-RegistryTree $a $b } finally { $a.Dispose(); $b.Dispose() }
    }
}
$globalPaths = @("SOFTWARE\Classes\CLSID\$id","SOFTWARE\Classes\AudioEngine\AudioProcessingObjects\$id")
$relativePaths = @("Classes\CLSID\$id","AudioEngine\AudioProcessingObjects\$id")
if ($action -notin @('verify','register','remove','preflight')) { throw 'Invalid APO action.' }
$lab = -not [string]::IsNullOrEmpty($expectedThumb)
if ($action -ne 'verify' -and (-not $lab -or (Get-CimInstance Win32_OperatingSystem).BuildNumber -ne '19045')) {
    throw 'Global registration is restricted to the signed Windows 10 22H2 lab route.'
}
if ($action -in @('remove','preflight')) {
    $check = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine,[Microsoft.Win32.RegistryView]::Registry64)
    try {
        $found = $false
        foreach ($sub in $globalPaths) {
            $g = $check.OpenSubKey($sub)
            if ($null -ne $g) { $g.Dispose(); $found = $true }
        }
        if (-not $found) { Write-Output 'OK'; return }
        if ($action -eq 'preflight') { throw 'Existing DGX global registration: clean the previous lab build before installing.' }
    } finally { $check.Dispose() }
}
$parent = @(Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -like 'PCI\VEN_13F6&DEV_8788&SUBSYS_85211043*' })
if ($parent.Count -ne 1) { throw 'Exact DGX parent not found.' }
if ((Get-PnpDeviceProperty -InstanceId $parent[0].InstanceId -KeyName DEVPKEY_Device_Service).Data -ne 'xonar_dgx_probe') { throw 'Experimental parent not active.' }
$children = @(foreach ($node in (Get-PnpDevice -PresentOnly -Class SoftwareComponent)) {
    if ($node.Status -ne 'OK') { continue }
    $ids = (Get-PnpDeviceProperty -InstanceId $node.InstanceId -KeyName DEVPKEY_Device_HardwareIds -ErrorAction SilentlyContinue).Data
    $p = (Get-PnpDeviceProperty -InstanceId $node.InstanceId -KeyName DEVPKEY_Device_Parent -ErrorAction SilentlyContinue).Data
    if ($ids -contains 'SWC\VEN_CODE34&CID_DGXAPO' -and $p -eq $parent[0].InstanceId) { $node }
})
if ($children.Count -ne 1) { throw 'Expected one active DGX APO child.' }
$child = $children[0]
$inf = (Get-PnpDeviceProperty -InstanceId $child.InstanceId -KeyName DEVPKEY_Device_DriverInfPath).Data
if ($inf -notmatch '^oem[0-9]+\.inf$' -or ($expectedInf -and $inf -ne $expectedInf)) { throw 'Unexpected active component INF.' }
$relative = (Get-PnpDeviceProperty -InstanceId $child.InstanceId -KeyName DEVPKEY_Device_Driver).Data
if ($relative -notmatch '^\{5c4c3332-344d-483c-8739-259e934c9cc8\}\\[0-9]{4}$') { throw 'Invalid component software key.' }
$root = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine,[Microsoft.Win32.RegistryView]::Registry64)
try {
    $base = "SYSTEM\CurrentControlSet\Control\Class\$relative"
    $com = $root.OpenSubKey("$base\Classes\CLSID\$id\InProcServer32")
    $apo = $root.OpenSubKey("$base\AudioEngine\AudioProcessingObjects\$id")
    try {
        if ($null -eq $com -or $null -eq $apo) { throw 'Device-relative COM or AudioEngine registration is missing.' }
        $dll = [string]$com.GetValue('')
        if ($com.GetValue('ThreadingModel') -ne 'Both' -or $apo.GetValue('Flags') -ne 12 -or
            $apo.GetValue('NumAPOInterfaces') -ne 1 -or $apo.GetValue('APOInterface0') -ne '{FD7F2B29-24D0-4B5C-B177-592C39F9CA10}') {
            throw 'Unexpected native APO registration properties.'
        }
        $store = [IO.Path]::Combine($env:SystemRoot,'System32','DriverStore','FileRepository') + '\'
        if (-not [IO.Path]::IsPathRooted($dll)) { throw 'APO DLL path must be absolute.' }
        $dll = [IO.Path]::GetFullPath($dll)
        if (-not $dll.StartsWith($store,[StringComparison]::OrdinalIgnoreCase) -or
            [IO.Path]::GetFileName($dll) -ne 'DgxApo.dll' -or
            [IO.Path]::GetFileName([IO.Path]::GetDirectoryName($dll)) -notmatch '^dgx_apo\.inf_amd64_[0-9a-f]+$') {
            throw 'APO DLL is not in the expected DriverStore package.'
        }
        $sig = Get-AuthenticodeSignature -LiteralPath $dll
        if ($sig.Status -ne 'Valid' -or -not $sig.SignerCertificate -or
            ($expectedThumb -and $sig.SignerCertificate.Thumbprint -ne $expectedThumb)) { throw 'Unexpected installed APO DLL signature.' }
        if ($lab) {
            $missing = @()
            for ($i=0; $i -lt 2; $i++) {
                $global = $root.OpenSubKey($globalPaths[$i])
                $local = $root.OpenSubKey("$base\$($relativePaths[$i])")
                try {
                    if ($null -eq $local) { throw 'Local DGX registration missing.' }
                    if ($null -eq $global) { $missing += $i }
                    elseif (-not (Compare-RegistryTree $local $global)) { throw 'Global DGX key differs from the verified local registration. No keys changed.' }
                } finally { if ($global) { $global.Dispose() }; if ($local) { $local.Dispose() } }
            }
            if ($action -eq 'remove') {
                for ($i=0; $i -lt 2; $i++) {
                    if ($missing -notcontains $i) { $root.DeleteSubKeyTree($globalPaths[$i],$false) }
                }
                Write-Output 'OK'
                return
            }
            if ($action -eq 'register') {
                $created = @()
                try {
                    foreach ($i in $missing) {
                        $local = $root.OpenSubKey("$base\$($relativePaths[$i])")
                        if ($null -eq $local) { throw 'Verified source no longer present.' }
                        try {
                            $global = $root.CreateSubKey($globalPaths[$i])
                            $created += $i
                            try { Copy-RegistryTree $local $global; if (-not (Compare-RegistryTree $local $global)) { throw 'Copy verification failed.' } }
                            finally { $global.Dispose() }
                        } finally { $local.Dispose() }
                    }
                } catch {
                    foreach ($i in $created) { $root.DeleteSubKeyTree($globalPaths[$i],$false) }
                    throw
                }
            } elseif ($missing.Count -ne 0) {
                throw 'Expected Windows 10 lab COM registration missing. Run activate-apo-lab after completing PnP installation.'
            }
        } else {
            foreach ($sub in $globalPaths) {
                $global = $root.OpenSubKey($sub)
                if ($null -ne $global) { $global.Dispose(); throw 'Release candidate must not have global registration.' }
            }
        }
        foreach ($sub in @("SOFTWARE\Classes\CLSID\$legacy","SOFTWARE\Classes\AudioEngine\AudioProcessingObjects\$legacy")) {
            $old = $root.OpenSubKey($sub)
            if ($null -ne $old) { $old.Dispose(); Write-Warning 'Legacy diagnostic global CLSID is still present; remove using the previous build recovery procedure.' }
        }
        Write-Output 'OK'
    } finally {
        if ($null -ne $com) { $com.Dispose() }
        if ($null -ne $apo) { $apo.Dispose() }
    }
} finally { $root.Dispose() }
