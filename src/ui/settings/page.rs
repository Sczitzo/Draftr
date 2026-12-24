//! Settings as drawn for Command deck and the Line: the basics, a door to each group, and a search
//! that shows the real controls. Every setting is written once, so all three show the same one.
//! What a control does is Original's; only the way they are arranged is different.
use super::*;
use crate::ui::look_pages::{self as look, buttons, note, row_width, semibold, Kind, GAP};
use crate::ui::FeatureWindow;
use eframe::egui::Response;

mod ask;
mod links;
mod plain;
mod speech;

/// How many settings a search shows before "Show all".
const FIRST: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Group {
    Look,
    Sound,
    Talking,
    Shortcuts,
    Speech,
    AskScreen,
    PaidAi,
    Connections,
    Privacy,
    App,
}

impl Group {
    pub(crate) const ALL: [Self; 10] = [
        Self::Look,
        Self::Sound,
        Self::Talking,
        Self::Shortcuts,
        Self::Speech,
        Self::AskScreen,
        Self::PaidAi,
        Self::Connections,
        Self::Privacy,
        Self::App,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Look => "Look",
            Self::Sound => "Sound",
            Self::Talking => "Talking",
            Self::Shortcuts => "Shortcuts",
            Self::Speech => "Speech and AI",
            Self::AskScreen => "Ask Screen",
            Self::PaidAi => "Paid AI",
            Self::Connections => "Connections",
            Self::Privacy => "Privacy",
            Self::App => "App and updates",
        }
    }

    fn small(self) -> &'static str {
        match self {
            Self::Look => "Colors, style and text size",
            Self::Sound => "Chimes and sound packs",
            Self::Talking => "Microphone, pasting, the floating bar",
            Self::Shortcuts => "Keys, mouse buttons, taps",
            Self::Speech => "What listens and what tidies",
            Self::AskScreen => "Answers about your screen",
            Self::PaidAi => "Claude, OpenAI, Gemini, ElevenLabs",
            Self::Connections => "AI agents, coding, calls, links",
            Self::Privacy => "Screen sharing and clearing",
            Self::App => "Start-up, updates, quit",
        }
    }

    /// Not in Dictation Only.
    fn full(self) -> bool {
        matches!(self, Self::AskScreen | Self::PaidAi | Self::Connections)
    }

    /// The part of Original's Settings that has the same things. The app loads what a part needs
    /// when it is on screen, so this keeps both the same.
    fn section(self) -> SettingsSection {
        match self {
            Self::Look => SettingsSection::Appearance,
            Self::Speech => SettingsSection::VoiceAi,
            Self::PaidAi => SettingsSection::PromptLab,
            Self::Connections => SettingsSection::Integrations,
            Self::Privacy | Self::App => SettingsSection::System,
            Self::Sound | Self::Talking | Self::Shortcuts | Self::AskScreen => SettingsSection::General,
        }
    }

    /// Where a link to a part of Original's Settings goes. General is the front page.
    fn of(section: SettingsSection) -> Option<Self> {
        match section {
            SettingsSection::General => None,
            SettingsSection::Appearance => Some(Self::Look),
            SettingsSection::VoiceAi => Some(Self::Speech),
            SettingsSection::PromptLab => Some(Self::PaidAi),
            SettingsSection::Integrations => Some(Self::Connections),
            SettingsSection::System => Some(Self::App),
        }
    }

    /// What it is set to now, for its door.
    fn now(self, view: &UiView<'_>) -> String {
        let s = view.settings;
        match self {
            Self::Look => format!("{}, {}", s.effective_look().label(), if crate::look::is_night(s) { "night" } else { "day" }),
            Self::Sound => {
                let (packs, now) = sound_choices(s);
                if s.sounds { packs.iter().find(|c| c.0 == now).map_or("Default", |c| c.1).to_owned() } else { "Off".to_owned() }
            }
            Self::Talking => plain::mic_name(view),
            Self::Shortcuts => format!("{} to talk", plain::talk_key(view)),
            Self::Speech => {
                let tidies = resolve_active_ai_summary(view);
                format!("{}, {}", active_speech_short_label(view), if s.cleanup { tidies.model_label.as_str() } else { "tidying off" })
            }
            Self::AskScreen => s.assistant_hotkey.map_or("No key yet".to_owned(), |k| format!("{} to ask", k.label())),
            Self::PaidAi => if s.cloud_enabled { "On" } else { "Off. Nothing is sent" }.to_owned(),
            Self::Connections => if s.mcp_allow_writes { "Agents can make changes" } else { "Agents can only read" }.to_owned(),
            Self::Privacy => if s.exclude_from_capture { "Hidden from screen sharing" } else { "Shown in screen sharing" }.to_owned(),
            Self::App => match &view.update_status.phase {
                crate::updater::UpdatePhase::Available(u) => format!("Draftr {} is ready", u.version),
                _ => format!("Draftr {}", crate::updater::CURRENT_VERSION),
            },
        }
    }

    fn door(self) -> Id {
        Id::new(("settings-door", self))
    }
}

/// Where a setting shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shows {
    Always,
    /// Behind "Show more".
    More,
    /// Only a search finds it, because it lives on another page.
    Search,
}

struct Def {
    id: &'static str,
    group: Group,
    /// It shows in this group too. A search finds it once.
    also: Option<Group>,
    title: &'static str,
    /// Other words people look for, with the names Original uses.
    words: &'static str,
    shows: Shows,
    /// Not in Dictation Only.
    full: bool,
    draw: fn(&mut Ui, &mut Cx<'_, '_>),
    /// The names the tour has for it.
    tour: &'static [&'static str],
}

const fn def(id: &'static str, group: Group, title: &'static str, words: &'static str, draw: fn(&mut Ui, &mut Cx<'_, '_>)) -> Def {
    Def { id, group, also: None, title, words, shows: Shows::Always, full: false, draw, tour: &[] }
}

impl Def {
    const fn more(self) -> Self {
        Self { shows: Shows::More, ..self }
    }
    const fn search(self) -> Self {
        Self { shows: Shows::Search, ..self }
    }
    const fn also(self, group: Group) -> Self {
        Self { also: Some(group), ..self }
    }
    const fn full(self) -> Self {
        Self { full: true, ..self }
    }
    const fn tour(self, tour: &'static [&'static str]) -> Self {
        Self { tour, ..self }
    }
    fn seen(&self, dictation_only: bool) -> bool {
        !dictation_only || !(self.full || self.group.full())
    }
}

/// The ones on the front page.
const BASICS: [&str; 6] = ["talk-key", "microphone", "light", "sounds", "tidy", "dictation-only"];

fn defs() -> impl Iterator<Item = &'static Def> {
    plain::LOOK.iter().chain(plain::TALK).chain(speech::DEFS).chain(ask::DEFS).chain(links::DEFS).chain(plain::APP)
}

fn find(id: &str) -> Option<&'static Def> {
    defs().find(|d| d.id == id)
}

/// Every setting you can go to, for the big search: its id, its name and its group.
pub(crate) fn places(dictation_only: bool) -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    defs().filter(move |d| d.seen(dictation_only) && d.shows != Shows::Search).map(|d| (d.id, d.title, d.group.name()))
}

/// Which part of Settings is open. Only the new pages use it.
#[derive(Clone, Debug, Default)]
pub struct PageState {
    /// Nothing is the front page.
    group: Option<Group>,
    /// Go to this setting and show where it is.
    pub(crate) to: Option<&'static str>,
    /// Settings was opened from somewhere else, so land on the part that was asked for.
    pub(crate) opened: bool,
    more: bool,
    all: bool,
    /// Start at the top of the page.
    top: bool,
    /// The parts of Original's Settings that are on screen in search results.
    on_screen: Vec<SettingsSection>,
    ask_quit: bool,
    /// Which paid AI's key is about to be removed.
    ask_key: Option<usize>,
    themes: bool,
    summary: bool,
    setup_text: bool,
}

impl PageState {
    /// True when a setting of this part is on screen, in its group or in a search.
    pub(crate) fn draws(&self, section: SettingsSection) -> bool {
        self.on_screen.contains(&section)
    }

}

/// Goes to a group, or to the front page.
pub(crate) fn open(st: &mut SettingsUiState, group: Option<Group>) {
    st.page = PageState { group, on_screen: std::mem::take(&mut st.page.on_screen), top: true, ..Default::default() };
    st.section = group.map_or(SettingsSection::General, Group::section);
    st.screen_assistant_open = group == Some(Group::AskScreen);
    st.voice_modal = 0;
    st.zonos_paths_open = false;
    (st.confirm_clear_drafts, st.confirm_clear_logs, st.confirm_clear_history) = (false, false, false);
}

/// Esc takes one step back: a question, then an open list, then the group, on the door you came
/// through. False when there is nothing to step back from.
pub(crate) fn esc(ctx: &egui::Context, st: &mut SettingsUiState) -> bool {
    if st.page.ask_quit || st.page.ask_key.is_some() {
        (st.page.ask_quit, st.page.ask_key) = (false, None);
    } else if st.voice_modal != 0 {
        st.voice_modal = 0;
    } else if let Some(group) = st.page.group {
        open(st, None);
        st.page.top = false;
        ctx.memory_mut(|m| m.request_focus(group.door()));
    } else {
        return false;
    }
    true
}

/// True when Esc has something to do here.
pub(crate) fn can_esc(st: &SettingsUiState) -> bool {
    st.page.group.is_some() || st.voice_modal != 0 || st.page.ask_quit || st.page.ask_key.is_some()
}

/// What every setting needs to draw itself.
struct Cx<'a, 'v> {
    p: &'a Palette,
    view: &'a UiView<'v>,
    st: &'a mut SettingsUiState,
    out: &'a mut Vec<UiAction>,
}

impl Cx<'_, '_> {
    /// A name, a quiet line, and what you can press on the right.
    fn row(&mut self, ui: &mut Ui, name: &str, small: &str, keys: f32, add: impl FnOnce(&mut Ui, &mut Self)) {
        look::item(ui, self.p, true, name, small, keys, |ui| add(ui, self));
        even(ui);
    }

    fn line(&self, ui: &mut Ui) {
        rule(ui, self.p);
    }

    /// A setting that is on or off. Says what it became when you change it.
    fn toggle(&mut self, ui: &mut Ui, name: &str, small: &str, mut on: bool) -> Option<bool> {
        ui.add_space(11.0);
        let changed = look::switch(ui, self.p, name, small, &mut on);
        ui.add_space(11.0);
        even(ui);
        changed.then_some(on)
    }

    /// One of a few, side by side. Gives the one you picked when it is a new one.
    fn choose<T: Copy + PartialEq>(&mut self, ui: &mut Ui, name: &str, small: &str, list: &[(T, &str)], now: T) -> Option<T> {
        let labels: Vec<&str> = list.iter().map(|l| l.1).collect();
        let mut picked = None;
        self.row(ui, name, small, row_width(ui, &labels), |ui, cx| {
            for &(value, label) in list {
                if look::named_choice(ui, cx.p, label, &format!("{name}: {label}"), value == now, "").clicked() && value != now {
                    picked = Some(value);
                }
            }
        });
        picked
    }

    /// One of many, in a dropdown.
    fn drop<T: Copy + PartialEq>(&mut self, ui: &mut Ui, name: &str, small: &str, width: f32, list: &[(T, &str)], now: T) -> Option<T> {
        let mut picked = None;
        let label = list.iter().find(|l| l.0 == now).map_or("", |l| l.1);
        self.row(ui, name, small, width, |ui, cx| {
            look::pick(ui, cx.p, ("settings", name), name, label, width, |ui| {
                for &(value, label) in list {
                    if ui.selectable_label(value == now, label).clicked() && value != now {
                        picked = Some(value);
                    }
                }
            });
        });
        picked
    }

    fn button(&self, ui: &mut Ui, label: &str, name: &str, on: bool, tip: &str) -> Response {
        look::named_button(ui, self.p, label, name, Kind::Plain, on, tip)
    }

    /// Asks before something that can't be undone. `Some(true)` is yes.
    fn sure(&mut self, ui: &mut Ui, title: &str, small: &str, yes: &str) -> Option<bool> {
        let mut said = None;
        let p = self.p;
        look::boxed(ui, p, |ui| {
            ui.label(RichText::new(title).font(semibold(15.0)).color(p.fg));
            ui.add_space(3.0);
            note(ui, p, small);
            ui.add_space(10.0);
            buttons(ui, |ui| {
                if look::button(ui, p, "Keep it", Kind::Main, true, "Esc").clicked() {
                    said = Some(false);
                }
                if look::button(ui, p, yes, Kind::Plain, true, "").clicked() {
                    said = Some(true);
                }
            });
        });
        ui.add_space(12.0);
        said
    }

    fn go(&mut self, id: &'static str) {
        self.st.page.to = Some(id);
    }

    fn warn(&self, ui: &mut Ui, says: &str) {
        look::wrong(ui, self.p, says);
        ui.add_space(8.0);
    }
}

/// Takes back the gap that comes after everything, so a row has as much room under it as over it.
fn even(ui: &mut Ui) {
    ui.add_space(-ui.spacing().item_spacing.y);
}

fn rule(ui: &Ui, p: &Palette) {
    let at = ui.cursor();
    ui.painter().hline(at.left()..=at.left() + ui.available_width(), at.top(), Stroke::new(1.0_f32, p.line_soft()));
}

/// Goes to what was asked for: a tour stop, a link, or a part of Original's Settings.
fn land(ctx: &egui::Context, view: &UiView<'_>, st: &mut SettingsUiState) {
    let only = view.settings.dictation_only;
    let stop = view.tour_registry.requested_reveal().and_then(|stop| defs().find(|d| d.tour.contains(&stop)));
    if let Some(def) = stop.or(st.page.to.take().and_then(find)).filter(|d| d.seen(only)) {
        let (section, list) = (st.section, st.voice_modal);
        open(st, Some(def.group));
        st.page.top = false;
        st.page.more = def.shows == Shows::More;
        if stop.is_some() {
            // The tour stops when this is not what it asked for.
            (st.section, st.voice_modal) = (section, list);
        }
        st.filter.clear();
        st.search_highlight_key = Some(def.id.to_owned());
        st.search_highlight_until = ctx.input(|i| i.time) + 2.2;
        st.search_scroll_to_key = Some(def.id.to_owned());
        st.search_scroll_frames_left = 2;
    } else if st.page.opened {
        let list = st.voice_modal;
        open(st, if st.screen_assistant_open { Some(Group::AskScreen) } else { Group::of(st.section) });
        st.voice_modal = list;
    }
    if only && st.page.group.is_some_and(Group::full) {
        open(st, None);
    }
}

pub(crate) fn render(ui: &mut Ui, p: &Palette, view: &UiView<'_>, st: &mut SettingsUiState, out: &mut Vec<UiAction>) {
    land(ui.ctx(), view, st);
    st.page.on_screen.clear();
    if std::mem::take(&mut st.page.top) {
        ui.scroll_to_cursor(Some(Align::Min));
    }
    let mut cx = Cx { p, view, st, out };
    match cx.st.page.group {
        Some(group) => one_group(ui, &mut cx, group),
        None => front(ui, &mut cx),
    }
}

/// One setting. Shows where it is when you were sent to it.
fn one(ui: &mut Ui, cx: &mut Cx<'_, '_>, def: &Def) {
    let section = def.group.section();
    if !cx.st.page.on_screen.contains(&section) {
        cx.st.page.on_screen.push(section);
    }
    let top = ui.cursor().min;
    ui.push_id(def.id, |ui| (def.draw)(ui, cx));
    even(ui);
    let rect = Rect::from_min_max(top, pos2(ui.max_rect().right(), ui.cursor().top()));
    for stop in def.tour {
        cx.view.tour_registry.track_rect(stop, ui, rect);
    }
    // Between the lines over and under it.
    maybe_highlight_search_target(ui, cx.p, cx.st, def.id, rect.shrink2(vec2(-4.0, 4.0)));
}

fn list<'d>(ui: &mut Ui, cx: &mut Cx<'_, '_>, defs: impl Iterator<Item = &'d Def>) {
    for (i, def) in defs.enumerate() {
        if i > 0 {
            cx.line(ui);
        }
        one(ui, cx, def);
    }
}

fn front(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let p = cx.p;
    let top = ui.cursor().min;
    look::head(ui, p, "Settings", "", &[]);
    ui.add_space(12.0);
    let mut enter = false;
    buttons(ui, |ui| {
        let looking = !cx.st.filter.is_empty();
        let clear = if looking { row_width(ui, &["Clear"]) + GAP } else { 0.0 };
        let width = (ui.available_width() - clear).max(120.0);
        let field = look::field(ui, p, Id::new(crate::ui::SETTINGS_SEARCH_ID), &mut cx.st.filter, "Find a setting", "Find a setting", width);
        enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if field.changed() {
            cx.st.page.all = false;
        }
        if looking && look::named_button(ui, p, "Clear", "Clear the search", Kind::Plain, true, "Esc").clicked() {
            cx.st.filter.clear();
        }
    });
    cx.view.tour_registry.track_rect("settings.header", ui, Rect::from_min_max(top, pos2(ui.max_rect().right(), ui.cursor().top())));
    if !cx.st.filter.trim().is_empty() {
        return found(ui, cx, enter);
    }
    look::part(ui, p, "The basics");
    let only = cx.view.settings.dictation_only;
    list(ui, cx, BASICS.iter().filter_map(|id| find(id)));
    look::part(ui, p, "Everything else");
    let groups: Vec<Group> = Group::ALL.into_iter().filter(|g| !(only && g.full())).collect();
    let across = if ui.available_width() >= 560.0 { 2 } else { 1 };
    let width = ((ui.available_width() - 10.0 * (across as f32 - 1.0)) / across as f32).floor();
    for row in groups.chunks(across) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for &group in row {
                if door(ui, cx, group, width).clicked() {
                    open(cx.st, Some(group));
                }
            }
        });
        ui.add_space(10.0);
    }
}

/// A tile that opens a group, with what it is set to now.
fn door(ui: &mut Ui, cx: &Cx<'_, '_>, group: Group, width: f32) -> Response {
    let p = cx.p;
    let (_, rect) = ui.allocate_space(vec2(width, 88.0));
    let resp = ui.interact(rect, group.door(), Sense::click());
    let now = group.now(cx.view);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(10), if resp.hovered() { p.surface2 } else { p.surface });
    painter.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), CornerRadius::ZERO, p.accent);
    let room = width - 34.0;
    let mut at = rect.min + vec2(20.0, 13.0);
    for (words, font, ink) in [(group.name(), semibold(16.0), p.fg), (group.small(), FontId::proportional(13.5), p.muted), (now.as_str(), FontId::proportional(13.5), p.fg)] {
        let text = look::fit(ui, words, font, ink, room);
        let tall = text.size().y;
        ui.painter().galley(at, text, ink);
        at.y += tall + 2.0;
    }
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(2.0_f32, p.fg), StrokeKind::Inside);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), format!("{}. {}. {now}", group.name(), group.small())));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn one_group(ui: &mut Ui, cx: &mut Cx<'_, '_>, group: Group) {
    let p = cx.p;
    if look::head(ui, p, group.name(), "Settings", &[("All settings", "All settings", Kind::Plain, true)])[0].clicked() {
        open(cx.st, None);
        return;
    }
    ui.add_space(8.0);
    let only = cx.view.settings.dictation_only;
    let mine = |shows: Shows| defs().filter(move |d| (d.group == group || d.also == Some(group)) && d.shows == shows && d.seen(only));
    list(ui, cx, mine(Shows::Always));
    let hidden: Vec<&Def> = mine(Shows::More).collect();
    if hidden.is_empty() {
        return;
    }
    cx.line(ui);
    ui.add_space(14.0);
    let more = cx.st.page.more;
    let label = if more { "Show less".to_owned() } else { format!("Show {} more", hidden.len()) };
    let mut pressed = false;
    buttons(ui, |ui| {
        pressed = look::button(ui, p, &label, Kind::Plain, true, "").clicked();
        if !more {
            let names = hidden.iter().map(|d| d.title).collect::<Vec<_>>().join(", ");
            ui.add(egui::Label::new(RichText::new(names).size(14.0).color(p.muted)).wrap());
        }
    });
    if pressed {
        cx.st.page.more = !more;
    }
    if more {
        ui.add_space(8.0);
        list(ui, cx, hidden.into_iter());
    }
}

/// The settings that have every word you typed. They stay in their groups, and a group with a
/// setting of that name comes first.
fn hits(filter: &str) -> Vec<&'static Def> {
    let words = crate::ui::query_tokens(filter);
    let has = |text: &str| words.iter().all(|w| text.to_lowercase().contains(w.as_str()));
    let mut all: Vec<_> = defs().filter(|d| has(&format!("{} {} {}", d.title, d.words, d.group.name()))).collect();
    let named: Vec<Group> = all.iter().filter(|d| has(d.title)).map(|d| d.group).collect();
    all.sort_by_key(|d| (!named.contains(&d.group), Group::ALL.iter().position(|g| *g == d.group), !has(d.title)));
    all
}

fn found(ui: &mut Ui, cx: &mut Cx<'_, '_>, enter: bool) {
    let p = cx.p;
    let only = cx.view.settings.dictation_only;
    let all = hits(&cx.st.filter);
    let list: Vec<&Def> = all.iter().copied().filter(|d| d.seen(only)).collect();
    if let (true, Some(first)) = (enter, list.first()) {
        cx.go(first.id);
    }
    ui.add_space(10.0);
    let mut says = match list.len() {
        0 => "No setting matches that.".to_owned(),
        n => format!("{}. Change them right here.", look::plural(n, "setting")),
    };
    match all.len() - list.len() {
        0 => {}
        1 => says.push_str(" 1 more comes back when you turn off Dictation Only."),
        n => says.push_str(&format!(" {n} more come back when you turn off Dictation Only.")),
    }
    note(ui, p, &says);
    if list.is_empty() {
        ui.add_space(8.0);
        buttons(ui, |ui| {
            ui.label(RichText::new("Try").size(14.5).color(p.muted));
            for word in ["microphone", "talk key", "privacy"] {
                if look::button(ui, p, word, Kind::Plain, true, "").clicked() {
                    cx.st.filter = word.to_owned();
                }
            }
        });
        return;
    }
    let shown = if cx.st.page.all { list.len() } else { FIRST.min(list.len()) };
    let mut last = None;
    for def in &list[..shown] {
        if last == Some(def.group) {
            cx.line(ui);
        } else {
            look::part(ui, p, def.group.name());
        }
        last = Some(def.group);
        one(ui, cx, def);
    }
    if shown < list.len() {
        ui.add_space(10.0);
        if look::button(ui, p, &format!("Show all {}", list.len()), Kind::Plain, true, "").clicked() {
            cx.st.page.all = true;
        }
    }
}
