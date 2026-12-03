Draftr is licensed under the MIT License, Copyright (c) 2026 Sczitzo (https://github.com/Sczitzo/draftr).
The full terms appear in LICENSE.

A packaged copy (package.bat) also carries transcribe.dll 0.4.2 with its ggml libraries
(their licences are in runtime\transcribe-0.4.2-cpu-vulkan\licenses) and the Parakeet
Unified 0.6B Q8_0 model file; their own licences apply to them.

Third-party Rust TLS & WebSocket transport:
- tungstenite v0.30.0 (https://github.com/snapview/tungstenite-rs, MIT OR Apache-2.0 License)
- rustls v0.23.46 (https://github.com/rustls/rustls, Apache-2.0 OR ISC OR MIT License)

Embedded brand font (`assets/fonts/Sora-SemiBold.ttf`, converted to static SemiBold from Google Fonts):
- Sora (https://github.com/sora-xor/sora-font, commit `7f9a9c5d0ccd1c099cfac420aa27133df1c5fdc4`, SIL Open Font License 1.1)

Optional on-demand built-in local AI runtime (downloaded only if requested by the user into `%LOCALAPPDATA%\Draftr\runtimes\llama-cpp\`, run strictly as an isolated child process):
- llama.cpp (https://github.com/ggml-org/llama.cpp, release `b12900`, asset `llama-b12900-bin-win-vulkan-x64.zip`, MIT License)

Optional on-demand built-in local AI GGUF model catalog (downloaded only if requested by the user into `%APPDATA%\Draftr\models\llm\`):
- Qwen2.5-1.5B-Instruct-Q4_K_M.gguf (https://huggingface.co/bartowski/Qwen2.5-1.5B-Instruct-GGUF, upstream https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct, Apache-2.0 License)
- Qwen3-4B-Q4_K_M.gguf (https://huggingface.co/Qwen/Qwen3-4B-GGUF, Apache-2.0 License)
- Qwen2.5-7B-Instruct-Q4_K_M.gguf (https://huggingface.co/bartowski/Qwen2.5-7B-Instruct-GGUF, upstream https://huggingface.co/Qwen/Qwen2.5-7B-Instruct, Apache-2.0 License)
- granite-4.0-h-1b-Q4_K_M.gguf (https://huggingface.co/ibm-granite/granite-4.0-h-1b-GGUF, upstream https://huggingface.co/ibm-granite/granite-4.0-h-1b, Apache-2.0 License)
- Qwen_Qwen3.5-2B-Q4_K_M.gguf (https://huggingface.co/bartowski/Qwen_Qwen3.5-2B-GGUF, upstream https://huggingface.co/Qwen/Qwen3.5-2B, Apache-2.0 License)
- granite-4.0-h-micro-Q4_K_M.gguf (https://huggingface.co/ibm-granite/granite-4.0-h-micro-GGUF, upstream https://huggingface.co/ibm-granite/granite-4.0-h-micro, Apache-2.0 License)

Optional macOS native speech-to-text runtimes and models (installed externally into `~/Library/Application Support/Draftr/runtimes/` and `~/Library/Application Support/Draftr/models/speech/`, never bundled in this repository):
- Apple SpeechAnalyzer helper (`tools/macos/draftr_apple_speech.swift`, compiled on macOS to `draftr-apple-speech`): links only Apple OS frameworks (`Foundation`, `Speech`, `AVFoundation`, `Darwin`) with zero third-party dependencies.
- Moonshine Voice v0.1.6 runtime (`https://github.com/moonshine-ai/moonshine/releases/tag/v0.1.6`, extracted from `moonshine_voice-0.1.6-py3-none-macosx_15_0_arm64.whl`: `libmoonshine.dylib`, `libonnxruntime.1.23.2.dylib`), MIT License (`https://github.com/moonshine-ai/moonshine/blob/v0.1.6/LICENSE`; upstream `onnxruntime` MIT, `kaldi-native-fbank` v1.22.3 Apache-2.0, `kissfft` v131.1.0 BSD-3-Clause, `utf8proc` v2.9.0 MIT, `nlohmann/json` MIT). Note: upstream's prebuilt `libonnxruntime.1.23.2.dylib` inside the optional external Moonshine runtime compiles `Eigen` 3.4.0 (MPL-2.0); neither `libonnxruntime` nor Eigen is ever bundled in this repository.
- Moonshine v2 Medium (`medium-streaming-en`, `quantized_26_11_02`, `https://download.moonshine.ai/model/medium-streaming-en/quantized_26_11_02`, upstream `https://huggingface.co/moonshine-ai/moonshine-streaming-medium`), MIT License (`https://github.com/moonshine-ai/moonshine/blob/v0.1.6/LICENSE`).
- Qwen3-ASR persistent server (`tools/macos/qwen3-asr/`): built from `antirez/qwen-asr` (`https://github.com/antirez/qwen-asr`, commit `924694251d9e0f18e5d86bbd06aa3ab5f870002d`, MIT License) linked against Apple `Accelerate`.
- Qwen3-ASR 0.6B weights (`https://huggingface.co/Qwen/Qwen3-ASR-0.6B`, commit `5eb144179a02acc5e5ba31e748d22b0cf3e303b0`), Apache-2.0 License.
