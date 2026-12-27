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

$cache = "$env:USERPROFILE\.cache\huggingface\hub\models--handy-computer--parakeet-unified-en-0.6b-gguf\snapshots\7e948f21b7bdbac698d3318db9d350f1096f3b6c"
New-Item -ItemType Directory -Force $cache | Out-Null
Set-Content "$cache\parakeet-unified-en-0.6b-Q8_0.gguf" 'a model that the try-out must not find'
New-Item -ItemType Directory -Force "$env:APPDATA\Draftr" | Out-Null; Set-Content "$env:APPDATA\Draftr\mine.txt" 'mine'
$realData = $env:APPDATA
$try = Join-Path $env:USERPROFILE 'Draftr-tryout'
if (Test-Path $try) { throw "$try already exists" }
gh run download 52087043556 -R Sczitzo/Draftr -n Draftr-windows-x64-unsigned -D "$try\app"
if ($LASTEXITCODE -ne 0) { throw 'The download failed' }
Move-Item "$try\app\models" "$try\models-left-out"
New-Item -ItemType Directory "$try\data" | Out-Null
Copy-Item C:\msys64\ucrt64\bin\opengl32.dll "$try\app\"; Get-ChildItem C:\msys64\ucrt64\bin\libgallium* | Copy-Item -Destination "$try\app\"
$env:PATH = "C:\msys64\ucrt64\bin;$env:PATH"; $env:GALLIUM_DRIVER = "llvmpipe"
$keep = $env:APPDATA, $env:LOCALAPPDATA, $env:USERPROFILE
$env:APPDATA = $env:LOCALAPPDATA = $env:USERPROFILE = "$try\data"
try { Start-Process "$try\app\Draftr.exe" -WorkingDirectory "$try\app" } finally { $env:APPDATA, $env:LOCALAPPDATA, $env:USERPROFILE = $keep }
Start-Sleep 20
$p = Get-Process Draftr | Select-Object -First 1; $p.Refresh()
Save-Names $p 'p1' | Out-Null; Save-Shot 'p1'
Click-Part $p 'Continue'; $names = Save-Names $p 'p2'; Save-Shot 'p2'
Write-Host "RESULT asks for a download: $($names -match 'Download 528 MB')"
Write-Host "RESULT own folder untouched: $((Get-ChildItem "$realData\Draftr" -Recurse).Name -join ' ')"
Write-Host "RESULT env back: $($env:USERPROFILE -eq $keep[2])"
Stop-Process $p -Force
Get-ChildItem "$try\data" -Recurse -File | ForEach-Object { Write-Host "FILE $($_.FullName)" }
