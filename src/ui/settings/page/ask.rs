//! Ask Screen: who answers a question about your screen, and with which voice.
use super::links::{model_name, Cloud};
use super::plain::slider;
use super::*;

pub(super) const DEFS: &[Def] = &[
    def("answers", Group::AskScreen, "Who answers", "assistant engine gemini live claude openai local ollama vision provider", answers).tour(&["settings.assistant_engine"]),
    def("looks", Group::AskScreen, "What I look at", "capture scope active window full monitor screenshot privacy", looks),
    def("read", Group::AskScreen, "Read answers aloud", "speak voice tts spoken reply", read),
    def("voice", Group::AskScreen, "Voice", "spoken voice windows zonos elevenlabs gemini live fallback backup preview tts tone speed", voice),
    def("hide", Group::AskScreen, "Hide the answer after", "reply seconds timer lantern close floating bar delay", hide).tour(&["settings.reply_delay"]),
    def("live-model", Group::AskScreen, "Gemini Live model", "live model id custom", |ui, cx| model_name(ui, cx, Cloud::Live)).more(),
    def("live-voice", Group::AskScreen, "Your own Google voice", "gemini live custom voice id", own_voice).more(),
    def("zonos", Group::AskScreen, "Zonos server", "local voice url port custom server", zonos_server).more(),
];

fn is_live(cx: &Cx<'_, '_>) -> bool {
    cx.view.settings.assistant_provider == PromptProvider::Gemini && cx.view.settings.assistant_live_mode
}

fn answers(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let s = cx.view.settings;
    let live = is_live(cx);
    let list = [
        ((PromptProvider::Gemini, true), "Gemini Live, talks back"),
        ((PromptProvider::Gemini, false), "Gemini"),
        ((PromptProvider::Anthropic, false), "Claude"),
        ((PromptProvider::OpenAi, false), "OpenAI"),
        ((PromptProvider::Local, false), "This PC, with Ollama"),
    ];
    let small = if s.assistant_provider == PromptProvider::Local { "Your picture stays on this PC" } else { crate::ui::assistant_capture_disclosure(live) };
    if let Some((provider, live_mode)) = cx.drop(ui, "Who answers", small, 220.0, &list, (s.assistant_provider, live)) {
        cx.out.push(UiAction::SetAssistantEngine { provider, live_mode });
    }
    if s.assistant_provider == PromptProvider::Local {
        cx.line(ui);
        let first = "The one Ollama uses";
        let now = s.assistant_local_model.as_str();
        let label = if now.is_empty() { first } else { now };
        cx.row(ui, "Local picture model", "It has to be one that can see pictures, like gemma3:4b", 220.0, |ui, cx| {
            look::pick(ui, cx.p, "settings-picture-model", "Local picture model", label, 220.0, |ui| {
                for (id, words) in std::iter::once(("", first)).chain(cx.view.models.iter().map(|m| (m.as_str(), m.as_str()))) {
                    if ui.selectable_label(id == now, words).clicked() && id != now {
                        cx.out.push(UiAction::SetAssistantLocalModel(id.to_owned()));
                    }
                }
            });
        });
        return;
    }
    let who = match s.assistant_provider {
        PromptProvider::Anthropic => "Claude",
        PromptProvider::OpenAi => "OpenAI",
        _ => "Gemini",
    };
    match crate::ui::provider_warning(s.assistant_provider, s.cloud_enabled, cx.view.api_keys_present) {
        Some((_, true)) => needs_key(ui, cx, who),
        Some((_, false)) => paid_is_off(ui, cx, &format!("{who} can't answer until you turn it on")),
        None => {}
    }
}

/// Paid AI has to be on for this.
fn paid_is_off(ui: &mut Ui, cx: &mut Cx<'_, '_>, small: &str) {
    cx.line(ui);
    cx.row(ui, "Paid AI is off", small, row_width(ui, &["See paid AI"]), |ui, cx| {
        if cx.button(ui, "See paid AI", "See paid AI", true, "").clicked() {
            cx.go("cloud");
        }
    });
}

fn needs_key(ui: &mut Ui, cx: &mut Cx<'_, '_>, who: &str) {
    cx.line(ui);
    cx.row(ui, &format!("{who} needs a key"), "You get it from them. They bill you directly", row_width(ui, &["Add a key"]), |ui, cx| {
        if cx.button(ui, "Add a key", &format!("Add a key for {who}"), true, "").clicked() {
            cx.go("keys");
        }
    });
}

fn looks(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let now = cx.view.settings.assistant_capture_full_screen;
    if let Some(all) = cx.choose(ui, "What I look at", "One picture, only when you press the key", &[(false, "The window I use"), (true, "The whole screen")], now) {
        cx.out.push(UiAction::SetAssistantCaptureFullScreen(all));
    }
}

fn read(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if is_live(cx) {
        return cx.row(ui, "Read answers aloud", "Gemini Live always talks. Press Esc to stop it. Ask again within 15 seconds and it picks up faster", 0.0, |_, _| {});
    }
    if let Some(on) = cx.toggle(ui, "Read answers aloud", "Press Esc to stop me", cx.view.settings.assistant_speak_reply) {
        cx.out.push(UiAction::SetAssistantSpeakReply(on));
    }
}

fn hide(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let list = [(1, "1 second"), (2, "2 seconds"), (3, "3 seconds"), (4, "4 seconds"), (5, "5 seconds")];
    let small = "Counts from when I stop speaking. The answer stays in Draftr until you close it";
    if let Some(seconds) = cx.drop(ui, "Hide the answer after", small, 140.0, &list, cx.view.settings.assistant_lantern_seconds.clamp(1, 5)) {
        cx.out.push(UiAction::SetAssistantLanternSeconds(seconds));
    }
}

fn voice(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    use AssistantTtsBackend::{ElevenLabs, Windows, Zonos};
    let s = cx.view.settings;
    let live = is_live(cx);
    if live {
        live_voice(ui, cx);
    } else if !s.assistant_speak_reply {
        return cx.row(ui, "Voice", "Turn on Read answers aloud to pick one", 0.0, |_, _| {});
    }
    let now = if s.assistant_use_zonos {
        Zonos
    } else if s.assistant_use_elevenlabs {
        ElevenLabs
    } else {
        Windows
    };
    let list = [(Windows, "Windows"), (Zonos, "Zonos"), (ElevenLabs, "ElevenLabs")];
    if live {
        cx.line(ui);
        if let Some(to) = cx.choose(ui, "Backup voice", "Used if Gemini Live can only send text", &list, now) {
            cx.out.push(UiAction::SetAssistantTtsBackend(to));
        }
        if s.assistant_speak_reply && now == ElevenLabs {
            cx.warn(ui, "If Live fails, ElevenLabs gets the answer and may charge you for the voice.");
        }
        return;
    }
    let small = match now {
        Windows => "Free and instant",
        Zonos => "Runs on this PC when needed",
        ElevenLabs => "Uses your own key and may cost money",
    };
    if let Some(to) = cx.choose(ui, "Voice", small, &list, now) {
        cx.out.push(UiAction::SetAssistantTtsBackend(to));
    }
    match now {
        Windows => windows_voice(ui, cx),
        Zonos => zonos(ui, cx),
        ElevenLabs => elevenlabs(ui, cx),
    }
    preview_failed(ui, cx);
}

fn preview_failed(ui: &mut Ui, cx: &Cx<'_, '_>) {
    if let Some(why) = cx.st.voice_preview_error.as_deref() {
        cx.warn(ui, why);
    }
}

const VOICES: f32 = 200.0;

/// One voice in a dropdown.
struct Voice {
    id: String,
    name: String,
    small: Option<String>,
    /// What the app calls its sample.
    sample: String,
    /// Why it has no sample now.
    silent: Option<&'static str>,
}

enum Heard {
    Use(usize),
    Play(usize),
    Stop,
}

/// Original's dropdown of voices, where each one can be played before you pick it.
fn voices(ui: &mut Ui, cx: &mut Cx<'_, '_>, name: &str, small: &str, id: &str, list: &[Voice], now: usize, find: Option<fn(&mut SettingsUiState) -> &mut String>) -> Option<Heard> {
    let mut heard = None;
    cx.row(ui, name, small, VOICES + 90.0, |ui, cx| {
        ui.scope(|ui| {
            look::drop_style(ui, cx.p);
            let items: Vec<widgets::VoicePickerItem<'_>> = list
                .iter()
                .map(|v| widgets::VoicePickerItem {
                    id: &v.id,
                    label: &v.name,
                    subtitle: v.small.as_deref(),
                    preview_key: v.sample.clone(),
                    preview_enabled: v.silent.is_none(),
                    preview_disabled_reason: v.silent,
                })
                .collect();
            let label = match &list[now].small {
                Some(small) => format!("{} ({small})", list[now].name),
                None => list[now].name.clone(),
            };
            let playing = cx.st.voice_preview_active.clone();
            let loading = cx.st.voice_preview_loading;
            let picked = widgets::voice_picker_combo(ui, cx.p, id, now, &label, VOICES, &items, playing.as_deref(), loading, find.map(|f| f(cx.st)));
            heard = picked.map(|e| match e {
                widgets::VoicePickerEvent::Selected(i) => Heard::Use(i),
                widgets::VoicePickerEvent::Preview(i) => Heard::Play(i),
                widgets::VoicePickerEvent::StopPreview => Heard::Stop,
            });
        });
    });
    heard
}

fn live_voice(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    use crate::gemini_live::{effective_live_voice, is_opaque_voice_id, is_valid_voice_id_syntax, LiveVoiceVerification, GEMINI_LIVE_VOICES};
    let view = cx.view;
    let silent = if !view.settings.cloud_enabled {
        Some("Turn on paid AI to hear Gemini Live voices.")
    } else if !view.api_keys_present.2 {
        Some("Add a Gemini key to hear Gemini Live voices.")
    } else {
        None
    };
    // Google's own IDs count capital letters. Voice names don't.
    let same = |a: &str, b: &str| if is_opaque_voice_id(b) { a == b } else { a.eq_ignore_ascii_case(b) };
    let one = |id: &str, name: &str, small: Option<String>| Voice { id: id.to_owned(), name: name.to_owned(), small, sample: format!("live:{id}"), silent };
    let mut list: Vec<Voice> = GEMINI_LIVE_VOICES
        .iter()
        .map(|(id, label)| one(id, id, label.split_once('(').and_then(|(_, rest)| rest.strip_suffix(')')).map(str::to_owned)))
        .collect();
    let own = list.len();
    for v in &cx.st.gemini_live_voices {
        if !list.iter().any(|l| same(&l.id, &v.id)) {
            list.push(one(&v.id, &v.display_name, v.subtitle.clone().or_else(|| Some("online".to_owned()))));
        }
    }
    let saved = view.settings.assistant_live_voice.trim();
    if is_valid_voice_id_syntax(saved) && !list.iter().any(|l| same(&l.id, saved)) {
        list.push(one(saved, saved, Some("yours".to_owned())));
    }
    let effective = effective_live_voice(&view.settings.assistant_live_voice);
    let now = list.iter().position(|l| same(&l.id, effective)).unwrap_or(0);
    let small = match cx.st.gemini_live_voices.len() {
        0 => format!("{own} built-in voices"),
        n => format!("{own} built-in voices and {n} online"),
    };
    match voices(ui, cx, "Live voice", &small, "settings_assistant_live_voice", &list, now, Some(|st| &mut st.gemini_live_voice_filter)) {
        Some(Heard::Use(i)) => cx.out.push(UiAction::SetAssistantLiveVoice(list[i].id.clone())),
        Some(Heard::Play(i)) => cx.out.push(UiAction::PreviewGeminiLiveVoice(list[i].id.clone())),
        Some(Heard::Stop) => cx.out.push(UiAction::StopVoicePreview),
        None => {}
    }
    preview_failed(ui, cx);
    if is_valid_voice_id_syntax(saved) && !GEMINI_LIVE_VOICES.iter().any(|(id, _)| id.eq_ignore_ascii_case(saved)) {
        let found = matches!(&cx.st.gemini_live_voice_verification, Some((id, LiveVoiceVerification::VerifiedOnline)) if id == saved);
        note(ui, cx.p, if found { "Google has this voice." } else { "This is your own voice ID. I haven't checked it with Google." });
        ui.add_space(8.0);
    }
    let loading = cx.st.gemini_live_voices_loading;
    if look::button(ui, cx.p, if loading { "Getting voices" } else { "Get online voices" }, Kind::Plain, !loading, "").clicked() {
        cx.out.push(UiAction::RefreshGeminiLiveVoices);
    }
    ui.add_space(12.0);
    if let Some(why) = cx.st.gemini_live_voices_error.as_deref() {
        cx.warn(ui, &format!("{why} I'm using the built-in voices."));
    }
}

fn own_voice(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    cx.row(ui, "Your own Google voice", "Enter its ID or the name of a studio voice", 180.0 + GAP + row_width(ui, &["Use it"]), |ui, cx| {
        let field = look::field(ui, cx.p, Id::new("settings_assistant_live_custom_voice"), &mut cx.st.gemini_live_custom_voice_input, "Your own Google voice", "voice_abc123", 180.0);
        if field.changed() {
            cx.st.gemini_live_custom_voice_error = None;
        }
        let ready = !cx.st.gemini_live_custom_voice_input.trim().is_empty();
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if cx.button(ui, "Use it", "Use this Google voice", ready, "").clicked() || (enter && ready) {
            cx.out.push(UiAction::SetAssistantLiveVoice(cx.st.gemini_live_custom_voice_input.clone()));
        }
    });
    if let Some(why) = cx.st.gemini_live_custom_voice_error.as_deref() {
        cx.warn(ui, why);
    }
}

fn windows_voice(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let saved = &cx.view.settings.assistant_windows_voice;
    let one = |id: &str, name: &str| Voice { id: id.to_owned(), name: name.to_owned(), small: None, sample: format!("win:{id}"), silent: None };
    let mut list = vec![one("", "System default")];
    list.extend(cx.st.windows_voices.iter().map(|v| one(&v.id, &v.name)));
    if !list.iter().any(|v| v.id == *saved) {
        list.push(one(saved, saved.rsplit('\\').next().unwrap_or(saved)));
    }
    let now = list.iter().position(|v| v.id == *saved).unwrap_or(0);
    cx.line(ui);
    match voices(ui, cx, "Windows voice", "Any voice Windows has on this PC", "settings_assistant_windows_voice", &list, now, None) {
        Some(Heard::Use(i)) => cx.out.push(UiAction::SetAssistantWindowsVoice(list[i].id.clone())),
        Some(Heard::Play(i)) => cx.out.push(UiAction::PreviewWindowsVoice { id: list[i].id.clone(), name: list[i].name.clone() }),
        Some(Heard::Stop) => cx.out.push(UiAction::StopVoicePreview),
        None => {}
    }
}

fn elevenlabs(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let view = cx.view;
    let s = view.settings;
    if !s.cloud_enabled {
        paid_is_off(ui, cx, "I use the Windows voice until you turn it on");
    } else if !view.elevenlabs_key_present {
        needs_key(ui, cx, "ElevenLabs");
        note(ui, cx.p, "I use the Windows voice until then.");
        ui.add_space(8.0);
    }
    let mut all = if cx.st.elevenlabs_voices.is_empty() { crate::tts::default_elevenlabs_voices() } else { cx.st.elevenlabs_voices.clone() };
    let saved = crate::tts::effective_elevenlabs_voice_id(&s.assistant_elevenlabs_voice).to_owned();
    if !all.iter().any(|v| v.voice_id == saved) {
        let name = s.assistant_elevenlabs_voice_name.trim();
        all.insert(
            0,
            crate::tts::ElevenLabsVoiceInfo {
                voice_id: saved.clone(),
                name: if name.is_empty() { saved.clone() } else { name.to_owned() },
                descriptor: "saved voice".into(),
                category: "custom".into(),
                preview_url: None,
            },
        );
    }
    let list: Vec<Voice> = all
        .iter()
        .map(|v| Voice {
            id: v.voice_id.clone(),
            name: v.name.clone(),
            small: (!v.descriptor.is_empty()).then(|| v.descriptor.clone()),
            sample: format!("11:{}", v.voice_id),
            silent: if !s.cloud_enabled {
                Some("Turn on paid AI to hear ElevenLabs voices.")
            } else if !view.elevenlabs_key_present && v.preview_url.is_none() {
                Some("Add an ElevenLabs key to hear this voice.")
            } else {
                None
            },
        })
        .collect();
    let now = all.iter().position(|v| v.voice_id == saved).unwrap_or(0);
    cx.line(ui);
    match voices(ui, cx, "ElevenLabs voice", "Play one before you pick it", "settings_assistant_elevenlabs_voice", &list, now, Some(|st| &mut st.elevenlabs_voice_filter)) {
        Some(Heard::Use(i)) => cx.out.push(UiAction::SetAssistantElevenLabsVoice { id: all[i].voice_id.clone(), name: all[i].name.clone() }),
        Some(Heard::Play(i)) => {
            cx.out.push(UiAction::PreviewElevenLabsVoice { id: all[i].voice_id.clone(), name: all[i].name.clone(), preview_url: all[i].preview_url.clone() });
        }
        Some(Heard::Stop) => cx.out.push(UiAction::StopVoicePreview),
        None => {}
    }
    if s.cloud_enabled && view.elevenlabs_key_present {
        let loading = cx.st.elevenlabs_voices_loading;
        if look::button(ui, cx.p, if loading { "Getting voices" } else { "Get my voices again" }, Kind::Plain, !loading, "").clicked() {
            cx.out.push(UiAction::RefreshElevenLabsVoices);
        }
        ui.add_space(12.0);
    }
    if let Some(why) = cx.st.elevenlabs_voices_error.as_deref() {
        cx.warn(ui, why);
    }
}

fn zonos(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let view = cx.view;
    let s = view.settings;
    let own = s.assistant_zonos_url.trim().is_empty();
    let st = cx.st.zonos_supervisor_status.clone();
    let here = st.runtime_installed && st.models_installed;
    let far = cx.st.zonos_status.clone().filter(|_| !own);
    let checking = cx.st.zonos_checking && !own;
    let idle = match st.idle_unload_secs.max(30) {
        secs if secs.is_multiple_of(60) => look::plural(secs as usize / 60, "minute"),
        secs => look::plural(secs as usize, "second"),
    };
    let (name, small) = match (own, st.running) {
        (true, true) if st.cpu_fallback => ("Zonos is running", "Without your graphics card, so it is slower".to_owned()),
        (true, true) => ("Zonos is running", format!("It uses about 1.6 GB of graphics memory. It stops after {idle}, or when a full screen game starts")),
        (true, false) if here => ("Zonos is ready", format!("It uses no graphics memory until I speak. Then it stops after {idle}, or when a full screen game starts")),
        (true, false) => ("Zonos isn't on this PC yet", "Add its files, then press Look again. Or use your own server below".to_owned()),
        (false, _) => match &far {
            _ if checking => ("Checking your Zonos server", String::new()),
            Some(st) if st.reachable => ("Your Zonos server answers", st.detail.clone()),
            Some(st) => ("Your Zonos server doesn't answer", format!("{}. Answers still show as text", st.detail.trim_end_matches('.'))),
            None => ("Your Zonos server", "Not checked yet".to_owned()),
        },
    };
    let playing = cx.st.voice_preview_active.as_deref() == Some("zonos:stock");
    let look_again = !own || !(st.running || here);
    let play = if playing { "Stop" } else { "Play it" };
    let labels: Vec<&str> = [(own && st.running, "Free it now"), (look_again, "Look again"), (true, play)].into_iter().filter(|l| l.0).map(|l| l.1).collect();
    cx.line(ui);
    cx.row(ui, name, &small, row_width(ui, &labels), |ui, cx| {
        if own && st.running && cx.button(ui, "Free it now", "Free the graphics memory Zonos uses", true, "").clicked() {
            cx.out.push(UiAction::UnloadZonosNow);
        }
        if look_again && cx.button(ui, "Look again", "Look for Zonos again", !checking, "").clicked() {
            cx.out.push(UiAction::RefreshZonosStatus);
        }
        if cx.button(ui, play, if playing { "Stop the Zonos voice" } else { "Play the Zonos voice" }, playing || !own || st.running || here, "").clicked() {
            cx.out.push(if playing { UiAction::StopVoicePreview } else { UiAction::PreviewZonosVoice });
        }
    });
    if own && !here && !st.running {
        if look::button(ui, cx.p, if cx.st.zonos_paths_open { "Hide where its files go" } else { "Show where its files go" }, Kind::Plain, true, "").clicked() {
            cx.st.zonos_paths_open = !cx.st.zonos_paths_open;
        }
        ui.add_space(8.0);
        if cx.st.zonos_paths_open {
            note(ui, cx.p, "Program: %LOCALAPPDATA%\\Draftr\\runtimes\\zonos3\\zonos3-server.exe\nVoices: %APPDATA%\\Draftr\\models\\zonos3");
            ui.add_space(8.0);
        }
    }
    if let Some(why) = st.last_error.as_deref().filter(|e| own && cx.st.voice_preview_error.as_deref() != Some(*e)) {
        cx.warn(ui, why);
    }

    let there: Vec<(String, String)> = match &far {
        Some(st) if !st.speakers.is_empty() => st.speakers.iter().map(|v| (v.id.clone(), crate::zonos::format_zonos_voice_label(&v.label))).collect(),
        _ => cx.st.zonos_local_voices.iter().map(|v| (v.key.clone(), v.label.clone())).collect(),
    };
    let now = s.assistant_zonos_voice.trim();
    let first = "Default (American Female)";
    let label = match there.iter().find(|v| v.0 == now) {
        _ if now.is_empty() => first.to_owned(),
        Some(v) => v.1.clone(),
        None => crate::zonos::format_zonos_voice_label(now),
    };
    cx.line(ui);
    cx.row(ui, "Zonos voice", "From your Zonos voices folder", 220.0, |ui, cx| {
        look::pick(ui, cx.p, "settings-zonos-voice", "Zonos voice", &label, 220.0, |ui| {
            for (key, words) in std::iter::once(("", first)).chain(there.iter().map(|v| (v.0.as_str(), v.1.as_str()))) {
                if ui.selectable_label(key == now, words).clicked() && key != now {
                    cx.out.push(UiAction::SetAssistantZonosVoice(key.to_owned()));
                }
            }
        });
    });
    if !now.is_empty() && !there.iter().any(|v| v.0 == now) && (!there.is_empty() || (own && st.models_installed)) {
        cx.warn(ui, &format!("I can't find the voice {label}. I'm using the default one for now."));
    }

    cx.line(ui);
    let list = ZonosVoiceStyle::ALL.map(|t| (t, t.label()));
    let small = match s.assistant_zonos_style {
        ZonosVoiceStyle::Natural => "The voice's own pace and energy",
        ZonosVoiceStyle::Upbeat => "Brighter and a little faster",
        ZonosVoiceStyle::Calm => "Softer and steadier",
    };
    if let Some(tone) = cx.choose(ui, "Tone", small, &list, s.assistant_zonos_style) {
        cx.out.push(UiAction::SetAssistantZonosStyle(tone));
    }

    cx.line(ui);
    let applied = crate::storage::clamp_zonos_speed(s.assistant_zonos_speed);
    let mut speed = cx.st.zonos_speed_draft.unwrap_or(applied);
    let resets = (speed - 1.0).abs() > 1e-4 || (applied - 1.0).abs() > 1e-4;
    let reset = if resets { row_width(ui, &["Reset"]) + GAP } else { 0.0 };
    cx.row(ui, "How fast it talks", "From 75% to 140%", 200.0 + reset, |ui, cx| {
        let resp = slider(ui, cx.p, &mut speed, 0.75..=1.40, "How fast Zonos talks");
        ui.label(RichText::new(format!("{}%", (speed * 100.0).round() as i32)).size(14.5).color(cx.p.fg));
        if let Some(to) = slider_commit_on_release(ui, &resp, speed, &mut cx.st.zonos_speed_draft, applied, |a, b| (a - b).abs() > 1e-4) {
            cx.out.push(UiAction::SetAssistantZonosSpeed(to));
        }
        if resets && cx.button(ui, "Reset", "Reset how fast Zonos talks", true, "").clicked() {
            cx.st.zonos_speed_draft = None;
            cx.out.push(UiAction::SetAssistantZonosSpeed(1.0));
        }
    });
}

fn zonos_server(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let saved = cx.view.settings.assistant_zonos_url.as_str();
    cx.row(ui, "Zonos server", "Empty means I start it myself. It must be on this PC", 240.0, |ui, cx| {
        let field = look::field(ui, cx.p, Id::new("settings_assistant_zonos_url"), &mut cx.st.zonos_url_input, "Zonos server", "http://127.0.0.1:8000", 240.0);
        if field.changed() {
            cx.st.zonos_url_error = None;
        }
        if field.lost_focus() {
            cx.out.push(UiAction::SetAssistantZonosUrl(cx.st.zonos_url_input.clone()));
        } else if !field.has_focus() && cx.st.zonos_url_error.is_none() && cx.st.zonos_url_input != saved {
            cx.st.zonos_url_input = saved.to_owned();
        }
    });
    if let Some(why) = cx.st.zonos_url_error.as_deref() {
        cx.warn(ui, why);
    }
}
