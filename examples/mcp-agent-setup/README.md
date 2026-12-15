# Example 2: MCP Agent Setup

Generates the JSON configuration needed to connect Claude Desktop, Cursor, Antigravity, or VS Code to Draftr's built-in stdio MCP server (`Draftr.exe mcp`).

Draftr's MCP server defaults to **read-only mode** so agents can search dictations, list meetings, and read tasks safely. Write tools require explicitly enabling **Allow MCP write tools** inside **Draftr → Settings → Integrations**.

## Run

```powershell
cd examples\mcp-agent-setup
.\setup-mcp.ps1 -Client claude
```

Supported clients: `claude`, `cursor`, `antigravity`, `vscode`.

See [`claude_desktop_config.example.json`](claude_desktop_config.example.json) for a sample snippet.
