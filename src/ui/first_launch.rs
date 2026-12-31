//! The first launch: privacy, the language someone speaks, their speech model, and a first try.
//!
//! It fills the window, and Draftr sends nothing until the reader chooses Continue. Keep the
//! privacy text in step with `PRIVACY.md`. The same screens come back, without the privacy part,
//! whenever Draftr finds no speech model.

use super::first_lines::{self, Lines, Mood, Part, Scene};
use super::widgets;
use crate::models;
use crate::speech_picks;
use crate::permissions::{self, Need, Notice};
use crate::models::{COHERE_NANO_ID, PARAKEET_ID, PARAKEET_ULTRA_ID, QWEN3_ASR_1_7B_ID};
use crate::theme::{Palette, ThemeId};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, pos2, vec2, Align, Color32, CornerRadius, FontFamily, FontId, Frame, Layout, Margin, Modifiers, Rect,
    Response, RichText, Sense, Stroke, TextFormat, Ui,
};

pub(crate) const POLICY_URL: &str = "https://github.com/Sczitzo/draftr/blob/main/PRIVACY.md";
pub(crate) const RELEASE_URL: &str = "https://github.com/Sczitzo/draftr/releases/latest";
pub(crate) const UPDATE_TOGGLE: &str = "Check for updates on launch";
pub(crate) const PRIVACY_TITLE: &str = if cfg!(target_os = "macos") {
    "What you say stays on this Mac"
} else {
    "What you say stays on this PC"
};

const WHISPER_TURBO: &str = "whisper:ggml-large-v3-turbo-q5_0.bin";
const WHISPER_SMALL: &str = "whisper:ggml-small.en-q5_1.bin";
/// How long the page takes to turn from the dark sheet to paper.
const TURN_SECS: f32 = 2.6;

const POINTS: [(&str, &str, &str); 5] = [
    ("Updates", "", "When it starts, Draftr can ask GitHub whether there is a newer version."),
    (
        "Downloads",
        "When needed",
        "Speech and AI models come from GitHub, Hugging Face, Ollama or Apple. After an update, Draftr may fetch a matching speech engine by itself.",
    ),
    ("Paid AI", "Off", "If you turn it on, your text, audio or a screenshot goes to the company you pick."),
    (
        "AI assistants",
        "Off",
        "One that you connect can read your dictations, meetings, notes, tasks, words and insights.",
    ),
    ("Comments and reports", "When you send", "These go to Draftr's maker."),
];

/// A language someone can pick: Draftr's code, its name, a greeting and a sentence.
struct Spoken {
    code: &'static str,
    name: &'static str,
    hello: &'static str,
    sentence: &'static str,
}

const LANGUAGES: [Spoken; 16] = [
    Spoken { code: "en", name: "English", hello: "Hello", sentence: "" },
    Spoken { code: "es", name: "Spanish", hello: "Hola", sentence: "Nos vemos el martes a las cuatro." },
    Spoken { code: "fr", name: "French", hello: "Bonjour", sentence: "On se voit mardi à seize heures." },
    Spoken { code: "de", name: "German", hello: "Guten Tag", sentence: "Wir treffen uns am Dienstag um vier." },
    Spoken { code: "pt", name: "Portuguese", hello: "Olá", sentence: "Vamos nos ver na terça às quatro." },
    Spoken { code: "it", name: "Italian", hello: "Ciao", sentence: "Ci vediamo martedì alle quattro." },
    Spoken { code: "nl", name: "Dutch", hello: "Hoi", sentence: "We zien elkaar dinsdag om vier uur." },
    Spoken { code: "pl", name: "Polish", hello: "Cześć", sentence: "Spotkajmy się we wtorek o czwartej." },
    Spoken { code: "ja", name: "Japanese", hello: "こんにちは", sentence: "火曜日の四時に会いましょう。" },
    Spoken { code: "zh", name: "Chinese", hello: "你好", sentence: "我们周二四点见。" },
    Spoken { code: "ko", name: "Korean", hello: "안녕하세요", sentence: "화요일 네 시에 만나요." },
    Spoken { code: "ar", name: "Arabic", hello: "مرحبا", sentence: "نلتقي يوم الثلاثاء الساعة الرابعة." },
    Spoken { code: "ru", name: "Russian", hello: "Привет", sentence: "Встретимся во вторник в четыре." },
    Spoken { code: "hi", name: "Hindi", hello: "नमस्ते", sentence: "मंगलवार को चार बजे मिलते हैं।" },
    Spoken { code: "tr", name: "Turkish", hello: "Merhaba", sentence: "Salı günü saat dörtte buluşalım." },
    Spoken { code: "auto", name: "Another language", hello: "Another", sentence: "Your words, written as you say them." },
];

fn spoken(code: &str) -> &'static Spoken {
    LANGUAGES.iter().find(|l| l.code == code).unwrap_or(&LANGUAGES[15])
}

/// What a new user needs to know about a model: name, size in MB as downloaded, and one line.
fn about(id: &str) -> (&'static str, u32, &'static str) {
    match id {
        PARAKEET_ID => ("Parakeet Unified", 731, "Words appear as you speak. NVIDIA license, not open source."),
        PARAKEET_ULTRA_ID => ("Parakeet Ultra", 740, "Knows 25 European languages. Free to use with credit."),
        QWEN3_ASR_1_7B_ID => (
            "Qwen3-ASR 1.7B",
            1517,
            "Knows over 30 languages. About 4 times as slow as my usual pick. Open source.",
        ),
        WHISPER_TURBO => (
            "Whisper Large v3 Turbo",
            583,
            "Knows 99 languages, but slow: a 5-second sentence takes about 4 seconds on a fast PC. Open source.",
        ),
        WHISPER_SMALL => ("Whisper Small", 190, "Smallest file. Slower, and makes more mistakes."),
        _ => (
            "Cohere Transcribe Nano",
            528,
            "Knows 14 languages. Words appear when you finish. Open source.",
        ),
    }
}

/// The recommended model for a language, then the others worth offering.
fn choices(code: &str) -> Vec<&'static str> {
    const OFFERED: [&str; 6] =
        [COHERE_NANO_ID, PARAKEET_ID, PARAKEET_ULTRA_ID, QWEN3_ASR_1_7B_ID, WHISPER_TURBO, WHISPER_SMALL];
    let pick = |role| OFFERED.into_iter().find(|id| speech_picks::role(id, code) == Some(role));
    let mut ids = Vec::new();
    ids.extend(pick(speech_picks::Role::Everyday));
    ids.extend(pick(speech_picks::Role::Live));
    ids.extend(pick(speech_picks::Role::Accurate));
    ids.push(if code == "en" { WHISPER_SMALL } else { WHISPER_TURBO });
    let mut seen = Vec::new();
    ids.retain(|id| !seen.contains(id) && { seen.push(*id); true });
    ids
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moment {
    Privacy,
    Language,
    Arriving,
    Clean,
    Voice,
    /// The end: `true` once someone finished, `false` after "Not now".
    End(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Act {
    SetMode { dictation_only: bool },
    RestartEngine,
    ReadPolicy,
    /// The privacy screen's Continue. Nothing may be sent before it.
    AcceptPrivacy,
    SetLanguage(String),
    Download(String),
    CancelDownload,
    /// "Not now": Draftr opens without asking again at each launch.
    NotNow,
    GetFullDownload,
    Talk,
    StopTalking,
    AskPermission(Need),
    OpenPermissionSettings(Need),
    Finish,
}

/// Where the speech model stands.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Arrival {
    pub active: bool,
    pub got: u64,
    pub total: u64,
    pub status: String,
    pub error: String,
}

/// What went wrong, which decides what the person can do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trouble {
    /// The drive is full.
    Room,
    /// It broke off, and what arrived is kept.
    Dropped,
    Offline,
    /// The model is here, but it won't run.
    Engine,
}

/// What the screens need to know about the rest of Draftr this frame.
pub(crate) struct View<'a> {
    pub high_contrast: Option<Palette>,
    pub animate: bool,
    pub auto_check: &'a mut bool,
    /// The speech model in use, if one works.
    pub ready: bool,
    /// Why the engine can't start, once a model is there.
    pub engine_error: Option<&'a str>,
    /// The model Draftr came with or found. `None` when there is none.
    pub installed: Option<&'a str>,
    pub arrival: Arrival,
    pub talk_key: &'a str,
    pub recording: bool,
    pub working: bool,
    pub level: f32,
    pub recording_error: &'a str,
    /// What macOS allows. `None` on Windows.
    pub permissions: Option<&'a permissions::State>,
    /// The window is closed to the tray, so nothing has to be drawn.
    pub hidden: bool,
}

pub(crate) struct FirstLaunch {
    pub moment: Moment,
    /// Someone new also reads the privacy screen and picks a mode.
    pub newcomer: bool,
    pub language: String,
    pub model: String,
    pub dictation_only: bool,
    more: bool,
    /// The model being fetched. Progress stays after an error, so the screen can say what is saved.
    fetching: Option<String>,
    /// Straightens the sample sentence when nothing has to be downloaded.
    settled: f32,
    turned: f32,
    heard: Option<(Vec<(String, Part)>, String)>,
    heard_for: f32,
    /// Since when the engine has been down, so a restart doesn't look like a fault.
    down_since: Option<Instant>,
    lines: Lines,
}

fn words(text: &[(&str, Part)]) -> Vec<(String, Part)> {
    text.iter().map(|(t, p)| ((*t).to_owned(), *p)).collect()
}

/// Marks the words of `raw` that did not make it into `clean`.
pub(crate) fn mark_slips(raw: &str, clean: &str) -> Vec<(String, Part)> {
    let bare = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let raw: Vec<&str> = raw.split_whitespace().collect();
    let clean: Vec<String> = clean.split_whitespace().map(bare).collect();
    // The longest run of words both share, in order.
    let mut best = vec![vec![0_u16; clean.len() + 1]; raw.len() + 1];
    for i in (0..raw.len()).rev() {
        for j in (0..clean.len()).rev() {
            best[i][j] = if bare(raw[i]) == clean[j] {
                best[i + 1][j + 1] + 1
            } else {
                best[i + 1][j].max(best[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < raw.len() {
        let kept = j < clean.len() && bare(raw[i]) == clean[j] && best[i][j] == best[i + 1][j + 1] + 1;
        if !kept && j < clean.len() && best[i][j + 1] > best[i + 1][j] {
            j += 1;
            continue;
        }
        out.push((raw[i].to_owned(), if kept { Part::Keep } else { Part::Slip }));
        i += 1;
        j += usize::from(kept);
    }
    out
}

impl FirstLaunch {
    pub(crate) fn new(newcomer: bool, language: &str) -> Self {
        let language = spoken(language).code.to_owned();
        let model = choices(&language)[0].to_owned();
        FirstLaunch {
            moment: if newcomer { Moment::Privacy } else { Moment::Language },
            newcomer,
            language,
            model,
            dictation_only: true,
            more: false,
            fetching: None,
            settled: 0.0,
            turned: 0.0,
            heard: None,
            heard_for: 0.0,
            down_since: None,
            lines: Lines::new(),
        }
    }

    /// The person's first dictation, as heard and as Draftr would type it.
    pub(crate) fn hear(&mut self, raw: &str, clean: &str) {
        if self.moment == Moment::Voice && !clean.trim().is_empty() {
            self.heard = Some((mark_slips(raw, clean), clean.trim().to_owned()));
            self.heard_for = 0.0;
        }
    }

    #[cfg(test)]
    pub(crate) fn finish_turn(&mut self) {
        self.turned = 1.0;
    }

    /// The talk key works for the first try, and at the end, where the screen says to use it anywhere.
    pub(crate) fn wants_voice(&self) -> bool {
        matches!(self.moment, Moment::Voice | Moment::End(true))
    }

    /// The lines hold graphics memory, so they outlive the screens for a frame.
    pub(crate) fn lines(self) -> Lines {
        self.lines
    }

    fn english(&self) -> bool {
        self.language == "en"
    }

    fn go(&mut self, moment: Moment) {
        self.moment = moment;
        self.lines.ruffle();
        if moment == Moment::Clean {
            self.turned = 0.001;
        }
        if moment == Moment::Voice {
            self.heard = None;
        }
    }

    /// Whether the model Draftr already has suits the chosen language.
    fn suits(&self, view: &View<'_>) -> bool {
        cfg!(target_os = "macos")
            || view.installed.is_some_and(|id| {
                // Any language at all needs a model that knows many.
                let many = id == WHISPER_TURBO || id == QWEN3_ASR_1_7B_ID;
                models::knows_language(id, &self.language) && (self.language != "auto" || many)
            })
    }

    fn trouble(&self, view: &View<'_>) -> Option<Trouble> {
        if self.moment != Moment::Arriving || view.arrival.active {
            return None;
        }
        if self.fetching.is_some() && !view.arrival.error.is_empty() {
            return Some(if view.arrival.error.contains("enough room") {
                Trouble::Room
            } else if view.arrival.got > 0 {
                Trouble::Dropped
            } else {
                Trouble::Offline
            });
        }
        let down = self.down_since.is_some_and(|since| since.elapsed() > Duration::from_millis(1500));
        (down && (self.settled >= 1.0 || self.fetching.is_some())).then_some(Trouble::Engine)
    }

    /// The model these screens are getting, or have just got.
    pub(crate) fn fetching(&self) -> Option<&str> {
        self.fetching.as_deref()
    }

    /// Joins a download that was started in Settings.
    pub(crate) fn join(&mut self, id: &str) {
        self.model = id.to_owned();
        self.fetching = Some(id.to_owned());
        self.go(Moment::Arriving);
    }

    /// Draws the screens over the whole window and returns what the person chose.
    pub(crate) fn show(&mut self, ctx: &egui::Context, mut view: View<'_>) -> Vec<Act> {
        let mut acts = Vec::new();
        // Escape must not count as a choice here.
        ctx.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::Escape));
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let still = view.high_contrast.is_some() || self.lines.is_still(view.animate);
        self.down_since = match self.down_since {
            _ if view.engine_error.is_none() || view.arrival.active => None,
            since => since.or_else(|| Some(Instant::now())),
        };
        self.move_on(&view, if still { f32::INFINITY } else { dt });
        if still || view.hidden {
            // Nothing moves by itself, but the download and the engine still do.
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        let trouble = self.trouble(&view);
        let paper = match self.moment {
            Moment::Clean => {
                let t = ((self.turned - 0.5) * 2.4).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            }
            Moment::Voice | Moment::End(true) => 1.0,
            _ => 0.0,
        };
        let p = view.high_contrast.unwrap_or_else(|| if paper > 0.6 { paper_palette() } else { dark_palette() });
        let screen = ctx.screen_rect();
        let small = first_lines::narrow(screen.size());
        let area = egui::Area::new(egui::Id::new("draftr_first_launch"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .constrain(false)
            .interactable(true);
        area.show(ctx, |ui| {
            ui.ctx().memory_mut(|m| m.set_modal_layer(ui.layer_id()));
            ui.set_min_size(screen.size());
            ui.interact(screen, ui.id().with("sheet"), Sense::click());
            if view.high_contrast.is_some() || view.hidden {
                ui.painter().rect_filled(screen, CornerRadius::ZERO, p.bg);
            } else {
                let mut mood = self.mood(&view, small, trouble.is_some(), paper);
                if mood.left <= 0.0 {
                    // The lines end where the text begins.
                    let text = page_height(ui, (self.moment, trouble.is_some())) + 18.0 + screen.height() * 0.06;
                    let free = (1.0 - text / screen.height()).max(0.07);
                    mood.squeeze = ((free / mood.bottom).min(1.0) * 50.0).round() / 50.0;
                    mood.bottom = mood.bottom.min(free);
                }
                let scene = self.scene(&view, trouble.is_some(), still);
                self.lines.show(ui, screen, &scene, mood, view.animate);
            }
            style(ui, &p);
            let edge = if small { 18.0 } else { (screen.width() * 0.04).clamp(18.0, 56.0) };
            let head = Rect::from_min_size(screen.min + vec2(edge, 14.0), vec2(screen.width() - edge * 2.0, 30.0));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(head), |ui| {
                ui.horizontal(|ui| {
                    widgets::brand_mark(ui, &p, 26.0);
                    ui.label(RichText::new("Draftr").font(brand(16.0)).color(p.fg));
                });
            });
            let body = Rect::from_min_max(
                pos2(screen.left() + edge, screen.top() + 52.0),
                pos2(screen.right() - edge, screen.bottom() - 18.0),
            );
            let (width, side) = match self.moment {
                Moment::Privacy | Moment::Language | Moment::End(_) if !small => {
                    ((screen.width() * 0.43).clamp(400.0, 560.0), Align::Center)
                }
                _ => (body.width(), Align::Max),
            };
            let body = Rect::from_min_size(body.min, vec2(width.min(body.width()), body.height()));
            let key = (self.moment, trouble.is_some());
            let foot = |me: &mut Self, ui: &mut Ui, view: &mut View<'_>, acts: &mut Vec<Act>| match (&trouble, me.moment) {
                (None, Moment::Privacy) => me.privacy_foot(ui, &p, acts),
                (None, Moment::Language) => me.language_foot(ui, &p, view, acts),
                _ => {}
            };
            let mut state = (self, view, &mut acts);
            settle(ui, body, side, key, &mut state, |(me, view, acts), ui| match (&trouble, me.moment) {
                (Some(t), _) => me.trouble_page(ui, &p, view, *t, acts),
                (None, Moment::Privacy) => me.privacy_page(ui, &p, view, acts),
                (None, Moment::Language) => me.language_page(ui, &p, view, acts),
                (None, Moment::Arriving) => me.arriving_page(ui, &p, view, small, acts),
                (None, Moment::Clean) => me.clean_page(ui, &p, acts),
                (None, Moment::Voice) => me.voice_page(ui, &p, view, acts),
                (None, Moment::End(done)) => me.end_page(ui, &p, view, done, acts),
            }, |(me, view, acts), ui| foot(me, ui, view, acts));
        });
        acts
    }

    /// Moves everything that runs by itself. `dt` is infinite when nothing may move.
    fn move_on(&mut self, view: &View<'_>, dt: f32) {
        match self.moment {
            Moment::Arriving if self.fetching.is_none() => self.settled = (self.settled + dt / 3.2).min(1.0),
            Moment::Arriving if view.ready && !view.arrival.active && view.arrival.error.is_empty() => {
                self.fetching = None;
                self.settled = 1.0;
                self.go(Moment::Clean);
            }
            Moment::Clean if self.turned < 1.0 => self.turned = (self.turned + dt / TURN_SECS).min(1.0),
            Moment::Voice if self.heard.is_some() => self.heard_for = (self.heard_for + dt / 1.6).min(1.0),
            _ => {}
        }
    }

    fn arrived(&self, view: &View<'_>) -> f32 {
        if self.fetching.is_none() {
            return self.settled;
        }
        let total = view.arrival.total.max(1) as f32;
        if view.arrival.total == 0 { 0.0 } else { (view.arrival.got as f32 / total).clamp(0.0, 1.0) }
    }

    fn mood(&self, view: &View<'_>, small: bool, quiet: bool, paper: f32) -> Mood {
        let (left, bottom) = match self.moment {
            Moment::Privacy | Moment::Language if small => (0.0, 0.27),
            Moment::Privacy | Moment::Language => (0.51, 1.3),
            Moment::Arriving => (0.0, if small { 0.44 } else { 0.55 }),
            Moment::Clean => (0.0, if small { 0.42 } else { 0.5 }),
            Moment::Voice => (0.0, if small { 0.32 } else { 0.36 }),
            Moment::End(_) if small => (0.0, 0.22),
            Moment::End(_) => (0.5, 1.3),
        };
        let voice = if view.recording { 0.35 + (view.level * 14.0).max(0.0).sqrt().min(1.0) * 0.65 } else { 0.0 };
        Mood { paper, voice, quiet, left, bottom, squeeze: 1.0 }
    }

    fn scene(&self, view: &View<'_>, trouble: bool, still: bool) -> Scene {
        let say = |rows: &[&str], calm| Scene::Say { rows: rows.iter().map(|r| (*r).to_owned()).collect(), calm };
        let me = spoken(&self.language);
        match self.moment {
            Moment::Privacy => say(&["what", "you", "say"], 150.0),
            Moment::Language => say(&[if me.code == "auto" { "Hello?" } else { me.hello }], 235.0),
            Moment::Voice => match &self.heard {
                Some((raw, clean)) if first_lines::can_draw(clean) && raw.len() <= 24 => {
                    Scene::Spoken { words: raw.clone(), clean: clean.clone(), tidied: self.heard_for }
                }
                Some(_) => Scene::Spoken { words: Vec::new(), clean: "\u{2009}".into(), tidied: 1.0 },
                None => Scene::Spoken { words: Vec::new(), clean: String::new(), tidied: 0.0 },
            },
            Moment::End(_) => say(&["talk"], 235.0),
            Moment::Arriving | Moment::Clean => {
                let (messy, clean) = if self.english() {
                    use Part::{Keep, Settled, Slip};
                    (
                        words(&[
                            ("um,", Slip),
                            ("let's", Keep),
                            ("text", Keep),
                            ("José", Slip),
                            ("at 3 p.m.", Slip),
                            ("actually,", Slip),
                            ("that's", Slip),
                            ("Sarah at 4 p.m.", Settled),
                        ]),
                        words(&[("Let's text", Keep), ("Sarah at 4 p.m.", Settled)]),
                    )
                } else {
                    let whole: Vec<(String, Part)> = if first_lines::picture(me.sentence).is_some() {
                        vec![(me.sentence.to_owned(), Part::Keep)]
                    } else {
                        me.sentence.split(' ').map(|w| (w.to_owned(), Part::Keep)).collect()
                    };
                    (whole.clone(), whole)
                };
                let arrived = if self.moment == Moment::Clean { 1.0 } else { self.arrived(view) };
                let arrived = if trouble { arrived.min(0.99) } else { arrived };
                // A still picture is worked out anew for each step, so it takes fewer of them.
                let arrived = if still && arrived < 1.0 { (arrived * 48.0).floor() / 48.0 } else { arrived };
                Scene::Sentence { messy, clean, arrived, tidied: if self.moment == Moment::Clean { self.turned } else { 0.0 } }
            }
        }
    }

    fn privacy_page(&mut self, ui: &mut Ui, p: &Palette, view: &mut View<'_>, acts: &mut Vec<Act>) {
        let (start, end) = PRIVACY_TITLE.split_at("What you say ".len());
        heading(ui, p, start, end, 34.0);
        body(ui, p, "Recordings, transcripts, notes and settings stay here unless you use one of these.", 14.5, p.fg);
        ui.add_space(4.0);
        for (i, (name, state, text)) in POINTS.into_iter().enumerate() {
            rule(ui, p);
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).font(strong(14.5)).color(p.fg));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if i == 0 {
                        widgets::pill_toggle_labeled(ui, p, view.auto_check, UPDATE_TOGGLE);
                        ui.label(RichText::new(if *view.auto_check { "On" } else { "Off" }).size(13.5).color(p.fg));
                    } else {
                        ui.label(RichText::new(state).size(13.5).color(p.fg));
                    }
                });
            });
            body(ui, p, text, 13.0, p.muted);
            ui.add_space(2.0);
        }
        rule(ui, p);
    }

    fn privacy_foot(&mut self, ui: &mut Ui, p: &Palette, acts: &mut Vec<Act>) {
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            if go_btn(ui, p, "Continue").clicked() {
                acts.push(Act::AcceptPrivacy);
                self.go(Moment::Language);
            }
            if alt_btn(ui, p, "Read the privacy policy").clicked() {
                acts.push(Act::ReadPolicy);
            }
        });
        ui.add_space(4.0);
        body(ui, p, "Nothing is sent before you choose Continue.", 13.0, p.muted);
    }

    fn language_page(&mut self, ui: &mut Ui, p: &Palette, view: &View<'_>, acts: &mut Vec<Act>) {
        heading(ui, p, "Say hello ", "in your language", 38.0);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for l in &LANGUAGES {
                if hello_btn(ui, p, l, l.code == self.language).clicked() && l.code != self.language {
                    self.language = l.code.to_owned();
                    self.model = choices(l.code)[0].to_owned();
                    self.more = false;
                    self.lines.ruffle();
                    acts.push(Act::SetLanguage(l.code.to_owned()));
                }
            }
        });
        ui.add_space(16.0);
        if self.suits(view) {
            rule(ui, p);
            ui.add_space(8.0);
            let name = spoken(&self.language).name;
            let line = if cfg!(target_os = "macos") {
                "Draftr uses your Mac's own speech. If it doesn't know your language, Settings has other models.".to_owned()
            } else if self.language == "auto" {
                "Speech is already here, and nothing has to be downloaded.".to_owned()
            } else {
                format!("Speech for {name} is already here. Nothing has to be downloaded.")
            };
            body(ui, p, &line, 15.0, p.fg);
            return;
        }
        let ids = choices(&self.language);
        let shown = if self.more { &ids[..] } else { &[] };
        if !self.more {
            let (name, size, text) = about(&self.model);
            rule(ui, p);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).font(brand(18.0)).color(p.fg));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(size_text(size)).font(brand(18.0)).color(p.fg));
                });
            });
            let before = if self.language == "auto" {
                "I haven't compared models for your language, so this is the one that knows the most. ".to_owned()
            } else if self.model == ids[0] {
                format!("My pick for {}. ", spoken(&self.language).name)
            } else {
                String::new()
            };
            body(ui, p, &(before + text), 14.0, p.muted);
        }
        for id in shown {
            rule(ui, p);
            if model_row(ui, p, id, *id == ids[0] && self.language != "auto", *id == self.model).clicked() {
                self.model = (*id).to_owned();
            }
        }
    }

    fn language_foot(&mut self, ui: &mut Ui, p: &Palette, view: &View<'_>, acts: &mut Vec<Act>) {
        ui.add_space(12.0);
        if self.suits(view) {
            if go_btn(ui, p, "Continue").clicked() {
                self.fetching = None;
                self.settled = 0.0;
                self.go(Moment::Arriving);
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if go_btn(ui, p, &format!("Download {}", size_text(about(&self.model).1))).clicked() {
                self.fetch(acts);
            }
            if choices(&self.language).len() > 1 && alt_btn(ui, p, if self.more { "Fewer choices" } else { "Other choices" }).clicked() {
                self.more = !self.more;
            }
            if alt_btn(ui, p, "Not now").clicked() {
                acts.push(Act::NotNow);
                self.go(Moment::End(false));
            }
        });
        ui.add_space(4.0);
        body(ui, p, if self.model.starts_with("whisper:") {
            "It comes from Hugging Face and GitHub, which see your internet address."
        } else {
            "It comes from Hugging Face, which sees your internet address."
        }, 13.0, p.muted);
    }

    fn fetch(&mut self, acts: &mut Vec<Act>) {
        self.fetching = Some(self.model.clone());
        acts.push(Act::Download(self.model.clone()));
        if self.moment != Moment::Arriving {
            self.go(Moment::Arriving);
        }
    }

    fn arriving_page(&mut self, ui: &mut Ui, p: &Palette, view: &View<'_>, small: bool, acts: &mut Vec<Act>) {
        let words = |me: &mut Self, ui: &mut Ui, acts: &mut Vec<Act>| {
            let fetching = me.fetching.is_some();
            let title = if fetching { ("It's learning ", "to follow you") } else { ("How will you ", "use it?") };
            heading(ui, p, title.0, title.1, 30.0);
            if fetching {
                let a = &view.arrival;
                let mb = |b: u64| thousands((b / 1_000_000) as u32);
                let line = if a.active && a.total > 0 && a.got < a.total {
                    format!("{} of {} MB. You can close the window. It keeps going.", mb(a.got), mb(a.total))
                } else if a.active && !a.status.is_empty() {
                    a.status.clone()
                } else {
                    "Getting it ready.".to_owned()
                };
                body(ui, p, &line, 14.5, p.muted);
                ui.add_space(4.0);
                if alt_btn(ui, p, "Stop the download").clicked() {
                    acts.push(Act::CancelDownload);
                    me.fetching = None;
                    me.go(Moment::Language);
                }
            } else {
                body(ui, p, "You can change this later in Settings.", 14.5, p.muted);
                ui.add_space(8.0);
                let ready = view.ready;
                let label = if ready { "Continue" } else { "Getting ready" };
                if big_btn(ui, p, label, ready, 44.0).clicked() {
                    me.settled = 1.0;
                    me.go(Moment::Clean);
                }
            }
        };
        if !self.newcomer {
            words(self, ui, acts);
        } else if small {
            words(self, ui, acts);
            ui.add_space(12.0);
            self.modes(ui, p, acts);
        } else {
            let width = ui.available_width();
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(width * 0.46, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(width * 0.46);
                    words(self, ui, acts);
                });
                ui.add_space(width * 0.06);
                ui.allocate_ui_with_layout(vec2(width * 0.44, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(width * 0.44);
                    self.modes(ui, p, acts);
                });
            });
        }
    }

    /// Draftr's two sizes. The choice counts at once, so quitting doesn't lose it.
    fn modes(&mut self, ui: &mut Ui, p: &Palette, acts: &mut Vec<Act>) {
        for (only, name, text) in [
            (true, "Dictation Only", "Speak into a text box in another app."),
            (false, "Full Workspace", "Dictate, edit drafts and take meeting notes."),
        ] {
            if mode_btn(ui, p, name, text, self.dictation_only == only).clicked() {
                self.dictation_only = only;
                acts.push(Act::SetMode { dictation_only: only });
            }
            ui.add_space(8.0);
        }
    }

    fn clean_page(&mut self, ui: &mut Ui, p: &Palette, acts: &mut Vec<Act>) {
        if self.turned < 0.7 {
            // Keep the space, so the words don't move once they appear.
            ui.disable();
            ui.set_invisible();
        }
        let size = (ui.available_width() * 0.066).clamp(34.0, 72.0);
        if self.english() {
            heading(ui, p, "Say it messy.\n", "Get it clean.", size);
        } else {
            heading(ui, p, "Say it out loud.\n", "See it written.", size);
        }
        let place = if cfg!(target_os = "macos") { "Mac" } else { "PC" };
        body(ui, p, &format!("It runs on this {place} now, with or without internet."), 16.0, p.fg);
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            if go_btn(ui, p, "Try it with your voice").clicked() {
                self.go(Moment::Voice);
            }
            if alt_btn(ui, p, "Skip this").clicked() {
                acts.push(Act::Finish);
            }
        });
        ui.add_space(24.0);
    }

    /// Asks for the microphone before the first try, so nobody talks to a Mac that isn't listening.
    fn mic_page(&mut self, ui: &mut Ui, p: &Palette, notice: &Notice, acts: &mut Vec<Act>) {
        ui.vertical_centered(|ui| {
            ui.set_max_width(ui.available_width().min(620.0));
            let end = match (notice.ask, notice.open) {
                (Some(_), _) => "first",
                (_, Some(_)) => "is off",
                _ => "is blocked",
            };
            heading(ui, p, "Your microphone ", end, 36.0);
            body(ui, p, &notice.says, 15.0, p.fg);
            if !notice.steps.is_empty() {
                ui.add_space(4.0);
                body(ui, p, &notice.steps.join(" "), 14.0, p.muted);
            }
            ui.add_space(14.0);
            centered_row(ui, |ui| {
                if let Some(label) = notice.ask {
                    if big_btn(ui, p, label, true, 48.0).clicked() {
                        acts.push(Act::AskPermission(notice.need));
                    }
                }
                if let Some(label) = notice.open {
                    if big_btn(ui, p, label, true, 48.0).clicked() {
                        acts.push(Act::OpenPermissionSettings(notice.need));
                    }
                }
                if alt_btn(ui, p, "Skip this").clicked() {
                    self.go(Moment::End(true));
                }
            });
            ui.add_space(20.0);
        });
    }

    fn voice_page(&mut self, ui: &mut Ui, p: &Palette, view: &View<'_>, acts: &mut Vec<Act>) {
        let key = view.talk_key;
        let english = self.english();
        let missing = view.permissions.and_then(permissions::notice);
        if let Some(notice) = missing.as_ref().filter(|n| n.need == Need::Mic && !view.recording && !view.working) {
            return self.mic_page(ui, p, notice, acts);
        }
        ui.vertical_centered(|ui| {
            ui.set_max_width(ui.available_width().min(700.0));
            // The button works without the talk key's permission. The last page helps with that one.
            let hold = if missing.is_some() { "Press the button ".to_owned() } else { format!("Hold {key} ") };
            let (start, end) = if view.recording && english {
                ("Change your mind ", "halfway")
            } else if view.recording {
                ("I'm ", "listening")
            } else if view.working {
                ("Writing ", "it down")
            } else if !view.recording_error.is_empty() {
                ("I couldn't ", "hear you")
            } else if self.heard.is_some() {
                ("The first draft ", "stays between us")
            } else if english {
                (hold.as_str(), "and ramble")
            } else {
                (hold.as_str(), "and say hello")
            };
            heading(ui, p, start, end, 36.0);
            if !view.recording_error.is_empty() {
                body(ui, p, view.recording_error, 14.0, p.rec);
            } else if english && self.heard.is_none() {
                body(ui, p, "Try: \u{201c}Um, let's meet Monday, sorry, Tuesday.\u{201d}", 14.5, p.muted);
            }
            ui.add_space(6.0);
            note(ui, p, self.heard.as_ref().map_or("", |h| h.1.as_str()));
            ui.add_space(14.0);
            let label = match (view.recording, view.working, self.heard.is_some()) {
                (true, ..) => "Stop",
                (_, true, _) => "One moment",
                (.., true) => "Speak again",
                _ => "Press to speak",
            };
            centered_row(ui, |ui| {
                if big_btn(ui, p, label, !view.working, 48.0).clicked() {
                    if view.recording {
                        acts.push(Act::StopTalking);
                    } else {
                        self.heard = None;
                        acts.push(Act::Talk);
                    }
                }
                if self.heard.is_some() && !view.recording && alt_btn(ui, p, "Finish").clicked() {
                    self.go(Moment::End(true));
                } else if self.heard.is_none() && !view.recording && !view.working && alt_btn(ui, p, "Skip this").clicked() {
                    self.go(Moment::End(true));
                }
            });
            ui.add_space(20.0);
        });
    }

    fn end_page(&mut self, ui: &mut Ui, p: &Palette, view: &View<'_>, done: bool, acts: &mut Vec<Act>) {
        let key = view.talk_key;
        if let Some(notice) = view.permissions.and_then(permissions::notice).filter(|_| done) {
            if notice.ask.is_none() && notice.open.is_none() {
                heading(ui, p, "Your microphone ", "is blocked", 36.0);
                body(ui, p, &notice.says, 15.0, p.fg);
            } else {
                heading(ui, p, "Draftr needs ", "your OK", 36.0);
                body(ui, p, &format!("{}. {}", notice.title, notice.says), 15.0, p.fg);
            }
            for (i, step) in notice.steps.iter().enumerate() {
                body(ui, p, &format!("{}. {step}", i + 1), 14.0, p.fg);
            }
            if let Some(also) = view.permissions.and_then(permissions::also_keys) {
                body(ui, p, also, 14.0, p.fg);
            }
            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                if let Some(label) = notice.open {
                    if go_btn(ui, p, label).clicked() {
                        acts.push(Act::OpenPermissionSettings(notice.need));
                    }
                }
                if let Some(label) = notice.ask {
                    if alt_btn(ui, p, label).clicked() {
                        acts.push(Act::AskPermission(notice.need));
                    }
                }
                if alt_btn(ui, p, "Open Draftr").clicked() {
                    acts.push(Act::Finish);
                }
            });
        } else if done {
            heading(ui, p, "Talk anywhere ", "you can type", 40.0);
            body(ui, p, &format!("Hold {key} and talk. Draftr types where your cursor is, in any app."), 16.0, p.fg);
            ui.add_space(14.0);
            if go_btn(ui, p, "Open Draftr").clicked() {
                acts.push(Act::Finish);
            }
        } else {
            let line = if let Some(id) = view.installed {
                heading(ui, p, "You can change ", "this later", 40.0);
                format!("Draftr keeps using {} for now. Settings has the other models.", about(id).0)
            } else {
                heading(ui, p, "Speech ", "can wait", 40.0);
                format!("Draftr opens without it. Press {key} any time, and this comes back.")
            };
            body(ui, p, &line, 16.0, p.fg);
            if self.newcomer {
                ui.add_space(12.0);
                self.modes(ui, p, acts);
            }
            ui.add_space(14.0);
            ui.horizontal_wrapped(|ui| {
                if go_btn(ui, p, "Open Draftr").clicked() {
                    acts.push(Act::Finish);
                }
                if alt_btn(ui, p, "Set up speech").clicked() {
                    self.go(Moment::Language);
                }
            });
        }
    }

    fn trouble_page(&mut self, ui: &mut Ui, p: &Palette, view: &View<'_>, trouble: Trouble, acts: &mut Vec<Act>) {
        let error = view.arrival.error.as_str();
        let (start, end, text) = match trouble {
            Trouble::Room => ("Not enough room ", "yet", error.to_owned()),
            Trouble::Dropped => {
                let (start, end, text, _) = dropped_words(error);
                (start, end, text)
            }
            Trouble::Offline => ("No connection ", "yet", format!("{error} Speech needs one download.")),
            Trouble::Engine => (
                "Speech ",
                "didn't start",
                format!("{} If trying again doesn't help, Settings can check the model's file and repair it.", view.engine_error.unwrap_or_default()),
            ),
        };
        heading(ui, p, start, end, 40.0);
        ui.set_max_width(620.0);
        body(ui, p, text.trim(), 15.5, p.fg);
        let network = matches!(trouble, Trouble::Dropped | Trouble::Offline);
        if network {
            let hint = "On a work network, your browser often gets through when Draftr can't. The full download has speech inside.";
            body(ui, p, hint, 14.0, p.muted);
        }
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            let label = match trouble {
                Trouble::Room => "Check again",
                Trouble::Dropped => dropped_words(error).3,
                Trouble::Offline | Trouble::Engine => "Try again",
            };
            if go_btn(ui, p, label).clicked() {
                if trouble == Trouble::Engine {
                    self.down_since = None;
                    acts.push(Act::RestartEngine);
                } else {
                    self.fetch(acts);
                }
            }
            if network && alt_btn(ui, p, "Get the full download").clicked() {
                acts.push(Act::GetFullDownload);
            }
            let smaller = trouble == Trouble::Room && self.english() && self.model != WHISPER_SMALL;
            if smaller && alt_btn(ui, p, "Take the smallest one, 190 MB").clicked() {
                self.model = WHISPER_SMALL.to_owned();
                self.fetch(acts);
            }
            if alt_btn(ui, p, if trouble == Trouble::Engine { "Open Draftr" } else { "Not now" }).clicked() {
                if trouble == Trouble::Engine {
                    acts.push(Act::Finish);
                } else {
                    acts.push(Act::NotNow);
                    self.go(Moment::End(false));
                }
            }
        });
        ui.add_space(24.0);
    }
}

fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Draftr's own navy and amber, whatever theme is set. The page has to turn from night to paper.
fn dark_palette() -> Palette {
    Palette {
        bg: hex(0x0d1727),
        surface: hex(0x12203a),
        fg: hex(0xf5efe2),
        muted: hex(0xb4c1d6),
        line: hex(0x3c5376),
        accent: hex(0xeeb044),
        accent_fg: hex(0x1c1406),
        blue: hex(0x7fb6f4),
        ..ThemeId::MidnightBeacon.palette()
    }
}

fn paper_palette() -> Palette {
    Palette {
        dark: false,
        bg: hex(0xf4f1e4),
        surface: hex(0xffffff),
        surface2: hex(0xe9e5d5),
        fg: hex(0x12233a),
        muted: hex(0x4b5a73),
        faint: hex(0x5d6a80),
        line: hex(0xc2bfab),
        accent: hex(0x12233a),
        accent_fg: hex(0xf5efe2),
        rec: hex(0xa3222b),
        blue: hex(0x1d4f8f),
        ..ThemeId::MidnightBeacon.palette()
    }
}

fn style(ui: &mut Ui, p: &Palette) {
    let v = ui.visuals_mut();
    v.dark_mode = p.dark;
    v.override_text_color = Some(p.fg);
    v.hyperlink_color = p.blue;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.blue);
    v.selection.stroke = Stroke::new(2.0_f32, p.blue);
    ui.spacing_mut().item_spacing = vec2(10.0, 4.0);
}

fn brand(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("brand".into()))
}

fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

fn page_id(key: (Moment, bool)) -> egui::Id {
    egui::Id::new(("draftr_first_launch_page", format!("{key:?}")))
}

/// How tall a page was when it was last drawn, with its foot.
fn page_height(ui: &Ui, key: (Moment, bool)) -> f32 {
    ui.ctx().data(|d| d.get_temp::<(f32, f32)>(page_id(key))).map_or(0.0, |(page, foot)| page + foot)
}

/// Places a page in the middle or at the bottom. When the window is short the page scrolls, and its
/// foot, with the buttons, stays in view.
fn settle<S>(
    ui: &mut Ui,
    area: Rect,
    side: Align,
    key: (Moment, bool),
    state: &mut S,
    page: impl FnOnce(&mut S, &mut Ui),
    foot: impl FnOnce(&mut S, &mut Ui),
) {
    let id = page_id(key);
    let known = ui.ctx().data(|d| d.get_temp::<(f32, f32)>(id));
    let (page_h, foot_h) = known.unwrap_or((area.height(), 0.0));
    let room = (area.height() - foot_h).max(60.0);
    let free = (room - page_h).max(0.0);
    let top = match side {
        Align::Min => 0.0,
        Align::Center => free * 0.5,
        Align::Max => free,
    };
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(area), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if known.is_none() {
            // The first pass only measures.
            ui.set_invisible();
            ui.ctx().request_repaint();
        }
        ui.add_space(top);
        let inner = egui::ScrollArea::vertical()
            .id_salt(id)
            .max_height(if known.is_some() { page_h.min(room) } else { f32::INFINITY })
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    // The scroll bar needs a little room of its own.
                    ui.set_width(area.width() - if page_h > room { 14.0 } else { 0.0 });
                    page(state, ui);
                })
                .response
                .rect
                .height()
            });
        let foot = ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.set_width(area.width());
            foot(state, ui);
        });
        let now = (inner.inner.ceil(), foot.response.rect.height().ceil());
        if known != Some(now) {
            ui.ctx().data_mut(|d| d.insert_temp(id, now));
            ui.ctx().request_repaint();
        }
    });
}

fn heading(ui: &mut Ui, p: &Palette, start: &str, end: &str, size: f32) {
    let size = size.min(ui.available_width() * 0.105);
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    job.halign = ui.layout().horizontal_placement();
    let line_height = Some(size * 1.12);
    if !start.is_empty() {
        let format = TextFormat { font_id: brand(size), color: p.fg, line_height, ..Default::default() };
        job.append(start, 0.0, format);
    }
    if !end.is_empty() {
        let font_id = FontId::new(size * 1.05, FontFamily::Name("serif".into()));
        job.append(end, 0.0, TextFormat { font_id, color: p.blue, italics: true, line_height, ..Default::default() });
    }
    ui.add(egui::Label::new(job).wrap());
    ui.add_space(size * 0.16);
}

fn body(ui: &mut Ui, _p: &Palette, text: &str, size: f32, color: Color32) {
    ui.add(egui::Label::new(RichText::new(text).size(size).line_height(Some(size * 1.4)).color(color)).wrap());
}

/// A row in the middle of the page. Its width is known from the frame before.
fn centered_row(ui: &mut Ui, row: impl FnOnce(&mut Ui)) {
    let id = egui::Id::new("draftr_first_launch_row");
    let wide = ui.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(260.0);
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - wide) * 0.5).max(0.0) - ui.spacing().item_spacing.x);
        let now = ui.horizontal(row).response.rect.width();
        if (now - wide).abs() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(id, now));
            ui.ctx().request_repaint();
        }
    });
}

fn rule(ui: &mut Ui, p: &Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, p.line));
}

fn thousands(n: u32) -> String {
    if n >= 1000 { format!("{},{:03}", n / 1000, n % 1000) } else { n.to_string() }
}

fn size_text(mb: u32) -> String {
    format!("{} MB", thousands(mb))
}

fn focus_ring(ui: &Ui, p: &Palette, r: &Response) {
    if r.has_focus() {
        let stroke = Stroke::new(2.0_f32, p.blue);
        ui.painter().rect_stroke(r.rect.expand(3.0), CornerRadius::same(12), stroke, egui::StrokeKind::Middle);
    }
}

fn big_btn(ui: &mut Ui, p: &Palette, text: &str, enabled: bool, height: f32) -> Response {
    let (fg, fill) =
        if enabled { (p.accent_fg, p.accent) } else { (p.disabled_btn_fg(), p.disabled_btn_fill()) };
    let label = RichText::new(text).font(strong(16.0)).color(fg);
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(22.0, 8.0);
        let button = egui::Button::new(label).fill(fill).corner_radius(CornerRadius::same(10)).min_size(vec2(0.0, height));
        let r = ui.add_enabled(enabled, button);
        focus_ring(ui, p, &r);
        r
    })
    .inner
}

fn go_btn(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    big_btn(ui, p, text, true, 48.0)
}

fn alt_btn(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    let label = RichText::new(text).size(15.0).underline().color(p.fg);
    let button = egui::Button::new(label).fill(Color32::TRANSPARENT).stroke(Stroke::NONE).min_size(vec2(0.0, 44.0));
    let r = ui.add(button);
    focus_ring(ui, p, &r);
    r
}

/// A greeting in the language itself. Some scripts are drawn from a picture.
fn hello_btn(ui: &mut Ui, p: &Palette, l: &Spoken, on: bool) -> Response {
    let (fg, fill) = if on { (p.bg, p.fg) } else { (p.fg, p.bg.gamma_multiply(0.6)) };
    let font = if on { strong(15.0) } else { FontId::proportional(15.0) };
    let galley = ui.painter().layout_no_wrap(l.hello.to_owned(), font, fg);
    let texture = first_lines::picture(l.hello).map(|image| {
        let id = egui::Id::new(("draftr_hello", l.code));
        ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
            let size = [image.width() as usize, image.height() as usize];
            let pixels = image.pixels().map(|v| Color32::from_white_alpha(v.0[0])).collect();
            let picture = egui::ColorImage { size, pixels };
            let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..Default::default() };
            let made = ui.ctx().load_texture(format!("draftr_hello_{}", l.code), picture, options);
            ui.ctx().data_mut(|d| d.insert_temp(id, made.clone()));
            made
        })
    });
    let inner = texture.as_ref().map_or(galley.size(), |t| t.size_vec2() * (15.0 / 96.0));
    let (rect, r) = ui.allocate_exact_size(vec2(inner.x + 24.0, 40.0), Sense::click());
    let r = r.on_hover_text(l.name);
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, ui.is_enabled(), on, l.name));
    let edge = if on { p.fg } else if r.hovered() { p.blue } else { p.line };
    let corner = CornerRadius::same(8);
    ui.painter().rect(rect, corner, fill, Stroke::new(1.0_f32, edge), egui::StrokeKind::Inside);
    let at = Rect::from_center_size(rect.center(), inner);
    match texture {
        Some(t) => {
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(t.id(), at.translate(vec2(0.0, 1.5)), whole, fg);
        }
        None => {
            ui.painter().galley(at.min, galley, fg);
        }
    }
    focus_ring(ui, p, &r);
    r
}

fn row_text(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout(text.to_owned(), font, color, width)
}

fn model_row(ui: &mut Ui, p: &Palette, id: &str, pick: bool, on: bool) -> Response {
    let (name, size, text) = about(id);
    let width = ui.available_width();
    let color = if on { p.accent } else { p.fg };
    let text = format!("{}{text}", if pick { "My pick. " } else { "" });
    let title = row_text(ui, name, strong(15.0), color, width - 110.0);
    let amount = row_text(ui, &size_text(size), strong(15.0), color, 90.0);
    let detail = row_text(ui, &text, FontId::proportional(13.0), p.muted, width - 20.0);
    let height = title.size().y + detail.size().y + 16.0;
    let (rect, r) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, ui.is_enabled(), on, format!("{name}. {text}")));
    let y = rect.top() + 7.0;
    ui.painter().galley(pos2(rect.right() - amount.size().x, y), amount, color);
    let below = y + title.size().y + 2.0;
    // A dot as well as a color, for people who don't see the difference in color.
    let dot = pos2(rect.left() + 6.0, y + title.size().y * 0.5);
    ui.painter().circle_stroke(dot, 5.5, Stroke::new(1.5_f32, color));
    if on {
        ui.painter().circle_filled(dot, 2.8, color);
    }
    ui.painter().galley(pos2(rect.left() + 20.0, y), title, color);
    ui.painter().galley(pos2(rect.left() + 20.0, below), detail, p.muted);
    focus_ring(ui, p, &r);
    r
}

fn mode_btn(ui: &mut Ui, p: &Palette, name: &str, text: &str, on: bool) -> Response {
    let width = ui.available_width();
    let title = row_text(ui, name, strong(15.5), p.fg, width - 30.0);
    let detail = row_text(ui, text, FontId::proportional(13.5), p.muted, width - 30.0);
    let height = title.size().y + detail.size().y + 24.0;
    let (rect, r) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, ui.is_enabled(), on, format!("{name}. {text}")));
    let edge = if on { Stroke::new(2.0_f32, p.accent) } else { Stroke::new(1.0_f32, if r.hovered() { p.blue } else { p.line }) };
    ui.painter().rect(rect, CornerRadius::same(10), p.bg.gamma_multiply(0.8), edge, egui::StrokeKind::Inside);
    let below = rect.top() + 13.0 + title.size().y;
    ui.painter().galley(pos2(rect.left() + 15.0, rect.top() + 11.0), title, p.fg);
    ui.painter().galley(pos2(rect.left() + 15.0, below), detail, p.muted);
    focus_ring(ui, p, &r);
    r
}

/// The page the first words land on.
fn note(ui: &mut Ui, p: &Palette, text: &str) {
    let width = ui.available_width().min(700.0);
    Frame::default()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.line))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(width - 32.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.label(RichText::new("A note in any other app").size(12.5).color(p.muted));
                ui.add_space(4.0);
                ui.set_min_height(58.0);
                body(ui, p, if text.is_empty() { "|" } else { text }, 20.0, if text.is_empty() { p.faint } else { p.fg });
            });
        });
}

/// The heading, the message and the button for a download that stopped partway. The message comes
/// from `download.rs`, which knows whether anything was saved.
fn dropped_words(error: &str) -> (&'static str, &'static str, String, &'static str) {
    if error.contains("carries on from there") {
        ("The line ", "went quiet", error.to_owned(), "Carry on")
    } else {
        ("The download ", "didn't finish", error.to_owned(), "Try again")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_link_is_one_draftr_may_open_and_the_policy_covers_every_point() {
        assert!(crate::diagnostics::validate_approved_github_url(POLICY_URL).is_ok());
        assert!(crate::diagnostics::validate_approved_github_url(RELEASE_URL).is_ok());
        let policy = include_str!("../../PRIVACY.md");
        for heading in ["Update check", "Downloads", "Paid cloud AI", "AI assistants", "Comments and problem reports"] {
            assert!(policy.contains(heading), "PRIVACY.md does not cover {heading}");
        }
        assert!(policy.contains(UPDATE_TOGGLE));
    }

    #[test]
    fn every_language_draftr_lists_has_a_greeting_a_sentence_and_a_model_that_knows_it() {
        for (code, _) in crate::storage::SPEECH_LANGUAGE_OPTIONS {
            let l = LANGUAGES.iter().find(|l| l.code == *code).unwrap_or_else(|| panic!("{code} is missing"));
            assert!(first_lines::can_draw(l.hello), "{code}: {}", l.hello);
            assert!(first_lines::can_draw(l.sentence), "{code}: {}", l.sentence);
            if cfg!(target_os = "macos") {
                continue;
            }
            for id in choices(code) {
                let entry = models::find_speech_entry(id).unwrap_or_else(|| panic!("{id} is not in the catalog"));
                assert!(*code == "auto" || models::knows_language(id, code), "{id} doesn't know {code}");
                // The catalog counts in MiB for some files and MB for others, so allow for both.
                let (shown, listed) = (about(id).1 as f32, entry.size_mb as f32);
                assert!((0.98..1.07).contains(&(shown / listed)), "{id}: {shown} MB against {listed}");
            }
            if let Some(best) = choices(code).first().filter(|_| *code != "auto") {
                assert_eq!(speech_picks::role(best, code), Some(speech_picks::Role::Everyday), "{code}");
            }
        }
    }

    #[test]
    fn slips_are_the_words_that_did_not_make_it() {
        let marked = |raw, clean| {
            let all = mark_slips(raw, clean);
            assert_eq!(all.iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" "), raw);
            all.into_iter().filter(|w| w.1 == Part::Slip).map(|w| w.0).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(marked("Um, let's meet Monday, sorry, Tuesday.", "Let's meet Tuesday."), "Um, Monday, sorry,");
        assert_eq!(marked("Hello there", "Hello there."), "");
        assert_eq!(marked("one two", "One new two"), "");
        assert_eq!(marked("so it is", ""), "so it is");
        assert_eq!(marked("the the end", "The end"), "the");
    }

    fn view<'a>(check: &'a mut bool, installed: Option<&'a str>, arrival: Arrival) -> View<'a> {
        View {
            high_contrast: None,
            animate: false,
            auto_check: check,
            ready: false,
            engine_error: None,
            installed,
            arrival,
            talk_key: "Right Ctrl",
            recording: false,
            working: false,
            level: 0.0,
            recording_error: "",
            permissions: None,
            hidden: false,
        }
    }

    #[test]
    fn each_kind_of_trouble_gets_its_own_way_out() {
        let mut check = false;
        let mut screens = FirstLaunch::new(true, "en");
        screens.join(COHERE_NANO_ID);
        let failed = |error: &str, got| Arrival { error: error.into(), got, total: 100, ..Arrival::default() };
        let mut kind = |arrival: Arrival| screens.trouble(&view(&mut check, None, arrival));
        assert_eq!(kind(Arrival { active: true, ..failed("old", 0) }), None);
        assert_eq!(kind(failed("There isn't enough room on drive C.", 0)), Some(Trouble::Room));
        assert_eq!(kind(failed("The connection dropped.", 40)), Some(Trouble::Dropped));
        assert_eq!(kind(failed("Draftr could not reach the download site.", 0)), Some(Trouble::Offline));
        // An engine that is only starting is no trouble. One that stays down is, and needs no download.
        let down = |screens: &FirstLaunch, check: &mut bool| {
            let mut v = view(check, None, Arrival::default());
            v.engine_error = Some("no runtime");
            screens.trouble(&v)
        };
        screens.down_since = Some(Instant::now());
        assert_eq!(down(&screens, &mut check), None);
        screens.down_since = Instant::now().checked_sub(Duration::from_secs(3));
        assert_eq!(down(&screens, &mut check), Some(Trouble::Engine));
    }

    #[test]
    fn high_contrast_shows_the_next_page_at_once() {
        // It draws no lines, so nothing asks for the next picture while the page would turn.
        let ctx = egui::Context::default();
        crate::app::install_fonts(&ctx);
        let mut screens = FirstLaunch::new(true, "en");
        screens.go(Moment::Clean);
        let mut check = false;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let mut v = view(&mut check, None, Arrival::default());
            (v.high_contrast, v.animate) = (Some(crate::theme::ThemeId::HighContrast.palette()), true);
            screens.show(ctx, v);
        });
        assert_eq!(screens.turned, 1.0);
    }

    #[test]
    fn only_a_saved_download_promises_to_carry_on() {
        let saved = "Draftr could not reach the download site. 84 MB is saved, so the next try carries on from there.";
        assert_eq!(dropped_words(saved), ("The line ", "went quiet", saved.to_owned(), "Carry on"));
        let gone = "The downloaded file didn't match the one Draftr expects, so it was deleted.";
        assert_eq!(dropped_words(gone), ("The download ", "didn't finish", gone.to_owned(), "Try again"));
    }

    #[test]
    #[cfg(not(target_os = "macos"))]
    fn only_a_model_that_knows_the_language_saves_the_download() {
        let mut check = false;
        let mut suits = |language: &str, installed| {
            FirstLaunch::new(true, language).suits(&view(&mut check, installed, Arrival::default()))
        };
        assert!(!suits("en", None));
        assert!(suits("en", Some(COHERE_NANO_ID)) && !suits("tr", Some(COHERE_NANO_ID)));
        assert!(suits("en", Some(WHISPER_SMALL)) && !suits("es", Some(WHISPER_SMALL)));
        assert!(suits("auto", Some(WHISPER_TURBO)) && !suits("auto", Some(COHERE_NANO_ID)));
    }

    #[test]
    fn a_first_try_only_counts_while_it_is_asked_for() {
        let mut screens = FirstLaunch::new(true, "en");
        screens.hear("hello", "Hello.");
        assert!(screens.heard.is_none() && !screens.wants_voice());
        screens.moment = Moment::Voice;
        screens.hear("um", "  ");
        assert!(screens.heard.is_none());
        screens.hear("hello", "Hello.");
        assert_eq!(screens.heard.unwrap().1, "Hello.");
    }
}
