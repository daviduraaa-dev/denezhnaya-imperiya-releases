# Клетки окна «Бизнес»: правая часть каждой карточки из assets/ui/cards уменьшается до 360×195.
# Запускать после tools/ui/cards.cjs: pwsh tools/ui/thumbs.ps1
Add-Type -AssemblyName System.Drawing
$cards = Resolve-Path "$PSScriptRoot/../../assets/ui/cards"
$small = New-Item -ItemType Directory -Force "$cards/small"
foreach ($file in Get-ChildItem $cards -Filter *.png -File) {
    $card = [System.Drawing.Image]::FromFile($file.FullName)
    $cell = [System.Drawing.Bitmap]::new(360, 195, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $draw = [System.Drawing.Graphics]::FromImage($cell)
    $draw.InterpolationMode = 'HighQualityBicubic'
    $draw.PixelOffsetMode = 'HighQuality'
    $to = [System.Drawing.Rectangle]::new(0, 0, 360, 195)
    $from = [System.Drawing.Rectangle]::new(480, 0, 720, 390)
    $draw.DrawImage($card, $to, $from, 'Pixel')
    $cell.Save("$small/$($file.Name)", [System.Drawing.Imaging.ImageFormat]::Png)
    $draw.Dispose(); $cell.Dispose(); $card.Dispose()
}
