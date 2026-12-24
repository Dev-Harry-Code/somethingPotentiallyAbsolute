param([Parameter(Mandatory = $true)][string]$Source)

Add-Type -AssemblyName System.Drawing
$root = Split-Path $PSScriptRoot -Parent
$inputImage = [System.Drawing.Bitmap]::new($Source)
$mask = [System.Drawing.Bitmap]::new($inputImage.Width, $inputImage.Height, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$left = $inputImage.Width; $top = $inputImage.Height; $right = 0; $bottom = 0
for ($y = 0; $y -lt $inputImage.Height; $y++) {
  for ($x = 0; $x -lt $inputImage.Width; $x++) {
    $pixel = $inputImage.GetPixel($x, $y)
    $light = [int](0.2126 * $pixel.R + 0.7152 * $pixel.G + 0.0722 * $pixel.B)
    $alpha = [Math]::Max(0, [Math]::Min(255, [int](($light - 18) * 255 / 237)))
    if ($alpha -gt 0) {
      $mask.SetPixel($x, $y, [System.Drawing.Color]::FromArgb($alpha, 255, 255, 255))
      if ($alpha -gt 32) {
        $left = [Math]::Min($left, $x); $right = [Math]::Max($right, $x)
        $top = [Math]::Min($top, $y); $bottom = [Math]::Max($bottom, $y)
      }
    }
  }
}
$inputImage.Dispose()
if ($right -le $left) { throw 'No visible mark found in source image.' }
$bounds = [System.Drawing.Rectangle]::new($left, $top, $right - $left + 1, $bottom - $top + 1)
$mark = $mask.Clone($bounds, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$mask.Dispose()
$assetDir = Join-Path $root 'ui/assets'
[System.IO.Directory]::CreateDirectory($assetDir) | Out-Null
$mark.Save((Join-Path $assetDir 'chrome-mark.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$mark.Dispose()
& (Join-Path $PSScriptRoot 'make-taskbar-icons.ps1')
