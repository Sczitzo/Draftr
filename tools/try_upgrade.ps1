param([string]$Old, [string]$New, [string]$Out)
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
$work = Join-Path $env:RUNNER_TEMP 'upgrade'
$trial = Join-Path $work 'profile'
$exe = ''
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

function Copy-App($From, $To) {
  New-Item -ItemType Directory -Force $To | Out-Null
  Copy-Item "$From\*" $To -Recurse -Force
  Copy-Item C:\msys64\ucrt64\bin\opengl32.dll $To -Force
  Get-ChildItem C:\msys64\ucrt64\bin\libgallium* | Copy-Item -Destination $To -Force
}
function Read-Settings { $f = Get-ChildItem $trial -Recurse -Filter settings.json | Select-Object -First 1; $script:file = $f.FullName; [IO.File]::ReadAllText($f.FullName) }
function Show-State($P, $Name) {
  $model = [regex]::Match((Read-Settings), '"speech_model"\s*:\s*"[^"]*"').Value
  Write-Host "RESULT $Name saved: $model"
  foreach ($q in Get-CimInstance Win32_Process -Filter "Name='Draftr.exe'") {
    Write-Host "RESULT $Name process: $($q.CommandLine -replace '.*Draftr.exe"?') $([int]($q.WorkingSetSize / 1MB)) MB"
  }
  foreach ($m in Get-ChildItem (Split-Path $exe) -Recurse -Filter *.gguf) {
    $busy = try { [IO.File]::Open($m.FullName, 'Open', 'ReadWrite', 'None').Dispose(); 'free' } catch { 'in use' }
    Write-Host "RESULT $Name file: $($m.Name) $busy"
  }
  Write-Host "RESULT $Name kept: words=$((Read-Settings) -match 'Priyanka') asked=$(Test-Asked)"
  Get-ChildItem $trial -Recurse -Filter '*.jsonl' | ForEach-Object { Write-Host "RESULT $Name $($_.Name) $($_.Length)" }
}
function Stop-All($P) { $P.CloseMainWindow() | Out-Null; Start-Sleep 3; Get-Process Draftr -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2 }
function Wait-Model {
  foreach ($i in 1..12) {
    $mb = (Get-Process Draftr -ErrorAction SilentlyContinue | ForEach-Object { [int]($_.WorkingSet64 / 1MB) }) -join ' '
    Write-Host "RESULT after $($i * 10)s: $mb MB"; Start-Sleep 10
  }
}
function Read-File($P, $Name) {
  Wait-Model
  $watch = [Diagnostics.Stopwatch]::StartNew()
  Click-Part $P 'Audio file' 'Button' 4
  [System.Windows.Forms.SendKeys]::SendWait("$work\talk.wav"); Start-Sleep 1
  Save-Shot "$Name-dialog"
  [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
  foreach ($i in 1..24) {
    Start-Sleep 10
    $n = (Get-Parts $P | ForEach-Object { $_.Current.Name }) -join "`n"
    if ($n -match 'lighthouse') { break }
  }
  Write-Host "RESULT $Name took $([int]$watch.Elapsed.TotalSeconds)s, heard: $($n -match 'lighthouse')"
  Save-Names $P $Name | Out-Null; Save-Shot $Name
}
function Try-Click($P, $Name) { try { Click-Part $P $Name } catch { Write-Host "no $Name" } }

try {
  New-Item -ItemType Directory -Force $work | Out-Null
  Add-Type -AssemblyName System.Speech
  $voice = New-Object System.Speech.Synthesis.SpeechSynthesizer
  $voice.SetOutputToWaveFile("$work\talk.wav", (New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo 16000, 'Sixteen', 'Mono'))
  $builder = New-Object System.Speech.Synthesis.PromptBuilder
  $builder.AppendText('The old lighthouse keeper wrote a letter every morning before breakfast. One letter went to his sister, two went to the harbor office, and three went to people he had never met.')
  $builder.AppendBreak([TimeSpan]::FromSeconds(9))
  $builder.AppendText('After the long pause he counted the boats again. Four red boats, five green boats, and six white boats were waiting near the wall. My glucose this morning at one forty is better.')
  $builder.AppendBreak([TimeSpan]::FromSeconds(4))
  $builder.AppendText('Please move the dentist appointment to Thursday at three forty five, and remind me to bring twenty dollars. The last sentence ends with the word elephant.')
  $voice.Speak($builder); $voice.Dispose()
  $a = "$work\old\Draftr"; $b = "$work\new\Draftr"
  Copy-App $Old $a
  $script:exe = "$a\Draftr.exe"
  $p = Start-Draftr; Start-Sleep 4
  Save-Names $p 'a1-old-first' | Out-Null
  Try-Click $p 'Start in Full Workspace'; Start-Sleep 25
  Save-Names $p 'a2-old-home' | Out-Null
  Stop-All $p
  $text = Read-Settings
  $json = $text | ConvertFrom-Json
  $json | Add-Member -Force vocab 'Priyanka, Zyrtexa'
  [IO.File]::WriteAllText($file, ($json | ConvertTo-Json -Depth 20))
  $p = Start-Draftr; Start-Sleep 25; Show-State $p 'A 1.29.1'; Read-File $p 'a3-old-file'; Stop-All $p
  Copy-Item $trial "$work\saved" -Recurse

  Copy-Item "$New\Draftr.exe", "$New\draftr-cli.exe" $a -Force
  Clear-DnsClientCache
  $p = Start-Draftr @('--after-update', '0'); Start-Sleep 25
  $n = Save-Names $p 'b-updated'; Save-Shot 'b-updated'
  Write-Host "RESULT B privacy screen: $($n -match 'What Draftr sends') whats new: $($n -match 'What.s new|1\.30')"
  Show-State $p 'B updated in place'; Stop-All $p
  $p = Start-Draftr; Start-Sleep 20
  Try-Click $p 'Skip'; Try-Click $p 'Close'; Try-Click $p 'Settings'; $n = Save-Names $p 'b2-settings'; Save-Shot 'b2-settings'
  Stop-All $p

  Remove-Item $trial -Recurse -Force; Copy-Item "$work\saved" $trial -Recurse
  Copy-App $New $a
  $p = Start-Draftr; Start-Sleep 25; Show-State $p 'C unzipped over'; Stop-All $p

  Remove-Item $trial -Recurse -Force; Copy-Item "$work\saved" $trial -Recurse
  Copy-App $New $b; Remove-Item "$work\old" -Recurse -Force
  $script:exe = "$b\Draftr.exe"
  $p = Start-Draftr; Start-Sleep 25
  $n = Save-Names $p 'd-new-folder'; Save-Shot 'd-new-folder'
  Write-Host "RESULT D privacy screen: $($n -match 'What Draftr sends')"
  Show-State $p 'D new folder'
  Try-Click $p 'Got it'
  Read-File $p 'd2-new-file'; Show-State $p 'D after the file'; Stop-All $p

  Copy-App $Old $a
  $script:exe = "$a\Draftr.exe"
  $p = Start-Draftr; Start-Sleep 25; Save-Names $p 'e-back' | Out-Null; Show-State $p 'E back to 1.29.1'; Stop-All $p

  Write-Host 'RESULT finished'
} catch { Write-Host "FAILED: $_"; Save-Shot 'failed'; throw } finally {
  Write-Host '== files Draftr wrote'
  Get-ChildItem $trial -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object {
    Write-Host "$($_.FullName.Substring($trial.Length)) $($_.Length)"
    if ($_.Extension -in '.log', '.txt', '.jsonl' -and $_.Length -lt 20000) { Get-Content $_.FullName | Select-Object -Last 40 | Write-Host }
  }
  Get-WinEvent -FilterHashtable @{ LogName = 'Application'; StartTime = (Get-Date).AddMinutes(-10) } -ErrorAction SilentlyContinue |
    Where-Object { $_.Message -match 'Draftr' } | Select-Object -First 3 | ForEach-Object { Write-Host "EVENT $($_.Message)" }
}
