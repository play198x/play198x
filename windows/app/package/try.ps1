# Installs the package from the files that went into it, opens a file by its
# type as File Explorer would, and checks that the app takes it.
#
#   ./package/try.ps1 <output directory>/<x64 or arm64>
#
# It needs a computer in developer mode with the Windows App Runtime. It
# replaces any copy of the app that is installed, and leaves this one there.
param([Parameter(Mandatory)][string]$Layout)
$ErrorActionPreference = 'Stop'

$manifest = (Resolve-Path "$Layout/AppxManifest.xml").Path
$name = ([xml](Get-Content -Raw $manifest)).Package.Identity.Name
# PowerShell 7 has no package commands of its own.
powershell.exe -NoProfile -Command "`$ErrorActionPreference = 'Stop'; Get-AppxPackage '$name' | Remove-AppxPackage; Add-AppxPackage -Register '$manifest'"
if ($LASTEXITCODE) { throw 'The package did not install.' }

# Not a real tune, so the app must say so. Only Play198x opens this type.
$file = "$([IO.Path]::GetTempPath())/play198x-try.nsf"
[IO.File]::WriteAllText($file, 'not a tune')
Start-Process explorer.exe (Resolve-Path $file).Path

$deadline = (Get-Date).AddSeconds(40)
do {
    if ((Get-Date) -gt $deadline) { throw 'The app did not open the file.' }
    Start-Sleep -Milliseconds 500
    $app = Get-Process play198x -ErrorAction SilentlyContinue | Where-Object MainWindowTitle -eq 'play198x-try.nsf'
} until ($app)
$expected = (Resolve-Path "$Layout/play198x.exe").Path
if ($app.Path -ne $expected) { throw "$($app.Path) opened it, not the package." }
Stop-Process $app
Remove-Item $file
'The package installed, and opened a file by its type.'
