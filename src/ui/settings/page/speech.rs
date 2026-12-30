//! Speech and AI: what turns your voice into text, and what tidies it.
use super::plain::progress;
use super::*;
use crate::storage::Style;

pub(super) const DEFS: &[Def] = &[
    def("listens", Group::Speech, "What listens", "speech engine voice recognition model parakeet whisper offline download accuracy install", listens).tour(&["settings.voice_recognition"]),
    def("language", Group::Speech, "Language I speak", "speech language spanish french german auto detect multilingual", language),
    def("tidy", Group::Speech, "Tidy my words", "ai cleanup clean up filler um formatting dictate in-app", tidy),
    def("rewording", Group::Speech, "How much I change", "ai rewording keep words tighten style", rewording),
    def("tidies", Group::Speech, "What tidies", "ai model writing local llm built-in ollama qwen download install engine backend", tidies).tour(&["settings.local_ai"]),
    def("writing", Group::Speech, "Sound like me", "writing preferences tone style formality samples app exceptions fine-tune contractions casual formal", writing).full(),
    def("words", Group::Speech, "Words and snippets", "dictionary spelling names vocabulary voice shortcuts", words),
    def("memory", Group::Speech, "Graphics memory", "gpu vram unload idle free memory gaming", memory).more(),
    def("tests", Group::Speech, "Speed tests", "benchmark speed accuracy compare models test my pc", tests).more(),
    def("program", Group::Speech, "Speech program", "speech runtime backend advanced whisper.cpp transcribe", program).more(),
    def("rewrite-ai", Group::Speech, "AI for Rewrite", "rewrite recipes transform model pin command mode", |ui, cx| elsewhere(ui, cx, "AI for Rewrite", "Rewrite can use a model of its own", FeatureWindow::Rewrite, "rewrite.model")).full().search(),
    def("meetings-ai", Group::Speech, "AI for calls", "meetings summary model pin template computer sound", |ui, cx| elsewhere(ui, cx, "AI for calls", "Summaries and answers can use a model of their own", FeatureWindow::Meetings, "meetings.model")).full().search(),
];

/// A setting that has its own place on another page.
pub(super) fn elsewhere(ui: &mut Ui, cx: &mut Cx<'_, '_>, name: &str, small: &str, window: FeatureWindow, highlight: &'static str) {
    cx.row(ui, name, small, row_width(ui, &["Open"]), |ui, cx| {
        if cx.button(ui, "Open", &format!("Open {name}"), true, "").clicked() {
            cx.out.push(UiAction::JumpToFeatureSetting { window, home_tab: None, highlight });
        }
    });
}

const LISTENS: u8 = 1;
const TIDIES: u8 = 2;

/// Opens and closes a list of models under its row.
fn change(ui: &mut Ui, cx: &mut Cx<'_, '_>, which: u8, name: &str) {
    let open = cx.st.voice_modal == which;
    let label = if open { "Close" } else { "Change" };
    if cx.button(ui, label, &format!("{label} {name}"), true, "").clicked() {
        cx.st.voice_modal = if open { 0 } else { which };
    }
}

/// True while a model is being downloaded or tested. Nothing else can start then.
fn busy(cx: &Cx<'_, '_>) -> bool {
    cx.view.model_status.install_active || cx.view.model_status.benchmark_active
}

/// A model in a list, with the one thing you can do with it.
struct Model<'a> {
    name: &'a str,
    small: String,
    /// The button, if it can be pressed, and what it does. Or only a word, like "In use".
    does: Result<(&'static str, bool, UiAction), &'static str>,
}

fn model(ui: &mut Ui, cx: &mut Cx<'_, '_>, m: Model<'_>) {
    let label = m.does.as_ref().map_or_else(|says| *says, |d| d.0);
    look::item(ui, cx.p, false, m.name, &m.small, row_width(ui, &[label]), |ui| match m.does {
        Ok((label, on, does)) => {
            if cx.button(ui, label, &format!("{label}: {}", m.name), on, "").clicked() {
                cx.out.push(does);
            }
        }
        Err(says) => {
            ui.label(RichText::new(says).font(semibold(14.5)).color(cx.p.fg));
        }
    });
}

/// How a model did in its speed test.
fn score(rec: &models::BenchmarkRecord) -> String {
    if rec.is_incomplete() {
        return format!("Incomplete: {}, {:.2} seconds each", rec.answered_score(), rec.median_seconds);
    }
    if rec.effective_task() != "speech" {
        return format!("{} of {} right, {:.2} seconds each", rec.passed, rec.cases, rec.median_seconds);
    }
    let speed = match rec.rtf.filter(|r| *r > 0.0) {
        Some(r) => format!("{:.1} times as fast as talking", (1.0 / r).min(999.9)),
        None => format!("{:.2} seconds a clip", rec.median_seconds),
    };
    format!("{}% of words right, {speed}", rec.effective_score_pct())
}

/// One line for each thing there is to say.
fn lines(parts: [Option<String>; 3]) -> String {
    parts.into_iter().flatten().collect::<Vec<_>>().join("\n")
}

/// Something that takes a while, with how far it is and a way to stop it.
fn work(ui: &mut Ui, cx: &mut Cx<'_, '_>, title: &str, done: f32, stage: &str, stop: UiAction) {
    if look::working(ui, cx.p, title) {
        cx.out.push(stop);
    }
    ui.add_space(8.0);
    progress(ui, cx.p, done, format!("{:.0}%. {stage}", done.clamp(0.0, 1.0) * 100.0).trim());
}

fn installing(ui: &mut Ui, cx: &mut Cx<'_, '_>, ai: bool) {
    let ms = cx.view.model_status;
    if is_ai_install_kind(&ms.install_kind) != ai {
        return;
    }
    if ms.install_active {
        work(ui, cx, &format!("Installing {}", install_target_display_name(ms)), ms.install_progress, &ms.install_stage, UiAction::CancelModelInstall);
    }
    if let Some(why) = ms.install_error.as_deref().filter(|s| !s.is_empty()) {
        cx.warn(ui, why);
    }
}

fn testing(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let ms = cx.view.model_status;
    if ms.benchmark_active {
        let title = benchmark_banner_title(ms).replace("Benchmarking local AI writing models", "Testing everything that tidies").replace("Benchmarking", "Testing");
        work(ui, cx, &title, ms.benchmark_progress, &ms.benchmark_stage, UiAction::CancelBenchmark);
    }
    if let Some(why) = ms.benchmark_error.as_deref().filter(|s| !s.is_empty()) {
        cx.warn(ui, why);
    }
}

/// A test that is running shows here while the speed tests are folded away.
fn testing_here(ui: &mut Ui, cx: &mut Cx<'_, '_>, speech: bool) {
    if !cx.st.page.more && (cx.view.model_status.benchmark_target_kind == "speech") == speech {
        testing(ui, cx);
    }
}

fn listens(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    use crate::engine::EngineState;
    let ms = cx.view.model_status;
    let advice = speech_advice(cx.view);
    let small = match (&cx.view.snap.engine, advice.as_ref().filter(|a| a.switch)) {
        (EngineState::Ready(_), Some(better)) => format!("Turns your voice into text on this PC. {}", better.title),
        (EngineState::Ready(_), None) => "Turns your voice into text on this PC".to_owned(),
        (EngineState::Loading, _) => "Getting ready".to_owned(),
        (EngineState::Unavailable(_), _) => "Not working right now".to_owned(),
    };
    let open = cx.st.voice_modal == LISTENS;
    let label = if open { "Close" } else { "Change" };
    let title = format!("What listens: {}", active_speech_short_label(cx.view));
    let broken = models::find_speech_entry(&ms.active_speech_id).filter(|e| speech_needs_repair(cx.view, e) && !busy(cx));
    let labels: Vec<&str> = broken.iter().map(|_| "Repair").chain([label]).collect();
    cx.row(ui, &title, &small, row_width(ui, &labels), |ui, cx| {
        if let Some(entry) = broken {
            if look::named_button(ui, cx.p, "Repair", "Repair what listens", Kind::Main, true, REPAIR_NOTE).clicked() {
                cx.out.push(UiAction::RepairSpeechModel(entry.id.to_owned()));
            }
        }
        change(ui, cx, LISTENS, "what listens");
    });
    if let EngineState::Unavailable(why) = &cx.view.snap.engine {
        cx.warn(ui, why);
    }
    let updating = ms.install_active && ms.install_kind == "speech_runtime";
    if ms.transcribe_upgrade_available && !cx.st.transcribe_upgrade_dismissed && !updating {
        let p = cx.p;
        let free = !busy(cx);
        look::boxed(ui, p, |ui| {
            ui.label(RichText::new("A faster speech engine is ready").font(semibold(15.0)).color(p.fg));
            ui.add_space(3.0);
            note(ui, p, "Version 0.6.0, 17 MB. It is quicker, listens for the words you taught me, and can use more models. The old one stays as a spare.");
            ui.add_space(10.0);
            buttons(ui, |ui| {
                if look::named_button(ui, p, "Update it", "Update the speech engine", Kind::Main, free, "").clicked() {
                    cx.out.push(UiAction::UpgradeTranscribeRuntime);
                }
                if look::named_button(ui, p, "Not now", "Not now: the speech engine", Kind::Plain, true, "").clicked() {
                    cx.st.transcribe_upgrade_dismissed = true;
                }
            });
        });
        ui.add_space(12.0);
    }
    installing(ui, cx, false);
    testing_here(ui, cx, true);
    if open {
        if let Some(advice) = &advice {
            let p = cx.p;
            look::boxed(ui, p, |ui| {
                ui.add(egui::Label::new(RichText::new(&advice.title).font(semibold(15.0)).color(p.fg)).wrap());
                ui.add_space(3.0);
                for line in &advice.lines {
                    ui.add(egui::Label::new(RichText::new(line).size(14.0).color(p.fg)).wrap());
                }
                ui.add_space(3.0);
                note(ui, p, &speech_picks::source());
            });
            ui.add_space(12.0);
        }
        for entry in SPEECH_CATALOG.iter().filter(|e| !(cfg!(target_os = "macos") && e.id == PARAKEET_ID)) {
            speech_model(ui, cx, entry);
        }
    }
}

fn speech_model(ui: &mut Ui, cx: &mut Cx<'_, '_>, entry: &models::SpeechCatalogEntry) {
    let ms = cx.view.model_status;
    let free = !busy(cx);
    let installed = speech_installed(ms, entry);
    // These need the newer speech engine first.
    let old = entry.backend == models::SpeechBackendKind::TranscribeGguf && !ms.transcribe_v060_ready;
    let (does, why) = if ms.install_active && !is_ai_install_kind(&ms.install_kind) && ms.install_target_id == entry.id {
        (Err("Installing"), None)
    } else if speech_needs_repair(cx.view, entry) {
        (Ok(("Repair", free, UiAction::RepairSpeechModel(entry.id.to_owned()))), Some(REPAIR_NOTE))
    } else if ms.active_speech_id == entry.id && installed {
        (Err("In use"), None)
    } else if old && installed && ms.transcribe_upgrade_available {
        (Ok(("Update engine", free, UiAction::UpgradeTranscribeRuntime)), Some("It needs the newer speech engine"))
    } else if old && !ms.transcribe_upgrade_available {
        (Err("Not ready"), Some("It needs speech engine 0.6.0. Your own speech folder is older: clear or update transcribe_dir in settings.json"))
    } else if installed {
        (Ok(("Use this", free, UiAction::SelectSpeechModel(entry.id.to_owned()))), None)
    } else {
        match entry.id {
            APPLE_SPEECH_ID => (Err("macOS 26+"), Some("Built into macOS 26 and newer when bundled with scripts/build-mac.sh")),
            QWEN3_ASR_ID => (Err("By hand"), Some("Install draftr-qwen3-asr-server and its model files to use it")),
            _ => (Ok(("Install", free, UiAction::InstallSpeechModel(entry.id.to_owned()))), None),
        }
    };
    let tested = ms.saved_benchmarks.results.get(&models::benchmark_key_speech(entry.id)).filter(|_| installed);
    use speech_picks::Role;
    let good_for = match (speech_picks::role(entry.id, &spoken_language(cx.view)), entry.id) {
        (Some(Role::Everyday), _) => "My pick for your language. ",
        (Some(Role::Live), _) => "My pick if you want to see words as you speak. ",
        (Some(Role::Accurate), _) => "The fewest mistakes, but slower. ",
        (None, APPLE_SPEECH_ID) => "Best on a Mac. ",
        (None, "whisper:ggml-large-v3-turbo-q5_0.bin") if cfg!(target_os = "macos") => "Best for other languages. ",
        _ => "",
    };
    let fastest = if fastest_tested_speech(ms) == Some(entry.id) { "Fastest in your speed tests. " } else { "" };
    let small = [
        Some(format!("{good_for}{fastest}{} {} MB, {}", entry.note, entry.size_mb, entry.ram_note)),
        speech_model_facts(entry.id, &spoken_language(cx.view)),
        why.map(str::to_owned),
        tested.map(score),
    ];
    let small = small.into_iter().flatten().collect::<Vec<_>>().join("\n");
    model(ui, cx, Model { name: entry.name, small, does });
}

fn language(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let model = cx.view.model_status.active_speech_id.as_str();
    let english = crate::storage::normalize_speech_language(&cx.view.settings.speech_language);
    if (model == PARAKEET_ID || model.contains(".en")) && english == "en" {
        return cx.row(ui, "Language I speak", "The model you use only knows English", row_width(ui, &["See others"]), |ui, cx| {
            if cx.button(ui, "See others", "See models for other languages", true, "").clicked() {
                cx.go("listens");
                cx.st.voice_modal = LISTENS;
            }
        });
    }
    let small = if model == PARAKEET_ID || model.contains(".en") { "The model you use only knows English. Pick another one under What listens" } else if !models::knows_language(model, &english) { "The model you use doesn't know this language, so it guesses. Pick another one under What listens" } else { "English is the fastest. Auto-detect is slower" };
    if let Some(code) = cx.drop(ui, "Language I speak", small, 200.0, crate::storage::SPEECH_LANGUAGE_OPTIONS, english.as_str()) {
        cx.out.push(UiAction::SetSpeechLanguage(code.to_owned()));
    }
}

fn tidy(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let small = "Fixes ums and commas on this PC. Your talk key has its own rule: let go or tap once for tidy, tap twice for plain";
    if let Some(on) = cx.toggle(ui, "Tidy my words inside Draftr", small, cx.view.settings.cleanup) {
        cx.out.push(UiAction::SetCleanup(on));
    }
}

fn rewording(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let now = if cx.view.settings.style == Style::Tighten { Style::Tighten } else { Style::Clean };
    let small = if now == Style::Tighten { "I trim rambling and never add meaning" } else { "I fix only marks and spelling" };
    if let Some(style) = cx.choose(ui, "How much I change", small, &[(Style::Clean, "Keep my words"), (Style::Tighten, "Tighten")], now) {
        cx.out.push(UiAction::SetStyle(style));
    }
}

fn tidies(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let view = cx.view;
    let ai = resolve_active_ai_summary(view);
    let st = view.local_llm_status;
    let builtin_ready = st.runtime_installed && !view.installed_local_llm_ids.is_empty();
    let asleep = !ai.selected_builtin && !view.ollama_available;
    let small = if asleep {
        "It needs Ollama, and Ollama is not running".to_owned()
    } else if ai.missing_selected {
        "It is not on this PC. Install it or pick another".to_owned()
    } else if ai.selected_builtin && !ai.using_builtin {
        "Install Qwen 2.5 1.5B to start. It uses no graphics memory until you need it".to_owned()
    } else if !ai.selected_builtin {
        "Runs on this PC with Ollama".to_owned()
    } else if st.running && st.cpu_fallback {
        "Runs on this PC, without your graphics card".to_owned()
    } else {
        "Runs on this PC. It uses no graphics memory until you need it".to_owned()
    };
    let open = cx.st.voice_modal == TIDIES;
    let mut quick: Vec<(&str, UiAction, bool)> = Vec::new();
    if asleep {
        quick.push(("Start Ollama", UiAction::StartOllama, !cx.st.models_refreshing));
        if builtin_ready {
            quick.push(("Use Built-in", UiAction::SetLocalAiBackend(LocalAiBackend::BuiltIn), true));
        }
    } else if ai.selected_builtin && !ai.using_builtin && !busy(cx) {
        let wanted = resolved_builtin_model_id(view);
        let id = if ai.missing_selected && local_llm::find_catalog_entry(wanted).is_some() { wanted } else { "qwen2.5-1.5b" };
        quick.push(("Install it", UiAction::InstallLocalLlm(id.to_owned()), true));
    }
    let labels: Vec<&str> = quick.iter().map(|q| q.0).chain([if open { "Close" } else { "Change" }]).collect();
    cx.row(ui, &format!("What tidies: {}", ai.model_label), &small, row_width(ui, &labels), |ui, cx| {
        for (label, does, on) in quick {
            if look::button(ui, cx.p, label, Kind::Main, on, "").clicked() {
                cx.out.push(does);
            }
        }
        change(ui, cx, TIDIES, "what tidies");
    });
    if let Some(why) = st.last_error.as_deref().filter(|s| !s.is_empty()) {
        cx.warn(ui, why);
    }
    installing(ui, cx, true);
    testing_here(ui, cx, false);
    if open {
        writing_models(ui, cx, &ai);
    }
}

fn writing_models(ui: &mut Ui, cx: &mut Cx<'_, '_>, ai: &ActiveAiSummary) {
    use LocalAiBackend::{Auto, BuiltIn, Ollama};
    let view = cx.view;
    let backend = view.settings.local_ai_backend;
    cx.line(ui);
    let small = if backend == Auto { "Built-in first, then Ollama" } else { "" };
    if let Some(to) = cx.choose(ui, "Where it runs", small, &[(Auto, "Automatic"), (BuiltIn, "Built-in only"), (Ollama, "Ollama only")], backend) {
        cx.out.push(UiAction::SetLocalAiBackend(to));
    }
    let ms = view.model_status;
    let free = !busy(cx);
    let best = best_benchmarked_writing(view);
    let small = |key: &str, good_for: Option<&str>, about: String| {
        let good_for = if best.iter().any(|b| b == key) { Some(if best.len() > 1 { "Tied for best in your speed tests" } else { "Best in your speed tests" }) } else { good_for };
        let rec = ms.saved_benchmarks.results.get(key);
        lines([Some(good_for.map_or(about.clone(), |g| format!("{g}. {about}"))), rec.map(score), rec.and_then(|r| r.not_comparable(view.settings.style))])
    };
    let getting = |kind: &str, id: &str| ms.install_active && ms.install_kind == kind && ms.install_target_id == id;
    // What is here already comes first.
    if backend != Ollama {
        let here = |e: &&local_llm::LocalLlmCatalogEntry| view.installed_local_llm_ids.contains(e.id);
        for entry in LOCAL_LLM_CATALOG.iter().filter(here).chain(LOCAL_LLM_CATALOG.iter().filter(|e| !here(e))) {
            let does = if ai.using_builtin && resolved_builtin_model_id(view) == entry.id {
                Err("In use")
            } else if here(&entry) {
                Ok(("Use this", free, UiAction::ActivateAiModel { backend: BuiltIn, model_id: entry.id.to_owned() }))
            } else if getting("local_llm", entry.id) {
                Err("Installing")
            } else {
                Ok(("Install", free, UiAction::InstallLocalLlm(entry.id.to_owned())))
            };
            let good_for = match entry.id {
                "qwen2.5-1.5b" => Some("Good first choice"),
                "qwen3-4b" => Some("Good balance"),
                _ => None,
            };
            let about = format!("{} {} MB to download, about {} MB of graphics memory in use. {}", entry.note, entry.disk_mb, entry.est_vram_mb, entry.license);
            let small = small(&models::benchmark_key_builtin(entry.id), good_for, about);
            model(ui, cx, Model { name: entry.name, small, does });
        }
    }
    if backend != BuiltIn {
        look::part(ui, cx.p, "Ollama");
        let on = view.ollama_available;
        let labels = if on { vec!["Look again"] } else { vec!["Start Ollama", "Look again"] };
        let (name, small_words) = match (on, view.models.len()) {
            (true, 0) => ("Ollama is running", "Nothing is installed in it yet".to_owned()),
            (true, n) => ("Ollama is running", format!("{} ready", look::plural(n, "model"))),
            (false, 0) => ("Ollama is not running", "Start it to use or get its models".to_owned()),
            (false, n) => ("Ollama is not running", format!("{} on this PC. Start it to use them", look::plural(n, "model"))),
        };
        let quiet = !cx.st.models_refreshing;
        cx.row(ui, name, &small_words, row_width(ui, &labels), |ui, cx| {
            if !on && cx.button(ui, "Start Ollama", "Start Ollama for its models", quiet, "").clicked() {
                cx.out.push(UiAction::StartOllama);
            }
            if cx.button(ui, "Look again", "Look for models again", quiet, "").clicked() {
                cx.out.push(UiAction::RefreshModels);
            }
        });
        for m in view.models {
            let used = view.settings.local_model == *m || find_installed_ollama_model(std::slice::from_ref(m), &view.settings.local_model).is_some();
            let does = if !ai.selected_builtin && on && used { Err("In use") } else { Ok(("Use this", free, UiAction::ActivateAiModel { backend: Ollama, model_id: m.clone() })) };
            let good_for = (m == "qwen3.5:4b" || m.starts_with("qwen3.5:4b:")).then_some("Good for an 8 GB graphics card");
            let small = small(&models::benchmark_key_ollama(m), good_for, "On this PC".to_owned());
            model(ui, cx, Model { name: m, small, does });
        }
        for entry in CLEANUP_CATALOG.iter().filter(|e| find_installed_ollama_model(view.models, e.id).is_none()) {
            let does = if getting("cleanup", entry.id) { Err("Installing") } else { Ok(("Install", on && free, UiAction::InstallCleanupModel(entry.id.to_owned()))) };
            let good_for = (entry.id == "qwen3.5:4b").then(|| "Good for an 8 GB graphics card. ".to_owned()).unwrap_or_default();
            model(ui, cx, Model { name: entry.name, small: format!("{good_for}{} {}, {}", entry.note, entry.size_gb, entry.vram_note), does });
        }
        any_model(ui, cx, on && free);
    }
}

/// Any model Ollama has, by its name.
fn any_model(ui: &mut Ui, cx: &mut Cx<'_, '_>, can: bool) {
    cx.line(ui);
    cx.row(ui, "Another Ollama model", "Type its name from ollama.com/library", 200.0 + GAP + row_width(ui, &["Get it"]), |ui, cx| {
        let field = look::field(ui, cx.p, Id::new("settings_custom_ollama_model_input"), &mut cx.st.custom_ollama_model_input, "Another Ollama model", "llama3.2:3b", 200.0);
        if field.changed() {
            cx.st.custom_ollama_model_error = None;
        }
        let ready = can && !cx.st.custom_ollama_model_input.trim().is_empty();
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if cx.button(ui, "Get it", "Get this Ollama model", ready, "").clicked() || (enter && ready) {
            match models::validate_ollama_model_id(&cx.st.custom_ollama_model_input) {
                Ok(id) => {
                    cx.st.custom_ollama_model_error = None;
                    cx.out.push(UiAction::InstallCleanupModel(id));
                }
                Err(why) => cx.st.custom_ollama_model_error = Some(why),
            }
        }
    });
    if let Some(why) = cx.st.custom_ollama_model_error.clone() {
        cx.warn(ui, &why);
    }
}

fn writing(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    cx.row(ui, "Sound like me", "How I write in email, chat, work and each app", row_width(ui, &["Open"]), |ui, cx| {
        if cx.button(ui, "Open", "Open writing preferences", true, "").clicked() {
            cx.out.push(UiAction::GoPage(Page::Style));
        }
    });
}

fn words(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let small = format!("{}, {}", look::plural(cx.view.dictionary.entries.len(), "saved word"), look::plural(cx.view.settings.snippets.len(), "snippet"));
    cx.row(ui, "Words and snippets", &small, row_width(ui, &["Open"]), |ui, cx| {
        if cx.button(ui, "Open", "Open words and snippets", true, "").clicked() {
            cx.out.push(UiAction::GoPage(Page::Dictionary));
        }
    });
}

fn memory(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let st = cx.view.local_llm_status;
    let used = st.model_id.as_deref().and_then(local_llm::find_catalog_entry).map_or(1550, |e| e.est_vram_mb);
    let small = match (st.running, st.cpu_fallback) {
        (true, false) => format!("About {used} MB now. I let go of it when I'm idle, or when a full screen game starts"),
        (true, true) => "None. The AI is running without your graphics card".to_owned(),
        _ => "None now. It loads again when you need it".to_owned(),
    };
    let label = if st.running { "Free it now" } else { "" };
    let keys = if st.running { row_width(ui, &[label]) } else { 0.0 };
    cx.row(ui, "Graphics memory I use", &small, keys, |ui, cx| {
        // Freeing it in the middle of a job would lose that job.
        if st.running && look::button(ui, cx.p, label, Kind::Plain, st.in_flight == 0, if st.in_flight == 0 { "" } else { "The AI is working. Wait for it to finish" }).clicked() {
            cx.out.push(UiAction::UnloadLocalAiNow);
        }
    });
    cx.line(ui);
    let now = cx.view.settings.local_ai_idle_unload_secs;
    let mut list: Vec<(u64, String)> = [60, 120, 180, 300, 600].map(|s| (s, format!("After {}", look::plural(s as usize / 60, "minute")))).to_vec();
    if !list.iter().any(|l| l.0 == now) {
        list.push((now, format!("After {}", look::plural(now as usize, "second"))));
    }
    let list: Vec<(u64, &str)> = list.iter().map(|l| (l.0, l.1.as_str())).collect();
    if let Some(secs) = cx.drop(ui, "Let go when idle", "", 180.0, &list, now) {
        cx.out.push(UiAction::SetLocalAiIdleUnloadSecs(secs));
    }
}

fn tests(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let view = cx.view;
    let ms = view.model_status;
    let free = !busy(cx);
    let writes = (view.local_llm_status.runtime_installed && !view.installed_local_llm_ids.is_empty()) || (view.ollama_available && !view.models.is_empty());
    cx.row(ui, "Speed tests", "I try each model on this PC with sample clips and text. Nothing is sent", row_width(ui, &["Test all that tidy"]), |ui, cx| {
        if cx.button(ui, "Test all that tidy", "Test all that tidy", free && writes, "").clicked() {
            cx.out.push(UiAction::StartBenchmark);
        }
    });
    testing(ui, cx);
    let test = |ui: &mut Ui, cx: &mut Cx<'_, '_>, name: &str, kind: &str, id: &str, key: &str, can: bool, does: UiAction| {
        let rec = ms.saved_benchmarks.results.get(key);
        let small = rec.map_or("Not tested yet".to_owned(), |r| {
            let load = r.load_seconds.map(|s| format!(", {s:.1} seconds to load")).unwrap_or_default();
            let clips = if r.effective_task() == "speech" { format!(". {} of {} clips, {:.2} seconds each", r.passed, r.cases, r.median_seconds) } else { String::new() };
            let tested = match r.not_comparable(view.settings.style) {
                Some(why) => format!("Tested {}. {why}", r.recorded),
                None => format!("Tested {}", r.recorded),
            };
            lines([Some(format!("{}{clips}{load}", score(r))), Some(tested), (!r.summary_note.is_empty()).then(|| r.summary_note.clone())])
        });
        let running = ms.benchmark_active && ms.benchmark_target_kind == kind && ms.benchmark_target_id == id;
        let label = if rec.is_some() { "Test again" } else { "Test" };
        model(ui, cx, Model { name, small, does: if running { Err("Testing") } else { Ok((label, can, does)) } });
    };
    for e in SPEECH_CATALOG.iter().filter(|e| speech_installed(ms, e)) {
        let can = free && (e.backend != models::SpeechBackendKind::TranscribeGguf || ms.transcribe_v060_ready);
        test(ui, cx, e.name, "speech", e.id, &models::benchmark_key_speech(e.id), can, UiAction::StartSpeechBenchmark(e.id.to_owned()));
    }
    for e in LOCAL_LLM_CATALOG.iter().filter(|e| view.installed_local_llm_ids.contains(e.id)) {
        test(ui, cx, e.name, "builtin", e.id, &models::benchmark_key_builtin(e.id), free, UiAction::StartBuiltInBenchmark(e.id.to_owned()));
    }
    for m in view.models {
        test(ui, cx, m, "ollama", m, &models::benchmark_key_ollama(m), free && view.ollama_available, UiAction::StartOllamaBenchmark(m.clone()));
    }
}

fn program(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    use SpeechChoice::{AppleSpeech, Auto, Qwen3Asr, Transcribe, WhisperCli};
    let list: &[SpeechChoice] = if cfg!(target_os = "macos") { &[Auto, AppleSpeech, Qwen3Asr, WhisperCli] } else { &[Auto, Transcribe, WhisperCli] };
    let list: Vec<_> = list.iter().map(|c| (*c, c.label())).collect();
    if let Some(choice) = cx.drop(ui, "Speech program", "Leave this on Automatic unless something breaks", 220.0, &list, cx.view.settings.speech_engine) {
        cx.out.push(UiAction::SetSpeechEngine(choice));
    }
}
