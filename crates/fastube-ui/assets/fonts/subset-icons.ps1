# Rebuilds the icon font the app embeds, keeping only the icons listed in
# icons.txt next to it.
#
# Source: the official Lucide icon font from the lucide-static npm package
# (ISC licence, see LICENSE-lucide.txt). The full font is about 1 MB for
# 2500 icons; the subset is a few tens of KB.
#
# Needs PowerShell 7 and uvx (https://docs.astral.sh/uv/). fontTools runs
# from the uv cache, so nothing is installed into a Python environment.
# The first run downloads fontTools and the font files.
#
#   pwsh crates/fastube-ui/assets/fonts/subset-icons.ps1
#   pwsh crates/fastube-ui/assets/fonts/subset-icons.ps1 -Version 1.97.0
#
# To add an icon: put its Lucide name in icons.txt, then run this script.
# To upgrade fontTools, change the default of -FontTools and rebuild.

param(
    [string]$Version = '1.96.0',
    [string]$FontTools = '4.69.1'
)

$ErrorActionPreference = 'Stop'

$assets = $PSScriptRoot
$work = Join-Path ([IO.Path]::GetTempPath()) "fastube-lucide-$Version"
New-Item -ItemType Directory -Force $work | Out-Null

$base = "https://unpkg.com/lucide-static@$Version"
foreach ($file in 'font/lucide.ttf', 'font/codepoints.json') {
    Invoke-WebRequest "$base/$file" -OutFile (Join-Path $work (Split-Path $file -Leaf))
}
Invoke-WebRequest "$base/LICENSE" -OutFile (Join-Path $assets 'LICENSE-lucide.txt')

$codepoints = Get-Content (Join-Path $work 'codepoints.json') -Raw | ConvertFrom-Json -AsHashtable
$names = Get-Content (Join-Path $assets 'icons.txt') |
    ForEach-Object { $_.Trim() } |
    Where-Object { $_ -and -not $_.StartsWith('#') }

$unknown = $names | Where-Object { -not $codepoints.ContainsKey($_) }
if ($unknown) {
    throw "Not in lucide-static ${Version}: $($unknown -join ', ')"
}

$full = Join-Path $work 'lucide.ttf'
$plain = Join-Path $work 'lucide-nolayout.ttf'
$out = Join-Path $assets 'lucide-subset.ttf'

# fontTools cannot decompile the ligature lookups of the full font, and an
# icon font needs no OpenType layout: remove those tables without parsing
# them, then keep only the wanted glyphs.
$strip = @'
import sys
from fontTools.ttLib import TTFont
font = TTFont(sys.argv[1], lazy=True, recalcBBoxes=False, recalcTimestamp=False)
for tag in ("GSUB", "GPOS", "GDEF"):
    if tag in font:
        del font[tag]
font.save(sys.argv[2])
'@

uvx --from "fonttools==$FontTools" python -c $strip $full $plain
if ($LASTEXITCODE -ne 0) {
    throw "Removing the layout tables failed with exit code $LASTEXITCODE"
}

$unicodes = ($names | ForEach-Object { 'U+{0:X4}' -f $codepoints[$_] }) -join ','
uvx --from "fonttools==$FontTools" pyftsubset $plain "--unicodes=$unicodes" "--output-file=$out"
if ($LASTEXITCODE -ne 0) {
    throw "pyftsubset failed with exit code $LASTEXITCODE"
}

"{0} icons, {1:N0} bytes -> {2}" -f $names.Count, (Get-Item $out).Length, $out
