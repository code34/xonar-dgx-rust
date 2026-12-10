$ErrorActionPreference = 'Stop'
# Verify actual settings functions from the embedded control, with an
# in-memory registry stand-in. No write to the system or WinForms needed.
$source = Get-Content -Raw -Encoding UTF8 (Join-Path $PSScriptRoot '../crates/dgx-installer/src/control.ps1')
$tokens = $null
$errors = $null
[void][System.Management.Automation.Language.Parser]::ParseInput($source,[ref]$tokens,[ref]$errors)
if ($errors.Count -ne 0) { throw ($errors | Out-String) }
$a = $source.IndexOf('# DGX_DIRECTIONAL_ROOM_BEGIN')
$b = $source.IndexOf('# DGX_DIRECTIONAL_ROOM_END')
if ($a -lt 0 -or $b -le $a) { throw 'Directional room settings block missing' }
. ([scriptblock]::Create($source.Substring($a,$b-$a)))
$script:uiEnglish = $true
if ((@(Get-DirectionalRoomOptions)).Count -ne 4 -or (@(Get-DirectionalRoomOptions))[3] -ne 'Original room (0.1.25)') {
    throw 'English options are out of order'
}
$script:uiEnglish = $false
if ((@(Get-DirectionalRoomOptions)).Count -ne 4 -or (@(Get-DirectionalRoomOptions))[3] -notlike 'Pi*origine*') {
    throw 'French options are out of order'
}
$script:writes = @()
$script:disposals = 0
$script:failWrite = $false
$key = [pscustomobject]@{}
$key | Add-Member ScriptMethod SetValue { param($name,$value,$kind)
    if ($script:failWrite) { throw 'mock write failure' }
    $script:writes += @{Name=$name; Value=$value; Kind=$kind}
}
$key | Add-Member ScriptMethod Dispose { $script:disposals++ }
$registry = [pscustomobject]@{ Key=$key }
$registry | Add-Member ScriptMethod CreateSubKey { param($path)
    if ($path -ne 'TEST') { throw 'Unexpected registry path' }; $this.Key
}
foreach ($v in 0..3) { Set-DirectionalRoomPreference $registry 'TEST' $v }
if ($script:writes.Count -ne 4 -or $script:disposals -ne 4) {throw 'Expected four writes and four disposals'}
foreach ($v in 0..3) {
    $record = $script:writes[$v]
    if ($record.Name -ne 'DirectionalRoomV1' -or $record.Value -ne $v -or
        $record.Kind -ne [Microsoft.Win32.RegistryValueKind]::DWord) {throw 'Incorrect persistence contract'}
}
try { Set-DirectionalRoomPreference $registry 'TEST' 4; throw 'unexpected acceptance' }
catch { if ($_.Exception.Message -notlike '*Invalid directional room selection*') { throw } }
if ($script:disposals -ne 4 -or $script:writes.Count -ne 4) {throw 'Invalid preference touched the registry'}
$script:failWrite = $true
try { Set-DirectionalRoomPreference $registry 'TEST' 0; throw 'unexpected success' }
catch { if ($_.Exception.Message -notlike '*mock write failure*') { throw } }
if ($script:disposals -ne 5) {throw 'Failed write did not dispose the key'}
Write-Host 'Directional room captions and persistence contract passed.'
