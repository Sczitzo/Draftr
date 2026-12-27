@echo off
rem Package Draftr (Rust build) with its speech runtime and model into dist\Draftr,
rem ready to run locally or zip for GitHub Releases.
setlocal
cd /d "%~dp0"

set "OUT=dist\Draftr"
set "RUNTIME=%LOCALAPPDATA%\Draftr\runtimes\transcribe-0.6.0-cpu-vulkan"
if not exist "%RUNTIME%\transcribe.dll" (
  if exist "%OUT%\runtime\transcribe-0.6.0-cpu-vulkan\transcribe.dll" (
    set "RUNTIME=%CD%\%OUT%\runtime\transcribe-0.6.0-cpu-vulkan"
  )
)

set "MODEL=%USERPROFILE%\.cache\huggingface\hub\models--handy-computer--cohere-transcribe-2.0-nano-gguf\snapshots\e964315c3683c5c767418452ccce0819f455ac11\cohere-transcribe-2.0-nano-Q8_0.gguf"
if not exist "%MODEL%" (
  if exist "%OUT%\models\cohere-transcribe-2.0-nano-Q8_0.gguf" (
    set "MODEL=%CD%\%OUT%\models\cohere-transcribe-2.0-nano-Q8_0.gguf"
  )
)
if not exist "%MODEL%" (
  if exist "%APPDATA%\Draftr\models\speech\cohere-transcribe-2.0-nano-Q8_0.gguf" (
    set "MODEL=%APPDATA%\Draftr\models\speech\cohere-transcribe-2.0-nano-Q8_0.gguf"
  )
)

if not exist "%RUNTIME%\transcribe.dll" (
  echo Speech runtime not found at "%RUNTIME%".
  echo Place transcribe-0.6.0-cpu-vulkan in %%LOCALAPPDATA%%\Draftr\runtimes\ or dist\Draftr\runtime\.
  exit /b 1
)
powershell -NoProfile -Command "$p = Join-Path $env:RUNTIME 'contract.json'; if (-not (Test-Path $p)) { Write-Error 'Missing contract.json in speech runtime'; exit 1 }; $c = Get-Content -Raw $p | ConvertFrom-Json; if ($c.version -ne '0.6.0' -or $c.header_hash -ne 'bbf5386cbd965136') { Write-Error ('Unexpected transcribe.cpp contract: version=' + $c.version + ' header_hash=' + $c.header_hash); exit 1 }" || exit /b 1
if not exist "%MODEL%" (
  echo Speech model not found at "%MODEL%".
  echo Install Cohere Transcribe 2.0 Nano in Draftr's settings, or download cohere-transcribe-2.0-nano-Q8_0.gguf into dist\Draftr\models\.
  exit /b 1
)
powershell -NoProfile -Command "if ((Get-FileHash -Algorithm SHA256 -LiteralPath $env:MODEL).Hash -ne '2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89') { Write-Error 'The speech model is not the expected file'; exit 1 }" || exit /b 1

cargo build --release --locked --manifest-path tools\live-input-service\Cargo.toml --target-dir target || exit /b 1
cargo build --release --locked --manifest-path tools\live-input-setup\Cargo.toml --target-dir target || exit /b 1
rem Embed these exact sidecars so the signed standalone update carries the optional setup.
set "DRAFTR_LIVE_INPUT_PAYLOAD_DIR=%CD%\target\release"
cargo build --release --locked --target-dir target || exit /b 1

set "STAGE=dist\_stage_Draftr"
if exist "%STAGE%" rmdir /s /q "%STAGE%"
mkdir "%STAGE%\runtime\transcribe-0.6.0-cpu-vulkan" "%STAGE%\models" || exit /b 1
copy /y "target\release\draftr.exe" "%STAGE%\Draftr.exe" >nul || exit /b 1
copy /y "target\release\draftr-cli.exe" "%STAGE%\draftr-cli.exe" >nul || exit /b 1
copy /y "target\release\draftr-live-input-setup.exe" "%STAGE%\draftr-live-input-setup.exe" >nul || exit /b 1
copy /y "target\release\draftr_live_input_service.dll" "%STAGE%\draftr_live_input_service.dll" >nul || exit /b 1
xcopy /e /i /q /y "%RUNTIME%" "%STAGE%\runtime\transcribe-0.6.0-cpu-vulkan" >nul || exit /b 1
copy /y "%MODEL%" "%STAGE%\models\" >nul || exit /b 1
copy /y NOTICE.md "%STAGE%\" >nul || exit /b 1
copy /y LICENSE "%STAGE%\" >nul || exit /b 1
rem The speech model's own licence travels with it.
copy /y licenses\Apache-2.0.txt "%STAGE%\models\LICENSE-cohere-transcribe.txt" >nul || exit /b 1
powershell -NoProfile -Command "foreach ($name in @('draftr-live-input-setup.exe','draftr_live_input_service.dll')) { if ((Get-FileHash ('target\release\' + $name)).Hash -ne (Get-FileHash ('%STAGE%\' + $name)).Hash) { throw ('Windows input package hash mismatch: ' + $name) } }" || exit /b 1

set "OLD_OUT=dist\_old_Draftr"
if exist "%OLD_OUT%" rmdir /s /q "%OLD_OUT%" >nul 2>nul
if exist "%OUT%" (
  move /y "%OUT%" "%OLD_OUT%" >nul 2>nul || (
    echo ERROR: "%OUT%" is currently in use ^(close Draftr.exe first^). Left "%OUT%" untouched.
    rmdir /s /q "%STAGE%" >nul 2>nul
    exit /b 1
  )
)
move /y "%STAGE%" "%OUT%" >nul || exit /b 1
if exist "%OLD_OUT%" rmdir /s /q "%OLD_OUT%" >nul 2>nul

rem Also copy standalone Draftr.exe and draftr-cli.exe, verify SHA-256 against target\release,
rem and sign update-manifest.json for GitHub Releases when a release signing key is available.
copy /y "%OUT%\Draftr.exe" "dist\Draftr.exe" >nul || exit /b 1
copy /y "%OUT%\draftr-cli.exe" "dist\draftr-cli.exe" >nul || exit /b 1
powershell -NoProfile -Command "$src = (Get-FileHash -Algorithm SHA256 'target\release\draftr.exe').Hash; $pkg = (Get-FileHash -Algorithm SHA256 '%OUT%\Draftr.exe').Hash; $standalone = (Get-FileHash -Algorithm SHA256 'dist\Draftr.exe').Hash; $cliSrc = (Get-FileHash -Algorithm SHA256 'target\release\draftr-cli.exe').Hash; $cliPkg = (Get-FileHash -Algorithm SHA256 '%OUT%\draftr-cli.exe').Hash; $cliStandalone = (Get-FileHash -Algorithm SHA256 'dist\draftr-cli.exe').Hash; if ($src -ne $pkg -or $src -ne $standalone -or $cliSrc -ne $cliPkg -or $cliSrc -ne $cliStandalone) { Write-Error 'SHA-256 mismatch against target\release binaries'; exit 1 }" || exit /b 1

set "KEY_FILE=%USERPROFILE%\.draftr-release-key.b64"
if defined DRAFTR_UPDATE_SIGNING_KEY (
  "target\release\draftr-sign.exe" sign --asset Draftr.exe --exe "dist\Draftr.exe" --cli-exe "dist\draftr-cli.exe" --out "dist\update-manifest.json" || exit /b 1
  "target\release\draftr-sign.exe" verify --manifest "dist\update-manifest.json" --exe "dist\Draftr.exe" --cli-exe "dist\draftr-cli.exe" || exit /b 1
) else if exist "%KEY_FILE%" (
  "target\release\draftr-sign.exe" sign --key "%KEY_FILE%" --asset Draftr.exe --exe "dist\Draftr.exe" --cli-exe "dist\draftr-cli.exe" --out "dist\update-manifest.json" || exit /b 1
  "target\release\draftr-sign.exe" verify --manifest "dist\update-manifest.json" --exe "dist\Draftr.exe" --cli-exe "dist\draftr-cli.exe" || exit /b 1
) else (
  echo Note: no release signing key found; skipped dist\update-manifest.json.
)

echo Packaged into %CD%\%OUT%
dir /s "%OUT%" | findstr /r /c:"File(s)"
exit /b 0
