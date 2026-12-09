# Run on the isolated Windows 10 DGX lab system after installing the matching
# test-signed package. No registry, boot, certificate or service changes.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][ValidateRange(0,1024)][int]$EndpointIndex,
    [switch]$StereoOn71,
    [string]$LiveExe = (Join-Path $PSScriptRoot 'DgxLive.exe'),
    [string]$Output = (Join-Path $PWD ('DGX-diagnostics-' + (Get-Date -Format 'yyyyMMdd-HHmmss')))
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $LiveExe -PathType Leaf)) { throw 'Matching DgxLive.exe is missing' }
$LiveExe = (Resolve-Path -LiteralPath $LiveExe).Path
if (Test-Path -LiteralPath $Output) { throw 'Choose a new diagnostics directory' }
$root = (New-Item -ItemType Directory -Path $Output).FullName
$session = 'DGXApo-' + $PID
$etl = Join-Path $root 'apo.etl'
$provider = '{0D0E0A69-94D7-48EC-82E5-B99255E65E6D}'
$start = Get-Date
$started = $false
$liveExit = $null
try {
    & logman.exe start $session -ets -p $provider 0xFFFFFFFFFFFFFFFF 0x5 -o $etl
    if ($LASTEXITCODE -ne 0) { throw 'Could not start ETW (administrator required)' }
    $started = $true
    $layoutArg = if ($StereoOn71) { '--test-stereo-on-71' } else { '--test-71' }
    & $LiveExe $layoutArg $EndpointIndex 2>&1 | Tee-Object -FilePath (Join-Path $root 'wasapi.txt')
    $liveExit = $LASTEXITCODE
} finally {
    if ($started) {
        & logman.exe stop $session -ets
        if ($LASTEXITCODE -ne 0) { Write-Warning "ETW stop failed; inspect session $session" }
    }
    if (Test-Path -LiteralPath $etl) {
        & tracerpt.exe $etl -of XML -o (Join-Path $root 'apo.xml') -lr -y
        if ($LASTEXITCODE -ne 0) { Write-Warning 'ETW decode failed; raw ETL preserved' }
    }
    try {
        $events = Get-WinEvent -FilterHashtable @{LogName='Microsoft-Windows-CodeIntegrity/Operational';StartTime=$start} -ErrorAction Stop
        $events | Where-Object { $_.Message -match 'DgxApo|audiodg|dgx_apo' } |
            Format-List TimeCreated,Id,Message | Out-File (Join-Path $root 'code-integrity.txt') -Encoding utf8
    } catch {
        $_ | Out-File (Join-Path $root 'code-integrity.txt') -Encoding utf8
    }
    $traceLines = @()
    $xmlPath = Join-Path $root 'apo.xml'
    if (Test-Path -LiteralPath $xmlPath) {
        $traceLines = @(Select-String -LiteralPath $xmlPath -Pattern 'DGX APO' | ForEach-Object { $_.Line })
        $traceLines | Set-Content -Encoding utf8 (Join-Path $root 'apo-events.txt')
    }
    $lockSuccess = @($traceLines | Where-Object { $_ -match 'DGX APO LockForProcess hr=0x00000000' }).Count
    $processed = @($traceLines | Where-Object { $_ -match 'DGX APO ProcessedBlocks hr=0x00000000 a=[1-9][0-9]* b=0' }).Count
    @("Test start: $start","DgxLive exit: $liveExit","Stereo source requested: $StereoOn71","Provider: $provider",
        "Successful lock events (all processes): $lockSuccess",
        "Processing summaries with nonzero blocks and zero errors (all processes): $processed",
        "Correlate event process and endpoint; these counts alone do not prove physical 7.1.",
        "No provider event does not prove a DLL rejection; correlate with kernel image-load ETW.",
        "Standalone COM success does not prove protected audiodg activation.") |
        Set-Content -Encoding utf8 (Join-Path $root 'summary.txt')
}
Write-Host "Diagnostics saved to $root"
if ($null -eq $liveExit -or $liveExit -ne 0) { throw "WASAPI test unsuccessful; see diagnostics" }
