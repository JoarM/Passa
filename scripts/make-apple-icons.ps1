<#
.SYNOPSIS
Draws Passa's placeholder macOS app icon from the arc mark (branddesign.md §5–6).

.DESCRIPTION
Writes platforms/apple/macOS/Resources/Assets.xcassets/AppIcon.appiconset/:
the PNG sizes macOS asks for and their Contents.json. The icon follows
Apple's grid: an Ember rounded square of 824 px on a 1024 px canvas, with
the mark in Ink, the same as the Windows icon (make-windows-icons.ps1).

These are placeholders until the designer's icon (made with Icon Composer,
branddesign.md §6) replaces them.

Runs in Windows PowerShell 5.1 (System.Drawing).
#>
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'platforms/apple/macOS/Resources/Assets.xcassets/AppIcon.appiconset'
New-Item -ItemType Directory -Force $out | Out-Null

$Ember = [System.Drawing.Color]::FromArgb(0xF2, 0x68, 0x3C)
$Ink = [System.Drawing.Color]::FromArgb(0x1F, 0x1A, 0x24)

# A quadratic curve (start, control, end) as the cubic GDI+ draws.
function Add-Arc($path, [double[]]$p0, [double[]]$p1, [double[]]$p2, [double]$scale, [double]$offset) {
    $c1 = @(($p0[0] + 2 / 3 * ($p1[0] - $p0[0])), ($p0[1] + 2 / 3 * ($p1[1] - $p0[1])))
    $c2 = @(($p2[0] + 2 / 3 * ($p1[0] - $p2[0])), ($p2[1] + 2 / 3 * ($p1[1] - $p2[1])))
    $path.AddBezier(
        [float]($offset + $p0[0] * $scale), [float]($offset + $p0[1] * $scale),
        [float]($offset + $c1[0] * $scale), [float]($offset + $c1[1] * $scale),
        [float]($offset + $c2[0] * $scale), [float]($offset + $c2[1] * $scale),
        [float]($offset + $p2[0] * $scale), [float]($offset + $p2[1] * $scale))
}

function Fill-Circle($g, $color, [double]$cx, [double]$cy, [double]$r, [double]$scale, [double]$offset) {
    $brush = New-Object System.Drawing.SolidBrush $color
    $g.FillEllipse($brush, [float]($offset + ($cx - $r) * $scale), [float]($offset + ($cy - $r) * $scale),
        [float](2 * $r * $scale), [float](2 * $r * $scale))
    $brush.Dispose()
}

function Draw-MacIcon([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.Clear([System.Drawing.Color]::Transparent)
    $k = $size / 1024.0
    # The plate: 824 px with a 185 px corner radius, centered.
    $offset = 100 * $k
    $plateSize = 824 * $k
    $d = 2 * 185 * $k
    $plate = New-Object System.Drawing.Drawing2D.GraphicsPath
    $plate.AddArc($offset, $offset, $d, $d, 180, 90)
    $plate.AddArc($offset + $plateSize - $d, $offset, $d, $d, 270, 90)
    $plate.AddArc($offset + $plateSize - $d, $offset + $plateSize - $d, $d, $d, 0, 90)
    $plate.AddArc($offset, $offset + $plateSize - $d, $d, $d, 90, 90)
    $plate.CloseFigure()
    $g.FillPath((New-Object System.Drawing.SolidBrush $Ember), $plate)
    # The mark on the plate's 100-unit grid, thicker when small.
    $s = $plateSize / 100.0
    $stroke = if ($size -le 32) { 10 } elseif ($size -le 64) { 8 } else { 6 }
    $dot = if ($size -le 32) { 10 } elseif ($size -le 64) { 8 } else { 6.5 }
    $arc = New-Object System.Drawing.Drawing2D.GraphicsPath
    Add-Arc $arc @(26, 70) @(50, 6) @(74, 70) $s $offset
    $pen = New-Object System.Drawing.Pen $Ink, ([float]($stroke * $s))
    $pen.StartCap = 'Round'; $pen.EndCap = 'Round'
    $g.DrawPath($pen, $arc)
    Fill-Circle $g $Ink 26 70 $dot $s $offset
    Fill-Circle $g $Ink 74 70 $dot $s $offset
    Fill-Circle $g $Ink 50 38 ($dot + 4) $s $offset
    $g.Dispose()
    return $bmp
}

# macOS icon slots: point size and scale.
$slots = @(
    @(16, 1), @(16, 2), @(32, 1), @(32, 2), @(128, 1), @(128, 2), @(256, 1), @(256, 2), @(512, 1), @(512, 2)
)
$images = @()
foreach ($slot in $slots) {
    $points = $slot[0]; $scale = $slot[1]
    $pixels = $points * $scale
    $name = "icon-$($points)@$($scale)x.png"
    (Draw-MacIcon $pixels).Save((Join-Path $out $name), [System.Drawing.Imaging.ImageFormat]::Png)
    $images += "    { `"filename`" : `"$name`", `"idiom`" : `"mac`", `"scale`" : `"$($scale)x`", `"size`" : `"$($points)x$($points)`" }"
}
$json = "{`n  `"images`" : [`n" + ($images -join ",`n") + "`n  ],`n  `"info`" : { `"author`" : `"xcode`", `"version`" : 1 }`n}`n"
[System.IO.File]::WriteAllText((Join-Path $out 'Contents.json'), $json, (New-Object System.Text.UTF8Encoding $false))
Get-ChildItem $out | ForEach-Object { "$($_.Name) $($_.Length) bytes" }
