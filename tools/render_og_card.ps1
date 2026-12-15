param(
    [Parameter(Mandatory = $true)][string]$OutputPath,
    [Parameter(Mandatory = $true)][string]$IconPath,
    [Parameter(Mandatory = $true)][string]$FontPath,
    [Parameter(Mandatory = $true)][string]$ScreenshotPath
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

Add-Type -AssemblyName System.Drawing

function New-RoundedRectPath {
    param([float]$X, [float]$Y, [float]$W, [float]$H, [float]$R)
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $R * 2
    $path.AddArc($X, $Y, $d, $d, 180, 90)
    $path.AddArc($X + $W - $d, $Y, $d, $d, 270, 90)
    $path.AddArc($X + $W - $d, $Y + $H - $d, $d, $d, 0, 90)
    $path.AddArc($X, $Y + $H - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    return $path
}

$W = 1280
$H = 640

$bmp = New-Object System.Drawing.Bitmap($W, $H, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$pfc = New-Object System.Drawing.Text.PrivateFontCollection

try {
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit

    $pfc.AddFontFile((Resolve-Path $FontPath).Path)
    $soraFamily = $pfc.Families[0]

    # Midnight Beacon palette (ThemeId::MidnightBeacon)
    $bgNavy      = [System.Drawing.Color]::FromArgb(255, 11, 21, 36)    # #0B1524
    $surfaceNavy = [System.Drawing.Color]::FromArgb(255, 17, 32, 54)    # #112036
    $ringColor   = [System.Drawing.Color]::FromArgb(46, 94, 124, 166)   # subtle Fresnel arc
    $borderColor = [System.Drawing.Color]::FromArgb(140, 94, 124, 166)  # #5E7CA6
    $inkCream    = [System.Drawing.Color]::FromArgb(255, 244, 238, 223) # #F4EEDF
    $mutedBlue   = [System.Drawing.Color]::FromArgb(255, 194, 207, 223) # #C2CFDF
    $goldAccent  = [System.Drawing.Color]::FromArgb(255, 230, 170, 66)  # #E6AA42

    $g.Clear($bgNavy)

    # Subtle Beacon Fresnel concentric arcs anchored behind the right screenshot
    $ringPen = New-Object System.Drawing.Pen($ringColor, 1.5)
    foreach ($radius in @(210, 320, 440, 580, 740)) {
        $cx = 920
        $cy = 320
        $g.DrawEllipse($ringPen, $cx - $radius, $cy - $radius, $radius * 2, $radius * 2)
    }
    $ringPen.Dispose()

    # Outer architectural hairline frame
    $outerPath = New-RoundedRectPath -X 24 -Y 24 -W ($W - 48) -H ($H - 48) -R 16
    $framePen = New-Object System.Drawing.Pen($borderColor, 1.25)
    $g.DrawPath($framePen, $outerPath)
    $framePen.Dispose()
    $outerPath.Dispose()

    # Brand lockup: icon + two-tone "Draft" + gold "r"
    $iconImg = [System.Drawing.Image]::FromFile((Resolve-Path $IconPath).Path)
    $iconClip = New-RoundedRectPath -X 64 -Y 64 -W 52 -H 52 -R 12
    $state = $g.Save()
    $g.SetClip($iconClip)
    $g.DrawImage($iconImg, 64, 64, 52, 52)
    $g.Restore($state)
    $iconClip.Dispose()
    $iconImg.Dispose()

    $brandFont = New-Object System.Drawing.Font($soraFamily, 30, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
    $inkBrush = New-Object System.Drawing.SolidBrush($inkCream)
    $mutedBrush = New-Object System.Drawing.SolidBrush($mutedBlue)
    $goldBrush = New-Object System.Drawing.SolidBrush($goldAccent)
    $fmt = [System.Drawing.StringFormat]::GenericTypographic
    $fmt.FormatFlags = $fmt.FormatFlags -bor [System.Drawing.StringFormatFlags]::MeasureTrailingSpaces

    $g.DrawString("Draft", $brandFont, $inkBrush, 130, 72, $fmt)
    $draftSize = $g.MeasureString("Draft", $brandFont, 500, $fmt)
    $g.DrawString("r", $brandFont, $goldBrush, (130 + $draftSize.Width - 1), 72, $fmt)
    $brandFont.Dispose()

    # Main headline
    $headFont = New-Object System.Drawing.Font($soraFamily, 42, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
    $g.DrawString("Voice typing and", $headFont, $inkBrush, 64, 162, $fmt)
    $g.DrawString("meeting memory", $headFont, $inkBrush, 64, 214, $fmt)
    $g.DrawString("for Windows", $headFont, $goldBrush, 64, 266, $fmt)
    $headFont.Dispose()

    # Subline
    $bodyFont = New-Object System.Drawing.Font("Segoe UI", 20, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
    $subRect = New-Object System.Drawing.RectangleF(64, 344, 535, 92)
    $g.DrawString("Speak offline on CPU, record bot-free calls, and query your meetings and notes inside your AI agent.", $bodyFont, $mutedBrush, $subRect)
    $bodyFont.Dispose()

    # Three verified spec pills
    $pillFont = New-Object System.Drawing.Font("Segoe UI", 16, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
    $pillBrush = New-Object System.Drawing.SolidBrush($surfaceNavy)
    $pillPen = New-Object System.Drawing.Pen($borderColor, 1.25)
    $pills = @("363 ms live CPU", "10 local MCP tools", "Free MIT, 0 MB idle GPU")
    $px = 64
    $py = 474
    foreach ($label in $pills) {
        $sz = $g.MeasureString($label, $pillFont)
        $pw = [int][Math]::Ceiling($sz.Width) + 28
        $ph = 40
        if (($px + $pw) -gt 610) {
            $px = 64
            $py += 52
        }
        $pPath = New-RoundedRectPath -X $px -Y $py -W $pw -H $ph -R 8
        $g.FillPath($pillBrush, $pPath)
        $g.DrawPath($pillPen, $pPath)
        $g.DrawString($label, $pillFont, $inkBrush, ($px + 14), ($py + 9))
        $pPath.Dispose()
        $px += $pw + 12
    }
    $pillFont.Dispose()
    $pillBrush.Dispose()
    $pillPen.Dispose()

    # Right framed native Midnight Beacon screenshot (3:2 ratio: 585x390)
    $sx = 632
    $sy = 125
    $sw = 585
    $sh = 390
    $shotImg = [System.Drawing.Image]::FromFile((Resolve-Path $ScreenshotPath).Path)
    $shotPath = New-RoundedRectPath -X $sx -Y $sy -W $sw -H $sh -R 12
    $state2 = $g.Save()
    $g.SetClip($shotPath)
    $g.DrawImage($shotImg, $sx, $sy, $sw, $sh)
    $g.Restore($state2)
    $shotPen = New-Object System.Drawing.Pen($borderColor, 1.5)
    $g.DrawPath($shotPen, $shotPath)
    $shotPen.Dispose()
    $shotPath.Dispose()
    $shotImg.Dispose()

    $inkBrush.Dispose()
    $mutedBrush.Dispose()
    $goldBrush.Dispose()

    $outDir = Split-Path -Parent $OutputPath
    if ($outDir -and -not (Test-Path $outDir)) {
        New-Item -ItemType Directory -Path $outDir -Force | Out-Null
    }
    $bmp.Save($OutputPath, [System.Drawing.Imaging.ImageFormat]::Png)
}
finally {
    $pfc.Dispose()
    $g.Dispose()
    $bmp.Dispose()
}
