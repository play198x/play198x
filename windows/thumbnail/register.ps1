# Run from a 64-bit PowerShell session as the user who wants thumbnails.
param([Parameter(Mandatory)][ValidateSet('Install','Uninstall')][string]$Action)
$ErrorActionPreference = 'Stop'
# Explorer loads the DLL natively, so an emulated PowerShell is the wrong one.
$machine = 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
$native = (Get-ItemProperty -LiteralPath $machine).PROCESSOR_ARCHITECTURE
if ($native -notin 'AMD64', 'ARM64' -or $env:PROCESSOR_ARCHITECTURE -ne $native) {
    throw 'Use the native 64-bit PowerShell on x64 or Arm64 Windows.'
}
$id = '{7174325A-7161-4EC1-A3FE-FFA706582BE2}'
$category = '{E357FCCD-A995-4576-B01F-234630154E96}'
$classes = 'HKCU:\Software\Classes'
$class = "CLSID\$id"
$server = "$classes\$class\InprocServer32"
$handler = ".ilbm\ShellEx\$category"
$key = "$classes\$handler"
$dll = Join-Path $PSScriptRoot 'Play198x.dll'

function Get-DefaultValue([string]$Path) {
    if (Test-Path -LiteralPath $Path) { (Get-Item -LiteralPath $Path).GetValue('') }
}

if ($Action -eq 'Install') {
    if (-not (Test-Path -LiteralPath $dll -PathType Leaf)) { throw "Missing $dll" }
    $merged = 'Registry::HKEY_CLASSES_ROOT'
    $progId = Get-DefaultValue "$merged\.ilbm"
    $targets = @($class, $handler, "SystemFileAssociations\$handler")
    if ($progId) { $targets += "$progId\ShellEx\$category" }
    foreach ($target in $targets) {
        if (Test-Path -LiteralPath "$merged\$target") { throw "Already registered at $target" }
    }
    # Set only the two leaf keys. Never set .ilbm's default value.
    $created = @()
    try {
        foreach ($path in @("$classes\CLSID", "$classes\$class", $server, "$classes\.ilbm", "$classes\.ilbm\ShellEx", $key)) {
            if (-not (Test-Path -LiteralPath $path)) {
                New-Item -Path $path | Out-Null
                $created = @($path) + $created
            }
        }
        Set-Item -LiteralPath $server -Value $dll
        New-ItemProperty -LiteralPath $server -Name ThreadingModel -Value Apartment | Out-Null
        Set-Item -LiteralPath $key -Value $id
    } catch {
        foreach ($path in $created) {
            if ((Get-Item -LiteralPath $path).SubKeyCount -eq 0) { Remove-Item -LiteralPath $path }
        }
        throw
    }
} else {
    if ((Get-DefaultValue $key) -ne $id -or (Get-DefaultValue $server) -ne $dll) {
        throw 'Registration missing or changed. Leaving it untouched.'
    }
    foreach ($path in @($key, $server)) {
        $item = Get-Item -LiteralPath $path
        $expected = if ($path -eq $key) { 1 } else { 2 }
        if ($item.SubKeyCount -or $item.ValueCount -ne $expected) { throw "Unexpected contents at $path" }
    }
    if ((Get-Item -LiteralPath $server).GetValue('ThreadingModel') -ne 'Apartment') {
        throw 'Unexpected threading model.'
    }
    Remove-Item -LiteralPath $key
    Remove-Item -LiteralPath $server
    $parent = Get-Item -LiteralPath "$classes\$class"
    if (!$parent.SubKeyCount -and !$parent.ValueCount) { Remove-Item -LiteralPath "$classes\$class" }
}
