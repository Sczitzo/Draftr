# Example 1: Daily Standup Digest

Reads local dictations, meeting summaries, and unified open tasks via `draftr-cli.exe --json` and formats a clean Markdown standup summary. By default it points `--data-dir` at [`sample-data/`](sample-data/) so it runs safely on any machine with zero prior dictation history.

## Run

```powershell
cd examples\daily-standup-digest
.\run.ps1
```

To run against your own live Draftr data instead of the bundled sample data:

```powershell
.\run.ps1 -DataDir "$env:APPDATA\Draftr"
```
