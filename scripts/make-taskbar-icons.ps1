Add-Type -AssemblyName System.Drawing
$root = Split-Path $PSScriptRoot -Parent
$mark = [System.Drawing.Image]::FromFile((Join-Path $root 'ui/assets/chrome-mark.png'))
$frames = @()
try {
  foreach ($size in @(16, 32, 48, 64, 128, 256)) {
    $scale = 4
    $side = $size * $scale
    $large = [System.Drawing.Bitmap]::new($side, $side, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $graphics = [System.Drawing.Graphics]::FromImage($large)
    $graphics.Clear([System.Drawing.Color]::Transparent)
    $graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $margin = [int]($side * 0.035)
    $extent = $side - 2 * $margin
    # A 29% corner radius stays visible at taskbar sizes.
    $diameter = [int]($extent * 0.58)
    $end = $margin + $extent - $diameter
    $shape = [System.Drawing.Drawing2D.GraphicsPath]::new()
    $shape.AddArc($margin, $margin, $diameter, $diameter, 180, 90)
    $shape.AddArc($end, $margin, $diameter, $diameter, 270, 90)
    $shape.AddArc($end, $end, $diameter, $diameter, 0, 90)
    $shape.AddArc($margin, $end, $diameter, $diameter, 90, 90)
    $shape.CloseFigure()
    $brush = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(16, 16, 19))
    $graphics.FillPath($brush, $shape)
    $height = [int]($extent * 0.82)
    $width = [int]($height * $mark.Width / $mark.Height)
    $graphics.DrawImage($mark, [int](($side - $width) / 2), [int](($side - $height) / 2), $width, $height)
    $brush.Dispose(); $shape.Dispose(); $graphics.Dispose()
    $canvas = [System.Drawing.Bitmap]::new($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $downsample = [System.Drawing.Graphics]::FromImage($canvas)
    $downsample.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $downsample.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $downsample.DrawImage($large, 0, 0, $size, $size)
    $downsample.Dispose(); $large.Dispose()
    $stream = [System.IO.MemoryStream]::new()
    $canvas.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
    $frames += [pscustomobject]@{ Size = $size; Bytes = $stream.ToArray() }
    $stream.Dispose()
    if ($size -in @(32, 128)) {
      $canvas.Save((Join-Path $root "src-tauri/icons/${size}x${size}.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    }
    $canvas.Dispose()
  }
} finally { $mark.Dispose() }
$file = [System.IO.File]::Create((Join-Path $root 'src-tauri/icons/icon.ico'))
$writer = [System.IO.BinaryWriter]::new($file)
try {
  $writer.Write([uint16]0); $writer.Write([uint16]1); $writer.Write([uint16]$frames.Count)
  $offset = 6 + 16 * $frames.Count
  foreach ($frame in $frames) {
    $dimension = if ($frame.Size -eq 256) { 0 } else { $frame.Size }
    $writer.Write([byte]$dimension); $writer.Write([byte]$dimension)
    $writer.Write([byte]0); $writer.Write([byte]0); $writer.Write([uint16]1); $writer.Write([uint16]32)
    $writer.Write([uint32]$frame.Bytes.Length); $writer.Write([uint32]$offset)
    $offset += $frame.Bytes.Length
  }
  foreach ($frame in $frames) { $writer.Write([byte[]]$frame.Bytes) }
} finally { $writer.Dispose(); $file.Dispose() }
