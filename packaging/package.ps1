# Puts the release build together as players get it (called by package.cmd).
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$bin = Join-Path $root 'target\package\release'
$version = (Select-String -Path (Join-Path $root 'Snapera Live\Cargo.toml') -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$dist = Join-Path $root 'dist'
# Put together in the build folder, not in dist: only the files to upload
# are left in dist. (The folder is the input for the zip and the installer.)
$stage = Join-Path $root 'target\package\stage'
$out = Join-Path $stage 'Snapera Live'
$zip = Join-Path $dist "Snapera-Live-$version-windows-portable.zip"

foreach ($file in 'snapera-live.exe', 'snapera_vcam.dll', 'nvngx_dlss.dll') {
    if (-not (Test-Path (Join-Path $bin $file))) { throw "$file is missing from $bin (did the build finish?)" }
}
foreach ($file in 'assets\fsr\amd_fidelityfx_loader_vk.dll', 'assets\fsr\amd_fidelityfx_upscaler_vk.dll') {
    if (-not (Test-Path (Join-Path $root $file))) { throw "$file is missing" }
}

# A fresh folder each time (only this script writes to dist and to stage).
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
# (Until 1.4.0 the folder was kept in dist: that copy isn't made any more.)
$old = Join-Path $dist 'Snapera Live'
if (Test-Path $old) { Remove-Item -Recurse -Force $old }
New-Item -ItemType Directory -Force $dist | Out-Null
if (Test-Path $zip) { Remove-Item -Force $zip }
New-Item -ItemType Directory -Force $out | Out-Null

# The program, the Snapera Camera, and NVIDIA's DLSS library beside them.
# (Players see the program as "Snapera Live.exe"; the icon is built into it.)
Copy-Item (Join-Path $bin 'snapera-live.exe') (Join-Path $out 'Snapera Live.exe')
Copy-Item (Join-Path $bin 'snapera_vcam.dll'), (Join-Path $bin 'nvngx_dlss.dll') $out

# The assets folder: AMD's FSR files and empty library folders, each with a
# note. (The tracking models, fonts and icon are inside the program.)
$assets = Join-Path $out 'assets'
New-Item -ItemType Directory -Force (Join-Path $assets 'fsr') | Out-Null
Copy-Item (Join-Path $root 'assets\fsr\*.dll') (Join-Path $assets 'fsr')
foreach ($folder in 'avatars', 'props', 'scenes') {
    New-Item -ItemType Directory -Force (Join-Path $assets $folder) | Out-Null
}
Copy-Item (Join-Path $PSScriptRoot 'folder notes\*') $assets -Recurse -Force
# Starter avatars, props and scenes, if any are put in packaging\starter
# (same folders as assets: avatars, props, scenes).
$starter = Join-Path $PSScriptRoot 'starter'
if (Test-Path $starter) { Copy-Item (Join-Path $starter '*') $assets -Recurse -Force }

# Read me, licenses and the itch app's launch file.
Copy-Item (Join-Path $PSScriptRoot 'README.txt') $out
Copy-Item (Join-Path $PSScriptRoot '.itch.toml') $out
$licenses = Join-Path $out 'licenses'
New-Item -ItemType Directory -Force $licenses | Out-Null
Copy-Item (Join-Path $PSScriptRoot 'notices\*') $licenses
Copy-Item (Join-Path $root 'assets\fonts\OFL-Manrope.txt') (Join-Path $licenses 'Manrope font (OFL).txt')

Compress-Archive -Path (Join-Path $out '*') -DestinationPath $zip -CompressionLevel Optimal
$size = [math]::Round((Get-Item $zip).Length / 1MB, 1)

# The installer (packaging\installer.iss), if Inno Setup is on this PC: a
# setup program that installs to Program Files\Snapera\Snapera Live and
# updates an older version in place, zipped for uploading.
$setup = Join-Path $dist "Snapera-Live-$version-setup.exe"
$setupZip = Join-Path $dist "Snapera-Live-$version-windows-setup.zip"
$iscc = @(
    (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { $found = Get-Command ISCC.exe -ErrorAction SilentlyContinue; if ($found) { $iscc = $found.Source } }
$made = $false
if ($iscc) {
    if (Test-Path $setup) {
        try { Remove-Item -Force $setup }
        catch { throw "The last installer ($setup) is open: close its setup window, then run package.cmd again" }
    }
    if (Test-Path $setupZip) { Remove-Item -Force $setupZip }
    & $iscc /Qp "/DAppVersion=$version" "/DSourceDir=$out" (Join-Path $PSScriptRoot 'installer.iss')
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup couldn't make the installer (see its message above)" }
    Compress-Archive -Path $setup -DestinationPath $setupZip -CompressionLevel Optimal
    $made = $true
}

Write-Host ''
Write-Host "Done: Snapera Live $version"
Write-Host ''
Write-Host 'To upload:'
Write-Host "  $zip ($size MB)"
Write-Host '      the no-install version: unzip and run'
if ($made) {
    $setupSize = [math]::Round((Get-Item $setupZip).Length / 1MB, 1)
    $exeSize = [math]::Round((Get-Item $setup).Length / 1MB, 1)
    Write-Host "  $setupZip ($setupSize MB)"
    Write-Host '      the installer, zipped (itch.io)'
    Write-Host "  $setup ($exeSize MB)"
    Write-Host '      the installer itself (GitHub takes it as it is)'
} else {
    Write-Host '  No installer was made: Inno Setup 6 is not on this PC. Get it with:'
    Write-Host '      winget install JRSoftware.InnoSetup'
}
Write-Host ''
Write-Host 'itch.io: Edit game -> Uploads. Upload the zips and tick Windows on each.'
Write-Host "GitHub:  Releases -> Draft a new release, tag v$version (the app's update check"
Write-Host '         looks for that tag), and attach the installer and the no-install zip.'

# The put-together folder has done its job.
Remove-Item -Recurse -Force $stage
