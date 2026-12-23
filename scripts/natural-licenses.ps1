# The licenses of what the program that makes the voices of a graphics card is
# made with, taken from its sources, whole: each asks to go with its copies.
#
#   scripts/natural-licenses.ps1 -Source <the sources of qwentts.cpp> -To <file>
param([Parameter(Mandatory)][string]$Source, [Parameter(Mandatory)][string]$To)

$ErrorActionPreference = "Stop"

function Read-Text($file) { [IO.File]::ReadAllText((Join-Path $Source $file)).Replace("`r`n", "`n") }

# yyjson has its own in the first comment of its header.
$yyjson = [regex]::Match((Read-Text "vendor/yyjson/yyjson.h"), "(?s)Copyright \(c\).*?OTHER DEALINGS IN THE\s+SOFTWARE\.").Value
$licenses = [ordered]@{
    "qwentts.cpp" = Read-Text "LICENSE"
    "ggml"        = Read-Text "ggml/LICENSE"
    "cpp-httplib" = Read-Text "vendor/cpp-httplib/LICENSE"
    "yyjson"      = $yyjson -replace "(?m)^ ", ""
}
$text = foreach ($name in $licenses.Keys) {
    $license = $licenses[$name].Trim()
    if ($license -notmatch "Copyright \(c\)" -or $license -notmatch "WITHOUT WARRANTY OF ANY KIND") { throw "no license found for ${name}" }
    "$name`n$("-" * $name.Length)`n$license`n"
}
[IO.File]::WriteAllText($To, ($text -join "`n"))
