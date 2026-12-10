$ErrorActionPreference = 'Stop'
# Execute the actual EQ page from the embedded control script, not a copy of
# the presets. No registry writes, device access or display of the full UI.
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$source = Get-Content -Raw -Encoding UTF8 (Join-Path $PSScriptRoot '../crates/dgx-installer/src/control.ps1')
$locStart=$source.IndexOf('# DGX_LOCALIZATION_BEGIN')
$locEnd=$source.IndexOf('# DGX_LOCALIZATION_END',$locStart)
if ($locStart -lt 0 -or $locEnd -le $locStart) { throw 'Localization block missing' }
. ([scriptblock]::Create($source.Substring($locStart,$locEnd-$locStart)))
$script:uiEnglish=$true
if ((T ([string][char]0xC9+'coute')) -ne 'Listening' -or (T 'Appliquer') -ne 'Apply') {throw 'English captions not translated'}
$script:uiEnglish=$false
if ((T 'Appliquer') -ne 'Appliquer') {throw 'French captions not preserved'}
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
$script:uiEnglish=$true
. ([scriptblock]::Create($source.Substring($start,$end-$start)))
if ($script:eqPresets.Items[0] -ne 'Flat' -or $script:eqPresets.Items[$script:eqNames.Count] -ne 'Custom') {throw 'EQ English combo localization failed'}
foreach ($name in $script:eqNames) {
    $max = 4
    if (@($script:eqProfiles[$name] | Where-Object { [Math]::Abs($_) -gt $max }).Count -ne 0) {throw "Overaggressive built-in preset: $name"}
}
if (@($script:eqNames | Where-Object { $_ -match '\[0\.1\.25\]' }).Count -ne 0) {throw 'Obsolete preset present'}
if ($script:eqNames.Count -ne 16 -or @($script:eqNames | Sort-Object -Unique).Count -ne 16) {throw 'Expected 16 unique modern presets'}
if (($script:eqProfiles['Drum and Bass'] -join ',') -ne '4,3,0,-2,-1,0,1,2,1,0') {throw 'Modern DnB curve changed'}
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
