# Gathers what the application needs to run on Windows into one folder: the
# program, and the libraries of the speech engine it loads. The speech models
# are not in it: the application downloads them when it is first opened.
#
# The program that makes the voices of a graphics card goes with them when it
# was built, with scripts/build-natural.cmd: without it they are not offered.
#
#   scripts/package-windows.ps1 [-From target/release] [-To dist/Aloud] [-Natural dist/natural]
param(
    [string]$From = "target/release",
    [string]$To = "dist/Aloud",
    [string]$Natural = "dist/natural"
)

$ErrorActionPreference = "Stop"

# Anything missing here is a broken package, so each one must be found.
$files = @("aloud.exe", "sherpa-onnx-c-api.dll", "onnxruntime.dll", "onnxruntime_providers_shared.dll")
foreach ($file in $files) {
    if (-not (Test-Path (Join-Path $From $file))) { throw "missing ${file} in ${From}: build first, with cargo build --release" }
}
$version = (Select-String -Path "Cargo.toml" -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (-not $version) { throw "no version in Cargo.toml" }

if (Test-Path $To) { Remove-Item -Recurse -Force $To }
New-Item -ItemType Directory -Force $To | Out-Null
foreach ($file in $files) { Copy-Item (Join-Path $From $file) $To }
foreach ($file in "LICENSE", "NOTICE") { Copy-Item $file $To }
Copy-Item "licenses/Apache-2.0.txt" (Join-Path $To "LICENSE-Apache-2.0.txt")
if (Test-Path (Join-Path $Natural "tts-server.exe")) {
    Copy-Item -Recurse $Natural (Join-Path $To "natural")
} else {
    "without the voices of a graphics card: ${Natural} isn't built"
}
& (Join-Path $PSScriptRoot "name-windows-program.ps1") -Program (Join-Path $To "aloud.exe") -Name "Aloud" -Version $version -Icon "assets/icon.ico"

$size = (Get-ChildItem -Recurse $To | Measure-Object -Property Length -Sum).Sum
"packaged {0} ({1:N0} MB)" -f $To, ($size / 1MB)
