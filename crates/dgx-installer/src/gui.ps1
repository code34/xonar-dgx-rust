# Embedded in the Rust executable. No downloaded script or elevation bypass.
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()

$form = New-Object Windows.Forms.Form
$form.Text = 'Xonar DGX Rust - Installation et récupération'
$form.StartPosition = 'CenterScreen'
$form.ClientSize = New-Object Drawing.Size(720,460)
$form.MinimumSize = New-Object Drawing.Size(736,499)
$font = New-Object Drawing.Font('Segoe UI',10)
$form.Font = $font

$top = New-Object Windows.Forms.Label
$top.Location = New-Object Drawing.Point(16,12)
$top.Size = New-Object Drawing.Size(688,48)
$top.Text = 'Version expérimentale : installation normale désactivée. Réglages audio réservés au pilote de laboratoire.'
$form.Controls.Add($top)

$folder = New-Object Windows.Forms.TextBox
$folder.Location = New-Object Drawing.Point(16,65)
$folder.Size = New-Object Drawing.Size(550,28)
$folder.Anchor = 'Top,Left,Right'
$folder.Text = [IO.Path]::GetDirectoryName($env:DGX_INSTALLER_EXE)
$form.Controls.Add($folder)

$log = New-Object Windows.Forms.TextBox
$log.Location = New-Object Drawing.Point(16,155)
$log.Size = New-Object Drawing.Size(688,290)
$log.Anchor = 'Top,Bottom,Left,Right'
$log.Multiline = $true
$log.ReadOnly = $true
$log.ScrollBars = 'Both'
$log.WordWrap = $false
$form.Controls.Add($log)

function Add-Button($caption, $x, $y, $width) {
    $b = New-Object Windows.Forms.Button
    $b.Text = $caption
    $b.Location = New-Object Drawing.Point($x,$y)
    $b.Size = New-Object Drawing.Size($width,34)
    $form.Controls.Add($b)
    return $b
}
$browse = Add-Button 'Parcourir' 576 62 128
$browse.Anchor = 'Top,Right'
$status = Add-Button 'État du pilote' 16 108 128
$check = Add-Button 'Vérifier package' 150 108 145
$backup = Add-Button 'Sauver ASUS' 301 108 128
$restore = Add-Button 'Restaurer ASUS' 435 108 142
$control = Add-Button 'Audio' 583 108 121
$control.Add_Click({ Invoke-Installer @('control') })

$browse.Add_Click({
    $dialog = New-Object Windows.Forms.FolderBrowserDialog
    try {
        if ($dialog.ShowDialog($form) -eq 'OK') { $folder.Text = $dialog.SelectedPath }
    } finally { $dialog.Dispose() }
})
function Invoke-Installer([string[]]$arguments) {
    $form.UseWaitCursor = $true
    $form.Enabled = $false
    try {
        $log.Text = "Exécution : " + ($arguments -join ' ') + [Environment]::NewLine
        # The call operator preserves the selected path as an argument; no
        # user-provided expression or shell command is constructed.
        $result = & $env:DGX_INSTALLER_EXE @arguments 2>&1
        $code = $LASTEXITCODE
        $log.AppendText(($result | Out-String))
        $log.AppendText([Environment]::NewLine + "Code de retour : $code")
    } catch { $log.AppendText($_.Exception.Message) }
    finally { $form.Enabled = $true; $form.UseWaitCursor = $false }
}
$status.Add_Click({ Invoke-Installer @('status') })
$check.Add_Click({ Invoke-Installer @('preflight', $folder.Text) })
$backup.Add_Click({
    if ([Windows.Forms.MessageBox]::Show($form,'Exporter le package ASUS actif sans changer de pilote ?','Sauvegarde','YesNo','Question') -eq 'Yes') {
        Invoke-Installer @('backup')
    }
})
$restore.Add_Click({
    if ([Windows.Forms.MessageBox]::Show($form,'Restaurer le dernier package ASUS enregistré ? Le son peut être interrompu.','Restauration','YesNo','Warning') -eq 'Yes') {
        Invoke-Installer @('uninstall')
    }
})
$form.Add_Shown({ Invoke-Installer @('status') })
[void]$form.ShowDialog()
$form.Dispose()
