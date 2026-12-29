# Packages the built app as an MSIX, the kind of file that the Microsoft Store
# takes. It isn't signed: the Store signs it, and Windows won't install it
# before then.
#
#   ./package/package.ps1 <x64 or arm64> <output directory>
#
# It leaves the files that went in at <output directory>/<x64 or arm64>, which a
# computer in developer mode can try with
# `Add-AppxPackage -Register <that>/AppxManifest.xml`. Beside the package is a
# ZIP that any computer can run from its folder, for people to test.
param(
    [Parameter(Mandatory)][ValidateSet('x64', 'arm64')][string]$Processor,
    [Parameter(Mandatory)][string]$Out,
    # The Store gives us these three when we register. Until then, any will do.
    [string]$Identity = 'Play198x.Play198x',
    [string]$Publisher = 'CN=Play198x',
    [string]$Author = 'Play198x',
    [string]$Program = "$PSScriptRoot/../target/release/play198x.exe",
    # Written by scripts/licences.py.
    [Parameter(Mandatory)][string]$Licences
)
$ErrorActionPreference = 'Stop'

# The newest of Microsoft's tools here that this computer can run.
$machine = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' }
$kits = "${env:ProgramFiles(x86)}/Windows Kits/10/bin"
if ($env:WINDOWS_TOOLS) { $kits = $env:WINDOWS_TOOLS }
$tools = Get-ChildItem "$kits/*/$machine/makeappx.exe" | Sort-Object FullName | Select-Object -Last 1
if (-not $tools) { throw 'makeappx is missing. It comes with the Windows SDK.' }

$found = Select-String -Path "$PSScriptRoot/../Cargo.toml" -Pattern '^version = "(.+)"' | Select-Object -First 1
$version = $found.Matches[0].Groups[1].Value

# The words are in its list of libraries if it needs that one.
$bytes = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Resolve-Path $Program)))
if ($bytes -match 'VCRUNTIME\d+') { throw "$Program needs Microsoft's C library, which not every computer has." }

$layout = "$Out/$Processor"
if (Test-Path $layout) { throw "$layout is already there" }
New-Item -ItemType Directory -Force "$layout/Assets" | Out-Null
$layout = (Resolve-Path $layout).Path
Copy-Item $Program "$layout/play198x.exe"
Copy-Item $Licences "$layout/licences.txt"
Copy-Item "$PSScriptRoot/../icon/play198x.ico" $layout
Copy-Item "$PSScriptRoot/Assets/*.png" "$layout/Assets"

$manifest = Get-Content -Raw -Encoding UTF8 "$PSScriptRoot/AppxManifest.xml"
$words = @{ IDENTITY = $Identity; PUBLISHER = $Publisher; AUTHOR = $Author; VERSION = $version; PROCESSOR = $Processor }
foreach ($word in $words.Keys) {
    $value = [Security.SecurityElement]::Escape($words[$word])
    $manifest = $manifest -creplace "\b$word\b", $value.Replace('$', '$$')
}
[IO.File]::WriteAllText("$layout/AppxManifest.xml", $manifest)

function Run($tool) {
    $printed = & "$($tools.DirectoryName)/$tool" @args 2>&1
    if ($LASTEXITCODE) { $printed; throw "$tool failed" }
}
# This list is how Windows finds the icon of the right size.
$config = "$Out/$Processor-resources.xml"
Run makepri.exe createconfig /cf $config /dq en-GB /o
Run makepri.exe new /pr $layout /cf $config /mn "$layout/AppxManifest.xml" /of "$layout/resources.pri" /o
Remove-Item $config

$package = "$Out/Play198x-$Processor.msix"
Run makeappx.exe pack /d $layout /p $package /o

$folder = "$Out/Play198x-test-$Processor"
New-Item -ItemType Directory $folder | Out-Null
Copy-Item "$layout/play198x.exe", "$layout/play198x.ico", "$layout/licences.txt" $folder
(Get-Content -Raw -Encoding UTF8 "$PSScriptRoot/testing.txt").Replace('PROCESSOR', $Processor) |
    Set-Content -Encoding UTF8 "$folder/Read me first.txt"
Compress-Archive $folder "$folder.zip"
Remove-Item -Recurse $folder

$hash = (Get-FileHash $package -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText("$((Resolve-Path $package).Path).sha256", "$hash  Play198x-$Processor.msix`n")
Get-Item $package, "$folder.zip" | Select-Object Name, Length
