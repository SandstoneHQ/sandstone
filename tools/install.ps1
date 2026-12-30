# Installs Sandstone for this user, on Windows. Nothing needs a password.
#   irm https://usesandstone.com/install.ps1 | iex
& {
    $ErrorActionPreference = 'Stop'
    # Without this Windows PowerShell draws a bar that makes the download many times slower.
    $ProgressPreference = 'SilentlyContinue'
    $place = if ($env:SANDSTONE_PLACE) { $env:SANDSTONE_PLACE } else { 'https://usesandstone.com' }
    $work = $null
    try {
        if ($env:OS -ne 'Windows_NT') { throw 'This line is for Windows. On a Mac or on Linux it is curl -fsSL https://usesandstone.com/install.sh | sh' }
        if ([Environment]::OSVersion.Version.Build -lt 17763) { throw 'Sandstone needs Windows 10 from 2018 or newer, or Windows 11.' }
        if (-not [Environment]::Is64BitOperatingSystem) { throw 'Sandstone needs a 64-bit Windows.' }
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

        # Each line is the system, the processor, the version, the address, the size and the checksum.
        try { $list = (Invoke-WebRequest "$place/releases/latest.txt" -UseBasicParsing).Content } catch { throw 'The list of versions could not be fetched. Nothing was changed.' }
        if ($list -is [byte[]]) { $list = [Text.Encoding]::UTF8.GetString($list) }
        $line = $list -split "`n" | Where-Object { $_.StartsWith('windows x86_64 ') } | Select-Object -First 1
        if (-not $line) { throw 'There is no version for Windows yet. Nothing was changed.' }
        $version, $address, $size, $sum = $line.Trim().Split(' ')[2..5]

        $work = Join-Path ([IO.Path]::GetTempPath()) ('sandstone-' + [Guid]::NewGuid())
        New-Item -ItemType Directory $work | Out-Null
        $file = Join-Path $work 'Sandstone-setup.exe'
        Write-Host "Getting Sandstone $version"
        try { Invoke-WebRequest "$place$address" -OutFile $file -UseBasicParsing } catch { throw 'The download did not finish. Nothing was changed.' }
        if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $sum) { throw 'The download is damaged. Nothing was changed.' }

        # An open Sandstone is closed the way its window is, so that it saves first. Its notes are elsewhere and stay.
        $open = @(Get-Process sandstone -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 })
        $open | ForEach-Object { $_.CloseMainWindow() | Out-Null }
        $open | Wait-Process -Timeout 15 -ErrorAction SilentlyContinue

        $words = @('--quiet'); if ($env:SANDSTONE_NO_LAUNCH) { $words += '--no-launch' }
        $did = Start-Process $file -ArgumentList $words -PassThru -Wait
        if ($did.ExitCode -ne 0) { throw "Sandstone $version could not be put in place." }
        Write-Host "Sandstone $version is in the Start menu. It keeps itself up to date from here."
    } catch {
        Write-Host $_.Exception.Message -ForegroundColor Red
        # The window that somebody pasted this in stays open, and a script that waits for it still hears.
        $global:LASTEXITCODE = 1
    } finally {
        if ($work) { Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue }
    }
}
