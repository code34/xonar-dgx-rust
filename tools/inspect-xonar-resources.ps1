[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
$hardwareIdPrefix = "PCI\VEN_13F6&DEV_8788&SUBSYS_85211043"

Write-Host "Recherche de la Xonar DGX ($hardwareIdPrefix)..." -ForegroundColor Cyan

$device = Get-CimInstance -ClassName Win32_PnPEntity |
    Where-Object { $_.PNPDeviceID -like "$hardwareIdPrefix*" } |
    Select-Object -First 1

if (-not $device) {
    throw "Périphérique introuvable. Vérifier l'identifiant PCI dans le Gestionnaire de périphériques."
}

[PSCustomObject]@{
    Name         = $device.Name
    PNPDeviceID  = $device.PNPDeviceID
    Status       = $device.Status
    Service      = $device.Service
    Manufacturer = $device.Manufacturer
} | Format-List

Write-Host "Ressources PnP attribuées (lecture seule) :" -ForegroundColor Cyan

try {
    $resources = Get-CimAssociatedInstance -InputObject $device -Association Win32_PnPAllocatedResource -ErrorAction Stop

    if (-not $resources) {
        Write-Warning "WMI n'a retourné aucune ressource associée."
    }
    else {
        $resources | ForEach-Object {
            Write-Host ("--- " + $_.CimClass.CimClassName + " ---") -ForegroundColor Yellow
            $_ | Format-List *
        }
    }
}
catch {
    Write-Warning ("Lecture WMI des ressources impossible : " + $_.Exception.Message)
    Write-Host "Alternative : Gestionnaire de périphériques > Xonar DGX > Propriétés > Ressources."
}

Write-Host "Aucune ressource n'a été modifiée. Ce script ne lit pas les registres et n'effectue aucun accès matériel." -ForegroundColor Green
