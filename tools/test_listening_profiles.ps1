$ErrorActionPreference = 'Stop'
$source = Get-Content -Raw -Encoding UTF8 (Join-Path $PSScriptRoot '../crates/dgx-installer/src/control.ps1')
$tokens = $null
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseInput($source,[ref]$tokens,[ref]$errors)
if ($errors.Count -ne 0) { throw ($errors | Out-String) }
function Import-ActualFunction([string]$name) {
    $def = $ast.Find({param($n)
        $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $name
    },$true)
    if (-not $def) { throw "Missing $name" }
    [scriptblock]::Create($def.Extent.Text)
}
$profiles = $ast.Find({param($n)
    $n -is [System.Management.Automation.Language.AssignmentStatementAst] -and
    $n.Left.Extent.Text -eq '$script:listeningProfiles'
},$true)
. ([scriptblock]::Create($profiles.Extent.Text))
foreach ($fn in 'Get-ListeningProfileIndex','Stage-ListeningProfile','Test-SceneWord','Get-SceneWord','Publish-DgxDsp') {
    . (Import-ActualFunction $fn)
}
function T($name) { $name }
function Close-DspAck {}
function Update-Notice {}
function Set-EqPreset([int]$index) {
    if ($index -ne $script:eqNames.Count) { throw 'Profile did not stage custom EQ' }
}
$notice = [pscustomobject]@{}
$notice | Add-Member ScriptMethod Refresh {}
$script:captured = @{}
$script:key = [pscustomobject]@{}
$script:key | Add-Member ScriptMethod SetValue { param($name,$data,$type) $script:captured[$name]=$data }
$script:key | Add-Member ScriptMethod Dispose {}
$root = [pscustomobject]@{}
$root | Add-Member ScriptMethod CreateSubKey { param($name) $script:key }
$keyName = 'TEMP'
$script:eqNames = @('Neutral')
$script:eqSliders = @(1..10 | ForEach-Object { [pscustomobject]@{Value=0} })
$script:eqPresets = [pscustomobject]@{SelectedIndex=0}
$precisionRoom=[pscustomobject]@{Checked=$false}
$limiterCheck=[pscustomobject]@{Checked=$true}
$sceneExpand=[pscustomobject]@{Checked=$true}
$sceneEnable=[pscustomobject]@{Checked=$true}
$roomBox=[pscustomobject]@{SelectedIndex=3}
$hrtfProfile=[pscustomobject]@{SelectedIndex=2}
$processing=[pscustomobject]@{SelectedIndex=0}
$slider=[pscustomobject]@{Value=5}
$spatial=[pscustomobject]@{Value=64}
$headphoneModel=[pscustomobject]@{SelectedIndex=1}
$correctionAmount=[pscustomobject]@{Value=67}
$directionalChoice=[pscustomobject]@{SelectedIndex=2}
$correctionNotice=[pscustomobject]@{Text=''}
$roomNotice=[pscustomobject]@{Text=''}
$script:sceneAngles=[int[]]::new(8)
$script:sceneAngles[0]=23
$script:sceneDistances=[int[]]::new(8)
$untouchedMask = [uint64]::MaxValue -bxor ([uint64]1 -shl 61)
$baseScene = (Get-SceneWord) -band $untouchedMask
for($i=1;$i -le 3;$i++) {
    Stage-ListeningProfile $i
    $band = [int[]]@($script:eqSliders | ForEach-Object Value)
    $scene = Get-SceneWord
    if (($scene -band $untouchedMask) -ne $baseScene) { throw 'A profile changed other scene controls' }
    if ((Get-ListeningProfileIndex $band $scene) -ne $i) { throw 'Profile restoration failed' }
    if ((Get-ListeningProfileIndex $band ($scene -bxor ([uint64]1 -shl 61))) -ne 0) { throw 'Wrong room setting accepted' }
    if (-not (Publish-DgxDsp)) { throw "DSP publish failed: $script:dspStatus" }
    $blob = $script:captured['LiveDspSettings']
    if ($blob.Length -ne 80 -or [BitConverter]::ToInt32($blob,0) -ne 4 -or
        [BitConverter]::ToInt32($blob,8) -ne 5 -or [BitConverter]::ToInt32($blob,68) -ne 64 -or
        [BitConverter]::ToUInt64($blob,72) -ne $scene) { throw 'Encoded settings changed' }
    for($j=0;$j -lt 10;$j++) {
        if ([BitConverter]::ToInt32($blob,12+$j*4) -ne $band[$j]) { throw 'Encoded EQ is wrong' }
    }
    if ($script:captured['HeadphoneCorrectionV1'] -ne (1 -bor (67 -shl 8)) -or $script:captured['DirectionalRoomV1'] -ne 2) { throw 'Casque DSP settings not encoded' }
    if (@($script:captured.Keys | Where-Object {$_ -notin @('LiveDspSettings','MakeupGainDb','DirectStereo','EqBands','HeadphoneCorrectionV1','DirectionalRoomV1')}).Count) {
        throw 'DSP-only path wrote a hardware setting'
    }
}
$custom=[int[]]@(2,-1,2,-1,2,-1,2,-1,2,-1)
if ((Get-ListeningProfileIndex $custom (Get-SceneWord)) -ne 0) { throw 'Custom profile mislabeled' }
if ($source -notmatch '\$applyDsp\.Add_Click\(\{ \[void\]\(Publish-DgxDsp\); Update-Notice \}\)') {throw 'Separate button not wired'}
$headphoneModel.SelectedIndex=0
$directionalChoice.SelectedIndex=3
if (-not (Publish-DgxDsp)) { throw "DSP publish failed: $script:dspStatus" }
if ($script:captured['HeadphoneCorrectionV1'] -ne 0 -or $script:captured['DirectionalRoomV1'] -ne 3) {throw 'Disable / balanced settings not encoded'}
$pub = $ast.Find({param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq 'Publish-DgxDsp'},$true)
if ($pub.Extent.Text -match '\[DgxCodecControl\]|Apply-HardwareLevels') {throw 'DSP path calls codec'}
Write-Host 'Listening profiles and casque settings: stage, restore and publish without hardware changes passed.'
