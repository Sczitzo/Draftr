# Example 3: Vocabulary & Snippets Sync

Imports a shared JSON glossary of technical terms and spoken voice snippets into Draftr using `draftr-cli.exe --allow-writes`, then reads them back to confirm persistence.

By default this script writes to a fresh temporary directory (`%TEMP%\draftr-example-glossary`) so it never touches your real `%APPDATA%\Draftr` profile.

## Run

```powershell
cd examples\vocabulary-and-snippets-sync
.\sync-glossary.ps1
```

To apply [`team-glossary.json`](team-glossary.json) to your live Draftr profile (back up `%APPDATA%\Draftr` first; re-running skips existing terms and snippet triggers idempotently):

```powershell
.\sync-glossary.ps1 -DataDir "$env:APPDATA\Draftr" -Force
```
