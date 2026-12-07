$ErrorActionPreference = 'Stop'
$source = Get-Content -Raw -Encoding UTF8 (Join-Path $PSScriptRoot '../crates/dgx-installer/src/cleanup_residues.ps1')
$tokens = $null
$errors = $null
[void][System.Management.Automation.Language.Parser]::ParseInput($source,[ref]$tokens,[ref]$errors)
if ($errors.Count -ne 0) { throw ($errors | Out-String) }
$end = $source.IndexOf('# END PURE FUNCTIONS')
if ($end -lt 0) { throw 'Missing pure function boundary' }
. ([scriptblock]::Create($source.Substring(0,$end)))
$driver = Get-Content -Raw (Join-Path $PSScriptRoot '../windows/apo/package/xonar_dgx.inf')
$apo = Get-Content -Raw (Join-Path $PSScriptRoot '../windows/apo/package/dgx_apo.inf')
if ((Get-DgxPackageKind 'code34' 'xonar_dgx.inf' $driver) -ne 'driver') { throw 'Parent rejected' }
if ((Get-DgxPackageKind 'code34' 'dgx_apo.inf' $apo) -ne 'component') { throw 'APO rejected' }
if (Get-DgxPackageKind 'ASUSTeK' 'xonar_dgx.inf' $driver) { throw 'Foreign provider accepted' }
if (Get-DgxPackageKind 'code34' 'other.inf' $apo) { throw 'Unexpected filename accepted' }
if (Get-DgxPackageKind 'code34' 'dgx_apo.inf' ($apo -replace 'CID_DGXAPO','CID_OTHER')) { throw 'Foreign component accepted' }
$recorded = @{driver=@{'ABC'=$true}; component=@{'DEF'=$true}}
if (-not (Test-RecordedInf 'component' 'DEF' $recorded)) { throw 'Recorded component rejected' }
if (Test-RecordedInf 'component' 'ABC' $recorded) { throw 'Wrong kind accepted' }
if (Test-RecordedInf 'component' 'REUSED' $recorded) { throw 'Reused INF accepted' }
Write-Host 'Cleanup parser and exact package/manifest selection checks passed.'
