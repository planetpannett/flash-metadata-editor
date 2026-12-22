# Puts mkvpropedit, mkvmerge and mkvextract (MKVToolNix, GPL v2) into
# vendor\mkvtoolnix, ready to be included in the installer.
# Used by make-installers.bat and by the GitHub build.
param([string]$Version = "104.0")
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$vendor = Join-Path $root "vendor"
$dest = Join-Path $vendor "mkvtoolnix"
$tools = "mkvpropedit.exe", "mkvmerge.exe", "mkvextract.exe"
New-Item -ItemType Directory -Force $dest | Out-Null

function Have-All { foreach ($t in $tools) { if (-not (Test-Path (Join-Path $dest $t))) { return $false } }; return $true }

if (-not (Have-All)) {
    $archive = Join-Path $vendor "mkvtoolnix-64-bit-$Version.7z"
    $url = "https://mkvtoolnix.download/windows/releases/$Version/mkvtoolnix-64-bit-$Version.7z"
    try {
        if (-not (Test-Path $archive)) {
            Write-Host "Downloading MKVToolNix $Version..."
            [Net.ServicePointManager]::SecurityProtocol = 'Tls12'
            Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $archive -UserAgent "FlashMetadataEditor-build"
        }
        $tmp = Join-Path $vendor "extract"
        if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
        New-Item -ItemType Directory -Force $tmp | Out-Null
        $sevenZip = @((Get-Command 7z -ErrorAction SilentlyContinue).Source, "$env:ProgramFiles\7-Zip\7z.exe", "${env:ProgramFiles(x86)}\7-Zip\7z.exe") | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
        if ($sevenZip) {
            & $sevenZip x $archive "-o$tmp" -y | Out-Null
        } else {
            tar -xf $archive -C $tmp
        }
        if ($LASTEXITCODE -ne 0) { throw "couldn't unpack $archive" }
        foreach ($t in $tools + @("COPYING.txt", "COPYING")) {
            $f = Get-ChildItem -Path $tmp -Recurse -Filter $t | Select-Object -First 1
            if ($f) { Copy-Item $f.FullName (Join-Path $dest $(if ($t -eq "COPYING") { "COPYING.txt" } else { $t })) -Force }
        }
        Remove-Item -Recurse -Force $tmp
    } catch {
        Write-Host "Couldn't download / unpack MKVToolNix ($_)."
        $installed = @("$env:ProgramFiles\MKVToolNix", "${env:ProgramFiles(x86)}\MKVToolNix", "$env:LOCALAPPDATA\Programs\MKVToolNix") | Where-Object { Test-Path (Join-Path $_ "mkvpropedit.exe") } | Select-Object -First 1
        if (-not $installed) { throw "Install 7-Zip (https://7-zip.org) or MKVToolNix, then run this again." }
        Write-Host "Using the installed copy in $installed"
        foreach ($t in $tools + @("COPYING.txt")) { $f = Join-Path $installed $t; if (Test-Path $f) { Copy-Item $f $dest -Force } }
    }
}
if (-not (Have-All)) { throw "mkvpropedit / mkvmerge / mkvextract are missing from $dest" }

$copying = Join-Path $dest "COPYING.txt"
if (-not (Test-Path $copying)) {
    try { Invoke-WebRequest -UseBasicParsing -Uri "https://www.gnu.org/licenses/old-licenses/gpl-2.0.txt" -OutFile $copying }
    catch { Set-Content -Path $copying -Value "MKVToolNix is licensed under the GNU General Public License, version 2: https://www.gnu.org/licenses/old-licenses/gpl-2.0.html" }
}
Set-Content -Path (Join-Path $dest "README.txt") -Value @"
These programs are from MKVToolNix $Version by Moritz Bunkus (https://mkvtoolnix.download),
licensed under the GNU General Public License, version 2 (see COPYING.txt).
Flash Metadata Editor runs them to edit MKV and WebM files.
Source code: https://mkvtoolnix.download/source.html  and  https://codeberg.org/mbunkus/mkvtoolnix
"@
Write-Host "MKVToolNix is ready in $dest"
