# Installs Sandstone the way people do, uses it and takes it off again. For a computer that has no Sandstone with notes in it.
param([string]$Setup, [string]$Pictures = "target/pictures")
$ErrorActionPreference = "Stop"
$root = "$env:LOCALAPPDATA\Programs\Sandstone"
$notes = "$env:LOCALAPPDATA\Sandstone\notes.db"
$exe = "$root\sandstone.exe"
$entry = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\com.usesandstone.Sandstone"
$script:bad = 0
New-Item -ItemType Directory -Force $Pictures | Out-Null
if (Test-Path $notes) { throw "There are notes on this computer. This is for an empty one." }

function Check($code, $what, [scriptblock]$is) {
    $ok = $false; $why = ""
    try { $ok = [bool](& $is) } catch { $why = " $_" }
    if ($ok) { Write-Host "ok   $code $what" } else { Write-Host "FAIL $code $what$why"; $script:bad++ }
}
function Await($seconds, [scriptblock]$is) {
    for ($i = 0; $i -lt $seconds * 4; $i++) { if (& $is) { return $true }; Start-Sleep -Milliseconds 250 }
    return $false
}
function Picture($name) {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $p = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    [System.Drawing.Graphics]::FromImage($p).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $p.Save((Join-Path (Resolve-Path $Pictures) "$name.png"))
}
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Win {
    [StructLayout(LayoutKind.Sequential)] public struct Box { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, out Box b);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr w, uint m, IntPtr a, IntPtr b);
}
"@
# Windows counts a border that nobody sees as part of a window.
function OnScreen {
    Add-Type -AssemblyName System.Windows.Forms
    $a = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea; $b = New-Object Win+Box; $slack = 16
    [Win]::GetWindowRect((Get-Process sandstone).MainWindowHandle, [ref]$b) | Out-Null
    if ($b.Left -lt $a.Left - $slack -or $b.Top -lt $a.Top - $slack -or $b.Right -gt $a.Right + $slack -or $b.Bottom -gt $a.Bottom + $slack) {
        throw "The window is at $($b.Left) $($b.Top) $($b.Right) $($b.Bottom), and there is room from $($a.Left) $($a.Top) to $($a.Right) $($a.Bottom)"
    }
    return $true
}
# Whether a call gets to the app and comes back. Nobody gave this one anything to read yet, and the app says so. An agent reads until
# the end, so that has to come although the app stays open.
function Reaches {
    $o = New-Object System.Diagnostics.ProcessStartInfo $exe
    $o.RedirectStandardOutput = $o.RedirectStandardError = $true; $o.UseShellExecute = $false
    $o.Arguments = "call folders_list {}"
    $p = [System.Diagnostics.Process]::Start($o)
    $out = $p.StandardOutput.ReadToEndAsync(); $err = $p.StandardError.ReadToEndAsync()
    if (-not $p.WaitForExit(40000)) { throw "It didn't come back" }
    if (-not [System.Threading.Tasks.Task]::WaitAll(@($out, $err), 5000)) { throw "It came back, and the app still holds on to where it writes" }
    if ($err.Result -notmatch "may not see anything") { throw "It said $($p.ExitCode): $($out.Result)$($err.Result)" }
    return $true
}

$p = Start-Process $Setup -ArgumentList "--quiet", "--no-launch" -PassThru -Wait
Check "WIN-01" "The installer finishes without asking for anything" { $p.ExitCode -eq 0 -and (Test-Path $exe) }
Check "WIN-02" "It is in the Start menu" { Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Sandstone.lnk" }
Check "WIN-03" "It is in the list of apps, with its version and who made it" {
    $e = Get-ItemProperty $entry
    $e.DisplayName -eq "Sandstone" -and $e.Publisher -eq "UpTech doo" -and (& $exe --version | Out-String) -match [regex]::Escape($e.DisplayVersion)
}
Start-Process $exe
Check "WIN-04" "It opens a window and stays open" { Await 40 { (Get-Process sandstone -ErrorAction SilentlyContinue).MainWindowHandle -ne 0 } }
Start-Sleep 6
Picture "first"
Check "WIN-18" "All of the window is on the screen, also on a small one" { OnScreen }
Check "WIN-19" "The window has the icon of Sandstone, small and large" {
    $w = (Get-Process sandstone).MainWindowHandle
    @(0, 1 | Where-Object { [Win]::SendMessage($w, 0x7F, [IntPtr]$_, [IntPtr]::Zero) -ne [IntPtr]::Zero }).Count -eq 2
}
Check "WIN-05" "The notes are where Windows apps keep theirs" { Test-Path $notes }
Check "WIN-06" "An agent's call reaches the open app and comes back" { Reaches }
Check "WIN-07" "A second start brings the first one to the front instead of opening another" {
    Start-Process $exe; Start-Sleep 5; @(Get-Process sandstone).Count -eq 1
}
Picture "second"
Get-Process sandstone | ForEach-Object { $_.CloseMainWindow() | Out-Null }
Check "WIN-08" "It closes when its window is closed" { Await 20 { -not (Get-Process sandstone -ErrorAction SilentlyContinue) } }
Check "WIN-09" "A call opens it when it is closed, and ends while it stays open" { (Reaches) -and @(Get-Process sandstone).Count -eq 1 }
Picture "called"
Get-Process sandstone -ErrorAction SilentlyContinue | ForEach-Object { $_.CloseMainWindow() | Out-Null }
Await 20 { -not (Get-Process sandstone -ErrorAction SilentlyContinue) } | Out-Null
$p = Start-Process $Setup -ArgumentList "--quiet", "--no-launch" -PassThru -Wait
Check "WIN-10" "Installing it again over itself works" { $p.ExitCode -eq 0 -and (Test-Path $exe) }
Start-Process $exe -ArgumentList "--uninstall", "--quiet" -Wait
Check "WIN-11" "Taking it off removes the program, the Start menu and the list" {
    Await 30 { -not (Test-Path $exe) -and -not (Test-Path $entry) -and -not (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Sandstone.lnk") }
}
Check "WIN-12" "The notes are still there afterwards" { Test-Path $notes }
if ($script:bad) { Write-Host "$($script:bad) did not work"; exit 1 }
Write-Host "Everything works"
