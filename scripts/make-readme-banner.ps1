Add-Type -AssemblyName System.Drawing
$root = Split-Path $PSScriptRoot -Parent
$output = Join-Path $root 'assets'
[System.IO.Directory]::CreateDirectory($output) | Out-Null
$bitmap = [System.Drawing.Bitmap]::new(2400, 720, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bitmap)
$g.ScaleTransform(2, 2)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
$background = [System.Drawing.Drawing2D.LinearGradientBrush]::new(
  [System.Drawing.Rectangle]::new(0, 0, 1200, 360),
  [System.Drawing.Color]::FromArgb(12, 12, 15),
  [System.Drawing.Color]::FromArgb(31, 31, 36),
  [System.Drawing.Drawing2D.LinearGradientMode]::ForwardDiagonal)
$g.FillRectangle($background, 0, 0, 1200, 360)
$background.Dispose()
$grid = [System.Drawing.Pen]::new([System.Drawing.Color]::FromArgb(20, 170, 170, 180), 1)
for ($x = 0; $x -lt 1200; $x += 32) { $g.DrawLine($grid, $x, 0, $x, 360) }
for ($y = 0; $y -lt 360; $y += 32) { $g.DrawLine($grid, 0, $y, 1200, $y) }
$grid.Dispose()
$orbit = [System.Drawing.Pen]::new([System.Drawing.Color]::FromArgb(65, 180, 180, 190), 1)
$state = $g.Save()
$g.TranslateTransform(1040, 180)
$g.RotateTransform(-22)
foreach ($radius in @(52, 79, 106, 133)) {
  $g.DrawEllipse($orbit, (-$radius), (-$radius), (2 * $radius), (2 * $radius))
  $g.DrawEllipse($orbit, (-[int]($radius * .45)), (-$radius), ([int]($radius * .9)), (2 * $radius))
}
foreach ($y in @(-70, -35, 0, 35, 70)) { $g.DrawLine($orbit, -100, $y, 100, $y) }
$g.Restore($state)
$orbit.Dispose()
$border = [System.Drawing.Pen]::new([System.Drawing.Color]::FromArgb(95, 100, 100, 110), 1)
$g.DrawRectangle($border, 12, 12, 1175, 335)
$g.DrawLine($border, 236, 70, 236, 290)
$border.Dispose()
$mark = [System.Drawing.Image]::FromFile((Join-Path $root 'ui/assets/chrome-mark.png'))
$height = 190
$width = [int]($height * $mark.Width / $mark.Height)
$g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
$g.DrawImage($mark, [int](124 - $width / 2), 85, $width, $height)
$mark.Dispose()
$title = [System.Drawing.Font]::new('Segoe UI', 40, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
$large = [System.Drawing.Font]::new('Segoe UI', 59, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
$mono = [System.Drawing.Font]::new('Consolas', 16, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$white = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(244, 244, 245))
$silver = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(165, 165, 175))
$g.DrawString('LOCAL-FIRST CODING AGENT', $mono, $silver, 276, 66)
$g.DrawString('Something Potentially', $title, $white, 272, 100)
$g.DrawString('Absolute', $large, $white, 270, 149)
$g.DrawString('RUST  /  TAURI 2  /  v0.1.0', $mono, $silver, 276, 260)
$title.Dispose(); $large.Dispose(); $mono.Dispose(); $white.Dispose(); $silver.Dispose()
$g.Dispose()
$bitmap.Save((Join-Path $output 'readme-banner.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$bitmap.Dispose()
