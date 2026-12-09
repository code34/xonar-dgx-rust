$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$source = Get-Content -Raw -Encoding UTF8 (Join-Path $PSScriptRoot '../crates/dgx-installer/src/control.ps1')
$start = $source.IndexOf('// DGX_METER_TYPES_BEGIN')
$end = $source.IndexOf('// DGX_METER_TYPES_END',$start)
if ($start -lt 0 -or $end -le $start) { throw 'Meter source boundaries missing' }
Add-Type -ReferencedAssemblies 'System.dll','System.Core.dll','System.Drawing.dll','System.Windows.Forms.dll' -TypeDefinition ($source.Substring($start,$end-$start))
if ([Math]::Abs([DgxMeterDisplay]::Db(0.5)+6.0206) -gt 0.001) { throw 'Incorrect dBFS conversion' }
$data = [int[]]::new(25)
$data[0]=500000; $data[8]=250000; $data[10]=31250; $data[12]=1; $data[14]=8; $data[15]=1; $data[17]=1050000; $data[18]=250000; $data[19]=750; $data[20]=375; $data[21]=0; $data[22]=0; $data[23]=750000; $data[24]=4
foreach ($kind in 0..2) {
    $meter = New-Object DgxMeterDisplay($kind)
    $meter.Size = New-Object Drawing.Size(655,350)
    $bitmap = New-Object Drawing.Bitmap(655,350)
    try {
        $meter.UpdateLevels($data,0.2,0.3)
        $meter.DrawToBitmap($bitmap,(New-Object Drawing.Rectangle(0,0,655,350)))
        $meter.English=$true
        $meter.DrawToBitmap($bitmap,(New-Object Drawing.Rectangle(0,0,655,350)))
        $meter.UpdateLevels($null,-1,-1)
    } finally { $bitmap.Dispose(); $meter.Dispose() }
}
Write-Host 'Meter type compilation, dBFS conversion and actual WinForms painting passed.'

# Exercise the exact slider used by every page via native mouse messages.
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DgxMouseTest {
    [DllImport("user32.dll", EntryPoint="SendMessageW")]
    static extern IntPtr Send(IntPtr h,int m,IntPtr w,IntPtr l);
    public static void Click(IntPtr handle,int x,int y) {
        IntPtr l=new IntPtr((y << 16) | (x & 65535));
        Send(handle,0x201,new IntPtr(1),l);
        Send(handle,0x202,IntPtr.Zero,l);
    }
}
'@
[Windows.Forms.Application]::EnableVisualStyles()
$form = New-Object Windows.Forms.Form
try {
    foreach ($case in @(@{Min=0;Max=100;Vertical=$false;Target=73},@{Min=-12;Max=12;Vertical=$true;Target=7},@{Min=0;Max=48;Vertical=$false;Target=31},@{Min=-12;Max=11;Vertical=$false;Target=-5},@{Min=0;Max=3;Vertical=$false;Target=2},@{Min=0;Max=24;Vertical=$false;Target=17})) {
        $track = New-Object DgxPreciseTrackBar
        $track.Minimum = $case.Min
        $track.Maximum = $case.Max
        $track.SmallChange = 1
        if ($case.Vertical) { $track.Orientation = 'Vertical'; $track.Size = New-Object Drawing.Size(45,186) }
        else { $track.Size = New-Object Drawing.Size(658,52) }
        $form.Controls.Add($track)
        try {
            $track.Value = $case.Min
            foreach ($target in @($case.Target,$case.Max,$case.Min)) {
                $p = $track.PointForValue($target)
                [DgxMouseTest]::Click($track.Handle,$p.X,$p.Y)
                if ($track.Value -ne $target) { throw "Mouse mapping failure: $($case.Min)..$($case.Max) vertical=$($case.Vertical), target=$target actual=$($track.Value)" }
            }
        } finally { $form.Controls.Remove($track); $track.Dispose() }
    }
} finally { $form.Dispose() }
$applyStart = $source.IndexOf('$apply.Add_Click({')
$applyEnd = $source.IndexOf('$script:meterSession = $null',$applyStart)
if ($applyStart -lt 0 -or $applyEnd -le $applyStart) { throw 'Apply handler boundaries missing' }
if ($source.Substring($applyStart,$applyEnd-$applyStart) -match 'MessageBox|OKCancel') { throw 'Modal Apply prompt remains' }
Write-Host 'Native slider mouse position tests (horizontal and vertical) and nonmodal Apply passed.'
