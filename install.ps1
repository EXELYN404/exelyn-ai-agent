#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$Repo = $(if ($env:EXELYN_REPO) { $env:EXELYN_REPO } else { "EXELYN404/exelyn-ai-agent" }),
    [string]$Version = $env:EXELYN_VERSION,
    [string]$Prefix = $(Join-Path $env:LOCALAPPDATA "Programs\exelyn")
)

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Target = "x86_64-pc-windows-msvc"
$Asset = "exelyn-$Target.zip"
if ($Version) {
    if (-not $Version.StartsWith("v")) {
        $Version = "v$Version"
    }
    $BaseUrl = "https://github.com/$Repo/releases/download/$Version"
} else {
    $BaseUrl = "https://github.com/$Repo/releases/latest/download"
}

$TempDir = Join-Path ([IO.Path]::GetTempPath()) ("exelyn-install-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TempDir | Out-Null

try {
    $Archive = Join-Path $TempDir $Asset
    Write-Host "Downloading $Asset..."
    Invoke-WebRequest -UseBasicParsing -Uri "$BaseUrl/$Asset" -OutFile $Archive

    try {
        $Sums = Join-Path $TempDir "SHA256SUMS"
        Invoke-WebRequest -UseBasicParsing -Uri "$BaseUrl/SHA256SUMS" -OutFile $Sums
        $Line = Get-Content $Sums |
            Where-Object { $_ -match "\s+$([regex]::Escape($Asset))$" } |
            Select-Object -First 1
        if ($Line) {
            $Expected = ($Line -split "\s+")[0].ToLower()
            $Actual = (Get-FileHash -Algorithm SHA256 -Path $Archive).Hash.ToLower()
            if ($Expected -ne $Actual) {
                throw "checksum mismatch for $Asset"
            }
        }
    } catch {
        if ($_.Exception.Message -like "*checksum mismatch*") {
            throw
        }
        Write-Warning "SHA256SUMS unavailable; skipping checksum verification"
    }

    $Unpack = Join-Path $TempDir "unpack"
    Expand-Archive -Path $Archive -DestinationPath $Unpack -Force

    New-Item -ItemType Directory -Force -Path $Prefix | Out-Null
    Copy-Item (Join-Path $Unpack "exelyn.exe") (Join-Path $Prefix "exelyn.exe") -Force
    Copy-Item (Join-Path $Unpack "exelyn.exe") (Join-Path $Prefix "exelyn-agent.exe") -Force

    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if ($null -eq $UserPath) {
        $UserPath = ""
    }
    if (($UserPath -split ";") -notcontains $Prefix) {
        $NewPath = if ($UserPath.TrimEnd(";")) { "$UserPath;$Prefix" } else { $Prefix }
        [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
        Write-Host "Added $Prefix to the user PATH. Open a new terminal."
    }

    Write-Host "Installed $Prefix\exelyn.exe (alias: exelyn-agent.exe)"
} finally {
    Remove-Item -Recurse -Force $TempDir -ErrorAction SilentlyContinue
}
