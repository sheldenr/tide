$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $MyInvocation.MyCommand.Path
Write-Host "Installing Tide (Windows)..."

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host "Rust/Cargo not found. Please install Rust from https://rustup.rs and re-run this script." -ForegroundColor Yellow
    exit 1
}

cargo install --path $RootDir --locked --force

$BinPath = Join-Path $env:USERPROFILE ".cargo\bin\tide.exe"
Write-Host "Installed binary to $BinPath"

# Create Start Menu shortcut if binary exists
if (Test-Path $BinPath) {
    $StartMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
    $ShortcutPath = Join-Path $StartMenu "Tide.lnk"
    $Shell = New-Object -ComObject WScript.Shell
    $Shortcut = $Shell.CreateShortcut($ShortcutPath)
    $Shortcut.TargetPath = $BinPath
    $Shortcut.Description = "Local Strudel live-coding REPL"
    $Shortcut.Save()
    Write-Host "Created Start Menu shortcut: $ShortcutPath"
}

Write-Host ""
Write-Host "Checking runtime dependencies:"
if (Get-Command node -ErrorAction SilentlyContinue) {
    Write-Host "  [ok] Node.js ($(node -v))"
} else {
    Write-Host "  [missing] Node.js - install via: winget install OpenJS.NodeJS.LTS" -ForegroundColor Yellow
}

if ((Get-Command ffplay -ErrorAction SilentlyContinue) -or (Get-Command play -ErrorAction SilentlyContinue)) {
    Write-Host "  [ok] Audio sink available"
} else {
    Write-Host "  [missing] Audio sink (ffplay/sox) - install via: winget install Gyan.FFmpeg" -ForegroundColor Yellow
}

Write-Host ""
Write-Host "Done! Run 'tide' from a terminal or launch Tide from the Start Menu."
