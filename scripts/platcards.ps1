# Discover's platform cards' backgrounds, drawn once: the platform's colours running across (as the gradient
# was), soft light up top, shade under the words, the corners rounded and see-through outside them. The
# software renderer draws a gradient square-cornered; a picture keeps its corners. (340 x 112, corners 18:
# the app stretches the middle and keeps the corners, a nine-slice.)
param([string]$Out)
Add-Type -AssemblyName System.Drawing
$W = 340; $H = 112; $R = 18

function Get-Rgb([string]$hex, [int]$a = 255) {
    [System.Drawing.Color]::FromArgb($a, [Convert]::ToInt32($hex.Substring(1, 2), 16), [Convert]::ToInt32($hex.Substring(3, 2), 16), [Convert]::ToInt32($hex.Substring(5, 2), 16))
}

function New-CardPicture([string]$name, [string[]]$colours, [single[]]$stops, [single]$angle) {
    $bmp = New-Object System.Drawing.Bitmap $W, $H, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)
    # the card's shape
    $d = $R * 2
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddArc(0, 0, $d, $d, 180, 90)
    $path.AddArc($W - $d, 0, $d, $d, 270, 90)
    $path.AddArc($W - $d, $H - $d, $d, $d, 0, 90)
    $path.AddArc(0, $H - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    # (the brushes a little larger than the card: a gradient's own edge wraps round to its other colour)
    $box = New-Object System.Drawing.RectangleF -2, -2, ($W + 4), ($H + 4)
    # its colours, across it
    $base = New-Object System.Drawing.Drawing2D.LinearGradientBrush $box, ([System.Drawing.Color]::Black), ([System.Drawing.Color]::White), $angle
    $blend = New-Object System.Drawing.Drawing2D.ColorBlend $colours.Length
    $blend.Colors = [System.Drawing.Color[]]($colours | ForEach-Object { Get-Rgb $_ })
    $blend.Positions = $stops
    $base.InterpolationColors = $blend
    $g.FillPath($base, $path)
    # soft light up top, to the right
    $circle = New-Object System.Drawing.Drawing2D.GraphicsPath
    $circle.AddEllipse(($W - 120), -70, 200, 200)
    $light = New-Object System.Drawing.Drawing2D.PathGradientBrush $circle
    $lb = New-Object System.Drawing.Drawing2D.ColorBlend 3
    $lb.Colors = [System.Drawing.Color[]]@((Get-Rgb "#ffffff" 0), (Get-Rgb "#ffffff" 0), (Get-Rgb "#ffffff" 0x55))
    $lb.Positions = [single[]]@(0, 0.3, 1)
    $light.InterpolationColors = $lb
    $g.FillPath($light, $path)
    # shade under the words
    $shade = New-Object System.Drawing.Drawing2D.LinearGradientBrush $box, ([System.Drawing.Color]::Black), ([System.Drawing.Color]::Black), 90
    $sb = New-Object System.Drawing.Drawing2D.ColorBlend 3
    $sb.Colors = [System.Drawing.Color[]]@((Get-Rgb "#000000" 0), (Get-Rgb "#000000" 0), (Get-Rgb "#000000" 0x70))
    $sb.Positions = [single[]]@(0, 0.35, 1)
    $shade.InterpolationColors = $sb
    $g.FillPath($shade, $path)
    $g.Dispose()
    $file = Join-Path $Out "plat-$name.png"
    $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    "{0}: {1} bytes" -f $file, (Get-Item $file).Length
}

# (45: towards the bottom right, as the cards' 135deg was; Everything's a little flatter, as its 115deg)
New-CardPicture "everything" @("#ff5500", "#ff1f45", "#a238ff", "#1db954") ([single[]]@(0, 0.28, 0.62, 1)) 25
New-CardPicture "soundcloud" @("#ff5a0a", "#8f1d00") ([single[]]@(0, 1)) 45
New-CardPicture "spotify" @("#1db954", "#06301a") ([single[]]@(0, 1)) 45
New-CardPicture "youtube" @("#ff1f45", "#4a0012") ([single[]]@(0, 1)) 45
New-CardPicture "deezer" @("#a238ff", "#1d0b52") ([single[]]@(0, 1)) 45
