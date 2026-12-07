# Embedded in the signed lab installer. Settings only, no driver or boot changes.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()

$devices = @(Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -like 'PCI\VEN_13F6&DEV_8788&SUBSYS_85211043*' })
if ($devices.Count -ne 1) { throw 'Exact DGX device not found' }
$service = (Get-PnpDeviceProperty -InstanceId $devices[0].InstanceId -KeyName DEVPKEY_Device_Service).Data
if ($service -ne 'xonar_dgx_probe') { throw 'Experimental DGX driver must be active' }
$root = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine,[Microsoft.Win32.RegistryView]::Registry64)
$keyName = 'SOFTWARE\code34\XonarDgxRust'
$current = 0
$currentMode = 0
$currentBands = [int[]]::new(10)
$key = $root.OpenSubKey($keyName)
if ($null -ne $key) {
    try {
        $value = $key.GetValue('MakeupGainDb',0)
        if ($value -is [int] -and $value -ge 0 -and $value -le 24) { $current = $value }
        $mode = $key.GetValue('HeadphoneMode',0)
        if ($mode -is [int] -and $mode -ge 0 -and $mode -le 3) { $currentMode = $mode }
        $blob = $key.GetValue('EqBands',$null)
        if ($blob -is [byte[]] -and $blob.Length -eq 40) {
            $decoded = [int[]]::new(10)
            [Buffer]::BlockCopy($blob,0,$decoded,0,40)
            if (@($decoded | Where-Object { $_ -lt -12 -or $_ -gt 12 }).Count -eq 0) { $currentBands = $decoded }
        }
    } finally { $key.Dispose() }
}

$form = New-Object Windows.Forms.Form
$form.Text = 'Xonar DGX Rust - Audio'
$form.StartPosition = 'CenterScreen'
$form.ClientSize = New-Object Drawing.Size(780,570)
$form.FormBorderStyle = 'FixedDialog'
$form.MaximizeBox = $false
$form.Font = New-Object Drawing.Font('Segoe UI',10)
function Add-Label($caption,$x,$y,$w,$h) {
    $l = New-Object Windows.Forms.Label
    $l.Text = $caption
    $l.Location = New-Object Drawing.Point($x,$y)
    $l.Size = New-Object Drawing.Size($w,$h)
    $form.Controls.Add($l)
    return $l
}
function Add-Button($caption,$x,$y,$w) {
    $b = New-Object Windows.Forms.Button
    $b.Text = $caption
    $b.Location = New-Object Drawing.Point($x,$y)
    $b.Size = New-Object Drawing.Size($w,32)
    $form.Controls.Add($b)
    return $b
}
[void](Add-Label 'Gain général du DSP (stéréo / 5.1 / 7.1)' 18 15 480 25)
$display = Add-Label ("+" + $current + " dB") 460 45 80 25
$slider = New-Object Windows.Forms.TrackBar
$slider.Location = New-Object Drawing.Point(18,45)
$slider.Size = New-Object Drawing.Size(435,50)
$slider.Minimum = 0
$slider.Maximum = 24
$slider.TickFrequency = 3
$slider.Value = $current
$form.Controls.Add($slider)
$slider.Add_ValueChanged({ $display.Text = '+' + $slider.Value + ' dB' })
[void](Add-Label 'Compensation numérique uniquement (pas le gain physique ASUS).' 18 100 515 26)
$b0 = Add-Button '0 dB' 18 128 90
$b9 = Add-Button '+9 dB' 115 128 90
$b16 = Add-Button '+16 dB' 212 128 90
$b0.Add_Click({ $slider.Value = 0 })
$b9.Add_Click({ $slider.Value = 9 })
$b16.Add_Click({ $slider.Value = 16 })
[void](Add-Label 'Niveau du DAC CS4245 (appliqué au prochain démarrage du pilote)' 18 174 744 25)
$modeBox = New-Object Windows.Forms.ComboBox
$modeBox.DropDownStyle = 'DropDownList'
$modeBox.Location = New-Object Drawing.Point(18,201)
$modeBox.Size = New-Object Drawing.Size(744,28)
[void]$modeBox.Items.AddRange([object[]]@('Actuel (-4 dB)','VOIP (<32 ohms, -16 dB DAC)','Pro-gaming (32-64 ohms, -7 dB DAC)','Exciter (>64 ohms, 0 dB DAC)'))
$modeBox.SelectedIndex = $currentMode
$form.Controls.Add($modeBox)
[void](Add-Label 'Égaliseur 10 bandes (+/-12 dB)' 18 240 370 24)
$profiles = [ordered]@{
    'Neutre' = @(0,0,0,0,0,0,0,0,0,0)
    'Rock' = @(4,3,2,0,-1,-1,1,3,4,3)
    'Jazz' = @(2,2,1,0,1,2,2,1,1,2)
    'Techno' = @(5,4,2,0,-2,-1,1,3,4,3)
    'Rap / Hip-hop' = @(5,4,2,0,-1,0,1,2,2,1)
    'Drum and Bass' = @(5,4,1,-1,-2,0,2,3,3,2)
    'Pop' = @(1,2,2,1,0,1,2,2,1,1)
    'Classique' = @(2,1,0,0,0,0,0,1,2,2)
    'Voix' = @(-3,-2,-1,0,2,3,3,2,0,-1)
    'Jeux' = @(0,1,0,-1,0,1,3,3,2,1)
}
$presets = New-Object Windows.Forms.ComboBox
$presets.DropDownStyle = 'DropDownList'
$presets.Location = New-Object Drawing.Point(450,237)
$presets.Size = New-Object Drawing.Size(312,28)
foreach ($name in $profiles.Keys) { [void]$presets.Items.Add($name) }
[void]$presets.Items.Add('Personnalisé')
$form.Controls.Add($presets)
$freq = @('31.5','63','125','250','500','1k','2k','4k','8k','16k')
$sliders = @()
$values = @()
for ($i=0; $i -lt 10; $i++) {
    $x = 18 + 74*$i
    [void](Add-Label $freq[$i] $x 275 70 23)
    $v = Add-Label ("$($currentBands[$i]) dB") $x 433 70 25
    $t = New-Object Windows.Forms.TrackBar
    $t.Orientation = 'Vertical'
    $t.Location = New-Object Drawing.Point($x,301)
    $t.Size = New-Object Drawing.Size(45,130)
    $t.Minimum = -12
    $t.Maximum = 12
    $t.TickFrequency = 6
    $t.Value = $currentBands[$i]
    $t.Tag = $i
    $form.Controls.Add($t)
    $sliders += $t
    $values += $v
    $t.Add_ValueChanged({
        param($sender,$eventArgs)
        $values[[int]$sender.Tag].Text = "$($sender.Value) dB"
        if (-not $script:loadingPreset) { $presets.SelectedIndex = $presets.Items.Count-1 }
    })
}
$script:loadingPreset = $false
$presets.SelectedIndex = $presets.Items.Count-1
foreach ($name in $profiles.Keys) {
    if (($profiles[$name] -join ',') -eq ($currentBands -join ',')) { $presets.SelectedItem = $name; break }
}
$presets.Add_SelectedIndexChanged({
    $selected = [string]$presets.SelectedItem
    if ($profiles.Contains($selected)) {
        $script:loadingPreset = $true
        try { for ($j=0; $j -lt 10; $j++) { $sliders[$j].Value = $profiles[$selected][$j] } }
        finally { $script:loadingPreset = $false }
    }
})
$notice = Add-Label 'Volume Windows bas avant application. Le mode DAC nécessite un redémarrage du pilote ; le DSP nécessite un nouveau graphe audio.' 18 468 744 48
$apply = Add-Button 'Appliquer' 540 528 105
$close = Add-Button 'Fermer' 657 528 105
$close.Add_Click({ $form.Close() })
$apply.Add_Click({
    if ($slider.Value -gt $current -or $modeBox.SelectedIndex -ne $currentMode -or @($sliders | Where-Object { $_.Value -gt 0 }).Count -gt 0) {
        $answer = [Windows.Forms.MessageBox]::Show($form,'Le volume peut augmenter fortement. Baissez le volume Windows avant de continuer.','Réglages audio','OKCancel','Warning')
        if ($answer -ne 'OK') { return }
    }
    try {
        $write = $root.CreateSubKey($keyName)
        try {
            $write.SetValue('MakeupGainDb',[int]$slider.Value,[Microsoft.Win32.RegistryValueKind]::DWord)
            $write.SetValue('HeadphoneMode',[int]$modeBox.SelectedIndex,[Microsoft.Win32.RegistryValueKind]::DWord)
            $bandValues = [int[]]@($sliders | ForEach-Object { $_.Value })
            $bytes = [byte[]]::new(40)
            [Buffer]::BlockCopy($bandValues,0,$bytes,0,40)
            $write.SetValue('EqBands',$bytes,[Microsoft.Win32.RegistryValueKind]::Binary)
        } finally { $write.Dispose() }
        $script:current = $slider.Value
        $script:currentMode = $modeBox.SelectedIndex
        $notice.Text = 'Réglages enregistrés. Relancer les applications audio pour le DSP ; redémarrer Windows pour le DAC. Aucun redémarrage automatique.'
    } catch { [void][Windows.Forms.MessageBox]::Show($form,$_.Exception.Message,'Erreur','OK','Error') }
})
try { [void]$form.ShowDialog() }
finally { $form.Dispose(); $root.Dispose() }
