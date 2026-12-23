# Regenerate the PNG and multi-resolution ICO from the straight-line SVG mark.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$assets = Join-Path $PSScriptRoot '../assets'
[xml]$source = Get-Content -Raw (Join-Path $assets 'logo.svg')
function New-BaconBitmap([int]$Size) {
    $bmp = [Drawing.Bitmap]::new($Size, $Size)
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.PixelOffsetMode = 'HighQuality'
    $g.ScaleTransform($Size / 64, $Size / 64)
    $p = [Drawing.Drawing2D.GraphicsPath]::new()
    $p.AddArc(0,0,30,30,180,90)
    $p.AddArc(34,0,30,30,270,90)
    $p.AddArc(34,34,30,30,0,90)
    $p.AddArc(0,34,30,30,90,90)
    $p.CloseFigure()
    $brush = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($source.svg.rect.fill))
    $g.FillPath($brush, $p)
    $brush.Dispose()
    $p.Dispose()
    foreach ($line in $source.svg.g.path) {
        $pen = [Drawing.Pen]::new([Drawing.ColorTranslator]::FromHtml($line.stroke), [float]$source.svg.g.'stroke-width')
        $pen.StartCap = $pen.EndCap = 'Round'
        $pen.LineJoin = 'Round'
        [Drawing.PointF[]]$points = foreach ($match in [regex]::Matches($line.d,'[ML](\d+) (\d+)')) {
            [Drawing.PointF]::new([float]$match.Groups[1].Value, [float]$match.Groups[2].Value)
        }
        $g.DrawLines($pen, $points)
        $pen.Dispose()
    }
    $g.Dispose()
    $bmp
}
$sizes = 16,20,24,32,40,48,64,96,128,256
$writer = [IO.BinaryWriter]::new([IO.File]::Create((Join-Path $assets 'BaconTask.ico')))
$images = [IO.MemoryStream]::new()
try {
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$sizes.Length)
    foreach ($size in $sizes) {
        $bmp = New-BaconBitmap $size
        $start = $images.Position
        $bmp.Save($images, [Drawing.Imaging.ImageFormat]::Png)
        $bmp.Dispose()
        $writer.Write([byte]($size % 256))
        $writer.Write([byte]($size % 256))
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]($images.Position - $start))
        $writer.Write([uint32](6 + $sizes.Length * 16 + $start))
    }
    $writer.Write($images.ToArray())
} finally {
    $writer.Dispose()
    $images.Dispose()
}
$large = New-BaconBitmap 512
$large.Save((Join-Path $assets 'logo.png'), [Drawing.Imaging.ImageFormat]::Png)
$large.Dispose()
