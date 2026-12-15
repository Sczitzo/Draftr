# Draftr Examples

Self-contained PowerShell workflows demonstrating Draftr's headless CLI (`draftr-cli.exe`) and local MCP server (`Draftr.exe mcp`). Every example works offline using isolated sample data so your personal `%APPDATA%\Draftr` folder stays untouched.

## Prerequisites

- **OS:** 64-bit Windows 10 or 11 (Windows PowerShell 5.1+ or PowerShell 7+).
- **Binary:** `draftr-cli.exe` from the [Draftr Windows release ZIP](https://github.com/Sczitzo/draftr/releases/latest) (already included alongside `Draftr.exe`), or built from source with `cargo build --release --locked`.

## Included Examples

| Example | What it does | Path |
| --- | --- | --- |
| **Daily Standup Digest** | Queries sample dictations, meeting notes, and open tasks via `--json` to print a Markdown standup report | [`daily-standup-digest/`](daily-standup-digest/README.md) |
| **MCP Agent Setup** | Generates ready-to-paste MCP client configuration JSON for Claude Desktop, Cursor, Antigravity, or VS Code | [`mcp-agent-setup/`](mcp-agent-setup/README.md) |
| **Vocabulary & Snippets Sync** | Batch-imports team terms and voice snippets into an isolated data directory and verifies read-back | [`vocabulary-and-snippets-sync/`](vocabulary-and-snippets-sync/README.md) |
