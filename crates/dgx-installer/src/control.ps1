# Embedded in the signed lab installer. No polling, audio thread or boot changes.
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
$currentDirect = 0
$currentMic = 24
$currentBalance = 24
$currentBands = [int[]]::new(10)
function Read-Setting($key,$name,$default,$maximum) {
    if ($null -eq $key) { return $default }
    $v = $key.GetValue($name,$default)
    if ($v -is [int] -and $v -ge 0 -and $v -le $maximum) { return $v }
    return $default
}
$key = $root.OpenSubKey($keyName)
if ($null -ne $key) {
    try {
        $current = Read-Setting $key 'MakeupGainDb' 0 24
        $currentMode = Read-Setting $key 'HeadphoneMode' 0 3
        $currentDirect = Read-Setting $key 'DirectStereo' 0 1
        $currentMic = Read-Setting $key 'MicGainCode' 24 48
        $currentBalance = Read-Setting $key 'DacBalanceCode' 24 48
        $blob = $key.GetValue('EqBands',$null)
        if ($blob -is [byte[]] -and $blob.Length -eq 40) {
            $decoded = [int[]]::new(10)
            [Buffer]::BlockCopy($blob,0,$decoded,0,40)
            if (@($decoded | Where-Object { $_ -lt -12 -or $_ -gt 12 }).Count -eq 0) { $currentBands = $decoded }
        }
    } finally { $key.Dispose() }
}

# Restrained, high-contrast palette. Native controls remain keyboard accessible.
$bg = [Drawing.ColorTranslator]::FromHtml('#16191C')
$nav = [Drawing.ColorTranslator]::FromHtml('#202428')
$surface = [Drawing.ColorTranslator]::FromHtml('#292E33')
$fg = [Drawing.ColorTranslator]::FromHtml('#E8ECEF')
$muted = [Drawing.ColorTranslator]::FromHtml('#B0BAC1')
$accent = [Drawing.ColorTranslator]::FromHtml('#8BC7BC')
$form = New-Object Windows.Forms.Form
$form.Text = 'Xonar DGX | Audio Control'
$form.StartPosition = 'CenterScreen'
$form.ClientSize = New-Object Drawing.Size(900,600)
$form.AutoScaleMode = 'Dpi'
$form.FormBorderStyle = 'FixedDialog'
$form.MaximizeBox = $false
$form.BackColor = $bg
$form.ForeColor = $fg
$form.Font = New-Object Drawing.Font('Segoe UI',10)
function Add-Label($caption,$x,$y,$w,$h,$size=10,$color=$fg) {
    $l = New-Object Windows.Forms.Label
    $l.Text = $caption
    $l.ForeColor = $color
    $l.Font = New-Object Drawing.Font('Segoe UI',$size)
    $l.Location = New-Object Drawing.Point($x,$y)
    $l.Size = New-Object Drawing.Size($w,$h)
    $page.Controls.Add($l)
    return $l
}
function Add-Button($caption,$x,$y,$w,$h=36) {
    $b = New-Object Windows.Forms.Button
    $b.Text = $caption
    $b.Location = New-Object Drawing.Point($x,$y)
    $b.Size = New-Object Drawing.Size($w,$h)
    $b.FlatStyle = 'Flat'
    $b.FlatAppearance.BorderSize = 0
    $b.BackColor = $surface
    $b.ForeColor = $fg
    $page.Controls.Add($b)
    return $b
}
function Add-Combo($x,$y,$w) {
    $c = New-Object Windows.Forms.ComboBox
    $c.DropDownStyle = 'DropDownList'
    $c.FlatStyle = 'Flat'
    $c.BackColor = $surface
    $c.ForeColor = $fg
    $c.Location = New-Object Drawing.Point($x,$y)
    $c.Size = New-Object Drawing.Size($w,30)
    $page.Controls.Add($c)
    return $c
}
function Add-Track($x,$y,$w,$h,$min,$max,$value,$step) {
    $t = New-Object Windows.Forms.TrackBar
    $t.Location = New-Object Drawing.Point($x,$y)
    $t.Size = New-Object Drawing.Size($w,$h)
    $t.BackColor = $bg
    $t.Minimum = $min
    $t.Maximum = $max
    $t.TickFrequency = $step
    $t.Value = $value
    $page.Controls.Add($t)
    return $t
}
$sidebar = New-Object Windows.Forms.Panel
$sidebar.Location = New-Object Drawing.Point(0,0)
$sidebar.Size = New-Object Drawing.Size(174,600)
$sidebar.BackColor = $nav
$form.Controls.Add($sidebar)
$page = $sidebar
[void](Add-Label 'XONAR' 20 24 135 30 19 $fg)
[void](Add-Label 'DGX / RUST' 22 58 135 22 10 $accent)
[void](Add-Label 'AUDIO CONTROL' 22 84 135 22 9 $muted)
$pages = @{}
$buttons = @{}
$names = @('Écoute','Égaliseur','Microphone','Système')
for ($i=0; $i -lt $names.Count; $i++) {
    $name = $names[$i]
    $b = Add-Button $name 12 (140+48*$i) 150 40
    $b.TextAlign = 'MiddleLeft'
    $b.Padding = New-Object Windows.Forms.Padding(10,0,0,0)
    $b.Tag = $name
    $buttons[$name] = $b
    $p = New-Object Windows.Forms.Panel
    $p.Location = New-Object Drawing.Point(174,0)
    $p.Size = New-Object Drawing.Size(726,510)
    $p.BackColor = $bg
    $p.Visible = $false
    $pages[$name] = $p
    $form.Controls.Add($p)
    $b.Add_Click({
        param($sender,$eventArgs)
        foreach ($n in $names) {
            $pages[$n].Visible = ($n -eq $sender.Tag)
            $buttons[$n].BackColor = if ($n -eq $sender.Tag) { $accent } else { $surface }
            $buttons[$n].ForeColor = if ($n -eq $sender.Tag) { $bg } else { $fg }
        }
    })
}
[void](Add-Label '0.1.12 · LAB' 22 546 135 30 9 $muted)

$page = $pages['Écoute']
[void](Add-Label 'Écoute' 30 23 650 38 25)
[void](Add-Label 'Réglages essentiels de la sortie casque.' 32 67 650 25 10 $muted)
[void](Add-Label 'Mode de traitement' 32 110 650 25 12)
$processing = Add-Combo 32 140 654
[void]$processing.Items.AddRange([object[]]@('Surround / DSP (automatique)','Direct Hi-Fi (stéréo uniquement)'))
$processing.SelectedIndex = $currentDirect
[void](Add-Label 'Pour le mode Direct, configurer Windows en stéréo. Les flux 5.1/7.1 restent traités pour ne perdre aucun canal.' 32 174 655 42 10 $muted)
[void](Add-Label 'Niveau casque · DAC CS4245' 32 230 650 25 12)
$modeBox = Add-Combo 32 260 654
[void]$modeBox.Items.AddRange([object[]]@('Réglage actuel (-4 dB)','VOIP (<32 ohms)','Pro-gaming (32-64 ohms)','Exciter (>64 ohms)'))
$modeBox.SelectedIndex = $currentMode
[void](Add-Label 'Gain général DSP' 32 322 460 25 12)
$display = Add-Label ("+" + $current + " dB") 590 318 96 30 16 $accent
$slider = Add-Track 28 355 658 52 0 24 $current 3
$slider.Add_ValueChanged({ $display.Text = '+' + $slider.Value + ' dB' })
[void](Add-Label 'Balance DAC (atténuation uniquement)' 32 418 480 25 11)
$balanceDisplay = Add-Label '' 525 418 165 25 10 $accent
$balance = Add-Track 28 450 658 45 0 48 $currentBalance 12
function Balance-Text {
    $v = ($balance.Value-24)/2
    if ($v -eq 0) { $balanceDisplay.Text = 'Centre' }
    elseif ($v -lt 0) { $balanceDisplay.Text = "Droite : $v dB" }
    else { $balanceDisplay.Text = "Gauche : -$v dB" }
}
Balance-Text
$balance.Add_ValueChanged({ Balance-Text })
function Update-DirectUi {
    $slider.Enabled = ($processing.SelectedIndex -eq 0)
}
$processing.Add_SelectedIndexChanged({ Update-DirectUi })
Update-DirectUi

$page = $pages['Égaliseur']
[void](Add-Label 'Égaliseur' 30 23 650 38 25)
[void](Add-Label '10 bandes · réglage identique aux deux oreilles.' 32 67 650 25 10 $muted)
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

[void](Add-Label 'Profil musical' 32 114 200 27 12)
$presets = Add-Combo 240 110 446
foreach ($name in $profiles.Keys) { [void]$presets.Items.Add($name) }
[void]$presets.Items.Add('Personnalisé')
$freq = @('31.5','63','125','250','500','1k','2k','4k','8k','16k')
$sliders = @()
$values = @()
for ($i=0; $i -lt 10; $i++) {
    $x = 30 + 66*$i
    [void](Add-Label $freq[$i] $x 170 62 25)
    $t = Add-Track ($x+6) 202 45 186 -12 12 $currentBands[$i] 6
    $t.Orientation = 'Vertical'
    $t.Size = New-Object Drawing.Size(45,186)
    $t.Tag = $i
    $v = Add-Label ("$($currentBands[$i]) dB") $x 395 64 25 10 $accent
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
$flat = Add-Button 'Réinitialiser' 32 446 144
$flat.Add_Click({ $presets.SelectedItem = 'Neutre' })
[void](Add-Label 'Fréquences en Hz · plage ±12 dB · ignoré en Direct stéréo.' 190 452 496 35 10 $muted)

$page = $pages['Microphone']
[void](Add-Label 'Microphone' 30 23 650 38 25)
[void](Add-Label 'Capture et communication, indépendantes de la sortie audio.' 32 67 650 25 10 $muted)
[void](Add-Label 'Gain analogique PGA' 32 116 500 25 12)
$micDisplay = Add-Label ("{0:+0.0;-0.0;0.0} dB" -f (($currentMic-24)/2)) 550 110 136 32 16 $accent
$mic = Add-Track 28 151 658 50 0 48 $currentMic 12
$mic.Add_ValueChanged({ $micDisplay.Text = "{0:+0.0;-0.0;0.0} dB" -f (($mic.Value-24)/2) })
[void](Add-Label 'Plage ±12 dB, par pas de 0,5 dB. Redémarrage requis pour le codec.' 32 208 655 34 10 $muted)
$test = Add-Button 'Tester le micro (5 s)' 32 258 214
$inputSettings = Add-Button 'Entrées Windows' 260 258 194
$inputSettings.Add_Click({ Start-Process -FilePath "$env:SystemRoot\System32\control.exe" -ArgumentList 'mmsys.cpl,,1' })
$micResult = Add-Label 'Parlez pendant le test. Aucun fichier audio ne sera enregistré.' 32 309 655 62 11 $muted
$test.Add_Click({
    try {
        $exe = Join-Path ([IO.Path]::GetDirectoryName($env:DGX_INSTALLER_EXE)) 'diagnostics\DgxLive.exe'
        $own = Get-AuthenticodeSignature -LiteralPath $env:DGX_INSTALLER_EXE
        $sig = Get-AuthenticodeSignature -LiteralPath $exe
        if ($own.Status -ne 'Valid' -or $sig.Status -ne 'Valid' -or $own.SignerCertificate.Thumbprint -ne $sig.SignerCertificate.Thumbprint) { throw 'Signature du diagnostic non vérifiée.' }
        $test.Enabled = $false
        $micResult.Text = 'Mesure en cours... parlez normalement pendant cinq secondes.'
        $micResult.Refresh()
        $out = & $exe --test-mic 2>&1
        $code = $LASTEXITCODE
        $micResult.Text = ($out -join [Environment]::NewLine)
        if ($code -ne 0) { $micResult.Text = "Test non concluant : " + $micResult.Text }
    } catch { $micResult.Text = $_.Exception.Message }
    finally { $test.Enabled = $true }
})
$aec = New-Object Windows.Forms.CheckBox
$aec.Text = 'Annulation d''écho acoustique (AEC)'
$aec.Location = New-Object Drawing.Point(32,391)
$aec.Size = New-Object Drawing.Size(650,30)
$aec.ForeColor = $fg
$aec.Enabled = $false
$page.Controls.Add($aec)
[void](Add-Label 'En développement : la référence des enceintes et la synchronisation du flux micro restent à intégrer. Aucun effet de capture actif.' 32 432 655 58 10 $muted)

$page = $pages['Système']
[void](Add-Label 'Système' 30 23 650 38 25)
[void](Add-Label 'Options avancées et état de validation.' 32 67 650 25 10 $muted)
[void](Add-Label 'Formats / configuration Windows' 32 114 650 26 12)
[void](Add-Label 'Le pilote négocie les formats pris en charge. 7.1 virtuel : 48 kHz. Le 24 bits et les autres fréquences dépendent du mode et du format accepté par Windows.' 32 147 654 62 10 $muted)
$sound = Add-Button 'Périphériques audio' 32 226 208
$sound.Add_Click({ Start-Process -FilePath "$env:SystemRoot\System32\control.exe" -ArgumentList 'mmsys.cpl' })
[void](Add-Label 'Temps réel' 32 286 650 26 12)
[void](Add-Label 'Pas de visualiseur permanent, ni de timer de suivi, ni d''accès au registre dans APOProcess. La latence physique reste à mesurer.' 32 318 654 58 10 $muted)
[void](Add-Label 'Monitoring matériel et réglage DMA : non exposés tant que routage et stabilité ne sont pas validés.' 32 391 654 55 10 $muted)

$page = $form
$notice = Add-Label 'Appliquer en volume Windows bas. DSP : nouveau graphe. DAC/PGA : redémarrage.' 204 515 662 38 10 $muted
$apply = Add-Button 'Appliquer' 640 556 106 34
$apply.BackColor = $accent
$apply.ForeColor = $bg
$close = Add-Button 'Fermer' 758 556 106 34
$close.Add_Click({ $form.Close() })
$apply.Add_Click({
    if ($slider.Value -gt $current -or $modeBox.SelectedIndex -ne $currentMode -or $mic.Value -gt $currentMic -or $balance.Value -ne $currentBalance -or @($sliders | Where-Object { $_.Value -gt 0 }).Count -gt 0) {
        $answer = [Windows.Forms.MessageBox]::Show($form,'Le niveau peut augmenter fortement. Baissez le volume Windows avant de continuer.','Réglages audio','OKCancel','Warning')
        if ($answer -ne 'OK') { return }
    }
    try {
        $write = $root.CreateSubKey($keyName)
        try {
            $write.SetValue('MakeupGainDb',[int]$slider.Value,[Microsoft.Win32.RegistryValueKind]::DWord)
            $write.SetValue('HeadphoneMode',[int]$modeBox.SelectedIndex,[Microsoft.Win32.RegistryValueKind]::DWord)
            $write.SetValue('DirectStereo',[int]$processing.SelectedIndex,[Microsoft.Win32.RegistryValueKind]::DWord)
            $write.SetValue('DacBalanceCode',[int]$balance.Value,[Microsoft.Win32.RegistryValueKind]::DWord)
            $write.SetValue('MicGainCode',[int]$mic.Value,[Microsoft.Win32.RegistryValueKind]::DWord)
            $bandValues = [int[]]@($sliders | ForEach-Object { $_.Value })
            $bytes = [byte[]]::new(40)
            [Buffer]::BlockCopy($bandValues,0,$bytes,0,40)
            $write.SetValue('EqBands',$bytes,[Microsoft.Win32.RegistryValueKind]::Binary)
        } finally { $write.Dispose() }
        $script:current = $slider.Value
        $script:currentMode = $modeBox.SelectedIndex
        $script:currentMic = $mic.Value
        $script:currentBalance = $balance.Value
        $notice.Text = 'Réglages enregistrés. Relancer les applications audio ; redémarrer Windows si modification du codec.'
    } catch { [void][Windows.Forms.MessageBox]::Show($form,$_.Exception.Message,'Erreur','OK','Error') }
})
$pages['Écoute'].Visible = $true
$buttons['Écoute'].BackColor = $accent
$buttons['Écoute'].ForeColor = $bg
try { [void]$form.ShowDialog() }
finally { $form.Dispose(); $root.Dispose() }
