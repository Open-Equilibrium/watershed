param($RootId,$Action,[int]$X,[int]$Y)
$ErrorActionPreference = 'Stop'
if ($Action -eq 'usage') {
  $all = Get-CimInstance Win32_Process
  $ids = @([int]$RootId)
  do {
    $more = @($all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | ForEach-Object ProcessId)
    $ids += $more
  } while ($more.Count)
  Get-Process -Id $ids -ErrorAction SilentlyContinue | Select-Object Name,Id,PrivateMemorySize64,CPU | ConvertTo-Json -Compress
  exit
}
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public class Display {
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr w,ref System.Drawing.Point p);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr w,out System.Drawing.Rectangle r);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
  [DllImport("user32.dll")] public static extern void mouse_event(int flags,int x,int y,int data,int info);
}
'@ -ReferencedAssemblies System.Drawing.Primitives
$w = (Get-Process -Id $RootId).MainWindowHandle
$p = [Drawing.Point]::new(0,0)
$r = [Drawing.Rectangle]::Empty
if (![Display]::ClientToScreen($w,[ref]$p) -or ![Display]::GetClientRect($w,[ref]$r)) {throw 'No client area'}
if ($Action -eq 'click') {
  [Display]::SetCursorPos($p.X+$X,$p.Y+$Y)
  [Display]::mouse_event(2,0,0,0,0)
  [Display]::mouse_event(4,0,0,0,0)
} else {
  $b=[Drawing.Bitmap]::new($r.Width,$r.Height)
  $g=[Drawing.Graphics]::FromImage($b)
  $g.CopyFromScreen($p,[Drawing.Point]::Empty,$r.Size)
  $b.Save($Action,[Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose()
  $b.Dispose()
}
