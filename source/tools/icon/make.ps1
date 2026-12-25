# Рисует значок игры: золотая монета с короной. Пишет crates/game/icon.ico (16–256 точек).
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'

function New-IconPng([int]$size) {
    $bitmap = [Drawing.Bitmap]::new($size, $size)
    $g = [Drawing.Graphics]::FromImage($bitmap)
    $g.SmoothingMode = 'AntiAlias'
    $g.PixelOffsetMode = 'HighQuality'
    $g.ScaleTransform($size / 256, $size / 256)
    $brush = { param($hex) [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($hex)) }

    # тёмно-синяя плитка с золотой каймой, как у окон игры
    foreach ($tile in @(@(4, 56, '#E8B85A'), @(14, 46, '#13233F'))) {
        $inset, $r, $color = $tile
        $side = 256 - 2 * $inset
        $path = [Drawing.Drawing2D.GraphicsPath]::new()
        $path.AddArc($inset, $inset, $r * 2, $r * 2, 180, 90)
        $path.AddArc($inset + $side - $r * 2, $inset, $r * 2, $r * 2, 270, 90)
        $path.AddArc($inset + $side - $r * 2, $inset + $side - $r * 2, $r * 2, $r * 2, 0, 90)
        $path.AddArc($inset, $inset + $side - $r * 2, $r * 2, $r * 2, 90, 90)
        $path.CloseFigure()
        $g.FillPath((& $brush $color), $path)
    }

    # монета
    $g.FillEllipse((& $brush '#B9812A'), 58, 96, 140, 140)
    $g.FillEllipse((& $brush '#FFD257'), 58, 90, 140, 140)
    $g.FillEllipse((& $brush '#E8A93A'), 74, 106, 108, 108)
    $center = [Drawing.StringFormat]::new()
    $center.Alignment = 'Center'
    $center.LineAlignment = 'Center'
    $font = [Drawing.Font]::new('Arial', 88, [Drawing.FontStyle]::Bold, [Drawing.GraphicsUnit]::Pixel)
    $g.DrawString('$', $font, (& $brush '#FFF6DC'), [Drawing.RectangleF]::new(58, 94, 140, 140), $center)

    # корона
    [Drawing.PointF[]]$crown = @(@(70, 96), @(58, 36), @(96, 62), @(128, 24), @(160, 62), @(198, 36), @(186, 96)) |
        ForEach-Object { [Drawing.PointF]::new($_[0], $_[1]) }
    $g.FillPolygon((& $brush '#FFE08A'), $crown)
    $g.FillRectangle((& $brush '#E2574C'), 72, 82, 112, 14)

    $stream = [IO.MemoryStream]::new()
    $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bitmap.Dispose()
    , $stream.ToArray()
}

$sizes = 16, 24, 32, 48, 64, 128, 256
$images = $sizes | ForEach-Object { , (New-IconPng $_) }
$out = [IO.MemoryStream]::new()
$w = [IO.BinaryWriter]::new($out)
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $side = [byte]($sizes[$i] % 256)
    $w.Write($side); $w.Write($side); $w.Write([uint16]0)
    $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$images[$i].Length); $w.Write([uint32]$offset)
    $offset += $images[$i].Length
}
foreach ($image in $images) { $w.Write([byte[]]$image) }
[IO.File]::WriteAllBytes("$PSScriptRoot/../../crates/game/icon.ico", $out.ToArray())
if ($args[0]) { [IO.File]::WriteAllBytes($args[0], $images[-1]) }
