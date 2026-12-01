Listen (Rust) is a rebuild of "Listen" by Sczitzo.

Original project and embedded screen files: MIT License, Copyright (c) 2026 Sczitzo.
The full terms appear in LICENSE.

This rebuild uses the original's colours and speech-runtime interface as described in
MECHANICS.md. The name "Listen" and its icon are used with the owner's confirmation.

A packaged copy (package.bat) also carries transcribe.dll 0.4.2 with its ggml libraries
(their licences are in runtime\transcribe-0.4.2-cpu-vulkan\licenses) and the Parakeet
Unified 0.6B Q8_0 model file; their own licences apply to them.

Third-party Rust TLS & WebSocket transport:
- tungstenite v0.30.0 (https://github.com/snapview/tungstenite-rs, MIT OR Apache-2.0 License)
- rustls v0.23.46 (https://github.com/rustls/rustls, Apache-2.0 OR ISC OR MIT License)
