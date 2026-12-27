param([string]$App, [string]$Out)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing, System.Windows.Forms
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
'@
[Win]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory -Force $Out | Out-Null
$exe = (Resolve-Path (Join-Path $App 'Draftr.exe')).Path
$trial = Join-Path (Split-Path $exe) 'trial'
New-Item -ItemType Directory -Force $trial | Out-Null
$env:PATH = "C:\msys64\ucrt64\bin;$env:PATH"
$env:GALLIUM_DRIVER = "llvmpipe"

function Start-Draftr([string[]]$Arguments = @()) {
  $old = $env:APPDATA, $env:LOCALAPPDATA
  $env:APPDATA = $trial; $env:LOCALAPPDATA = $trial
  try {
    $p = if ($Arguments) { Start-Process $exe -ArgumentList $Arguments -PassThru } else { Start-Process $exe -PassThru }
  } finally { $env:APPDATA, $env:LOCALAPPDATA = $old }
  foreach ($i in 1..60) {
    Start-Sleep 1; $p.Refresh()
    if ($p.HasExited) { throw "Draftr closed by itself, code $($p.ExitCode)" }
    if ($p.MainWindowHandle -ne 0) { break }
  }
  if ($p.MainWindowHandle -eq 0) { throw 'No window opened in a minute' }
  $p
}
function Save-Shot($Name) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save((Join-Path (Resolve-Path $Out) "$Name.png")); $g.Dispose()
  $codec = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -eq 'image/jpeg'
  $opt = New-Object System.Drawing.Imaging.EncoderParameters 1
  $opt.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter ([System.Drawing.Imaging.Encoder]::Quality), 70L
  $ms = New-Object IO.MemoryStream; $bmp.Save($ms, $codec, $opt); $bmp.Dispose()
  $text = [Convert]::ToBase64String($ms.ToArray())
  for ($i = 0; $i -lt $text.Length; $i += 4000) { Write-Host "PIC $Name $($text.Substring($i, [Math]::Min(4000, $text.Length - $i)))" }
}
function Get-Parts($P) {
  $P.Refresh()
  $root = [System.Windows.Automation.AutomationElement]::FromHandle($P.MainWindowHandle)
  $root.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition)
}
function Save-Names($P, $Name) {
  $names = Get-Parts $P | ForEach-Object { "$($_.Current.ControlType.ProgrammaticName -replace 'ControlType.') | $($_.Current.Name)" }
  $names | Set-Content (Join-Path $Out "$Name.txt"); Write-Host "== $Name"; $names | Select-Object -First 80 | Write-Host
  $names -join "`n"
}
function Click-Part($P, $Name, $Type = 'Button', $Wait = 3) {
  $part = Get-Parts $P | Where-Object { $_.Current.Name -eq $Name -and $_.Current.ControlType.ProgrammaticName -eq "ControlType.$Type" } | Select-Object -First 1
  if (-not $part) { throw "Nothing called '$Name' on the screen" }
  $r = $part.Current.BoundingRectangle
  [Win]::SetForegroundWindow($P.MainWindowHandle) | Out-Null
  [Win]::SetCursorPos([int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2)) | Out-Null
  Start-Sleep -Milliseconds 400
  [Win]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 120; [Win]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
  Start-Sleep $Wait
}
function Test-Asked { [bool](Get-DnsClientCache -ErrorAction SilentlyContinue | Where-Object { $_.Entry -eq 'api.github.com' }) }
function Get-Connections($P) {
  @(Get-NetTCPConnection -OwningProcess $P.Id -ErrorAction SilentlyContinue | Where-Object { $_.RemoteAddress -notin '127.0.0.1', '::1', '0.0.0.0', '::' })
}

try {
  $p = Start-Draftr; Start-Sleep 4
  Click-Part $p 'Continue'; Click-Part $p 'Start in Full Workspace'; Start-Sleep 3
  Stop-Process $p -Force; Start-Sleep 2
  $file = Get-ChildItem $trial -Recurse -Filter settings.json | Select-Object -First 1
  $text = [IO.File]::ReadAllText($file.FullName)
  $old = $text -replace '("last_seen_version"\s*:\s*)"[^"]*"', '$1"1.29.1"'
  Write-Host "RESULT version seen before: $([regex]::Match($text, '"last_seen_version"[^,]*').Value)"
  [IO.File]::WriteAllText($file.FullName, $old)
  $p = Start-Draftr; Start-Sleep 5
  Save-Names $p '1-whats-new' | Out-Null; Save-Shot '1-whats-new'
  Click-Part $p 'Next'; Save-Names $p '2-second' | Out-Null; Save-Shot '2-second'
  Click-Part $p 'Next'; Save-Names $p '2-third' | Out-Null; Save-Shot '2-third'
  Click-Part $p 'Walk me through it'; Start-Sleep 2; Save-Names $p '3-walk-speech' | Out-Null; Save-Shot '3-walk-speech'
  Click-Part $p 'Next'; Save-Names $p '4-walk-updates' | Out-Null; Save-Shot '4-walk-updates'
  Stop-Process $p -Force
} catch { Write-Host "FAILED: $_"; Save-Shot 'failed'; throw } finally {
  Write-Host '== files Draftr wrote'
  Get-ChildItem $trial -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object {
    Write-Host "$($_.FullName.Substring($trial.Length)) $($_.Length)"
    if ($_.Extension -in '.log', '.txt', '.jsonl' -and $_.Length -lt 20000) { Get-Content $_.FullName | Select-Object -Last 40 | Write-Host }
  }
  Get-WinEvent -FilterHashtable @{ LogName = 'Application'; StartTime = (Get-Date).AddMinutes(-10) } -ErrorAction SilentlyContinue |
    Where-Object { $_.Message -match 'Draftr' } | Select-Object -First 3 | ForEach-Object { Write-Host "EVENT $($_.Message)" }
}
