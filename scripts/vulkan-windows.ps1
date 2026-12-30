# Puts the Vulkan SDK that scripts/build-natural.cmd needs into a folder, and
# nothing anywhere else: the system is left as it is. Only the one named here is
# taken, by its SHA-256. Set VULKAN_SDK to that folder afterwards.
#
#   scripts/vulkan-windows.ps1 -To <folder>
param([Parameter(Mandatory)][string]$To)

$ErrorActionPreference = "Stop"
# The bar of what is downloaded makes it many times slower.
$ProgressPreference = "SilentlyContinue"

$version = "1.4.370.0"
$digest = "05b984f7279c82b5e4cee9db326ade1f759230fa07a37f5f1f486f158f3a4102"
$To = [IO.Path]::GetFullPath($To)
if (Test-Path (Join-Path $To "Bin/glslc.exe")) { "it is in ${To} already"; return }

$kit = Join-Path ([IO.Path]::GetTempPath()) "vulkansdk-${version}.exe"
if (-not (Test-Path $kit) -or (Get-FileHash $kit).Hash -ne $digest) {
    Invoke-WebRequest -UseBasicParsing "https://sdk.lunarg.com/sdk/download/${version}/windows/vulkansdk-windows-X64-${version}.exe" -OutFile $kit
}
if ((Get-FileHash $kit).Hash -ne $digest) { throw "what was downloaded isn't the Vulkan SDK ${version}" }
$done = Start-Process $kit -ArgumentList "--root", "`"$To`"", "--accept-licenses", "--default-answer", "--confirm-command", "install", "copy_only=1" -PassThru -Wait -NoNewWindow
if ($done.ExitCode -ne 0 -or -not (Test-Path (Join-Path $To "Bin/glslc.exe"))) { throw "the Vulkan SDK couldn't be put in ${To}" }
Remove-Item $kit
"the Vulkan SDK ${version} is in ${To}"
