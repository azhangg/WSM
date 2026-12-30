# Interactive smoke test for the WSM GUI using Win32 SendInput.
# Usage: powershell -File tools\ui_smoke.ps1
param(
    [string]$Exe = "C:\Users\Administrator\Desktop\Test\WSM\target\debug\wsm.exe",
    [string]$ShotDir = "C:\Users\Administrator\Desktop\Test\WSM\shots"
)
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class W {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint a, uint b, bool attach);
    public static bool ForceForeground(IntPtr h) {
        ShowWindow(h, 9);
        SetWindowPos(h, new IntPtr(-1), 0, 0, 0, 0, 0x0003);
        uint pid2 = 0;
        uint fg = GetWindowThreadProcessId(GetForegroundWindow(), out pid2);
        uint me = GetCurrentThreadId();
        AttachThreadInput(me, fg, true);
        BringWindowToTop(h);
        SetForegroundWindow(h);
        AttachThreadInput(me, fg, false);
        System.Threading.Thread.Sleep(300);
        return GetForegroundWindow() == h;
    }
    public static void DropTopmost(IntPtr h) { SetWindowPos(h, new IntPtr(-2), 0, 0, 0, 0, 0x0003); }
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern short VkKeyScanW(char ch);
    public static void TypeAscii(string s) {
        foreach (char c in s) {
            short v = VkKeyScanW(c);
            byte vk = (byte)(v & 0xff);
            bool shift = (v & 0x100) != 0;
            if (shift) keybd_event(0x10, 0, 0, UIntPtr.Zero);
            keybd_event(vk, 0, 0, UIntPtr.Zero);
            System.Threading.Thread.Sleep(25);
            keybd_event(vk, 0, 2, UIntPtr.Zero);
            if (shift) keybd_event(0x10, 0, 2, UIntPtr.Zero);
            System.Threading.Thread.Sleep(35);
        }
    }
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern uint SendInput(uint n, INPUT[] inputs, int size);
    [StructLayout(LayoutKind.Sequential)] public struct KEYBDINPUT { public ushort wVk; public ushort wScan; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Explicit)] public struct INPUT { [FieldOffset(0)] public uint type; [FieldOffset(8)] public KEYBDINPUT ki; }
    public static void TypeText(string s) {
        foreach (char c in s) {
            INPUT[] a = new INPUT[2];
            a[0].type = 1; a[0].ki.wScan = c; a[0].ki.dwFlags = 4;
            a[1].type = 1; a[1].ki.wScan = c; a[1].ki.dwFlags = 6;
            SendInput(2, a, Marshal.SizeOf(typeof(INPUT)));
            System.Threading.Thread.Sleep(25);
        }
    }
    public static void Key(byte vk) {
        keybd_event(vk, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(30);
        keybd_event(vk, 0, 2, UIntPtr.Zero);
    }
}
"@

function Click([int]$x, [int]$y) {
    [W]::SetCursorPos($x, $y) | Out-Null
    Start-Sleep -Milliseconds 120
    [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 60
    [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 250
}

function Shot([string]$path) {
    $r = New-Object W+RECT
    [W]::GetWindowRect($hwnd, [ref]$r) | Out-Null
    $w = $r.Right - $r.Left; $h = $r.Bottom - $r.Top
    $bmp = New-Object System.Drawing.Bitmap $w, $h
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object System.Drawing.Size $w, $h))
    $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
}

$proc = Start-Process -FilePath $Exe -PassThru
$hwnd = [IntPtr]::Zero
for ($i = 0; $i -lt 40; $i++) {
    Start-Sleep -Milliseconds 400
    $proc.Refresh()
    if ($proc.HasExited) { break }
    $h = [W]::FindWindowW([NullString]::Value, "WSM // Neon Service Grid")
    if ($h -ne [IntPtr]::Zero -and [W]::IsWindowVisible($h)) { $hwnd = $h; break }
}
if ($hwnd -eq [IntPtr]::Zero) { Write-Output "window not found"; if (-not $proc.HasExited) { $proc.Kill() }; exit 1 }
Start-Sleep -Milliseconds 1500
$r = New-Object W+RECT
[W]::GetWindowRect($hwnd, [ref]$r) | Out-Null
$ox = $r.Left; $oy = $r.Top; $ow = $r.Right - $r.Left; $oh = $r.Bottom - $r.Top
Write-Output "window rect: $ox,$oy ${ow}x${oh}"
$okfg = [W]::ForceForeground($hwnd)
Write-Output "foreground ok: $okfg"
if (-not $okfg) { Write-Output "could not focus window, aborting"; $proc.Kill(); exit 2 }
Start-Sleep -Milliseconds 600

# 1. Click the search box, type a filter.
Click ($ox + 150) ($oy + 79)
[W]::Key(0x10)   # tap Shift: toggle the IME between Chinese and English mode
Start-Sleep -Milliseconds 300
[W]::TypeAscii("WsmTest")
Start-Sleep -Milliseconds 700
Shot (Join-Path $ShotDir "smoke-1-search.png")

# 2. Click the first row in the filtered list.
Click ($ox + 150) ($oy + 211)
Start-Sleep -Milliseconds 1200
Shot (Join-Path $ShotDir "smoke-2-selected.png")

# 3. Switch to the config tab, edit the args input, press save.
Click ($ox + 616) ($oy + 229)
Start-Sleep -Milliseconds 500
Click ($ox + 480) ($oy + 458)
[W]::Key(0x23) # End
[W]::TypeAscii(" --extra")
Start-Sleep -Milliseconds 400
Shot (Join-Path $ShotDir "smoke-3-config-edit.png")
Click ($ox + 1368) ($oy + 287)   # save button
Start-Sleep -Milliseconds 1500
Shot (Join-Path $ShotDir "smoke-4-saved.png")

Start-Sleep -Milliseconds 300
[W]::DropTopmost($hwnd) | Out-Null
$proc.Kill()
Write-Output "done"
