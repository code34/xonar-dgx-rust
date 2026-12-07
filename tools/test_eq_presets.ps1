$ErrorActionPreference = 'Stop'
# Execute the actual EQ page from the embedded control script, not a copy of
# the presets. No registry writes, device access or display of the full UI.
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$source = Get-Content -Raw -Encoding UTF8 (Join-Path $PSScriptRoot '../crates/dgx-installer/src/control.ps1')
$eqName = [string][char]0xC9 + 'galiseur'
$start = $source.IndexOf(('$page = $pages[''' + $eqName + ''']'))
$end = $source.IndexOf('$page = $pages[''Microphone'']')
if ($start -lt 0 -or $end -le $start) { throw 'EQ page boundary not found' }
$pages = @{}
$pages[$eqName] = New-Object Windows.Forms.Panel
$muted = [Drawing.Color]::Gray
$accent = [Drawing.Color]::White
$currentBands = [int[]]::new(10)
function Add-Label($text,$x,$y,$w,$h,$size=10,$color=$accent) {
    $label = New-Object Windows.Forms.Label
    $label.Text = $text
    $label
}
function Add-Combo($x,$y,$w) {
    $combo = New-Object Windows.Forms.ComboBox
    $combo.DropDownStyle = 'DropDownList'
    $combo
}
function Add-Track($x,$y,$w,$h,$min,$max,$value,$step) {
    $track = New-Object Windows.Forms.TrackBar
    $track.Minimum = $min
    $track.Maximum = $max
    $track.Value = $value
    $track
}
function Add-Button($text,$x,$y,$w) {
    $button = New-Object Windows.Forms.Button
    $button.Text = $text
    $button
}
. ([scriptblock]::Create($source.Substring($start,$end-$start)))
if ($script:eqNames.Count -lt 10 -or $script:eqSliders.Count -ne 10) { throw 'EQ setup failed' }
for ($i=0; $i -lt $script:eqNames.Count; $i++) {
    $script:eqPresets.SelectedIndex = $i
    $name = [string]$script:eqNames[$i]
    $target = $script:eqProfiles[$name]
    for ($j=0; $j -lt 10; $j++) {
        if ($script:eqSliders[$j].Value -ne $target[$j]) { throw "Preset $name, slider $j mismatch" }
        if ($script:eqLabels[$j].Text -ne "$($target[$j]) dB") { throw "Preset $name, label $j mismatch" }
    }
}
$script:eqSliders[0].Value = -7
if ($script:eqPresets.SelectedIndex -ne $script:eqNames.Count) { throw 'Manual change did not select custom' }
Set-EqPreset ([int]$script:eqPresets.SelectedIndex)
if ($script:eqSliders[0].Value -ne -7) { throw 'Apply replaced custom band' }
Set-EqPreset 0
if (@($script:eqSliders | Where-Object { $_.Value -ne 0 }).Count -ne 0) { throw 'Reset failed' }
Write-Host 'All EQ preset selection, manual editing and reset tests passed'
