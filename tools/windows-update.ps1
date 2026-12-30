# Installs one version with the install line, offers it a newer one and looks whether it changes over. $Old and $New are folders
# with the files of bin/pack-windows, both signed with the key for this test. For a computer that has no Sandstone with notes in it.
param([string]$Old, [string]$New, [string]$Pictures = "target/pictures")
$ErrorActionPreference = "Stop"
$exe = "$env:LOCALAPPDATA\Programs\Sandstone\sandstone.exe"
$data = "$env:LOCALAPPDATA\Sandstone"
$script:bad = 0
if (Test-Path "$data\notes.db") { throw "There are notes on this computer. This is for an empty one." }
New-Item -ItemType Directory -Force $Pictures, target/site | Out-Null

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
function Version { (& $exe --version | Out-String).Trim() -replace '^sandstone (\S+) .*$', '$1' }
function Words { python -c "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); print(' '.join(r[0] or '' for r in c.execute('select text from blocks')))" "$data\notes.db" | Out-String }
function Open-It {
    Start-Process $exe
    if (-not (Await 40 { @(Get-Process sandstone -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 }).Count })) { throw "It did not open" }
    Start-Sleep 5
}
function Close-It {
    Get-Process sandstone -ErrorAction SilentlyContinue | ForEach-Object { $_.CloseMainWindow() | Out-Null }
    if (-not (Await 30 { -not (Get-Process sandstone -ErrorAction SilentlyContinue) })) { throw "It did not close" }
}
function Announce($folder, $version) {
    (Get-Content Cargo.toml) -replace '^version = ".*"$', "version = `"$version`"" | Set-Content Cargo.toml
    python bin/release --files $folder --folder target/site/releases
    if ($LASTEXITCODE) { throw "The version could not be signed" }
}

$first, $next = (Get-Content "$Old/version.txt"), (Get-Content "$New/version.txt")
$site = Start-Process python -ArgumentList "-m", "http.server", "8799", "--bind", "127.0.0.1", "--directory", "target/site" -PassThru -WindowStyle Hidden
try {
    Announce $Old $first
    $env:SANDSTONE_PLACE = "http://127.0.0.1:8799"; $env:SANDSTONE_NO_LAUNCH = "1"
    Get-Content tools/install.ps1 -Raw | Invoke-Expression
    Check "WIN-13" "The install line puts it in place" { (Version) -eq $first }

    $env:SANDSTONE_RELEASES = "http://127.0.0.1:8799/releases/latest.json"
    Announce $New $next
    Open-It
    (New-Object -ComObject WScript.Shell).AppActivate((Get-Process sandstone)[0].Id) | Out-Null
    Start-Sleep 1
    [System.Reflection.Assembly]::LoadWithPartialName("System.Windows.Forms") | Out-Null
    [System.Windows.Forms.SendKeys]::SendWait("^n"); Start-Sleep 2
    [System.Windows.Forms.SendKeys]::SendWait("Before the update{ENTER}These words stay"); Start-Sleep 3
    Picture "typed"
    Check "WIN-14" "What is typed is in the notes" { (Words) -match "These words stay" }
    # The new one waits beside the one that runs, under a name of its own.
    $ready = Await 60 { @(Get-ChildItem "$env:LOCALAPPDATA\Programs" -Force -Filter ".Sandstone.ready-*" -ErrorAction SilentlyContinue).Count }
    Get-ChildItem "$data\Updates" -Recurse -Depth 1 | ForEach-Object { Write-Host $_.FullName }
    Close-It
    Check "WIN-15" "A new version is fetched while it runs, and is in place after the window is closed" { $ready -and (Await 40 { (Test-Path $exe) -and (Version) -eq $next }) }
    Open-It
    Picture "after"
    Check "WIN-16" "It opens again with every word, and can take the next version too" { (Words) -match "These words stay" -and (Test-Path "$env:LOCALAPPDATA\Programs\Sandstone\install.json") }
    Close-It
    $list = Get-Content target/site/releases/latest.json -Raw
    $parts = $next.Split('.'); $forged = "$($parts[0]).$($parts[1]).$([int]$parts[2] + 1)"
    $list.Replace($next, $forged) | Set-Content target/site/releases/latest.json -NoNewline
    Copy-Item "target/site/releases/$next" "target/site/releases/$forged" -Recurse
    Open-It
    Start-Sleep 15
    Close-It
    Start-Sleep 5
    Check "WIN-17" "A list that somebody changed is refused" { (Version) -eq $next }
} finally {
    Stop-Process $site.Id -ErrorAction SilentlyContinue
    Get-ChildItem $data -Recurse -Include *.log -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "--- $($_.FullName)"; Get-Content $_ -Tail 40 }
}
if ($script:bad) { Write-Host "$($script:bad) did not work"; exit 1 }
Write-Host "Everything works"
