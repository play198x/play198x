# Opens the built app, presses Play and takes a picture of its window.
#
#   try.ps1 <output folder>
#
# Fails if the window doesn't open, doesn't answer, or the app stops by itself.
param([Parameter(Mandatory)] [string] $Out)
$ErrorActionPreference = 'Stop'

New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes

$app = Start-Process "$PSScriptRoot/target/release/play198x.exe" -ArgumentList "--sync-check" -PassThru
$deadline = (Get-Date).AddSeconds(30)
while (-not $app.HasExited -and $app.MainWindowTitle -ne 'Sync check') {
    if ((Get-Date) -gt $deadline) { break }
    Start-Sleep -Milliseconds 250
    $app.Refresh()
}

# With a speaker the button becomes Pause and the time moves. Without one, the
# window says it can't find one. Either way it has to answer.
$window = [System.Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
$all = [System.Windows.Automation.Condition]::TrueCondition
function Read-Window { $window.FindAll('Descendants', $all) | ForEach-Object { $_.Current.Name } }
$play = $window.FindAll('Descendants', $all) | Where-Object {
    $_.Current.Name -eq 'Play' -and $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button
} | Select-Object -First 1
if (-not $play) { throw 'There is no Play button.' }
$play.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
Start-Sleep -Seconds 3
$says = (Read-Window) -join "`n"

$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$picture = [System.Drawing.Bitmap]::new($screen.Width, $screen.Height)
$graphics = [System.Drawing.Graphics]::FromImage($picture)
$graphics.CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
$picture.Save("$Out/opened.png")

$app.Refresh()
if ($app.HasExited) { throw "The app stopped, with code $($app.ExitCode)." }
if ($app.MainWindowTitle -ne 'Sync check') { throw "The window's title is '$($app.MainWindowTitle)'." }
Stop-Process $app
$playing = $says -match '(?m)^Pause$' -and $says -match '(?m)^0:0[1-9]'
if (-not $playing -and $says -notmatch 'find a speaker') { throw "Play did nothing. The window says:`n$says" }
$says
