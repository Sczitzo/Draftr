Draftr is licensed under the MIT License, Copyright (c) 2026 Sczitzo (https://github.com/Sczitzo/draftr).
The full terms appear in LICENSE.

A packaged copy (package.bat) also carries `transcribe.dll` v0.6.0 from handy-computer/transcribe.cpp
(https://github.com/handy-computer/transcribe.cpp/releases/tag/v0.6.0, MIT License; its ggml libraries
and licenses are in `runtime\transcribe-0.6.0-cpu-vulkan\licenses`, with backward-compatible `0.4.2`
fallback) and the speech model `cohere-transcribe-2.0-nano-Q8_0.gguf` (https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf,
revision `e964315c3683c5c767418452ccce0819f455ac11`, upstream `CohereLabs/cohere-transcribe-2.0-nano`, Apache-2.0 License, full text
in `models\LICENSE-cohere-transcribe.txt`). Windows downloads up to 1.29.1 came with the Parakeet Unified 0.6B Q8_0 model file instead.

Optional on-demand `transcribe.cpp` speech GGUF model catalog on Windows (downloaded only if requested by the user into `%APPDATA%\Draftr\models\speech\`):
- parakeet-unified-en-0.6b-Q8_0.gguf (https://huggingface.co/handy-computer/parakeet-unified-en-0.6b-gguf, revision `7e948f21b7bdbac698d3318db9d350f1096f3b6c`, upstream `nvidia/parakeet-unified-en-0.6b`, NVIDIA Open Model License — https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-open-model-license/)
- parakeet-ultra-Q8_0.gguf (https://huggingface.co/handy-computer/parakeet-ultra-gguf, revision `a1539be1b849ea7463b88343e5277b373d0c4ea9`, converted to GGUF and Q8_0-quantized without retraining by handy-computer from upstream `moondream/parakeet-ultra` commit `73175eb`, CC-BY-4.0 License — https://creativecommons.org/licenses/by/4.0/)
- cohere-transcribe-2.0-nano-Q8_0.gguf (https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf, revision `e964315c3683c5c767418452ccce0819f455ac11`, upstream `CohereLabs/cohere-transcribe-2.0-nano`, Apache-2.0 License)
- Qwen3-ASR-1.7B-Q5_K_M.gguf (https://huggingface.co/handy-computer/Qwen3-ASR-1.7B-gguf, revision `0e0a596e3959c3f3f2ab7d443a5b6f0f4a4bba6f`, upstream `Qwen/Qwen3-ASR-1.7B`, Apache-2.0 License)

Speech model test scores (`src/speech_picks.json`, made by `tools/update_speech_picks.py`):
- transcribe.cpp model catalog (https://github.com/handy-computer/transcribe.cpp, folder `catalog`, commit `fcdf11ce393741db1bf7a84c9d3b6d74c6684866`, MIT License): published accuracy on the FLEURS recordings, and license names except for the Whisper models, which Draftr downloads from whisper.cpp under the MIT License

Third-party Rust TLS & WebSocket transport:
- tungstenite v0.30.0 (https://github.com/snapview/tungstenite-rs, MIT OR Apache-2.0 License)
- rustls v0.23.46 (https://github.com/rustls/rustls, Apache-2.0 OR ISC OR MIT License)
- ring v0.17.14 (https://github.com/briansmith/ring, Apache-2.0 AND ISC License)
- aws-lc-rs v1.20.0 and aws-lc-sys v0.48.0 (https://github.com/aws/aws-lc-rs, Apache-2.0, ISC, MIT and BSD-3-Clause Licenses), quantum-safe key exchange for cloud AI connections
- webpki-roots v1.0.12 (https://github.com/rustls/webpki-roots, CDLA-Permissive-2.0 License), Mozilla's list of trusted certificate authorities

Windows tray icon:
- tray-icon v0.27.0 (https://github.com/tauri-apps/tray-icon/tree/tray-icon-v0.27.0, MIT OR Apache-2.0 License)
- muda v0.22.0 (https://github.com/tauri-apps/muda, MIT OR Apache-2.0 License)
- keyboard-types v0.8.3 (https://github.com/rust-windowing/keyboard-types, MIT OR Apache-2.0 License)

Embedded brand font (`assets/fonts/Sora-SemiBold.ttf`, converted to static SemiBold from Google Fonts):
- Sora (https://github.com/sora-xor/sora-font, commit `7f9a9c5d0ccd1c099cfac420aa27133df1c5fdc4`, SIL Open Font License 1.1)

First launch:
- ab_glyph v0.2.32 (https://github.com/alexheretic/ab-glyph, Apache-2.0 License) draws the words in the ruled lines. egui already used it.
- Greetings and sentences in six scripts (`assets/first-launch/*.png`), drawn as pictures from Noto Sans, Noto Sans Arabic, Devanagari, JP, KR and SC (https://github.com/google/fonts, commit `d50d12f162efc7bde4ce60f64b03949c56c9f317`, folder `ofl`, SIL Open Font License 1.1). The fonts themselves don't ship.

Embedded sound recordings for the Command deck and The Line styles (`assets/sounds/*.wav`, cut, tuned and mixed for Draftr; both sources are public domain under CC0 1.0):
- Versilian Community Sample Library (https://github.com/sgossner/VCSL, commit `c1ea7bcc3c7309650ab0da9d15c9cd1fbc4a4c7e`, CC0 1.0): hand chimes, wine glasses, marimba, ocarina
- Fantasy Accessory SFX Library by janschupke (https://opengameart.org/content/fantasy-accessory-sfx-library, `accessory.zip`, SHA-256 `1d1166b2469be771d8894cd77ffcd6d500bcb676e2b6cb1c9cecacf97e957217`, CC0 1.0): glass vials, glass and clay bottles, wooden bowl

Optional on-demand built-in local AI runtime (downloaded only if requested by the user into `%LOCALAPPDATA%\Draftr\runtimes\llama-cpp\`, run strictly as an isolated child process):
- llama.cpp (https://github.com/ggml-org/llama.cpp, release `b12900`, asset `llama-b12900-bin-win-vulkan-x64.zip`, MIT License)

Optional on-demand built-in local AI GGUF model catalog (downloaded only if requested by the user into `%APPDATA%\Draftr\models\llm\` or `~/Library/Application Support/Draftr/models/llm/`):
- Qwen2.5-1.5B-Instruct-Q4_K_M.gguf (https://huggingface.co/bartowski/Qwen2.5-1.5B-Instruct-GGUF, upstream https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct, Apache-2.0 License)
- Qwen3-4B-Q4_K_M.gguf (https://huggingface.co/Qwen/Qwen3-4B-GGUF, Apache-2.0 License)
- Qwen2.5-7B-Instruct-Q4_K_M.gguf (https://huggingface.co/bartowski/Qwen2.5-7B-Instruct-GGUF, upstream https://huggingface.co/Qwen/Qwen2.5-7B-Instruct, Apache-2.0 License)
- Qwen_Qwen3.5-2B-Q4_K_M.gguf (https://huggingface.co/bartowski/Qwen_Qwen3.5-2B-GGUF, upstream https://huggingface.co/Qwen/Qwen3.5-2B, Apache-2.0 License)
- granite-4.0-h-micro-Q4_K_M.gguf (https://huggingface.co/ibm-granite/granite-4.0-h-micro-GGUF, upstream https://huggingface.co/ibm-granite/granite-4.0-h-micro, Apache-2.0 License)

Optional on-demand local Zonos speech engine (launched strictly on demand as an isolated child process from `%LOCALAPPDATA%\Draftr\runtimes\zonos3\` or `~/Library/Application Support/Draftr/runtimes/zonos3/` and `%APPDATA%\Draftr\models\zonos3\` or `~/Library/Application Support/Draftr/models/zonos3/`):
- ZONOS3-Mini (https://github.com/Zyphra/ZONOS3-Mini, commit `aaa1a9887046592759f950d60931141ff759a5ed`, MIT License)
- ZONOS3-Mini GGUF weights (https://huggingface.co/Zyphra/ZONOS3-Mini, revision `2921b8821772b0bd10a04456863d21abf9d2f283`, MIT License)

macOS platform dependencies (`aarch64-apple-darwin`, MIT / Apache-2.0):
- libc v0.2.191 (https://github.com/rust-lang/libc, MIT OR Apache-2.0 License)
- objc2 v0.6.5, objc2-foundation v0.3.2, objc2-app-kit v0.3.2, block2 v0.6.2 (https://github.com/madsmtm/objc2, MIT License)
- whisper.cpp (https://github.com/ggml-org/whisper.cpp, release `v1.9.6`, MIT License; compiled statically with Metal support as `Draftr.app/Contents/Helpers/draftr-whisper-worker`)
- Apple SpeechAnalyzer / SpeechTranscriber (macOS 26+ Apple OS system framework helper `draftr-apple-speech` compiled from `tools/macos/draftr_apple_speech.swift`, Apple SDK frameworks only)
- Optional native Qwen3-ASR 0.6B speech engine (`~/Library/Application Support/Draftr/runtimes/qwen3-asr/draftr-qwen3-asr-server` and `models/speech/qwen3-asr-0.6b/`):
  - antirez/qwen-asr (https://github.com/antirez/qwen-asr, commit `924694251d9e0f18e5d86bbd06aa3ab5f870002d`, MIT License)
  - Qwen/Qwen3-ASR-0.6B (https://huggingface.co/Qwen/Qwen3-ASR-0.6B, commit `5eb144179a02acc5e5ba31e748d22b0cf3e303b0`, Apache-2.0 License)
