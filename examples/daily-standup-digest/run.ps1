param(
    [string]$DataDir = (Join-Path $PSScriptRoot "sample-data"),
    [string]$CliPath = ""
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

$dictationsRaw = & $cli --data-dir $DataDir --json dictations search --limit 5
if ($LASTEXITCODE -ne 0) { throw "draftr-cli dictations search failed." }
$dictations = $dictationsRaw | ConvertFrom-Json

$meetingsRaw = & $cli --data-dir $DataDir --json meetings list --limit 3
if ($LASTEXITCODE -ne 0) { throw "draftr-cli meetings list failed." }
$meetings = $meetingsRaw | ConvertFrom-Json

$tasksRaw = & $cli --data-dir $DataDir --json tasks list --status open
if ($LASTEXITCODE -ne 0) { throw "draftr-cli tasks list failed." }
$tasks = $tasksRaw | ConvertFrom-Json

Write-Output "# Daily Standup Digest"
Write-Output ""
Write-Output "## Recent Dictations ($($dictations.returned))"
foreach ($item in $dictations.entries) {
    Write-Output "- [$($item.when) | $($item.app)] $($item.text)"
}

Write-Output ""
Write-Output "## Recent Meetings ($($meetings.returned))"
foreach ($m in $meetings.meetings) {
    Write-Output "- **$($m.title)** ($($m.ts)): $($m.summary_snippet)"
}

Write-Output ""
Write-Output "## Open Tasks ($($tasks.open_count))"
foreach ($t in $tasks.tasks) {
    Write-Output "- [ ] ($($t.priority)) $($t.text) [$($t.source_label)]"
}
