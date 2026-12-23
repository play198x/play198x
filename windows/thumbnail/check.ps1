# Install the built provider, ask the Shell for thumbnails, then uninstall.
# Run in Windows PowerShell as a disposable standard user, next to Play198x.dll.
# Elevated processes ignore per-user COM registration, so they never see it.
param([Parameter(Mandatory)][string]$Out, [string]$Query)
$ErrorActionPreference = 'Stop'

if ($Query) {
    # One query per process: the Shell remembers a missing handler until exit.
    Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Drawing;
using System.Runtime.InteropServices;
[ComImport, Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IShellItemImageFactory { [PreserveSig] int GetImage(long size, int flags, out IntPtr bitmap); }
public static class Shell {
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    static extern void SHCreateItemFromParsingName(string path, IntPtr context,
        [MarshalAs(UnmanagedType.LPStruct)] Guid iid, [MarshalAs(UnmanagedType.Interface)] out IShellItemImageFactory item);
    public static string Thumbnail(string path) {
        IShellItemImageFactory item;
        SHCreateItemFromParsingName(path, IntPtr.Zero, typeof(IShellItemImageFactory).GUID, out item);
        IntPtr handle;
        // 256 by 256, SIIGBF_THUMBNAILONLY: never fall back to an icon.
        int hr = item.GetImage(256L | (256L << 32), 8, out handle);
        if (hr != 0) return "none 0x" + hr.ToString("X8");
        using (var b = Image.FromHbitmap(handle)) {
            int r = b.Width - 2, d = b.Height - 2;
            return b.Width + "x" + b.Height + " " + b.GetPixel(1, 1).Name + " " + b.GetPixel(r, 1).Name
                + " " + b.GetPixel(1, d).Name + " " + b.GetPixel(r, d).Name;
        }
    }
}
'@
    [Shell]::Thumbnail($Query)
    exit
}

$files = Join-Path $Out 'files'
New-Item -ItemType Directory -Force $files | Out-Null
$failures = 0
# WTS_E_FAILEDEXTRACTION: the Shell found no usable thumbnail.
$none = 'none 0x8004B200'
$picture = '16x8 ffff0000 ff0000ff ff0000ff ffff0000'

function Assert-Equal([string]$What, $Actual, $Expected) {
    $ok = "$Actual" -eq "$Expected"
    if (-not $ok) { $script:failures++ }
    "$(if ($ok) { 'pass' } else { 'FAIL' }) ${What}: $Actual$(if (-not $ok) { " (expected $Expected)" })"
}
function Get-Thumbnail([string]$Name, [string]$Source) {
    $path = Join-Path $files "$Name-$(Get-Random).ilbm"
    Copy-Item (Join-Path $PSScriptRoot $Source) $path
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $PSCommandPath -Out $Out -Query $path
}
function Get-DefaultApp {
    $key = 'Registry::HKEY_CLASSES_ROOT\.ilbm'
    if (Test-Path -LiteralPath $key) { (Get-Item -LiteralPath $key).GetValue('') }
}

$os = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
"$($os.ProductName) $($os.DisplayVersion), build $($os.CurrentBuild).$($os.UBR), $env:PROCESSOR_ARCHITECTURE"
$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
Assert-Equal 'elevated' $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) $false
$register = Join-Path $PSScriptRoot 'register.ps1'
$default = Get-DefaultApp
Assert-Equal 'before install' (Get-Thumbnail 'before' 'test.ilbm') $none
& $register Install
try {
    $refused = $false
    try { & $register Install } catch { $refused = $true }
    Assert-Equal 'second install refused' $refused $true
    Assert-Equal 'ILBM' (Get-Thumbnail 'picture' 'test.ilbm') $picture
    Assert-Equal 'wrong format' (Get-Thumbnail 'wrong' 'README.md') $none
    Assert-Equal 'default app after install' (Get-DefaultApp) $default

    # Photograph Explorer. A person judges the picture; the checks above do not.
    $view = Join-Path $Out 'pictures'
    New-Item -ItemType Directory -Force $view | Out-Null
    Copy-Item (Join-Path $PSScriptRoot 'test.ilbm') "$view\checkerboard.ilbm"
    Copy-Item (Join-Path $PSScriptRoot 'sunset.ilbm') $view
    Copy-Item (Join-Path $PSScriptRoot 'README.md') "$view\not-a-picture.ilbm"
    $shell = New-Object -ComObject Shell.Application
    $shell.MinimizeAll()
    $shell.Open($view)
    Start-Sleep 6
    $window = @($shell.Windows() | Where-Object { $_.Document.Folder.Self.Path -eq $view })[0]
    $window.Document.CurrentViewMode = 1
    $window.Document.IconSize = 256
    Start-Sleep 5
    # Expect dllhost.exe: the Shell isolates the provider.
    & tasklist.exe /m Play198x.dll
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $shot = New-Object Drawing.Bitmap $screen.Width, $screen.Height
    [Drawing.Graphics]::FromImage($shot).CopyFromScreen(0, 0, 0, 0, $shot.Size)
    $shot.Save((Join-Path $Out 'explorer.png'))
    $window.Quit()
} finally {
    & $register Uninstall
}
Assert-Equal 'after uninstall' (Get-Thumbnail 'after' 'test.ilbm') $none
Assert-Equal 'default app after uninstall' (Get-DefaultApp) $default
$clsid = 'Registry::HKEY_CLASSES_ROOT\CLSID\{7174325A-7161-4EC1-A3FE-FFA706582BE2}'
Assert-Equal 'provider still registered' (Test-Path -LiteralPath $clsid) $false
if ($failures) { throw "$failures check(s) failed" }
