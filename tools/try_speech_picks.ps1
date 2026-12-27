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
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool r);
}
'@
try { Set-DisplayResolution -Width 1600 -Height 1200 -Force } catch { Write-Host "Screen size: $_" }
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
  foreach ($try in 1..20) {
    $part = Get-Parts $P | Where-Object { $_.Current.Name -eq $Name -and $_.Current.ControlType.ProgrammaticName -eq "ControlType.$Type" } | Select-Object -First 1
    if (-not $part) { $part = Get-Parts $P | Where-Object { $_.Current.Name.StartsWith($Name) -and $_.Current.ControlType.ProgrammaticName -eq "ControlType.$Type" } | Select-Object -First 1 }
    if ($part) { break }; Start-Sleep 1
  }
  if (-not $part) { throw "Nothing called '$Name' on the screen" }
  $can = $null
  if ($part.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$can)) { $can.Invoke(); Start-Sleep $Wait; return }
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

$file = Join-Path $trial 'Draftr\settings.json'
$model = Join-Path $App 'models\cohere-transcribe-2.0-nano-Q8_0.gguf'
function Set-Settings([hashtable]$New) {
  $all = Get-Content $file -Raw | ConvertFrom-Json
  foreach ($k in $New.Keys) { $all | Add-Member -NotePropertyName $k -NotePropertyValue $New[$k] -Force }
  $all | Add-Member -NotePropertyName last_seen_version -NotePropertyValue '1.29.1' -Force
  $all | ConvertTo-Json -Depth 30 | Set-Content $file -Encoding utf8NoBOM
}
function Scroll-Down($Notches) {
  [Win]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
  [Win]::SetCursorPos($script:X, 700) | Out-Null; Start-Sleep -Milliseconds 300
  foreach ($i in 1..$Notches) { [Win]::mouse_event(0x0800, 0, 0, [uint32]4294967176, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60 }
  Start-Sleep 2
}
function Show-List($Name, $Button, [hashtable]$New, [string]$Expect) {
  Set-Settings $New
  $p = Start-Draftr @('--page', 'settings', '--settings-section', 'speech'); Start-Sleep 5
  $w = if ($New.layout -eq 'Compact') { 480 } else { 1000 }
  [Win]::MoveWindow($p.MainWindowHandle, 200, 0, $w, 1150, $true) | Out-Null; $script:X = 200 + [int]($w * 0.6); Start-Sleep 2
  if ($New.look -eq 'command_deck') { Click-Part $p 'Speech and AI' }
  Save-Shot "$Name-closed"
  Click-Part $p $Button
  $names = Save-Names $p $Name; Scroll-Down $(if ($New.look -eq "command_deck") { 5 } else { 12 }); Save-Shot $Name
  Write-Host "RESULT ${Name}: expected words shown: $($names.Contains($Expect))"
  $p
}
try {
  $p = Start-Draftr
  Click-Part $p 'Continue'; Click-Part $p 'Start in Full Workspace'
  Stop-Process $p -Force; Start-Sleep 2
  $p = Show-List 'a-original-cohere' 'Change' @{ speech_language = 'en' } 'Keep Cohere Transcribe 2.0 Nano'
  Stop-Process $p -Force; Start-Sleep 2
  $p = Show-List 'b-small-window' 'Change' @{ layout = 'Compact' } 'Keep Cohere Transcribe 2.0 Nano'
  Stop-Process $p -Force; Start-Sleep 2
  $p = Show-List 'c-deck-russian' 'Change what listens' @{ layout = 'Sidebar'; look = 'command_deck'; look_pages = 'new'; speech_language = 'ru' } 'For Russian, try Parakeet Ultra 0.6B'
  Stop-Process $p -Force; Start-Sleep 2
  Move-Item $model "$model.away"
  New-NetFirewallRule -DisplayName 'No internet for Draftr' -Direction Outbound -Program $exe -Action Block | Out-Null
  $p = Show-List 'd-nothing-installed-offline' 'Change' @{ look = 'original'; speech_language = 'en' } 'For English, try Cohere Transcribe 2.0 Nano'
  Click-Part $p 'Install' 'Button' 20
  Save-Names $p 'e-install-offline' | Out-Null; Save-Shot 'e-install-offline'
  Write-Host "RESULT still running without internet: $(-not $p.HasExited)"
  Stop-Process $p -Force
} catch { Write-Host "FAILED: $_"; Save-Shot 'failed'; if ($p) { try { Save-Names $p 'failed' | Out-Null } catch {} }; throw } finally {
  Get-Content $file -ErrorAction SilentlyContinue | Select-Object -First 5 | Write-Host
}
