param(
    [string]$ReleaseDir = "$PSScriptRoot\..\target\release",
    [string]$OutMsix = "$PSScriptRoot\SuperiorIsland-sparse.msix",
    [string]$CertThumbprint = ""
)

$ErrorActionPreference = "Stop"

$sdkBin = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName | Select-Object -Last 1 -ExpandProperty DirectoryName

if (-not $sdkBin) {
    throw "Windows 10/11 SDK (makeappx.exe / signtool.exe) not found."
}

$makeappx = Join-Path $sdkBin "makeappx.exe"
$signtool = Join-Path $sdkBin "signtool.exe"
$stage = Join-Path $env:TEMP "SuperiorIslandSparseStage"

if (Test-Path $stage) {
    Remove-Item $stage -Recurse -Force
}
New-Item -ItemType Directory -Path (Join-Path $stage "Assets") | Out-Null
Copy-Item (Join-Path $PSScriptRoot "AppxManifest.xml") (Join-Path $stage "AppxManifest.xml")

# Create tiny valid 1x1 PNG placeholders if custom icons are not provided
$onePxPng = [Convert]::FromBase64String("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aF3kAAAAASUVORK5CYII=")
foreach ($asset in @("StoreLogo.png", "Square150x150Logo.png", "Square44x44Logo.png")) {
    [IO.File]::WriteAllBytes((Join-Path $stage "Assets\$asset"), $onePxPng)
}

& $makeappx pack /d $stage /p $OutMsix /nv /o
if ($LASTEXITCODE -ne 0) {
    throw "makeappx failed with exit code $LASTEXITCODE"
}

if ($CertThumbprint) {
    & $signtool sign /fd SHA256 /sha1 $CertThumbprint $OutMsix
    if ($LASTEXITCODE -ne 0) {
        throw "signtool failed with exit code $LASTEXITCODE"
    }
    Write-Host "Signed sparse MSIX created at: $OutMsix"
    Write-Host "Register with: Add-AppxPackage -Path `"$OutMsix`" -ExternalLocation `"$ReleaseDir`""
} else {
    Write-Host "Unsigned sparse MSIX created at: $OutMsix"
    Write-Host "Sign with a trusted cert before Add-AppxPackage -ExternalLocation `"$ReleaseDir`""
}
