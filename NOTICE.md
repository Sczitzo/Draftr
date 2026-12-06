Draftr is licensed under the MIT License, Copyright (c) 2026 Sczitzo (https://github.com/Sczitzo/draftr).
The full terms appear in LICENSE.

A packaged copy (package.bat) also carries transcribe.dll 0.4.2 with its ggml libraries
(their licences are in runtime\transcribe-0.4.2-cpu-vulkan\licenses) and the Parakeet
Unified 0.6B Q8_0 model file; their own licences apply to them.

Third-party Rust TLS & WebSocket transport:
- tungstenite v0.30.0 (https://github.com/snapview/tungstenite-rs, MIT OR Apache-2.0 License)
- rustls v0.23.46 (https://github.com/rustls/rustls, Apache-2.0 OR ISC OR MIT License)

Windows tray icon:
- tray-icon v0.27.0 (https://github.com/tauri-apps/tray-icon/tree/tray-icon-v0.27.0, MIT OR Apache-2.0 License)
- muda v0.22.0 (https://github.com/tauri-apps/muda, MIT OR Apache-2.0 License)
- keyboard-types v0.8.3 (https://github.com/rust-windowing/keyboard-types, MIT OR Apache-2.0 License)

Embedded brand font (`assets/fonts/Sora-SemiBold.ttf`, converted to static SemiBold from Google Fonts):
- Sora (https://github.com/sora-xor/sora-font, commit `7f9a9c5d0ccd1c099cfac420aa27133df1c5fdc4`, SIL Open Font License 1.1)

Optional on-demand built-in local AI runtime (downloaded only if requested by the user into `%LOCALAPPDATA%\Draftr\runtimes\llama-cpp\`, run strictly as an isolated child process):
- llama.cpp (https://github.com/ggml-org/llama.cpp, release `b12900`, asset `llama-b12900-bin-win-vulkan-x64.zip`, MIT License)

Optional on-demand built-in local AI GGUF model catalog (downloaded only if requested by the user into `%APPDATA%\Draftr\models\llm\`):
- Qwen2.5-1.5B-Instruct-Q4_K_M.gguf (https://huggingface.co/bartowski/Qwen2.5-1.5B-Instruct-GGUF, upstream https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct, Apache-2.0 License)
- Qwen3-4B-Q4_K_M.gguf (https://huggingface.co/Qwen/Qwen3-4B-GGUF, Apache-2.0 License)
- Qwen2.5-7B-Instruct-Q4_K_M.gguf (https://huggingface.co/bartowski/Qwen2.5-7B-Instruct-GGUF, upstream https://huggingface.co/Qwen/Qwen2.5-7B-Instruct, Apache-2.0 License)

Optional on-demand local Zonos speech engine (launched strictly on demand as an isolated child process from `%LOCALAPPDATA%\Draftr\runtimes\zonos3\` and `%APPDATA%\Draftr\models\zonos3\`):
- ZONOS3-Mini (https://github.com/Zyphra/ZONOS3-Mini, commit `aaa1a9887046592759f950d60931141ff759a5ed`, MIT License)
- ZONOS3-Mini GGUF weights (https://huggingface.co/Zyphra/ZONOS3-Mini, revision `2921b8821772b0bd10a04456863d21abf9d2f283`, MIT License)
