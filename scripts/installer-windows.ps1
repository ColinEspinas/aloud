# Makes the installer people download on Windows:
# dist/Aloud-windows-x64-setup.exe, from the folder scripts/package-windows.ps1
# gathers, with cargo-packager (cargo install cargo-packager --locked) and the
# NSIS it fetches.
#
# The installer puts Aloud in the user's own programs folder
# (%LOCALAPPDATA%\Programs\Aloud), with no administrator rights, and adds it to
# the Start menu and to the programs Windows can remove. What goes in is said
# in [package.metadata.packager] of crates/app/Cargo.toml;
# packaging/installer.nsi is the installer itself.
#
#   scripts/installer-windows.ps1
$ErrorActionPreference = "Stop"

$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $root
if (-not (Test-Path "dist/Aloud/aloud.exe")) { throw "missing dist/Aloud: gather it first, with scripts/package-windows.ps1" }
if (-not (Test-Path "dist/Aloud/natural")) { throw "missing dist/Aloud/natural, which every installer has: build it first, with scripts/build-natural.cmd, then gather dist/Aloud again" }
Get-ChildItem dist -Filter "*-setup.exe" -ErrorAction SilentlyContinue | Remove-Item
# It fetches NSIS from GitHub, which doesn't always answer: three tries.
foreach ($wait in 20, 60, 0) {
    cargo packager --packages aloud
    if ($LASTEXITCODE -eq 0) { break }
    if ($wait -eq 0) { throw "cargo-packager failed" }
    "cargo-packager failed: again in ${wait} seconds"
    Start-Sleep -Seconds $wait
}

$made = Get-ChildItem dist -Filter "*_x64-setup.exe" | Select-Object -First 1
if (-not $made) { throw "cargo-packager made no installer" }
$installer = "dist/Aloud-windows-x64-setup.exe"
Move-Item -Force $made.FullName $installer
"made {0} ({1:N0} MB)" -f $installer, ((Get-Item $installer).Length / 1MB)
