param(
    [string]$GlossaryPath = (Join-Path $PSScriptRoot "team-glossary.json"),
    [string]$DataDir = (Join-Path $env:TEMP "draftr-example-glossary"),
    [string]$CliPath = "",
    [switch]$Force,
    [switch]$KeepTemp
)

$ErrorActionPreference = "Stop"

function Resolve-DraftrCli {
    param([string]$ExplicitPath)
    if ($ExplicitPath -and (Test-Path $ExplicitPath)) { return (Resolve-Path $ExplicitPath).Path }
    $cmd = Get-Command draftr-cli.exe -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..\..")
    foreach ($candidate in @(
        (Join-Path $repoRoot "dist\Draftr\draftr-cli.exe"),
        (Join-Path $repoRoot "target\release\draftr-cli.exe"),
        (Join-Path $env:LOCALAPPDATA "Draftr\draftr-cli.exe")
    )) {
        if (Test-Path $candidate) { return $candidate }
    }
    throw "Could not find draftr-cli.exe. Pass -CliPath or build with 'cargo build --release --bin draftr-cli'."
}

$cli = Resolve-DraftrCli -ExplicitPath $CliPath
$isTempDefault = ($DataDir -eq (Join-Path $env:TEMP "draftr-example-glossary"))
if (-not $isTempDefault -and -not $Force) {
    throw "Refusing to modify non-temporary profile '$DataDir' without -Force. Back up '%APPDATA%\Draftr' first, then re-run with -Force."
}
if ($isTempDefault -and (Test-Path $DataDir)) {
    Remove-Item -Recurse -Force $DataDir
}
New-Item -ItemType Directory -Force -Path $DataDir | Out-Null

$glossary = Get-Content -Raw -Encoding UTF8 $GlossaryPath | ConvertFrom-Json

$existingDict = (& $cli --data-dir $DataDir --json dict list | ConvertFrom-Json).entries
if ($LASTEXITCODE -ne 0) { throw "Failed to list existing dictionary entries." }
$existingWrong = @{}
$existingRightHints = @{}
foreach ($e in @($existingDict)) {
    $w = [string]$e.wrong
    $r = [string]$e.right
    if ($w.Trim()) {
        $existingWrong[$w.Trim().ToLowerInvariant()] = $true
    } elseif ($r.Trim()) {
        $existingRightHints[$r.Trim().ToLowerInvariant()] = $true
    }
}

foreach ($entry in $glossary.dictionary) {
    $wKey = ([string]$entry.wrong).Trim().ToLowerInvariant()
    $rKey = ([string]$entry.right).Trim().ToLowerInvariant()
    if (($wKey -and $existingWrong.ContainsKey($wKey)) -or (-not $wKey -and $existingRightHints.ContainsKey($rKey))) {
        Write-Output "Skipped existing dictionary entry '$($entry.right)'."
        continue
    }
    $cliArgs = @("--data-dir", $DataDir, "--allow-writes", "--json", "dict", "add", "--right", $entry.right)
    if ($entry.wrong) { $cliArgs += @("--wrong", $entry.wrong) }
    if ($entry.case_sensitive) { $cliArgs += "--case-sensitive" }
    & $cli @cliArgs | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Failed to add dictionary entry '$($entry.right)'." }
}

$existingSnippets = (& $cli --data-dir $DataDir --json snippets list | ConvertFrom-Json).snippets
if ($LASTEXITCODE -ne 0) { throw "Failed to list existing snippets." }
$existingTriggers = @{}
foreach ($s in @($existingSnippets)) {
    if ($s.trigger) {
        $existingTriggers[([string]$s.trigger).Trim().ToLowerInvariant()] = $true
    }
}

foreach ($snip in $glossary.snippets) {
    $tKey = ([string]$snip.trigger).Trim().ToLowerInvariant()
    if ($existingTriggers.ContainsKey($tKey)) {
        Write-Output "Skipped existing snippet '$($snip.trigger)'."
        continue
    }
    $cliArgs = @(
        "--data-dir", $DataDir, "--allow-writes", "--json",
        "snippets", "add",
        "--trigger", $snip.trigger,
        "--expansion", $snip.expansion,
        "--category", $snip.category,
        "--format", $snip.format
    )
    & $cli @cliArgs | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Failed to add snippet '$($snip.trigger)'." }
}

Write-Output "=== Dictionary Read-Back ==="
& $cli --data-dir $DataDir --json dict list
if ($LASTEXITCODE -ne 0) { throw "Failed to list dictionary." }

Write-Output ""
Write-Output "=== Snippets Read-Back ==="
& $cli --data-dir $DataDir --json snippets list
if ($LASTEXITCODE -ne 0) { throw "Failed to list snippets." }

if ($isTempDefault -and -not $KeepTemp) {
    Remove-Item -Recurse -Force $DataDir
}
