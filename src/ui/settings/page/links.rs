//! Paid AI, and Connections: everything that reaches outside Draftr.
use super::*;

pub(super) const DEFS: &[Def] = &[
    def("cloud", Group::PaidAi, "Allow paid AI", "cloud api permission cost internet online anthropic openai gemini elevenlabs", cloud),
    def("keys", Group::PaidAi, "My keys", "api key environment variable secret token paste anthropic claude openai gemini elevenlabs", keys),
    def("models", Group::PaidAi, "Which models", "cloud model claude haiku sonnet opus gpt gemini flash", which_models).more(),
    def("prompt-lab-ai", Group::PaidAi, "AI for Prompt Lab", "prompt target writing checking provider engine judge model", |ui, cx| {
        speech::elsewhere(ui, cx, "AI for Prompt Lab", "Who writes, who checks, and what the prompt is for", FeatureWindow::PromptLab, "lab.cloud");
    })
    .search(),
    def("agents", Group::Connections, "Let an AI agent read my Draftr", "mcp claude desktop cursor antigravity vscode config json server tools", agents).tour(&["settings.integrations"]),
    def("agent-test", Group::Connections, "Test the connection", "mcp handshake check", agent_test).tour(&["settings.mcp_test"]),
    def("agent-changes", Group::Connections, "Let agents make changes", "mcp cli allow writes permission write tools", agent_changes),
    def("calls", Group::Connections, "Tell me when a call starts", "call auto detect zoom teams meet discord slack", calls).tour(&["settings.calls"]),
    def("coding", Group::Connections, "Coding file names", "vibe coding workspace symbols @file repo folder code index", coding).more(),
    def("toolbox", Group::Connections, "My toolbox file", "toolbox my tools commands plugins skills markdown cheat sheet slash", toolbox).more(),
    def("live-typing", Group::Talking, "Live typing in text boxes", "codex live dictation text fields windows input setup", live_typing).more().also(Group::Connections).tour(&["settings.live_setup"]),
    def("command-line", Group::Connections, "Command line", "cli draftr-cli powershell terminal json script", command_line).more(),
    def("links", Group::Connections, "draftr:// links", "deep links protocol url scheme bookmark register", links).more(),
];

fn cloud(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let s = cx.view.settings;
    let small = if s.cloud_enabled { "I send your words only when you pick one of these. They bill you directly" } else { "Off. None of your words go to a paid AI" };
    if let Some(on) = cx.toggle(ui, "Allow paid AI", small, s.cloud_enabled) {
        cx.out.push(UiAction::SetCloudEnabled(on));
    }
    if !s.cloud_enabled && (s.prompt_engine != PromptProvider::Local || s.prompt_judge != PromptProvider::Local) {
        cx.warn(ui, "Prompt Lab is set to use a paid AI. It needs this on, or pick a local AI in its Options.");
    }
}

fn keys(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let small = if cfg!(windows) {
        "Kept in your Windows account settings. Never in Draftr's files, logs or reports"
    } else {
        cleanup::api_key_storage_hint()
    };
    cx.row(ui, "My keys", small, row_width(ui, &["Look again"]), |ui, cx| {
        if cx.button(ui, "Look again", "Look for keys again", true, "").clicked() {
            cx.out.push(UiAction::RefreshApiKeys);
        }
    });
    let (claude, openai, gemini) = cx.view.api_keys_present;
    let saved = [claude, openai, gemini, cx.view.elevenlabs_key_present];
    for (i, &(var, who)) in cleanup::API_KEY_ENV_VARS.iter().enumerate() {
        cx.line(ui);
        one_key(ui, cx, i, var, who, saved[i]);
    }
    if let Some((says, failed)) = cx.st.api_key_status.clone() {
        if failed {
            cx.warn(ui, &says);
        } else {
            note(ui, cx.p, &says);
            ui.add_space(8.0);
        }
    }
}

fn one_key(ui: &mut Ui, cx: &mut Cx<'_, '_>, i: usize, var: &str, who: &str, saved: bool) {
    let open = cx.st.api_key_editor_open[i] || !cx.st.api_key_inputs[i].trim().is_empty();
    let edit = match (open, saved) {
        (true, _) => "Close",
        (false, true) => "Replace",
        (false, false) => "Type it",
    };
    let close = |st: &mut SettingsUiState| {
        st.api_key_inputs[i].clear();
        st.api_key_editor_open[i] = false;
        st.api_key_reveal[i] = false;
    };
    let labels: Vec<&str> = ["Paste", edit].into_iter().chain(saved.then_some("Remove")).collect();
    let small = format!("{}. {var}", if saved { "Saved" } else { "Not added yet" });
    cx.row(ui, who, &small, row_width(ui, &labels), |ui, cx| {
        if cx.button(ui, "Paste", &format!("Paste a key for {who}"), true, "").clicked() {
            cx.out.push(UiAction::PasteApiKeyEnv { var_name: var.to_owned() });
        }
        if cx.button(ui, edit, &format!("{edit}: {who} key"), true, "").clicked() {
            if open {
                close(cx.st);
            } else {
                cx.st.api_key_editor_open[i] = true;
            }
        }
        if saved && cx.button(ui, "Remove", &format!("Remove the {who} key"), true, "").clicked() {
            cx.st.page.ask_key = Some(i);
        }
    });
    if cx.st.page.ask_key == Some(i) {
        if saved {
            if let Some(yes) = cx.sure(ui, &format!("Remove your {who} key?"), "I'll stop using it. You can add it again later.", "Remove it") {
                cx.st.page.ask_key = None;
                if yes {
                    cx.out.push(UiAction::RemoveApiKeyEnv(var.to_owned()));
                }
            }
        } else {
            cx.st.page.ask_key = None;
        }
    }
    if !open {
        return;
    }
    let show = if cx.st.api_key_reveal[i] { "Hide" } else { "Show" };
    buttons(ui, |ui| {
        let width = (ui.available_width() - row_width(ui, &[show, "Save"]) - GAP).clamp(160.0, 320.0);
        let hidden = !cx.st.api_key_reveal[i];
        let field = look::secret(ui, cx.p, Id::new(("settings_api_key_input", var)), &mut cx.st.api_key_inputs[i], &format!("{who} key"), "Paste the key here", width, hidden);
        let ready = !cx.st.api_key_inputs[i].trim().is_empty();
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if cx.button(ui, show, &format!("{show} the {who} key"), true, "").clicked() {
            cx.st.api_key_reveal[i] = hidden;
        }
        if look::named_button(ui, cx.p, "Save", &format!("Save the {who} key"), Kind::Main, ready, "").clicked() || (enter && ready) {
            cx.out.push(UiAction::SaveApiKeyEnv { var_name: var.to_owned(), value: cx.st.api_key_inputs[i].clone() });
        }
    });
    ui.add_space(12.0);
}

/// The AI companies whose model you can pick.
#[derive(Clone, Copy)]
pub(super) enum Cloud {
    Live,
    Claude,
    OpenAi,
    Gemini,
}

impl Cloud {
    fn name(self) -> &'static str {
        match self {
            Self::Live => "Gemini Live model",
            Self::Claude => "Claude model",
            Self::OpenAi => "OpenAI model",
            Self::Gemini => "Gemini model",
        }
    }

    fn list(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Live => &crate::gemini_live::GEMINI_LIVE_MODEL_PRESETS,
            Self::Claude => CLAUDE_MODEL_PRESETS,
            Self::OpenAi => OPENAI_MODEL_PRESETS,
            Self::Gemini => GEMINI_MODEL_PRESETS,
        }
    }

    fn now(self, s: &crate::storage::Settings) -> &str {
        match self {
            Self::Live => &s.assistant_live_model,
            Self::Claude => &s.claude_model,
            Self::OpenAi => &s.openai_model,
            Self::Gemini => &s.gemini_model,
        }
    }

    /// The name you typed, what is wrong with it, and whether you are typing one.
    fn typed(self, st: &mut SettingsUiState) -> (&mut String, &Option<String>, &mut bool) {
        match self {
            Self::Live => (&mut st.assistant_live_model_input, &st.assistant_live_model_error, &mut st.assistant_live_model_custom_open),
            Self::Claude => (&mut st.claude_model_input, &st.claude_model_error, &mut st.claude_custom_open),
            Self::OpenAi => (&mut st.openai_model_input, &st.openai_model_error, &mut st.openai_custom_open),
            Self::Gemini => (&mut st.gemini_model_input, &st.gemini_model_error, &mut st.gemini_custom_open),
        }
    }

    fn set(self, id: String) -> UiAction {
        match self {
            Self::Live => UiAction::SetAssistantLiveModel(id),
            Self::Claude => UiAction::SetClaudeModel(id),
            Self::OpenAi => UiAction::SetOpenAiModel(id),
            Self::Gemini => UiAction::SetGeminiModel(id),
        }
    }

    fn keep(self) -> UiAction {
        match self {
            Self::Live => UiAction::FlushAssistantLiveModel,
            Self::Claude => UiAction::FlushClaudeModel,
            Self::OpenAi => UiAction::FlushOpenAiModel,
            Self::Gemini => UiAction::FlushGeminiModel,
        }
    }
}

/// Which model a company uses: one from the list, or any other by its name.
pub(super) fn model_name(ui: &mut Ui, cx: &mut Cx<'_, '_>, cloud: Cloud) {
    let name = cloud.name();
    let list = cloud.list();
    let saved = cloud.now(cx.view.settings);
    // An empty name means the first Live model.
    let now = if saved.trim().is_empty() { list[0].0 } else { saved };
    let known = list.iter().find(|l| l.0 == now);
    let (_, wrong, typing) = cloud.typed(cx.st);
    let own = *typing || wrong.is_some() || known.is_none();
    let label = known.filter(|_| !own).map_or("Another one", |l| l.1);
    let small = if matches!(cloud, Cloud::Live) { "Used when Gemini Live answers" } else { "" };
    cx.row(ui, name, small, 220.0, |ui, cx| {
        look::pick(ui, cx.p, ("settings-model", name), name, label, 220.0, |ui| {
            for &(id, words) in list {
                let on = !own && id == now;
                if ui.selectable_label(on, words).clicked() && !on {
                    let (input, _, typing) = cloud.typed(cx.st);
                    *typing = false;
                    *input = id.to_owned();
                    cx.out.extend([cloud.set(id.to_owned()), cloud.keep()]);
                }
            }
            if ui.selectable_label(own, "Another one").clicked() {
                *cloud.typed(cx.st).2 = true;
            }
        });
    });
    if !own {
        return;
    }
    cx.row(ui, "Model name", "Exactly as the company writes it", 220.0, |ui, cx| {
        let p = cx.p;
        let (input, wrong, typing) = cloud.typed(cx.st);
        let field = look::field(ui, p, Id::new(("settings-model-name", name)), input, &format!("{name}, by name"), list[0].0, 220.0);
        if field.has_focus() {
            *typing = true;
        }
        if field.changed() {
            cx.out.push(cloud.set(input.clone()));
        }
        if field.lost_focus() {
            cx.out.push(cloud.keep());
        } else if !field.has_focus() && wrong.is_none() && input != saved {
            *input = saved.to_owned();
        }
    });
    if let Some(why) = cloud.typed(cx.st).1.clone() {
        cx.warn(ui, &why);
    }
}

fn which_models(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if !cx.view.settings.cloud_enabled {
        ui.add_space(11.0);
        note(ui, cx.p, "Turn on paid AI to use these.");
    }
    for (i, cloud) in [Cloud::Claude, Cloud::OpenAi, Cloud::Gemini].into_iter().enumerate() {
        if i > 0 {
            cx.line(ui);
        }
        model_name(ui, cx, cloud);
    }
}

fn agents(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let labels: Vec<&str> = MCP_CLIENT_BUTTONS.iter().map(|c| c.1).collect();
    let small = "Copy the setup and paste it into your app. It works even when Draftr is closed";
    cx.row(ui, "Let an AI agent read my Draftr", small, row_width(ui, &labels), |ui, cx| {
        for &(id, label) in MCP_CLIENT_BUTTONS {
            if cx.button(ui, label, &format!("Copy the setup for {label}"), true, "").clicked() {
                cx.st.mcp_client_tab = id.to_owned();
                cx.out.push(UiAction::CopyMcpConfig(id.to_owned()));
            }
        }
    });
    let open = cx.st.page.setup_text;
    if look::button(ui, cx.p, if open { "Hide the setup text" } else { "Show the setup text" }, Kind::Plain, true, "").clicked() {
        cx.st.page.setup_text = !open;
    }
    ui.add_space(12.0);
    if !open {
        return;
    }
    let now = MCP_CLIENT_BUTTONS.iter().find(|c| c.0 == cx.st.mcp_client_tab).unwrap_or(&MCP_CLIENT_BUTTONS[0]).0;
    if let Some(id) = cx.choose(ui, "Setup for", "", MCP_CLIENT_BUTTONS, now) {
        cx.st.mcp_client_tab = id.to_owned();
    }
    let p = cx.p;
    look::boxed(ui, p, |ui| code(ui, p, &automation::mcp_client_config_json(now, &resolve_draftr_exe_path())));
    ui.add_space(12.0);
}

/// Text that has to be exactly this, like a command.
fn code(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).monospace().size(13.0).color(p.fg)).wrap());
}

fn agent_test(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let running = cx.st.mcp_test_running;
    let small = match &cx.st.mcp_test_status {
        _ if running => "Testing",
        Some(Ok(says)) => says.as_str(),
        _ => "I ask Draftr the way an agent would",
    }
    .to_owned();
    cx.row(ui, "Test the connection", &small, row_width(ui, &["Test it"]), |ui, cx| {
        if cx.button(ui, "Test it", "Test the connection", !running, "").clicked() {
            cx.out.push(UiAction::TestMcpHandshake);
        }
    });
    if let (false, Some(Err(why))) = (running, cx.st.mcp_test_status.clone()) {
        cx.warn(ui, &why);
    }
}

fn agent_changes(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let small = "They can add tasks, notes, words and snippets, and tick things off. You still approve changes to meeting tasks. A command with --allow-writes can make changes even when this is off";
    if let Some(on) = cx.toggle(ui, "Let agents make changes", small, cx.view.settings.mcp_allow_writes) {
        cx.out.push(UiAction::SetMcpAllowWrites(on));
    }
    if let Some(warning) = cx.st.mcp_access_warning {
        cx.warn(ui, if warning.starts_with("Unsaved") { "I couldn't save this change. Agents still use the old choice." } else { "I can't read your saved settings, so I'm not sure what agents can do." });
    }
}

fn calls(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let small = match cx.view.active_call {
        Some(call) => format!("You're in a call in {} now. I never record until you say so", call.app_name),
        None => "I check every 5 seconds for call apps. I never record until you say so".to_owned(),
    };
    if let Some(on) = cx.toggle(ui, "Tell me when a call starts", &small, cx.view.settings.call_auto_detect) {
        cx.out.push(UiAction::SetCallAutoDetect(on));
    }
}

/// A folder or a file, typed in or picked. True means use what is typed.
fn path_row(ui: &mut Ui, cx: &mut Cx<'_, '_>, name: &str, hint: &str, use_it: &str, text: fn(&mut SettingsUiState) -> &mut String, browse: UiAction) -> bool {
    let mut done = false;
    buttons(ui, |ui| {
        let width = (ui.available_width() - row_width(ui, &[use_it, "Browse"]) - GAP).clamp(160.0, 360.0);
        let field = look::field(ui, cx.p, Id::new(("settings-path", name)), text(cx.st), name, hint, width);
        let ready = !text(cx.st).trim().is_empty();
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        done = cx.button(ui, use_it, &format!("{use_it}: {name}"), ready, "").clicked() || (enter && ready);
        if cx.button(ui, "Browse", &format!("Browse for the {}", name.to_lowercase()), true, "").clicked() {
            cx.out.push(browse);
        }
    });
    ui.add_space(8.0);
    done
}

fn coding(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let s = cx.view.settings;
    let stats = cx.view.vibe_stats;
    let small = if s.vibe_coding_enabled && stats.files_count + stats.symbols_count > 0 {
        format!("I know {} and {}", look::plural(stats.files_count, "file"), look::plural(stats.symbols_count, "code name"))
    } else {
        "I learn the names from the folders you pick".to_owned()
    };
    if let Some(on) = cx.toggle(ui, "Spell code file names while I dictate", &small, s.vibe_coding_enabled) {
        cx.out.push(UiAction::SetVibeCodingEnabled(on));
    }
    if !s.vibe_coding_enabled {
        return;
    }
    if path_row(ui, cx, "Project folder", r"C:\dev\my-project", "Add", |st| &mut st.vibe_root_input, UiAction::BrowseVibeCodingRoot) {
        cx.out.push(UiAction::AddVibeCodingRoot(cx.st.vibe_root_input.clone()));
    }
    if let Some(why) = cx.st.vibe_root_error.clone().filter(|e| !e.is_empty()) {
        cx.warn(ui, &why);
    }
    for (i, root) in s.vibe_coding_roots.iter().enumerate() {
        cx.line(ui);
        cx.row(ui, root, "", row_width(ui, &["Remove"]), |ui, cx| {
            if cx.button(ui, "Remove", &format!("Remove {root}"), true, "").clicked() {
                cx.out.push(UiAction::RemoveVibeCodingRoot(i));
            }
        });
    }
    if !s.vibe_coding_roots.is_empty() {
        if look::button(ui, cx.p, "Learn the names again", Kind::Plain, true, "").clicked() {
            cx.out.push(UiAction::RefreshVibeIndex);
        }
        ui.add_space(12.0);
    }
    if stats.truncated {
        note(ui, cx.p, "I stop at 10,000 files, so some names are missing.");
        ui.add_space(8.0);
    }
}

fn toolbox(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let s = cx.view.settings;
    let stats = cx.st.toolbox_stats.clone();
    let has = !s.toolbox_file_path.trim().is_empty();
    let small = if s.toolbox_enabled && stats.commands_count > 0 {
        format!("I know {} from your file", look::plural(stats.commands_count, "command"))
    } else {
        "A list of your own tools and commands. I use it in Prompt Lab, and when you say a command in a coding app".to_owned()
    };
    if let Some(on) = cx.toggle(ui, "Use my toolbox file", &small, s.toolbox_enabled) {
        cx.out.push(UiAction::SetToolboxEnabled(on));
    }
    if !s.toolbox_enabled {
        return;
    }
    if path_row(ui, cx, "Toolbox file", r"C:\dev\toolbox.md", "Use it", |st| &mut st.toolbox_path_input, UiAction::BrowseToolboxFile) {
        cx.out.push(UiAction::SetToolboxFilePath(cx.st.toolbox_path_input.clone()));
    }
    buttons(ui, |ui| {
        if cx.button(ui, "Make a starter file", "Make a starter toolbox file", true, "I make toolbox.md in Draftr's folder, if it isn't there yet").clicked() {
            cx.out.push(UiAction::CreateStarterToolboxFile);
        }
        if cx.button(ui, "Read it again", "Read the toolbox file again", has, "").clicked() {
            cx.out.push(UiAction::RefreshToolboxIndex);
        }
        let can = has || !cx.st.toolbox_path_input.trim().is_empty();
        if cx.button(ui, "Stop using it", "Stop using this toolbox file", can, "Your file stays where it is").clicked() {
            cx.out.push(UiAction::ClearToolboxFilePath);
        }
    });
    ui.add_space(12.0);
    if let Some(why) = cx.st.toolbox_path_error.clone().or(stats.error).filter(|e| !e.is_empty()) {
        cx.warn(ui, &why);
    }
    if stats.truncated {
        note(ui, cx.p, "I read only the first 32 KB of it.");
        ui.add_space(8.0);
    }
}

#[cfg(windows)]
fn live_typing(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    use crate::live_editor::SetupStatus;
    let name = "Live typing in text boxes";
    let view = cx.view;
    let status = crate::live_editor::setup_status();
    let top = ui.cursor().min;
    let keys = view.settings.registered_hotkey.as_deref().is_some_and(|key| crate::winput::registered_keyboard_shortcut(key).is_some());
    let mut stop = None;
    match status {
        SetupStatus::Busy => {
            cx.row(ui, name, "Waiting for Windows", 0.0, |_, _| {});
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
        }
        SetupStatus::Unavailable => {
            stop = Some("settings.setup_missing");
            cx.row(ui, name, "Its files are missing. They come with the full Draftr download for Windows", 0.0, |_, _| {});
        }
        SetupStatus::Ready { installed, failed } => {
            let small = if installed {
                "Press Windows + Space and choose Draftr Live Dictation, then talk"
            } else if keys && !crate::models::shows_live_words(&view.model_status.active_speech_id) {
                "Your speech model shows words when you finish. To see them as you speak, choose Parakeet under What listens"
            } else if keys {
                "Your words appear in the box as you speak"
            } else {
                stop = Some("settings.needs_keys");
                "First give your talk key two or more keys, like Ctrl + Alt + D"
            };
            let label = match (installed, keys) {
                (true, _) => "Remove it",
                (false, true) => "Set it up",
                (false, false) => "Choose a key",
            };
            cx.row(ui, name, small, row_width(ui, &[label]), |ui, cx| {
                let idle = view.snap.phase == crate::engine::Phase::Idle && view.stacked_in_flight == 0;
                let choose = !installed && !keys;
                if cx.button(ui, label, &format!("{label}: live typing"), idle || choose, "").clicked() {
                    if choose {
                        cx.go("talk-key");
                    } else {
                        cx.out.push(UiAction::RequestCodexLiveSetup(!installed));
                    }
                }
            });
            note(ui, cx.p, crate::ui::settings::LIVE_SETUP_NOTICE);
            ui.add_space(8.0);
            if failed {
                cx.warn(ui, "Windows didn't finish the setup. You can try again.");
            }
        }
    }
    // The tour says something else when this can't be set up yet.
    if let Some(stop) = stop {
        view.tour_registry.register(stop, Rect::from_min_max(top, pos2(ui.max_rect().right(), ui.cursor().top())));
    }
}

#[cfg(not(windows))]
fn live_typing(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    cx.row(ui, "Live typing in text boxes", "Only on Windows so far. On a Mac I paste into the app you use", 0.0, |_, _| {});
}

fn command_line(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let path = resolve_cli_exe_path();
    let name = if cx.st.cli_binary_present == Some(false) { "I can't find the command line program" } else { "Command line" };
    let copy = |ui: &mut Ui, cx: &mut Cx<'_, '_>, name: &str, text: &str, says: &'static str| {
        if cx.button(ui, "Copy", &format!("Copy: {name}"), true, "").clicked() {
            cx.out.push(UiAction::CopyText(text.to_owned(), says));
        }
    };
    let keys = row_width(ui, &["Copy"]);
    cx.row(ui, name, &path, keys, |ui, cx| copy(ui, cx, "where it is", &path, "Copied where the command line program is"));
    for &(does, command) in CLI_EXAMPLE_COMMANDS {
        cx.line(ui);
        cx.row(ui, does, command, keys, |ui, cx| copy(ui, cx, does, command, "Copied the command"));
    }
}

fn links(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    use crate::deeplink::ProtocolRegistrationState::{NotRegistered, RegisteredCurrentExe, RegisteredOtherExe};
    let name = "Open draftr:// links";
    let state = match cx.st.deeplink_reg_state {
        NotRegistered if cx.view.deeplink_os_registered => RegisteredCurrentExe,
        state => state,
    };
    if state == RegisteredOtherExe {
        let labels = ["Use this copy", "Turn it off"];
        cx.row(ui, name, "Another copy of Draftr opens them now", row_width(ui, &labels), |ui, cx| {
            if cx.button(ui, labels[0], "Use this copy for draftr:// links", true, "").clicked() {
                cx.out.push(UiAction::SetDeeplinkRegistered(true));
            }
            if cx.button(ui, labels[1], "Turn off draftr:// links", true, "").clicked() {
                cx.out.push(UiAction::SetDeeplinkRegistered(false));
            }
        });
    } else if let Some(on) = cx.toggle(ui, name, "Lets a link in a note open a page in Draftr. Only for your Windows account", state == RegisteredCurrentExe) {
        cx.out.push(UiAction::SetDeeplinkRegistered(on));
    }
    buttons(ui, |ui| {
        for (label, link) in [("Try the Insights link", "draftr://page/insights"), ("Try the tour link", "draftr://tour/start")] {
            if look::button(ui, cx.p, label, Kind::Plain, true, link).clicked() {
                cx.out.push(UiAction::TestDeeplink(link.to_owned()));
            }
        }
    });
    ui.add_space(12.0);
}
