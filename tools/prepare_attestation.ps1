# Build an unsigned, offline Microsoft attestation submission candidate.
# No certificate import, driver installation, signing or external submission.
param(
    [Parameter(Mandatory=$true)][string]$Package,
    [Parameter(Mandatory=$true)][string]$KernelPdb,
    [Parameter(Mandatory=$true)][string]$ApoPdb,
    [Parameter(Mandatory=$true)][string]$Destination
)
$ErrorActionPreference = 'Stop'
if (Test-Path -LiteralPath $Destination) { throw 'Destination already exists' }
$source = (Resolve-Path -LiteralPath $Package).Path
$kernel = (Resolve-Path -LiteralPath $KernelPdb).Path
$apo = (Resolve-Path -LiteralPath $ApoPdb).Path
$root = (New-Item -ItemType Directory -Path $Destination).FullName
$stage = Join-Path $root 'stage'
$verify = Join-Path $root 'verify'
New-Item -ItemType Directory -Path $stage,$verify | Out-Null
$sets = @(
    @{ Name='driver'; Files=@('xonar_dgx.inf','xonar_dgx_probe.sys','xonar_dgx_apo_probe.cat'); Symbol=$kernel; SymbolName='xonar_dgx_probe.pdb' },
    @{ Name='component'; Files=@('dgx_apo.inf','DgxApo.dll','dgx_apo.cat'); Symbol=$apo; SymbolName='DgxApo.pdb' }
)
$ddf = @(
    '.OPTION EXPLICIT',
    '.Set CabinetFileCountThreshold=0',
    '.Set FolderFileCountThreshold=0',
    '.Set MaxCabinetSize=0',
    '.Set MaxDiskFileCount=0',
    '.Set MaxDiskSize=0',
    '.Set CompressionType=MSZIP',
    '.Set Cabinet=on',
    '.Set Compress=on',
    '.Set CabinetNameTemplate=DGX-attestation-unsigned.cab',
    '.Set DiskDirectoryTemplate=.',
    '.Set RptFileName=makecab.rpt',
    '.Set InfFileName=makecab.inf'
)
$expected = @()
foreach ($set in $sets) {
    $sub = Join-Path $stage $set.Name
    New-Item -ItemType Directory -Path $sub | Out-Null
    foreach ($file in $set.Files) {
        Copy-Item -LiteralPath (Join-Path (Join-Path $source $set.Name) $file) -Destination (Join-Path $sub $file)
    }
    Copy-Item -LiteralPath $set.Symbol -Destination (Join-Path $sub $set.SymbolName)
    $ddf += ".Set DestinationDir=$($set.Name)"
    foreach ($file in @($set.Files) + @($set.SymbolName)) {
        $path = Join-Path $sub $file
        if ((Get-Item -LiteralPath $path).Length -eq 0) { throw "Empty file: $path" }
        $relative = "$($set.Name)\$file"
        $expected += [pscustomobject]@{ Relative=$relative; File=$file; Hash=(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash }
        $ddf += ('"{0}"' -f $path)
    }
}
$ddf | Set-Content -Encoding ascii (Join-Path $root 'submission.ddf')
Push-Location $root
try {
    & makecab.exe /f submission.ddf
    if ($LASTEXITCODE -ne 0) { throw "MakeCab failed: $LASTEXITCODE" }
    $cab = Join-Path $root 'DGX-attestation-unsigned.cab'
    if (-not (Test-Path -LiteralPath $cab)) { throw 'CAB missing' }
    # The -i flag preserves cabinet paths on supported Windows expand.exe.
    & expand.exe -F:* $cab $verify
    if ($LASTEXITCODE -ne 0) { throw 'CAB extraction failed' }
    $extracted = @(Get-ChildItem -LiteralPath $verify -Recurse -File)
    if ($extracted.Count -ne $expected.Count) { throw 'Unexpected extracted file count' }
    foreach ($item in $expected) {
        $matches = @($extracted | Where-Object Name -eq $item.File)
        if ($matches.Count -ne 1 -or (Get-FileHash -LiteralPath $matches[0].FullName -Algorithm SHA256).Hash -ne $item.Hash) {
            throw "CAB content mismatch: $($item.Relative)"
        }
    }
    & expand.exe -D $cab | Tee-Object -FilePath (Join-Path $root 'CAB-CONTENTS.txt')
    if ($LASTEXITCODE -ne 0) { throw 'CAB listing failed' }
    $expected | ForEach-Object { "$($_.Hash)  $($_.Relative)" } | Set-Content -Encoding ascii (Join-Path $root 'MEMBERS-SHA256.txt')
    (Get-FileHash -LiteralPath $cab -Algorithm SHA256).Hash | Set-Content -Encoding ascii (Join-Path $root 'CAB-SHA256.txt')
    @'
UNSIGNED SUBMISSION CANDIDATE. DO NOT INSTALL.
The modern Windows 10 INF validation gate remains mandatory and may fail.
This archive is not Microsoft signed, certified, submitted or ready for release.
Microsoft requires a registered hardware developer account and EV signing of the CAB.
Keep the exact PDBs for crash diagnosis. Never submit the laboratory certificates.
No installation or security settings changes have been performed.
'@ | Set-Content -Encoding ascii (Join-Path $root 'README.txt')
} finally { Pop-Location }
Remove-Item -LiteralPath $stage,$verify -Recurse -Force
Remove-Item -LiteralPath (Join-Path $root 'submission.ddf'),(Join-Path $root 'makecab.rpt'),(Join-Path $root 'makecab.inf') -ErrorAction SilentlyContinue
