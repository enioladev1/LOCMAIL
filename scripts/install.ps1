#Requires -Version 5.1
<#
.SYNOPSIS
    LOC MAIL installer for Windows.

.DESCRIPTION
    Downloads a release, checks the archive against its checksum, installs locmail
    into your user profile and registers it to start when you sign in.
    Administrator rights are not needed.

    Environment variables:
      LOCMAIL_VERSION          release tag (default: latest)
      LOCMAIL_NO_SERVICE       set to 1 to install the programs only
      LOCMAIL_INSTALL_DIR      default: %LOCALAPPDATA%\Programs\locmail
      LOCMAIL_DOWNLOAD_BASE    https URL or local folder holding the assets
      LOCMAIL_REPOSITORY       GitHub "owner/name" to download from, for forks
      LOCMAIL_KEEP_DOWNLOADS   set to 1 to keep the temporary download folder
#>

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Install-LocMail {
    function Get-Setting([string] $Name, [string] $Default) {
        $value = [Environment]::GetEnvironmentVariable($Name)
        if ([string]::IsNullOrWhiteSpace($value)) { return $Default }
        return $value
    }

    $version = Get-Setting 'LOCMAIL_VERSION' 'latest'
    if ($version -notmatch '^[A-Za-z0-9._-]+$') { throw "Invalid version: $version" }

    $base = Get-Setting 'LOCMAIL_DOWNLOAD_BASE' ''
    if (-not $base) {
        $repository = Get-Setting 'LOCMAIL_REPOSITORY' 'enioladev1/LOCMAIL'
        $base = if ($version -eq 'latest') {
            "https://github.com/$repository/releases/latest/download"
        } else {
            "https://github.com/$repository/releases/download/$version"
        }
    }
    $base = $base.TrimEnd('/', '\')
    $isLocal = Test-Path -LiteralPath $base -PathType Container
    if (-not $isLocal -and -not $base.StartsWith('https://')) {
        throw "Refusing to download over an insecure connection: $base"
    }

    # Only x64 builds are published; Windows on Arm runs them under emulation.
    $architecture = Get-Setting 'PROCESSOR_ARCHITEW6432' $env:PROCESSOR_ARCHITECTURE
    if ($architecture -notin @('AMD64', 'ARM64')) { throw "Unsupported processor architecture: $architecture" }
    $asset = 'locmail-x86_64-pc-windows-msvc.zip'

    $installDir = Get-Setting 'LOCMAIL_INSTALL_DIR' (Join-Path $env:LOCALAPPDATA 'Programs\locmail')
    $work = Join-Path ([IO.Path]::GetTempPath()) ('locmail-install-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $work | Out-Null

    try {
        [Net.ServicePointManager]::SecurityProtocol =
            [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

        function Get-Asset([string] $Name) {
            $destination = Join-Path $work $Name
            if ($isLocal) {
                Copy-Item -LiteralPath (Join-Path $base $Name) -Destination $destination
            } else {
                Invoke-WebRequest -UseBasicParsing -Uri "$base/$Name" -OutFile $destination
            }
            return $destination
        }

        Write-Host "Downloading LOC MAIL ($version)"
        $sums = Get-Asset 'SHA256SUMS'

        $archive = Get-Asset $asset
        $expected = @(Get-Content -LiteralPath $sums | ForEach-Object {
                $fields = $_ -split '\s+', 2
                if ($fields.Count -eq 2 -and $fields[1].TrimStart('*') -eq $asset) { $fields[0] }
            })
        if ($expected.Count -ne 1) { throw "The checksum list has no single entry for $asset." }
        $actual = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash
        if ($actual -ne $expected[0]) { throw "Checksum mismatch for $asset. Nothing was installed." }
        Write-Host 'Checksum verified'

        # Refuse archives containing anything unexpected, including paths.
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $allowed = @('locmail.exe', 'locmaild.exe', 'LICENSE-MIT', 'LICENSE-APACHE', 'README.md')
        $zip = [IO.Compression.ZipFile]::OpenRead($archive)
        try {
            $names = @($zip.Entries | ForEach-Object { $_.FullName })
        } finally {
            $zip.Dispose()
        }
        foreach ($name in $names) {
            if ($allowed -notcontains $name) { throw "Unexpected file in the archive: $name" }
        }
        foreach ($required in @('locmail.exe', 'locmaild.exe')) {
            if ($names -notcontains $required) { throw "The archive does not contain $required." }
        }
        $contents = Join-Path $work 'contents'
        Expand-Archive -LiteralPath $archive -DestinationPath $contents

        $withService = (Get-Setting 'LOCMAIL_NO_SERVICE' '0') -ne '1'
        $cli = Join-Path $installDir 'locmail.exe'
        New-Item -ItemType Directory -Path $installDir -Force | Out-Null
        # A running engine keeps its executable locked.
        if (Test-Path -LiteralPath $cli) { & $cli stop | Out-Null }
        foreach ($program in @('locmail.exe', 'locmaild.exe')) {
            Copy-Item -LiteralPath (Join-Path $contents $program) -Destination (Join-Path $installDir $program) -Force
        }
        Write-Host "Installed locmail in $installDir"

        $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
        if (($userPath -split ';') -notcontains $installDir) {
            $updated = if ($userPath) { "$($userPath.TrimEnd(';'));$installDir" } else { $installDir }
            [Environment]::SetEnvironmentVariable('Path', $updated, 'User')
            Write-Host 'Added it to your PATH (new terminals will see it).'
        }

        if ($withService) {
            & $cli service install
            if ($LASTEXITCODE -eq 0) {
                Write-Host ''
                Write-Host 'Dashboard: http://localhost:8025'
                Write-Host 'Open it:   locmail open'
            } else {
                Write-Warning 'The background task could not be set up. Run "locmail serve" to start the engine.'
            }
        } else {
            Write-Host 'Start the engine with: locmail serve'
        }
    } finally {
        if ((Get-Setting 'LOCMAIL_KEEP_DOWNLOADS' '0') -eq '1') {
            Write-Host "Downloads kept in $work"
        } elseif (Test-Path -LiteralPath $work) {
            Remove-Item -LiteralPath $work -Recurse -Force
        }
    }
}

# Nothing runs until the whole script has been received.
Install-LocMail
