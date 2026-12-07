$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$source = Get-Content -Raw -Encoding UTF8 (Join-Path $PSScriptRoot '../crates/dgx-installer/src/control.ps1')
$start = $source.IndexOf('// DGX_METER_TYPES_BEGIN')
$end = $source.IndexOf('// DGX_METER_TYPES_END',$start)
if ($start -lt 0 -or $end -le $start) { throw 'Meter source boundaries missing' }
Add-Type -ReferencedAssemblies 'System.dll','System.Core.dll','System.Drawing.dll','System.Windows.Forms.dll' -TypeDefinition ($source.Substring($start,$end-$start))
if ([Math]::Abs([DgxMeterDisplay]::Db(0.5)+6.0206) -gt 0.001) { throw 'Incorrect dBFS conversion' }
$data = [int[]]::new(17)
$data[0]=500000; $data[8]=250000; $data[10]=31250; $data[12]=1; $data[14]=8; $data[15]=1
foreach ($kind in 0..2) {
    $meter = New-Object DgxMeterDisplay($kind)
    $meter.Size = New-Object Drawing.Size(655,350)
    $bitmap = New-Object Drawing.Bitmap(655,350)
    try {
        $meter.UpdateLevels($data,0.2,0.3)
        $meter.DrawToBitmap($bitmap,(New-Object Drawing.Rectangle(0,0,655,350)))
        $meter.UpdateLevels($null,-1,-1)
    } finally { $bitmap.Dispose(); $meter.Dispose() }
}
Write-Host 'Meter type compilation, dBFS conversion and actual WinForms painting passed.'
