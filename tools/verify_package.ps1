# Check a packaged Windows copy before it is signed or published.
# Usage: powershell -NoProfile -File tools\verify_package.ps1 [-Package dist\Draftr]
param([string]$Package = 'dist\Draftr')
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = Split-Path -Parent $PSScriptRoot
$match = [regex]::Match((Get-Content -Raw (Join-Path $root 'Cargo.toml')), '(?ms)^\[package\].*?^version = "([^"]+)"')
if (-not $match.Success) { throw 'No version in Cargo.toml' }
$version = $match.Groups[1].Value
$Package = (Resolve-Path $Package).Path
$problems = @()

# The four files that carry Draftr's name, and later its signature.
$ours = [ordered]@{
  'Draftr.exe'                    = 'Draftr voice dictation'
  'draftr-cli.exe'                = 'Draftr command line'
  'draftr-live-input-setup.exe'   = 'Draftr live dictation setup'
  'draftr_live_input_service.dll' = 'Draftr live dictation input method'
}
foreach ($name in $ours.Keys) {
  $path = Join-Path $Package $name
  if (-not (Test-Path -PathType Leaf $path)) { $problems += "$name is missing"; continue }
  $info = (Get-Item $path).VersionInfo
  $wanted = [ordered]@{
    ProductName = 'Draftr'; ProductVersion = $version; FileVersion = $version
    FileDescription = $ours[$name]; OriginalFilename = $name
  }
  foreach ($key in $wanted.Keys) {
    if ($info.$key -cne $wanted[$key]) { $problems += "$name has $key '$($info.$key)', expected '$($wanted[$key])'" }
  }
  $numbers = "$($info.ProductMajorPart).$($info.ProductMinorPart).$($info.ProductBuildPart)"
  if ($numbers -ne ($version -split '[-+]')[0]) { $problems += "$name has product version numbers $numbers" }
}

# Everything else must be the model, the speech runtime or the licence texts.
$model = 'models\cohere-transcribe-2.0-nano-Q8_0.gguf'
$modelHash = '2AFB16BCE03E75F2C25AEFC3DBC0EABA8734A98A6DDB3BBA50147D6B6FCBCD89'
$runtime = 'runtime\transcribe-0.6.0-cpu-vulkan\'
$required = @($model, 'models\LICENSE-cohere-transcribe.txt', "${runtime}transcribe.dll", "${runtime}contract.json", 'LICENSE', 'NOTICE.md')
$files = @(Get-ChildItem -Recurse -File $Package | ForEach-Object { $_.FullName.Substring($Package.Length + 1) })
foreach ($name in $required) { if ($files -notcontains $name) { $problems += "$name is missing" } }
foreach ($name in $files) {
  if (-not ($ours.Contains($name) -or $required -contains $name -or $name.StartsWith($runtime))) { $problems += "$name is unexpected" }
}
if ($files.Count -ne 26) { $problems += "$($files.Count) files, expected 26" }
if ($files -contains $model) {
  if ((Get-FileHash -Algorithm SHA256 (Join-Path $Package $model)).Hash -ne $modelHash) { $problems += 'the speech model is not the expected file' }
}

if ($problems) {
  $problems | ForEach-Object { Write-Host "FAIL: $_" }
  exit 1
}
Write-Host "Draftr $version package is complete: $($files.Count) files, version details correct in all $($ours.Count) Draftr files."
