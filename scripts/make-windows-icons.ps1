<#
.SYNOPSIS
Draws Passa's Windows icons from the arc mark (branddesign.md §5–6).

.DESCRIPTION
Writes into platforms/windows/Passa.App/Assets/:

  Passa.ico                     app and window icon: Ember rounded square, Ink mark
  Tray-<state>-<theme>.ico      tray icons, no plate: state on, off or active;
                                theme light (for a light taskbar) or dark

These are placeholders drawn from the mark's geometry on the design canvas.
Replace them with the designer's final icons; the file names are what the
app loads. Each .ico holds PNG images at the sizes Windows asks for.

Runs in Windows PowerShell 5.1 (System.Drawing).
#>
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'platforms/windows/Passa.App/Assets'
New-Item -ItemType Directory -Force $out | Out-Null

$Ember = [System.Drawing.Color]::FromArgb(0xF2, 0x68, 0x3C)
$EmberLight = [System.Drawing.Color]::FromArgb(0xFF, 0x8A, 0x5C)
$Ink = [System.Drawing.Color]::FromArgb(0x1F, 0x1A, 0x24)
$Paper = [System.Drawing.Color]::FromArgb(0xFA, 0xF6, 0xF2)

# A quadratic curve (start, control, end) as the cubic GDI+ draws.
function Add-Arc($path, [double[]]$p0, [double[]]$p1, [double[]]$p2, [double]$scale) {
    $c1 = @(($p0[0] + 2 / 3 * ($p1[0] - $p0[0])), ($p0[1] + 2 / 3 * ($p1[1] - $p0[1])))
    $c2 = @(($p2[0] + 2 / 3 * ($p1[0] - $p2[0])), ($p2[1] + 2 / 3 * ($p1[1] - $p2[1])))
    $path.AddBezier(
        [float]($p0[0] * $scale), [float]($p0[1] * $scale),
        [float]($c1[0] * $scale), [float]($c1[1] * $scale),
        [float]($c2[0] * $scale), [float]($c2[1] * $scale),
        [float]($p2[0] * $scale), [float]($p2[1] * $scale))
}

function Fill-Circle($g, $color, [double]$cx, [double]$cy, [double]$r, [double]$scale) {
    $brush = New-Object System.Drawing.SolidBrush $color
    $g.FillEllipse($brush, [float](($cx - $r) * $scale), [float](($cy - $r) * $scale), [float](2 * $r * $scale), [float](2 * $r * $scale))
    $brush.Dispose()
}

# The app icon: Ember rounded square with the arc and dots in Ink.
function Draw-AppIcon([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $s = $size / 100.0
    $radius = 20 * $s
    $plate = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = 2 * $radius
    $plate.AddArc(0, 0, $d, $d, 180, 90)
    $plate.AddArc($size - $d, 0, $d, $d, 270, 90)
    $plate.AddArc($size - $d, $size - $d, $d, $d, 0, 90)
    $plate.AddArc(0, $size - $d, $d, $d, 90, 90)
    $plate.CloseFigure()
    $g.FillPath((New-Object System.Drawing.SolidBrush $Ember), $plate)
    # Thicker strokes when small, so the mark still reads at 16 px.
    $stroke = if ($size -le 24) { 10 } elseif ($size -le 48) { 8 } else { 6 }
    $dot = if ($size -le 24) { 10 } elseif ($size -le 48) { 8 } else { 6.5 }
    $arc = New-Object System.Drawing.Drawing2D.GraphicsPath
    Add-Arc $arc @(26, 70) @(50, 6) @(74, 70) $s
    $pen = New-Object System.Drawing.Pen $Ink, ([float]($stroke * $s))
    $pen.StartCap = 'Round'; $pen.EndCap = 'Round'
    $g.DrawPath($pen, $arc)
    Fill-Circle $g $Ink 26 70 $dot $s
    Fill-Circle $g $Ink 74 70 $dot $s
    Fill-Circle $g $Ink 50 38 ($dot + 4) $s
    $g.Dispose()
    return $bmp
}

# A tray icon: the bare mark. State on, off (dimmed, hollow file) or active (file further along).
function Draw-TrayIcon([int]$size, [string]$state, [string]$theme) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $s = $size / 100.0
    $line = if ($theme -eq 'light') { $Ink } else { $Paper }
    $accent = if ($theme -eq 'light') { $Ember } else { $EmberLight }
    if ($state -eq 'off') {
        $line = [System.Drawing.Color]::FromArgb(140, $line.R, $line.G, $line.B)
        $accent = $line
    }
    $stroke = if ($size -le 20) { 11 } else { 9 }
    $arc = New-Object System.Drawing.Drawing2D.GraphicsPath
    Add-Arc $arc @(14, 80) @(50, -12) @(86, 80) $s
    $pen = New-Object System.Drawing.Pen $line, ([float]($stroke * $s))
    $pen.StartCap = 'Round'; $pen.EndCap = 'Round'
    $g.DrawPath($pen, $arc)
    Fill-Circle $g $line 14 80 11 $s
    Fill-Circle $g $line 86 80 11 $s
    switch ($state) {
        'on' { Fill-Circle $g $accent 50 34 18 $s }
        'active' { Fill-Circle $g $accent 68 46 18 $s }
        'off' {
            # A hollow file: clear the middle, then draw a ring.
            $g.CompositingMode = 'SourceCopy'
            Fill-Circle $g ([System.Drawing.Color]::Transparent) 50 34 18 $s
            $g.CompositingMode = 'SourceOver'
            $ring = New-Object System.Drawing.Pen $line, ([float]($stroke * 0.85 * $s))
            $g.DrawEllipse($ring, [float](36 * $s), [float](20 * $s), [float](28 * $s), [float](28 * $s))
        }
    }
    $g.Dispose()
    return $bmp
}

# One icon image: PNG at 256 px, a 32-bit bitmap (DIB) below, which every
# Windows API reads.
function Encode-Image([System.Drawing.Bitmap]$img) {
    $ms = New-Object System.IO.MemoryStream
    if ($img.Width -ge 256) {
        $img.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
        return , $ms.ToArray()
    }
    $size = $img.Width
    $w = New-Object System.IO.BinaryWriter $ms
    # BITMAPINFOHEADER; the height counts the colour image and the mask.
    $w.Write([uint32]40); $w.Write([int32]$size); $w.Write([int32]($size * 2))
    $w.Write([uint16]1); $w.Write([uint16]32); $w.Write([uint32]0)
    $w.Write([uint32]0); $w.Write([int32]0); $w.Write([int32]0); $w.Write([uint32]0); $w.Write([uint32]0)
    # Colour rows, bottom-up, BGRA.
    for ($y = $size - 1; $y -ge 0; $y--) {
        for ($x = 0; $x -lt $size; $x++) {
            $c = $img.GetPixel($x, $y)
            $w.Write([byte]$c.B); $w.Write([byte]$c.G); $w.Write([byte]$c.R); $w.Write([byte]$c.A)
        }
    }
    # AND mask, all zero (the alpha channel decides); rows padded to 4 bytes.
    $maskRow = [int]([Math]::Ceiling($size / 32.0) * 4)
    $w.Write((New-Object byte[] ($maskRow * $size)))
    $w.Flush()
    return , $ms.ToArray()
}

function Save-Ico([string]$file, [System.Drawing.Bitmap[]]$images) {
    $pngs = foreach ($img in $images) { , (Encode-Image $img) }
    $ms = New-Object System.IO.MemoryStream
    $w = New-Object System.IO.BinaryWriter $ms
    $w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$images.Count)
    $offset = 6 + 16 * $images.Count
    for ($i = 0; $i -lt $images.Count; $i++) {
        $size = $images[$i].Width
        $w.Write([byte]($(if ($size -ge 256) { 0 } else { $size })))
        $w.Write([byte]($(if ($size -ge 256) { 0 } else { $size })))
        $w.Write([byte]0); $w.Write([byte]0)
        $w.Write([uint16]1); $w.Write([uint16]32)
        $w.Write([uint32]$pngs[$i].Length); $w.Write([uint32]$offset)
        $offset += $pngs[$i].Length
    }
    foreach ($png in $pngs) { $w.Write($png) }
    $w.Flush()
    [System.IO.File]::WriteAllBytes($file, $ms.ToArray())
}

function Save-Png([System.Drawing.Bitmap]$img, [string]$name) {
    $img.Save((Join-Path $out $name), [System.Drawing.Imaging.ImageFormat]::Png)
}

# A wide tile: the app icon centered on Ember.
function Draw-Wide([int]$w, [int]$h) {
    $bmp = New-Object System.Drawing.Bitmap $w, $h, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear($Ember)
    $icon = Draw-AppIcon ([int]($h * 0.6))
    $g.DrawImage($icon, [int](($w - $icon.Width) / 2), [int](($h - $icon.Height) / 2))
    $g.Dispose()
    return $bmp
}

Save-Ico (Join-Path $out 'Passa.ico') (16, 20, 24, 32, 40, 48, 64, 256 | ForEach-Object { Draw-AppIcon $_ })

# MSIX package images (Package.appxmanifest). The taskbar and Start use the
# targetsize images; Passa keeps its Ember plate there too (branddesign.md §6).
Save-Png (Draw-AppIcon 44) 'Square44x44Logo.scale-100.png'
Save-Png (Draw-AppIcon 88) 'Square44x44Logo.scale-200.png'
foreach ($size in 16, 24, 32, 48, 256) {
    Save-Png (Draw-AppIcon $size) "Square44x44Logo.targetsize-$size.png"
    Save-Png (Draw-AppIcon $size) "Square44x44Logo.targetsize-$($size)_altform-unplated.png"
}
Save-Png (Draw-AppIcon 150) 'Square150x150Logo.scale-100.png'
Save-Png (Draw-AppIcon 300) 'Square150x150Logo.scale-200.png'
Save-Png (Draw-Wide 310 150) 'Wide310x150Logo.scale-100.png'
Save-Png (Draw-Wide 620 300) 'Wide310x150Logo.scale-200.png'
Save-Png (Draw-AppIcon 50) 'StoreLogo.scale-100.png'
Save-Png (Draw-AppIcon 100) 'StoreLogo.scale-200.png'
foreach ($state in 'on', 'off', 'active') {
    foreach ($theme in 'light', 'dark') {
        Save-Ico (Join-Path $out "Tray-$state-$theme.ico") (16, 20, 24, 32 | ForEach-Object { Draw-TrayIcon $_ $state $theme })
    }
}
Get-ChildItem $out -Filter *.ico | ForEach-Object { "$($_.Name) $($_.Length) bytes" }
