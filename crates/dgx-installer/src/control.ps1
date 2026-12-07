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
$key = $root.OpenSubKey($keyName)
if ($null -ne $key) {
    try {
        $value = $key.GetValue('MakeupGainDb',0)
        if ($value -is [int] -and $value -ge 0 -and $value -le 24) { $current = $value }
    } finally { $key.Dispose() }
}

$form = New-Object Windows.Forms.Form
$form.Text = 'Xonar DGX Rust - Audio'
$form.StartPosition = 'CenterScreen'
$form.ClientSize = New-Object Drawing.Size(550,345)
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
[void](Add-Label 'Gain général du DSP 5.1 / 7.1' 18 15 480 25)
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
[void](Add-Label 'Amplification matérielle : VOIP / Pro-gaming / Exciter' 18 175 515 25)
[void](Add-Label 'Non disponible : commande du codec non validée. Aucun changement matériel.' 18 201 515 42)
$notice = Add-Label 'Baisser le volume Windows avant tout changement. Fermer puis rouvrir les applications audio ; redémarrage audio si nécessaire.' 18 247 515 48
$apply = Add-Button 'Appliquer' 310 304 105
$close = Add-Button 'Fermer' 425 304 105
$close.Add_Click({ $form.Close() })
$apply.Add_Click({
    if ($slider.Value -gt $current) {
        $answer = [Windows.Forms.MessageBox]::Show($form,'Le volume peut augmenter fortement. Baissez le volume Windows avant de continuer.','Gain numérique','OKCancel','Warning')
        if ($answer -ne 'OK') { return }
    }
    try {
        $write = $root.CreateSubKey($keyName)
        try { $write.SetValue('MakeupGainDb',[int]$slider.Value,[Microsoft.Win32.RegistryValueKind]::DWord) }
        finally { $write.Dispose() }
        $script:current = $slider.Value
        $notice.Text = "Gain enregistré : +$current dB. Effectif à la prochaine création du graphe audio. Aucun service redémarré."
    } catch { [void][Windows.Forms.MessageBox]::Show($form,$_.Exception.Message,'Erreur','OK','Error') }
})
try { [void]$form.ShowDialog() }
finally { $form.Dispose(); $root.Dispose() }
