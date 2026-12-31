# Generates the WSM application icon (assets/icon/wsm.ico + wsm-256.png).
# The mark is drawn from vectors to match the logo highlighted in the original
# screenshot: a dark teal rounded tile, a two-tone neon X (cyan diagonal,
# magenta diagonal) and a bright white flare at the crossing.
param(
    [string]$OutDir = (Join-Path (Split-Path -Parent $PSScriptRoot) "assets\icon"),
    [string]$PreviewPath = ""
)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

$sizes = @(16, 20, 24, 32, 40, 48, 64, 128, 256)

function Color([int]$r, [int]$g, [int]$b, [int]$a = 255) {
    return [System.Drawing.Color]::FromArgb($a, $r, $g, $b)
}

function RoundRect([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = [single](2.0 * $r)
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function New-IconBitmap([int]$px) {
    $ss = if ($px -le 24) { 10 } else { 4 }
    $S = [single]($px * $ss)
    $bmp = [System.Drawing.Bitmap]::new($px, $px, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $big = [System.Drawing.Bitmap]::new([int]$S, [int]$S, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($big)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    $small = $px -le 24
    $m = $S * 0.018
    $tw = $S - 2.0 * $m
    $rad = $tw * 0.145
    $cx = $S * 0.5
    $cy = $S * 0.5

    # 1. Deep teal tile, nearly edge-to-edge. A radial teal bloom sits behind
    #    the X, fading to near-black toward the corners.
    $tile = RoundRect $m $m $tw $tw $rad
    $g.SetClip($tile)
    $base = New-Object System.Drawing.SolidBrush((Color 1 21 29))
    $g.FillPath($base, $tile)
    $base.Dispose()
    $bg = New-Object System.Drawing.Drawing2D.GraphicsPath
    $bg.AddEllipse([single]0, [single]0, $S, $S)
    $bgBrush = New-Object System.Drawing.Drawing2D.PathGradientBrush($bg)
    $bgBrush.CenterColor = Color 7 78 84
    $bgBrush.SurroundColors = @((Color 1 21 29))
    $g.FillPath($bgBrush, $bg)
    $bgBrush.Dispose(); $bg.Dispose()

    $inner = New-Object System.Drawing.Drawing2D.GraphicsPath
    $ir = $S * 0.42
    $inner.AddEllipse([single]($cx - $ir), [single]($cy - $ir), [single](2 * $ir), [single](2 * $ir))
    $innerBrush = New-Object System.Drawing.Drawing2D.PathGradientBrush($inner)
    $innerBrush.CenterColor = Color 18 134 138 185
    $innerBrush.SurroundColors = @((Color 0 52 58 0))
    $g.FillPath($innerBrush, $inner)
    $innerBrush.Dispose(); $inner.Dispose()

    # 2. Two-tone neon X. The top-left -> bottom-right diagonal is cyan, the
    #    bottom-left -> top-right diagonal is magenta. Each has its own soft
    #    glow and a brighter inner tube highlight.
    $span = 0.30
    $stroke = if ($px -le 16) { 0.155 } elseif ($small) { 0.135 } else { 0.118 }
    $xw = $S * $stroke
    $p1a = [System.Drawing.PointF]::new(($S * $span), ($S * $span))
    $p1b = [System.Drawing.PointF]::new(($S * (1.0 - $span)), ($S * (1.0 - $span)))
    $p2a = [System.Drawing.PointF]::new(($S * (1.0 - $span)), ($S * $span))
    $p2b = [System.Drawing.PointF]::new(($S * $span), ($S * (1.0 - $span)))

    $glows = @(
        @{ Add = 0.060; A = 20 },
        @{ Add = 0.032; A = 36 },
        @{ Add = 0.012; A = 58 }
    )
    foreach ($pass in $glows) {
        $w = [single]($xw + $S * $pass.Add)
        $pc = [System.Drawing.Pen]::new((Color 36 236 240 ([int]$pass.A)), $w)
        $pm = [System.Drawing.Pen]::new((Color 240 96 212 ([int]$pass.A)), $w)
        foreach ($pen in @($pc, $pm)) {
            $pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
            $pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
        }
        $g.DrawLine($pc, $p1a, $p1b)
        $g.DrawLine($pm, $p2a, $p2b)
        $pc.Dispose(); $pm.Dispose()
    }

    # Main tubes: solid neon colors with round caps (a gradient pen would tint
    # the round caps with the opposite end's color).
    $penC = [System.Drawing.Pen]::new((Color 36 238 243), [single]$xw)
    $penC.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $penC.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $g.DrawLine($penC, $p1a, $p1b)
    $penC.Dispose()

    $penM = [System.Drawing.Pen]::new((Color 244 98 212), [single]$xw)
    $penM.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $penM.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $g.DrawLine($penM, $p2a, $p2b)
    $penM.Dispose()

    # 3. White-hot flare where the two arms cross.
    $flare = New-Object System.Drawing.Drawing2D.GraphicsPath
    $fr = $S * 0.25
    $flare.AddEllipse([single]($cx - $fr), [single]($cy - $fr), [single](2 * $fr), [single](2 * $fr))
    $fb = New-Object System.Drawing.Drawing2D.PathGradientBrush($flare)
    $fb.CenterColor = Color 214 252 255 120
    $fb.SurroundColors = @((Color 170 240 250 0))
    $g.FillPath($fb, $flare)
    $fb.Dispose(); $flare.Dispose()

    $mid = New-Object System.Drawing.Drawing2D.GraphicsPath
    $mr = $S * 0.155
    $mid.AddEllipse([single]($cx - $mr), [single]($cy - $mr), [single](2 * $mr), [single](2 * $mr))
    $mb = New-Object System.Drawing.Drawing2D.PathGradientBrush($mid)
    $mb.CenterColor = Color 250 255 255 248
    $mb.SurroundColors = @((Color 232 238 252 0))
    $g.FillPath($mb, $mid)
    $mb.Dispose(); $mid.Dispose()

    $core = New-Object System.Drawing.Drawing2D.GraphicsPath
    $cr = $S * 0.09
    $core.AddEllipse([single]($cx - $cr), [single]($cy - $cr), [single](2 * $cr), [single](2 * $cr))
    $cb = New-Object System.Drawing.Drawing2D.PathGradientBrush($core)
    $cb.CenterColor = Color 252 255 255 255
    $cb.SurroundColors = @((Color 242 236 250 225))
    $g.FillPath($cb, $core)
    $cb.Dispose(); $core.Dispose()

    $g.ResetClip()

    # 4. Understated rim so the tile keeps an edge on dark shells without the
    #    bright outline rings that would change the mark's character.
    $rimPen = New-Object System.Drawing.Pen((Color 46 132 140 72), [single]($S * 0.009))
    $rimPen.Alignment = [System.Drawing.Drawing2D.PenAlignment]::Inset
    $g.DrawPath($rimPen, $tile)
    $rimPen.Dispose(); $tile.Dispose()
    $g.Dispose()

    # Downsample with high-quality bicubic sampling.
    $tg = [System.Drawing.Graphics]::FromImage($bmp)
    $tg.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $tg.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $tg.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $tg.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $tg.Clear([System.Drawing.Color]::Transparent)
    $attr = New-Object System.Drawing.Imaging.ImageAttributes
    $attr.SetWrapMode([System.Drawing.Drawing2D.WrapMode]::TileFlipXY)
    $dst = [System.Drawing.Rectangle]::new(0, 0, $px, $px)
    $tg.DrawImage($big, $dst, 0, 0, [int]$S, [int]$S, [System.Drawing.GraphicsUnit]::Pixel, $attr)
    $tg.Dispose(); $big.Dispose(); $attr.Dispose()
    return $bmp
}

function Get-PngBytes([System.Drawing.Bitmap]$bmp) {
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bytes = $ms.ToArray()
    $ms.Dispose()
    return $bytes
}

New-Item -ItemType Directory -Path $OutDir -Force | Out-Null

$frames = @()
foreach ($sz in $sizes) {
    $bmp = New-IconBitmap $sz
    $frames += [pscustomobject]@{ Size = $sz; Bytes = (Get-PngBytes $bmp); Bmp = $bmp }
    if ($sz -eq 256) {
        $bmp.Save((Join-Path $OutDir "wsm-256.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    }
}

# ICO container with PNG-compressed frames (supported since Windows Vista).
$ms = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter($ms)
$bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$frames.Count)
$offset = 6 + 16 * $frames.Count
foreach ($f in $frames) {
    $dim = if ($f.Size -ge 256) { [byte]0 } else { [byte]$f.Size }
    $bw.Write($dim); $bw.Write($dim); $bw.Write([byte]0); $bw.Write([byte]0)
    $bw.Write([uint16]1); $bw.Write([uint16]32)
    $bw.Write([uint32]$f.Bytes.Length); $bw.Write([uint32]$offset)
    $offset += $f.Bytes.Length
}
foreach ($f in $frames) { $bw.Write([byte[]]$f.Bytes) }
$bw.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $OutDir "wsm.ico"), $ms.ToArray())
$bw.Dispose(); $ms.Dispose()

if ($PreviewPath) {
    $sheet = [System.Drawing.Bitmap]::new(900, 360)
    $sg = [System.Drawing.Graphics]::FromImage($sheet)
    $sg.Clear((Color 9 15 27))
    $sg.FillRectangle((New-Object System.Drawing.SolidBrush((Color 230 234 240))), 0, 180, 900, 180)
    $x = 24
    foreach ($f in $frames) {
        if ($f.Size -ge 256) { continue }
        $show = [int]$f.Size
        $sg.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::NearestNeighbor
        $sg.DrawImage($f.Bmp, $x, 26, $show, $show)
        $sg.DrawImage($f.Bmp, $x, 206, $show, $show)
        $x += $show + 18
    }
    $g256 = $frames | Where-Object { $_.Size -eq 256 }
    $sg.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $sg.DrawImage($g256.Bmp, 720, 26, 150, 150)
    $sg.DrawImage($g256.Bmp, 720, 200, 150, 150)
    $sg.Dispose()
    $sheet.Save($PreviewPath, [System.Drawing.Imaging.ImageFormat]::Png)
    $sheet.Dispose()
}

foreach ($f in $frames) { $f.Bmp.Dispose() }
Write-Host ("icon written: {0} ({1} frames)" -f (Join-Path $OutDir "wsm.ico"), $frames.Count)
