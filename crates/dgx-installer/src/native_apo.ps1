# Read-only verification of the currently bound DGX component. Variables
# expectedInf and expectedThumb are supplied by the signed installer.
$ErrorActionPreference = 'Stop'
$id = '{B71D4A28-7C95-4B5F-9A2E-D1C60F8843AB}'
$legacy = '{87A9FA55-136B-4E77-9333-27D397AA6106}'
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
        foreach ($sub in @("SOFTWARE\Classes\CLSID\$id","SOFTWARE\Classes\AudioEngine\AudioProcessingObjects\$id")) {
            $global = $root.OpenSubKey($sub)
            if ($null -ne $global) { $global.Dispose(); throw 'New CLSID must not have global COM registration.' }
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
