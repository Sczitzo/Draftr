# Draftr Feature Audit Queue (New-User Journey Order)

Audit strictly in order (`1` → `13`), one feature per checkpoint, unless the owner explicitly redirects to a specific feature.

| # | Feature Area | UI (`--page` / Surface) | Mapped Files | Risk Tier & Escalation |
|---|---|---|---|---|
| 1 | First-Run Onboarding, Spotlight Tour & Setup | UI (`dictate` + tour modal) | `src/tour.rs`, `src/ui/tour_overlay.rs`, `src/models.rs`, `src/ui/help.rs` | Standard |
| 2 | Core Dictation, Hotkeys, Lantern, System Tray & Cross-App Paste/Recovery | UI (`--screenshot-lantern` + Tray + Desk/Compact) | `src/engine.rs`, `src/speech.rs`, `src/winput.rs`, `src/clipboard_paste.rs`, `src/lantern.rs`, `src/lantern_anim.rs`, `src/lantern_style.rs`, `src/tray.rs`, `src/media_duck.rs`, `src/audio.rs` | **[High-Risk]** Run `/paseo-advisor` + `security-audit` |
| 3 | Home (`Page::Dictate`) & Audio File Import | UI (`--page dictate`) | `src/ui/dictate_lab.rs`, `src/file_import.rs`, `src/dashboard_state.rs` | Standard |
| 4 | Writing Preferences / Style & Auto-Cleanup | UI (`--page settings` Voice & AI) | `src/style_profile.rs`, `src/app_tone.rs`, `src/cleanup.rs`, `src/formatting.rs`, `src/local_llm.rs`, `src/ui/settings.rs` | **[High-Risk]** Run `/paseo-advisor` + `security-audit` |
| 5 | Dictionary & Snippets (`Page::Dictionary`) | UI (`--page dictionary`) | `src/dictionary.rs`, `src/snippets.rs`, `src/ui/personalize.rs` | Standard |
| 6 | Writing Workspace — Rewrite Text (`Page::Transforms`) & Command Mode | UI (`--page transforms`) | `src/transforms.rs`, `src/command_mode.rs`, `src/ui/transform_editor.rs` | Standard |
| 7 | Writing Workspace — Prompt Lab (`Page::Lab`) | UI (`--page lab`) | `src/workspace.rs`, `src/ui/dictate_lab.rs`, `src/cleanup.rs`, `src/xml_guard.rs` | Standard (`security-audit` on XML guard) |
| 8 | Meetings (`Page::Meetings`) & Call Detection | UI (`--page meetings`) | `src/meeting.rs`, `src/meeting_qa.rs`, `src/call_detect.rs`, `src/ui/meetings_history.rs` | Standard |
| 9 | Screen Assistant | UI (`--screenshot-lantern` + Home CTA) | `src/screen_capture.rs`, `src/gemini_live.rs`, `src/tts.rs` | **[High-Risk]** Privacy/network (`security-audit` + `/paseo-advisor`) |
| 10 | Insights, History & Voice Profile (`Page::Insights`) | UI (`--page insights`) | `src/insights.rs`, `src/voice_profile.rs`, `src/ui/insights_view.rs`, `src/storage.rs`, `src/history_icon.rs` | Standard |
| 11 | Scratchpad & Tasks (`Page::Scratchpad`, `Page::Tasks`) | UI (`--page scratchpad`, `tasks`) | `src/scratchpad.rs`, `src/tasks.rs`, `src/ui/scratchpad_tasks.rs`, `src/mcp.rs`, `src/storage.rs` | Standard (`security-audit` on MCP/storage) |
| 12 | Settings (Appearance/18 Themes, Hotkeys, Models, Integrations), Help & Diagnostics | UI (`--page settings`, `help`) | `src/ui/settings.rs`, `src/ui/help.rs`, `src/theme.rs`, `src/diagnostics.rs`, `src/release_notes.rs` | Standard (verify 18 themes & Compact bounds) |
| 13 | Platform & Power Interfaces (Updater, `draftr-cli`, MCP, Deep Links, Vibe Coding) | Headless / CLI / IPC | `src/updater.rs`, `src/bin/draftr_sign.rs`, `src/bin/draftr_cli.rs`, `src/mcp.rs`, `src/deeplink.rs`, `src/vibe_code.rs`, `src/automation.rs`, `package.bat` | **[High-Risk]** Run `/paseo-advisor` + `security-audit` |
