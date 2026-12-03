# Capture the Portside window to a PNG, downscaled for the vision encoder.
#
# Used by the UI review loop: build, launch, screenshot, then look at the image.
# PrintWindow is tried first (works while the window is covered); the Slint
# surface is GPU-rendered, so if that comes back black the script raises the
# window above everything for the capture and puts it back afterwards.
#
#   powershell -ExecutionPolicy Bypass -File tools\shot.ps1 -Out docs\shots\before.png
param(
    [string]$Out = "docs\shots\shot.png",
    [string]$Proc = "llm-client",
    [int]$MaxWidth = 1400
)

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Shot {
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

[Shot]::SetProcessDPIAware() | Out-Null

$p = Get-Process $Proc -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if (-not $p) { throw "no visible window for process '$Proc' - start the app first" }

$h = $p.MainWindowHandle
[Shot]::ShowWindow($h, 9) | Out-Null      # SW_RESTORE
Start-Sleep -Milliseconds 400

$r = New-Object Shot+RECT
[Shot]::GetWindowRect($h, [ref]$r) | Out-Null
$w = $r.Right - $r.Left
$ht = $r.Bottom - $r.Top
if ($w -le 0 -or $ht -le 0) { throw "window has no size" }

$bmp = New-Object System.Drawing.Bitmap $w, $ht
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc()
$ok = [Shot]::PrintWindow($h, $hdc, 2)     # PW_RENDERFULLCONTENT
$g.ReleaseHdc($hdc)
$g.Dispose()

# PrintWindow on a GPU surface can return an all-black frame: check, then fall
# back to raising the window above everything for the capture.
$sum = 0
$samples = 0
for ($x = 0; $x -lt $w; $x += [Math]::Max(1, [int]($w / 24))) {
    for ($y = 0; $y -lt $ht; $y += [Math]::Max(1, [int]($ht / 24))) {
        $c = $bmp.GetPixel($x, $y)
        $sum += $c.R + $c.G + $c.B
        $samples++
    }
}
$mean = if ($samples -gt 0) { $sum / $samples / 3 } else { 0 }

if (-not $ok -or $mean -lt 6) {
    $bmp.Dispose()
    $TOPMOST = [IntPtr]::new(-1)
    $NOTOPMOST = [IntPtr]::new(-2)
    [Shot]::SetWindowPos($h, $TOPMOST, 0, 0, 0, 0, 0x0003) | Out-Null   # NOMOVE|NOSIZE
    Start-Sleep -Milliseconds 700
    $bmp = New-Object System.Drawing.Bitmap $w, $ht
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($r.Left, $r.Top, 0, 0, $bmp.Size)
    $g.Dispose()
    [Shot]::SetWindowPos($h, $NOTOPMOST, 0, 0, 0, 0, 0x0003) | Out-Null
    $mode = "screen"
} else {
    $mode = "printwindow"
}

if ($w -gt $MaxWidth) {
    $nh = [int]($ht * $MaxWidth / $w)
    $small = New-Object System.Drawing.Bitmap $MaxWidth, $nh
    $gs = [System.Drawing.Graphics]::FromImage($small)
    $gs.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $gs.DrawImage($bmp, 0, 0, $MaxWidth, $nh)
    $gs.Dispose()
    $bmp.Dispose()
    $bmp = $small
    $w = $MaxWidth
    $ht = $nh
}

$abs = [IO.Path]::GetFullPath((Join-Path (Get-Location) $Out))
$dir = Split-Path -Parent $abs
if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }
$bmp.Save($abs, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()

"{0}  {1}x{2}  {3} KB  via {4}" -f $abs, $w, $ht, [math]::Round((Get-Item $abs).Length / 1KB, 0), $mode
