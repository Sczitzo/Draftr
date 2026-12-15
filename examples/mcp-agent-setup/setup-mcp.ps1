param(
    [ValidateSet("claude", "cursor", "antigravity", "vscode")]
    [string]$Client = "claude",
    [string]$DraftrExe = "",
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
if ($DraftrExe) {
    & $cli mcp-config $Client --exe $DraftrExe
} else {
    & $cli mcp-config $Client
}
if ($LASTEXITCODE -ne 0) { throw "draftr-cli mcp-config failed." }
