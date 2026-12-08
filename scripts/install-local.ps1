<#
.SYNOPSIS
    Per-user install of FastPlay (no admin, no MSI) and registration as a video app.

.DESCRIPTION
    Copies the release build, its FFmpeg DLLs and the ffmpeg/ffprobe tools to
    %LOCALAPPDATA%\Programs\FastPlay, adds a Start menu shortcut, and registers
    FastPlay under HKCU so it appears in Settings > Apps > Default apps and in
    "Open with". Windows does not allow a program to make itself the default;
    pick FastPlay for each video type in Settings (or use "Open with > Always").

    Build prerequisites (FFMPEG_DIR, libclang, MSVC) are the same as for
    `cargo build`; pass -SkipBuild to reuse an existing target\release.

.EXAMPLE
    .\scripts\install-local.ps1
    .\scripts\install-local.ps1 -Uninstall
#>
[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [switch]$Uninstall,
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "Programs\FastPlay")
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot ".."))
$releaseDir = Join-Path $repoRoot "target\release"
$progId = "FastPlay.VideoFile"
$videoExtensions = @(".mp4", ".mkv", ".avi", ".mov", ".webm", ".wmv", ".flv", ".m4v", ".ts", ".mpg", ".mpeg")
$startMenuLink = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\FastPlay.lnk"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\FastPlay"
$classes = "HKCU:\Software\Classes"

function Set-RegValue {
    param([string]$Path, [string]$Name, [string]$Value)
    if (-not (Test-Path -LiteralPath $Path)) { New-Item -Path $Path -Force | Out-Null }
    if ($Name -eq "") {
        Set-ItemProperty -LiteralPath $Path -Name "(default)" -Value $Value
    } else {
        New-ItemProperty -LiteralPath $Path -Name $Name -Value $Value -PropertyType String -Force | Out-Null
    }
}

function Update-ShellAssociations {
    Add-Type -Namespace FastPlayInstall -Name Native -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("shell32.dll")]
public static extern void SHChangeNotify(int eventId, uint flags, System.IntPtr item1, System.IntPtr item2);
'@
    [FastPlayInstall.Native]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)
}

if ($Uninstall) {
    foreach ($ext in $videoExtensions) {
        Remove-ItemProperty -LiteralPath "$classes\$ext\OpenWithProgids" -Name $progId -ErrorAction SilentlyContinue
    }
    Remove-Item -LiteralPath "$classes\$progId" -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath "$classes\Applications\fastplay.exe" -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath "HKCU:\Software\FastPlay" -Recurse -Force -ErrorAction SilentlyContinue
    Remove-ItemProperty -LiteralPath "HKCU:\Software\RegisteredApplications" -Name "FastPlay" -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $uninstallKey -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $startMenuLink -Force -ErrorAction SilentlyContinue
    Update-ShellAssociations
    # The install folder is removed last; settings in %APPDATA%\FastPlay are kept.
    if (Test-Path -LiteralPath $InstallDir) { Remove-Item -LiteralPath $InstallDir -Recurse -Force }
    Write-Host "FastPlay uninstalled."
    return
}

if (-not $SkipBuild) {
    & cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed ($LASTEXITCODE)" }
}

$exeSource = Join-Path $releaseDir "fastplay.exe"
if (-not (Test-Path -LiteralPath $exeSource)) { throw "Missing $exeSource. Build first." }

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item -LiteralPath $exeSource -Destination $InstallDir -Force
Get-ChildItem -LiteralPath $releaseDir -Filter "*.dll" | Copy-Item -Destination $InstallDir -Force
foreach ($tool in "ffmpeg.exe", "ffprobe.exe") {
    $source = Join-Path $releaseDir $tool
    if (Test-Path -LiteralPath $source) { Copy-Item -LiteralPath $source -Destination $InstallDir -Force }
}
Copy-Item -LiteralPath $PSCommandPath -Destination (Join-Path $InstallDir "install-local.ps1") -Force

$exe = Join-Path $InstallDir "fastplay.exe"
$openCommand = "`"$exe`" `"%1`""

# ProgId used for the "Open with" / default-app choice.
Set-RegValue "$classes\$progId" "" "FastPlay video"
Set-RegValue "$classes\$progId\DefaultIcon" "" "`"$exe`",0"
Set-RegValue "$classes\$progId\shell\open\command" "" $openCommand

# App registration (shows FastPlay in Open with > Choose another app).
Set-RegValue "$classes\Applications\fastplay.exe" "FriendlyAppName" "FastPlay"
Set-RegValue "$classes\Applications\fastplay.exe\shell\open\command" "" $openCommand
foreach ($ext in $videoExtensions) {
    Set-RegValue "$classes\Applications\fastplay.exe\SupportedTypes" $ext ""
    Set-RegValue "$classes\$ext\OpenWithProgids" $progId ""
}

# Capabilities: makes FastPlay selectable under Settings > Default apps.
Set-RegValue "HKCU:\Software\FastPlay\Capabilities" "ApplicationName" "FastPlay"
Set-RegValue "HKCU:\Software\FastPlay\Capabilities" "ApplicationDescription" "Fast, minimal video player"
foreach ($ext in $videoExtensions) {
    Set-RegValue "HKCU:\Software\FastPlay\Capabilities\FileAssociations" $ext $progId
}
Set-RegValue "HKCU:\Software\RegisteredApplications" "FastPlay" "Software\FastPlay\Capabilities"

# Start menu shortcut.
$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut($startMenuLink)
$link.TargetPath = $exe
$link.WorkingDirectory = $InstallDir
$link.Description = "FastPlay"
$link.Save()

# Apps & features entry.
Set-RegValue $uninstallKey "DisplayName" "FastPlay"
Set-RegValue $uninstallKey "DisplayIcon" $exe
Set-RegValue $uninstallKey "InstallLocation" $InstallDir
Set-RegValue $uninstallKey "Publisher" "FastPlay"
Set-RegValue $uninstallKey "UninstallString" "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$InstallDir\install-local.ps1`" -Uninstall -InstallDir `"$InstallDir`""

Update-ShellAssociations
Write-Host "Installed to $InstallDir"
Write-Host "Next: Settings > Apps > Default apps > FastPlay, then choose it for each video type."
