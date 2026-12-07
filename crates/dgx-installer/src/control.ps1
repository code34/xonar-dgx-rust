# Embedded in the signed lab installer. Bounded acknowledgment wait, no boot changes.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()

$devices = @(Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -like 'PCI\VEN_13F6&DEV_8788&SUBSYS_85211043*' })
if ($devices.Count -ne 1) { throw 'Exact DGX device not found' }
$service = (Get-PnpDeviceProperty -InstanceId $devices[0].InstanceId -KeyName DEVPKEY_Device_Service).Data
if ($service -ne 'xonar_dgx_probe') { throw 'Experimental DGX driver must be active' }
# Use the exact present PCI device, not a guessed endpoint path. The custom
# KS property accepts only mode/balance/mic settings and reads physical levels.
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class DgxCodecControl {
    [DllImport("cfgmgr32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    static extern uint CM_Get_Device_Interface_List_SizeW(out uint n, ref Guid cls, string id, uint flags);
    [DllImport("cfgmgr32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    static extern uint CM_Get_Device_Interface_ListW(ref Guid cls, string id, IntPtr list, uint n, uint flags);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true, ExactSpelling=true)]
    static extern SafeFileHandle CreateFileW(string path, uint access, uint share, IntPtr sec, uint creation, uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool DeviceIoControl(SafeFileHandle h, uint code, byte[] input, uint inputSize,
        [In, Out] byte[] value, uint valueSize, out uint returned, IntPtr overlapped);
    static SafeFileHandle Open(string id) {
        Guid cls = new Guid("DDA54A40-1E4C-11D1-A050-405705C10000");
        uint n;
        if (CM_Get_Device_Interface_List_SizeW(out n, ref cls, id, 0) != 0 || n < 2 || n > 65536)
            throw new InvalidOperationException("DGX topology unavailable.");
        IntPtr p = Marshal.AllocHGlobal(checked((int)n * 2));
        try {
            if (CM_Get_Device_Interface_ListW(ref cls, id, p, n, 0) != 0)
                throw new InvalidOperationException("DGX topology enumeration failed.");
            string[] paths = Marshal.PtrToStringUni(p, (int)n).Split(new char[]{'\0'}, StringSplitOptions.RemoveEmptyEntries);
            string selected = null;
            foreach (string path in paths) {
                if (!path.EndsWith("\\DgxVirtualTopology", StringComparison.OrdinalIgnoreCase)) continue;
                if (selected != null) throw new InvalidOperationException("Ambiguous DGX topology.");
                selected = path;
            }
            if (selected == null) throw new InvalidOperationException("DGX topology not found.");
            SafeFileHandle h = CreateFileW(selected, 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
            if (h.IsInvalid) { int error = Marshal.GetLastWin32Error(); h.Dispose(); throw new Win32Exception(error); }
            return h;
        } finally { Marshal.FreeHGlobal(p); }
    }
    static void Property(SafeFileHandle h, uint verb, byte[] value) {
        byte[] input = new byte[24];
        Buffer.BlockCopy(new Guid("a3eb9481-31a7-4c58-a72d-8c55d19af260").ToByteArray(),0,input,0,16);
        Buffer.BlockCopy(BitConverter.GetBytes(verb),0,input,20,4);
        uint returned;
        if (!DeviceIoControl(h, 0x002f0003, input, 24, value, (uint)value.Length, out returned, IntPtr.Zero))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        if (verb == 1 && returned != (uint)value.Length) throw new InvalidOperationException("Invalid codec readback length.");
    }
    public static byte[] Read(string id) {
        using (SafeFileHandle h = Open(id)) {
            byte[] value = new byte[4];
            Property(h, 1, value);
            return value;
        }
    }
    public static byte[] Apply(string id, int mode, int balance, int mic) {
        if (mode < 0 || mode > 3 || balance < 0 || balance > 48 || mic < 0 || mic > 48)
            throw new ArgumentOutOfRangeException();
        using (SafeFileHandle h = Open(id)) {
            byte[] value = new byte[12];
            Buffer.BlockCopy(new int[]{mode,balance,mic},0,value,0,12);
            Property(h, 2, value);
            byte[] actual = new byte[4];
            Property(h, 1, actual);
            int gain = new int[]{8,32,14,0}[mode];
            int a = gain + Math.Max(0,balance-24), b = gain + Math.Max(0,24-balance);
            int pga = (mic-24)&63;
            if (actual[0]!=a || actual[1]!=b || actual[2]!=pga || actual[3]!=pga)
                throw new InvalidOperationException("Codec readback differs from requested levels.");
            return actual;
        }
    }
}
'@
$root = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine,[Microsoft.Win32.RegistryView]::Registry64)
$keyName = 'SOFTWARE\code34\XonarDgxRust'
$current = 0
$currentMode = 0
$currentDirect = 0
$currentMic = 24
$currentBalance = 24
$currentBands = [int[]]::new(10)
$currentSpatial = 100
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
        $live = $key.GetValue('LiveDspSettings',$null)
        if ($live -is [byte[]] -and ($live.Length -eq 52 -or $live.Length -eq 68 -or $live.Length -eq 72)) {
            $decoded = [int[]]::new(13)
            [Buffer]::BlockCopy($live,0,$decoded,0,52)
            if ((($live.Length -eq 52 -and $decoded[0] -eq 1) -or ($live.Length -eq 68 -and $decoded[0] -eq 2) -or ($live.Length -eq 72 -and $decoded[0] -eq 3 -and [BitConverter]::ToInt32($live,68) -ge 0 -and [BitConverter]::ToInt32($live,68) -le 100)) -and $decoded[1] -ge 0 -and $decoded[1] -le 1 -and $decoded[2] -ge 0 -and $decoded[2] -le 24 -and @($decoded[3..12] | Where-Object { $_ -lt -12 -or $_ -gt 12 }).Count -eq 0) {
                $currentDirect = $decoded[1]
                $current = $decoded[2]
                $currentBands = [int[]]$decoded[3..12]
                if ($decoded[0] -eq 3) { $currentSpatial = [BitConverter]::ToInt32($live,68) }
            }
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
$names = @('Écoute','Égaliseur','Microphone','Scène','Système')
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
[void](Add-Label ($env:DGX_CONTROL_VERSION + ' · LAB') 22 546 135 30 9 $muted)

$page = $pages['Écoute']
[void](Add-Label 'Écoute' 30 23 650 38 25)
[void](Add-Label 'Réglages essentiels de la sortie casque.' 32 67 650 25 10 $muted)
[void](Add-Label 'Mode de traitement' 32 110 650 25 12)
$processing = Add-Combo 32 140 654
[void]$processing.Items.AddRange([object[]]@('Surround / DSP (automatique)','Direct Hi-Fi (sans spatialisation)'))
$processing.SelectedIndex = $currentDirect
[void](Add-Label 'Direct : stéréo sans DSP ; les flux 5.1/7.1 sont mixés en stéréo sans filtre binaural.' 32 174 655 42 10 $muted)
[void](Add-Label 'Niveau casque · DAC CS4245' 32 230 650 25 12)
$modeBox = Add-Combo 32 260 654
[void]$modeBox.Items.AddRange([object[]]@('Réglage actuel (-4 dB)','VOIP (<32 ohms)','Pro-gaming (32-64 ohms)','Exciter : DAC 0 dB (ampli non vérifié)'))
$modeBox.SelectedIndex = $currentMode
[void](Add-Label 'Gain DSP facultatif (0 dB recommandé)' 32 322 460 25 12)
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
[void](Add-Label '10 bandes · marge EQ automatique · profils musicaux non calibrés.' 32 67 650 25 10 $muted)
# Independent octave-band listening profiles; see docs/EQ-PROFILES.md.
$script:eqProfiles = [ordered]@{
    'Neutre' = @(0,0,0,0,0,0,0,0,0,0)
    'Rock' = @(5,4,0,-4,-3,1,4,6,5,3)
    'Jazz' = @(4,4,1,-3,-2,1,3,4,2,1)
    'Techno' = @(7,6,2,-3,-4,-1,2,4,5,3)
    'Rap / Hip-hop' = @(7,6,3,-2,-3,0,3,3,1,0)
    'Drum and Bass' = @(8,6,1,-3,-4,-2,2,5,4,2)
    'Pop' = @(-2,1,3,4,3,0,-1,-2,-1,-2)
    'Classique' = @(0,0,0,0,0,-1,-3,-4,-4,-5)
    'Voix' = @(-6,-5,-3,-1,2,4,5,4,1,-2)
    'Jeux' = @(-4,-3,-2,-2,0,2,5,6,3,0)
    'Basses profondes' = @(8,7,3,0,-2,-2,-1,0,0,0)
    'Acoustique' = @(1,2,2,-2,-1,1,3,4,2,0)
    'Douceur' = @(2,2,1,0,0,-1,-3,-5,-5,-4)
    'Écoute en V' = @(6,5,1,-4,-5,-2,2,5,6,4)
}

[void](Add-Label 'Profil musical' 32 114 200 27 12)
$script:eqPresets = Add-Combo 240 110 446
$script:eqNames = @($script:eqProfiles.Keys)
foreach ($name in $script:eqNames) { [void]$script:eqPresets.Items.Add([string]$name) }
[void]$script:eqPresets.Items.Add('Personnalisé')
$freq = @('31.5','63','125','250','500','1k','2k','4k','8k','16k')
$script:eqSliders = @()
$script:eqLabels = @()
$script:eqLoadingPreset = $false
for ($i=0; $i -lt 10; $i++) {
    $x = 30 + 66*$i
    [void](Add-Label $freq[$i] $x 170 62 25)
    $t = Add-Track ($x+6) 202 45 186 -12 12 $currentBands[$i] 6
    $t.Orientation = 'Vertical'
    $t.Size = New-Object Drawing.Size(45,186)
    $t.Tag = $i
    $v = Add-Label ("$($currentBands[$i]) dB") $x 395 64 25 10 $accent
    $script:eqSliders += $t
    $script:eqLabels += $v
    $t.Add_ValueChanged({
        param($sender,$eventArgs)
        $script:eqLabels[[int]$sender.Tag].Text = "$($sender.Value) dB"
        if (-not $script:eqLoadingPreset) { $script:eqPresets.SelectedIndex = $script:eqNames.Count }
    })
}
function Set-EqPreset([int]$index) {
    if ($index -lt 0 -or $index -ge $script:eqNames.Count) { return }
    $name = [string]$script:eqNames[$index]
    [int[]]$target = $script:eqProfiles[$name]
    if ($target.Length -ne 10) { throw 'Profil EQ invalide.' }
    $script:eqLoadingPreset = $true
    try {
        $script:eqPresets.SelectedIndex = $index
        for ($j=0; $j -lt 10; $j++) {
            $script:eqSliders[$j].Value = $target[$j]
            $script:eqLabels[$j].Text = "$($target[$j]) dB"
            $script:eqSliders[$j].Invalidate()
        }
        $actual = @($script:eqSliders | ForEach-Object { $_.Value })
        if (($actual -join ',') -ne ($target -join ',')) { throw 'Profil EQ non chargé.' }
    } finally { $script:eqLoadingPreset = $false }
}
$script:eqPresets.SelectedIndex = $script:eqNames.Count
for ($j=0; $j -lt $script:eqNames.Count; $j++) {
    $name = [string]$script:eqNames[$j]
    if (($script:eqProfiles[$name] -join ',') -eq ($currentBands -join ',')) {
        $script:eqPresets.SelectedIndex = $j; break
    }
}
$script:eqPresets.Add_SelectedIndexChanged({
    param($sender,$eventArgs)
    if (-not $script:eqLoadingPreset) { Set-EqPreset ([int]$sender.SelectedIndex) }
})
$flat = Add-Button 'Réinitialiser' 32 446 144
$flat.Add_Click({ Set-EqPreset 0 })
[void](Add-Label '±12 dB · marge EQ automatique ; ignoré en mode Direct.' 190 452 496 35 10 $muted)

$page = $pages['Microphone']
[void](Add-Label 'Microphone' 30 23 650 38 25)
[void](Add-Label 'Capture et communication, indépendantes de la sortie audio.' 32 67 650 25 10 $muted)
[void](Add-Label 'Gain analogique PGA' 32 116 500 25 12)
$micDisplay = Add-Label ("{0:+0.0;-0.0;0.0} dB" -f (($currentMic-24)/2)) 550 110 136 32 16 $accent
$mic = Add-Track 28 151 658 50 0 48 $currentMic 12
$mic.Add_ValueChanged({ $micDisplay.Text = "{0:+0.0;-0.0;0.0} dB" -f (($mic.Value-24)/2) })
[void](Add-Label 'Plage ±12 dB, par pas de 0,5 dB. Appliqué directement au codec.' 32 208 655 34 10 $muted)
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

$page = $pages['Scène']
[void](Add-Label 'Scène sonore' 30 23 650 38 25)
[void](Add-Label 'Dosage HRTF mesurée / mixage conventionnel (5.1 / 7.1).' 32 67 655 30 10 $muted)
[void](Add-Label 'Spatialisation' 32 110 480 25 12)
$spatialDisplay = Add-Label ($currentSpatial.ToString() + ' %') 550 105 136 32 16 $accent
$spatial = Add-Track 28 142 658 52 0 100 $currentSpatial 25
$spatial.Add_ValueChanged({ $spatialDisplay.Text = $spatial.Value.ToString() + ' %' })
[void](Add-Label '100 % : HRTF SADIE II. 0 % : mixage sans HRTF. Direct ignore ce réglage. Le dosage ne crée pas de nouveaux canaux.' 32 204 655 46 10 $muted)

$page = $pages['Système']
[void](Add-Label 'Système' 30 23 650 38 25)
[void](Add-Label 'Options avancées et état de validation.' 32 67 650 25 10 $muted)
[void](Add-Label 'Formats / configuration Windows' 32 114 650 26 12)
[void](Add-Label 'Le pilote négocie les formats pris en charge. 7.1 virtuel : 48 kHz. Le 24 bits et les autres fréquences dépendent du mode et du format accepté par Windows.' 32 147 654 62 10 $muted)
$sound = Add-Button 'Périphériques audio' 32 226 208
$sound.Add_Click({ Start-Process -FilePath "$env:SystemRoot\System32\control.exe" -ArgumentList 'mmsys.cpl' })
[void](Add-Label 'Temps réel' 32 286 650 26 12)
[void](Add-Label 'Pas de visualiseur permanent ni d''accès au registre dans APOProcess. Confirmation DSP limitée à dix secondes. La latence physique reste à mesurer.' 32 318 654 58 10 $muted)
$diag = Add-Button 'Lire le codec' 32 384 218 32
$diag.Add_Click({
    try {
        $raw = [DgxCodecControl]::Read($devices[0].InstanceId)
        $report = ('DAC A/B {0:X2}/{1:X2} ; PGA A/B {2:X2}/{3:X2}' -f $raw[0],$raw[1],$raw[2],$raw[3])
        [Windows.Forms.Clipboard]::SetText($report)
        [void][Windows.Forms.MessageBox]::Show($form,$report + [Environment]::NewLine + 'Copié dans le presse-papiers.','Diagnostic codec (lecture seule)','OK','Information')
    } catch { [void][Windows.Forms.MessageBox]::Show($form,$_.Exception.Message,'Diagnostic matériel','OK','Error') }
})
[void](Add-Label 'Lecture des quatre niveaux du codec. Diagnostic étendu reporté pour isoler la régression de démarrage.' 32 423 654 44 10 $muted)

$page = $form
$notice = Add-Label 'Appliquer en volume Windows bas. Matériel et DSP à chaud (lab).' 204 510 680 46 9 $muted
$script:codecStatus = 'Codec : non vérifié.'
$script:dspStatus = 'DSP : non vérifié.'
$script:dspAck = $null
$script:dspDeadline = [datetime]::MinValue
$ackTimer = New-Object Windows.Forms.Timer
$ackTimer.Interval = 100
function Update-Notice {
    $notice.Text = $script:codecStatus + [Environment]::NewLine + $script:dspStatus
}
function Close-DspAck {
    $ackTimer.Stop()
    if ($null -ne $script:dspAck) { $script:dspAck.Dispose(); $script:dspAck = $null }
}
$ackTimer.Add_Tick({
    if ($null -eq $script:dspAck) { Close-DspAck; return }
    if ($script:dspAck.WaitOne(0)) {
        $script:dspStatus = 'DSP : confirmé par un flux traité, transition terminée.'
        Close-DspAck
    } elseif ([datetime]::UtcNow -ge $script:dspDeadline) {
        $script:dspStatus = 'DSP : publié, non confirmé (jouer un son puis réappliquer).'
        Close-DspAck
    }
    Update-Notice
})
$apply = Add-Button 'Appliquer' 640 556 106 34
$apply.BackColor = $accent
$apply.ForeColor = $bg
$close = Add-Button 'Fermer' 758 556 106 34
$close.Add_Click({ $form.Close() })
$apply.Add_Click({
    try { Set-EqPreset ([int]$script:eqPresets.SelectedIndex) }
    catch {
        [void][Windows.Forms.MessageBox]::Show($form,$_.Exception.Message,'Profil EQ','OK','Error')
        return
    }
    if ($slider.Value -gt $current -or $modeBox.SelectedIndex -ne $currentMode -or $mic.Value -gt $currentMic -or $balance.Value -ne $currentBalance -or @($script:eqSliders | Where-Object { $_.Value -gt 0 }).Count -gt 0) {
        $answer = [Windows.Forms.MessageBox]::Show($form,'Le niveau peut augmenter fortement. Baissez le volume Windows avant de continuer.','Réglages audio','OKCancel','Warning')
        if ($answer -ne 'OK') { return }
    }
    # Independent DSP and codec paths: publish DSP even if codec is unavailable.
    Close-DspAck
    $script:dspStatus = 'DSP : publication en cours.'
    $script:codecStatus = 'Codec : commande en cours.'
    Update-Notice
    $notice.Refresh()
    $bandValues = [int[]]@($script:eqSliders | ForEach-Object { $_.Value })
    $token = [Guid]::NewGuid().ToByteArray()
    $ackAvailable = $false
    try {
        $hex = -join @($token | ForEach-Object { $_.ToString('x2') })
        $security = New-Object System.Security.AccessControl.EventWaitHandleSecurity
        $me = [Security.Principal.WindowsIdentity]::GetCurrent().User
        $security.AddAccessRule([Security.AccessControl.EventWaitHandleAccessRule]::new($me,[Security.AccessControl.EventWaitHandleRights]::FullControl,[Security.AccessControl.AccessControlType]::Allow))
        foreach ($sid in @('S-1-5-19','S-1-5-18')) {
            $identity = [Security.Principal.SecurityIdentifier]::new($sid)
            $security.AddAccessRule([Security.AccessControl.EventWaitHandleAccessRule]::new($identity,[Security.AccessControl.EventWaitHandleRights]::Modify,[Security.AccessControl.AccessControlType]::Allow))
        }
        $created = $false
        $script:dspAck = [Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::ManualReset,('Global\DgxDspAck-' + $hex),[ref]$created,$security)
        if (-not $created) { throw 'Événement de confirmation déjà présent.' }
        $ackAvailable = $true
    } catch { Close-DspAck }
    try {
        $write = $root.CreateSubKey($keyName)
        try {
            [int[]]$liveValues = @(3; $processing.SelectedIndex; $slider.Value; $bandValues)
            $liveBytes = [byte[]]::new(72)
            [Buffer]::BlockCopy($liveValues,0,$liveBytes,0,52)
            if ($ackAvailable) { [Buffer]::BlockCopy($token,0,$liveBytes,52,16) }
            [Buffer]::BlockCopy([BitConverter]::GetBytes([int]$spatial.Value),0,$liveBytes,68,4)
            $write.SetValue('LiveDspSettings',$liveBytes,[Microsoft.Win32.RegistryValueKind]::Binary)
            $script:current = $slider.Value
            $script:currentDirect = $processing.SelectedIndex
            $script:currentBands = $bandValues
            $script:dspStatus = 'DSP : publié, confirmation indisponible.'
            if ($ackAvailable) {
                $script:dspStatus = 'DSP : publié, en attente d''un flux traité.'
                $script:dspDeadline = [datetime]::UtcNow.AddSeconds(10)
                $ackTimer.Start()
            }
            $write.SetValue('MakeupGainDb',[int]$slider.Value,[Microsoft.Win32.RegistryValueKind]::DWord)
            $write.SetValue('DirectStereo',[int]$processing.SelectedIndex,[Microsoft.Win32.RegistryValueKind]::DWord)
            $bytes = [byte[]]::new(40)
            [Buffer]::BlockCopy($bandValues,0,$bytes,0,40)
            $write.SetValue('EqBands',$bytes,[Microsoft.Win32.RegistryValueKind]::Binary)
        } finally { $write.Dispose() }
    } catch {
        if ($script:dspStatus -eq 'DSP : publication en cours.') {
            Close-DspAck
            $script:dspStatus = 'DSP : échec de publication : ' + $_.Exception.Message
        } else {
            $script:dspStatus += ' Sauvegarde legacy incomplète.'
        }
    }
    try {
        $codec = [DgxCodecControl]::Apply($devices[0].InstanceId,$modeBox.SelectedIndex,$balance.Value,$mic.Value)
        $script:currentMode = $modeBox.SelectedIndex
        $script:currentMic = $mic.Value
        $script:currentBalance = $balance.Value
        $script:codecStatus = ('Codec confirmé : DAC A/B {0:X2}/{1:X2}, PGA A/B {2:X2}/{3:X2}.' -f $codec[0],$codec[1],$codec[2],$codec[3])
        try {
            $write = $root.CreateSubKey($keyName)
            try {
                $write.SetValue('HeadphoneMode',[int]$currentMode,[Microsoft.Win32.RegistryValueKind]::DWord)
                $write.SetValue('DacBalanceCode',[int]$currentBalance,[Microsoft.Win32.RegistryValueKind]::DWord)
                $write.SetValue('MicGainCode',[int]$currentMic,[Microsoft.Win32.RegistryValueKind]::DWord)
            } finally { $write.Dispose() }
        } catch { $script:codecStatus += ' Sauvegarde incomplète.' }
    } catch { $script:codecStatus = 'Codec : non confirmé : ' + $_.Exception.Message }
    Update-Notice
})
$pages['Écoute'].Visible = $true
$buttons['Écoute'].BackColor = $accent
$buttons['Écoute'].ForeColor = $bg
try {
    try {
        $actual = [DgxCodecControl]::Read($devices[0].InstanceId)
        $script:codecStatus = ('Codec actuel : DAC A/B {0:X2}/{1:X2}, PGA A/B {2:X2}/{3:X2}.' -f $actual[0],$actual[1],$actual[2],$actual[3])
    } catch { $script:codecStatus = 'Lecture codec indisponible : ' + $_.Exception.Message }
    Update-Notice
    [void]$form.ShowDialog()
}
finally { Close-DspAck; $ackTimer.Dispose(); $form.Dispose(); $root.Dispose() }
