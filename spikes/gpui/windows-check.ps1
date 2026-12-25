# Drives the GPUI spike on a real Windows desktop through UI Automation (the API screen readers
# use) and compares its idle cost with the egui baseline. Writes out/report.txt.
param([string]$Gpui, [string]$Egui, [string]$Out)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class W {
  public struct RECT { public int L, T, R, B; }
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static string Class(IntPtr h) { var s = new StringBuilder(256); GetClassName(h, s, 256); return s.ToString(); }
  public static IntPtr[] Windows(uint pid) {
    var found = new List<IntPtr>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid) found.Add(h); return true; }, IntPtr.Zero);
    return found.ToArray();
  }
}
"@
New-Item -ItemType Directory -Force $Out | Out-Null
$report = New-Object System.Collections.Generic.List[string]
function Note($line) { $report.Add($line); Write-Host $line }
function Check($name, $ok, $detail) { Note ("[{0}] {1} {2}" -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $name, $detail) }
function Rect($h) { $r = New-Object W+RECT; [void][W]::GetWindowRect($h, [ref]$r); $r }
function Visible($p) { @([W]::Windows($p.Id) | Where-Object { [W]::IsWindowVisible($_) }) }
function Shot($name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save((Join-Path $Out "$name.png"))
}
function Cpu($p, $seconds, $work) {
  $p.Refresh(); $before = $p.TotalProcessorTime.TotalSeconds
  $clock = [Diagnostics.Stopwatch]::StartNew()
  while ($clock.Elapsed.TotalSeconds -lt $seconds) { if ($work) { & $work $clock.ElapsedMilliseconds }; Start-Sleep -Milliseconds 16 }
  $p.Refresh(); [math]::Round($p.TotalProcessorTime.TotalSeconds - $before, 2)
}
function Measure-App($name, $exe) {
  $log = Join-Path $Out "$name.log"
  $p = Start-Process $exe -PassThru -RedirectStandardError $log
  Start-Sleep 8; $p.Refresh()
  if ($p.HasExited) { Note "$name could not run on this machine: $(Get-Content $log -Raw)"; return $null }
  $h = $p.MainWindowHandle; [void][W]::SetForegroundWindow($h); $r = Rect $h
  [void][W]::SetCursorPos(5, 5); Start-Sleep 2
  $idle = Cpu $p 15 $null
  $move = Cpu $p 10 { param($t) [void][W]::SetCursorPos($r.L + 100 + ($t / 4) % 800, $r.T + 120 + ($t / 9) % 400) }
  $p.Refresh()
  Note ("{0}: exe {1:N1} MB, working set {2:N1} MB, private {3:N1} MB, CPU idle 15 s = {4} s, CPU while the mouse moves 10 s = {5} s" -f `
    $name, ((Get-Item $exe).Length / 1MB), ($p.WorkingSet64 / 1MB), ($p.PrivateMemorySize64 / 1MB), $idle, $move)
  Shot $name
  $p
}

$e = Measure-App 'egui' $Egui
if ($e) { Stop-Process -Id $e.Id }
$p = Measure-App 'gpui' $Gpui
if (-not $p) { $report | Set-Content -Encoding UTF8 (Join-Path $Out 'report.txt'); exit 1 }
$main = $p.MainWindowHandle
$start = Rect $main

# Frameless window: what Windows believes is under each point of the custom title bar.
# GPUI answers from the last real mouse position, so move the cursor there first.
[void][W]::SetForegroundWindow($main)
function Hit($x, $y) { [void][W]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 300; [int64][W]::SendMessageW($main, 0x84, [IntPtr]::Zero, [IntPtr](($y -shl 16) -bor ($x -band 0xffff))) }
Check 'Title bar drags the window' ((Hit ($start.L + 200) ($start.T + 18)) -eq 2) "hit=$(Hit ($start.L + 200) ($start.T + 18))"
Check 'Minimize button' ((Hit ($start.R - 120) ($start.T + 18)) -eq 8) "hit=$(Hit ($start.R - 120) ($start.T + 18))"
Check 'Maximize button (Snap Layouts)' ((Hit ($start.R - 74) ($start.T + 18)) -eq 9) "hit=$(Hit ($start.R - 74) ($start.T + 18))"
Check 'Close button' ((Hit ($start.R - 28) ($start.T + 18)) -eq 20) "hit=$(Hit ($start.R - 28) ($start.T + 18))"
Check 'Left edge resizes' ((Hit ($start.L + 3) ($start.T + 300)) -eq 10) "hit=$(Hit ($start.L + 3) ($start.T + 300))"
[void][W]::ShowWindow($main, 3); Start-Sleep 1
Check 'Maximizes' ([W]::IsZoomed($main)) ''
Shot 'gpui-maximized'
[void][W]::ShowWindow($main, 9); Start-Sleep 1
$back = Rect $main
Check 'Restores to the same place' ($back.L -eq $start.L -and $back.T -eq $start.T -and $back.R -eq $start.R -and $back.B -eq $start.B) ''

# Accessibility tree. The first query turns AccessKit on, so ask again until it fills in.
$root = [System.Windows.Automation.AutomationElement]::FromHandle($main)
$all = [System.Windows.Automation.TreeScope]::Descendants
$any = [System.Windows.Automation.Condition]::TrueCondition
for ($i = 0; $i -lt 10; $i++) { $nodes = @($root.FindAll($all, $any)); if ($nodes.Count -gt 5) { break }; Start-Sleep -Milliseconds 500 }
Note "Accessibility nodes: $($nodes.Count)"
foreach ($n in $nodes) { Note ("  {0} '{1}'" -f $n.Current.ControlType.ProgrammaticName, $n.Current.Name) }
function Find($name) { $nodes = @($root.FindAll($all, $any)); $nodes | Where-Object { $_.Current.Name -eq $name -and $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button } | Select-Object -First 1 }
function Press($name) {
  $b = Find $name
  if (-not $b) { Check "Screen reader can find '$name'" $false ''; return }
  try { $b.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); Check "Screen reader can press '$name'" $true '' }
  catch { Check "Screen reader can press '$name'" $false $_.Exception.Message }
  Start-Sleep 2
}
$edit = $nodes | Where-Object { $_.Current.ControlType -in [System.Windows.Automation.ControlType]::Edit, [System.Windows.Automation.ControlType]::Document } | Select-Object -First 1
Check 'Text input is exposed as an edit field' ($null -ne $edit) $(if ($edit) { "patterns: " + (($edit.GetSupportedPatterns() | ForEach-Object ProgrammaticName) -join ', ') })

# Extra windows.
$n0 = (Visible $p).Count
Press 'Mở cửa sổ phụ'
Check 'Second window opens' ((Visible $p).Count -eq $n0 + 1) "$n0 -> $((Visible $p).Count)"
$known = Visible $p
Press 'Mở popup'
$new = @(Visible $p | Where-Object { $_ -notin $known })
Check 'Popup window opens' ($new.Count -eq 1) ''
if ($new.Count) { Check 'Popup stays on top' (([int64][W]::GetWindowLongPtrW($new[0], -20) -band 8) -ne 0) '' }
Shot 'gpui-windows'

# Tray: the shipping windows_tray.rs, driven by the message Explorer would send on a click.
Press 'Thu xuống tray'
$tray = [W]::Windows($p.Id) | Where-Object { [W]::Class($_) -eq '1807zalo.NotificationArea' } | Select-Object -First 1
Check 'Tray icon is registered' ($null -ne $tray) ''
Check 'Main window is parked' ([W]::IsIconic($main)) ''
Shot 'gpui-tray'
$parked = Cpu $p 10 $null
Note "gpui parked in tray: CPU 10 s = $parked s"
if ($tray) {
  [void][W]::PostMessageW($tray, 0x8001, [IntPtr]::Zero, [IntPtr]0x0202); Start-Sleep 2
  $after = Rect $main
  Check 'Clicking the tray icon restores the window' ([W]::IsWindowVisible($main) -and -not [W]::IsIconic($main)) ''
  Check 'Window returns to the same place' ($after.L -eq $start.L -and $after.T -eq $start.T -and $after.R -eq $start.R) ''
  Check 'Tray icon is removed' (-not ([W]::Windows($p.Id) | Where-Object { [W]::Class($_) -eq '1807zalo.NotificationArea' })) ''
  Check 'Still responds after restore' ($null -ne (Find 'Mở popup')) ''
  Shot 'gpui-restored'
}
$p.Refresh(); Check 'Process is still alive' (-not $p.HasExited) ''
Stop-Process -Id $p.Id -ErrorAction SilentlyContinue
$report | Set-Content -Encoding UTF8 (Join-Path $Out 'report.txt')
