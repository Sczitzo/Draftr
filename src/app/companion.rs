//! The side menu, character and room tabs of the two redesigns.
//!
//! Only the frame around a page lives here. The pages themselves come from `render_central`, the
//! same code Original uses.
use super::*;
use crate::look::{
    self,
    ink::{self, Ink},
    lens::{self, Lens, Mode, Motion},
    sounds::Sound,
    Room,
};
use crate::engine::{PasteNote, TEXT_SENT};
use crate::look_style::Look;

const MENU_W: f32 = 246.0;
const MENU_FOLDED_W: f32 = 72.0;
/// Room each symbol gets at the bottom of the menu.
const DOCK: f32 = 38.0;
/// How much wider than Original's side menu this one is, with the band on both sides.
pub(super) const MENU_EXTRA: f32 = MENU_W - SIDEBAR_EXPANDED_W + look::WALL * 2.0;
/// How long the character stays pleased after your words land.
const HAPPY_FOR: Duration = Duration::from_millis(1900);
const PASTE_IT: &str = if cfg!(target_os = "macos") { "Press \u{2318}V to paste it" } else { "Press Ctrl+V to paste it" };

/// What the character is doing, from what Draftr is doing.
pub(super) fn mood(recording: bool, working: bool, missed: bool, landed: Option<Duration>) -> Mode {
    if recording {
        Mode::Listening
    } else if working {
        Mode::Thinking
    } else if missed {
        Mode::Stuck
    } else if landed.is_some_and(|t| t < HAPPY_FOR) {
        Mode::Happy
    } else {
        Mode::Idle
    }
}

/// How soon the main window should draw again for the character. `None` leaves it to the page.
fn next_step(mode: Mode, motion: Motion, awake: bool) -> Option<Duration> {
    match (motion, mode) {
        (Motion::Lively, _) if awake => Some(Duration::from_millis(33)),
        (_, Mode::Happy) => Some(Duration::from_millis(300)),
        _ => None,
    }
}

/// The character in the main window. The floating bar has its own.
pub(super) struct Helper {
    lens: Lens,
    ink: Ink,
    last: Option<f64>,
    was_busy: bool,
    /// When your last words reached another app, and what the engine said about it.
    landed: Option<(Instant, String)>,
    /// Set by the Style card, so picking a style sounds like more than a click.
    pub(super) picked_look: bool,
    /// The room whose note played last.
    heard_room: Option<Room>,
    tapped: Option<Instant>,
    /// How the last draft or snippet landed, and until when that is news.
    pub(super) note: Option<(PasteNote, Instant)>,
    /// The note it already cheered about.
    cheered: Option<Instant>,
    /// Your words are on the clipboard and nowhere else, so it is not holding them.
    copied: bool,
}

impl Default for Helper {
    fn default() -> Self {
        Self {
            lens: Lens::new(),
            ink: Ink::new(false),
            last: None,
            was_busy: false,
            landed: None,
            picked_look: false,
            heard_room: None,
            tapped: None,
            note: None,
            cheered: None,
            copied: false,
        }
    }
}

impl DraftrApp {
    pub(super) fn look(&self) -> Look {
        self.settings.effective_look()
    }

    pub(super) fn palette(&self) -> Palette {
        look::active_palette(&self.settings, self.look_room)
    }

    /// Settings and Help keep the colors of the room you came from.
    pub(super) fn sync_look_room(&mut self) {
        if let Some(room) = Room::of(self.page, self.insights_ui.tab) {
            self.look_room = room;
        }
    }

    /// True when the redesigned side menu is showing, with its band around the window.
    pub(super) fn look_shell(&self) -> bool {
        look::has_room_tabs(&self.settings)
    }

    /// The mark at the start of the Desk, Compact and dictation-only bars. The redesigns put their
    /// character there, so it is one click away in every layout.
    pub(super) fn shell_mark(&self, ui: &mut Ui, p: &Palette, size: f32, actions: &mut Vec<UiAction>) {
        match self.look() {
            Look::Original => ui::widgets::brand_mark(ui, p, size),
            Look::CommandDeck => self.helper_button(ui, vec2(size + 14.0, 44.0), actions),
            Look::Line => self.helper_button(ui, vec2(size + 30.0, 40.0), actions),
        }
    }

    fn look_menu_width(&self, window: f32) -> f32 {
        if self.look_menu_folded(window) { MENU_FOLDED_W } else { MENU_W }
    }

    /// The new Meet page has room beside the open menu, so it folds only when every page's does.
    fn look_menu_folded(&self, window: f32) -> bool {
        let page = if self.settings.new_pages() { Page::Dictate } else { self.page };
        effective_sidebar_collapsed_for_page(self.settings.sidebar_collapsed, page, self.meetings_sidebar_override, window - MENU_EXTRA)
    }

    /// The open menu names the microphone in use.
    pub(super) fn mic_in_menu(&self, window: f32) -> bool {
        self.look_shell() && !self.look_menu_folded(window)
    }

    /// Room left for the page beside the menu and inside the band.
    pub(super) fn look_page_width(&self, window: f32) -> f32 {
        window - self.look_menu_width(window) - look::WALL * 2.0
    }

    /// The whole Sidebar window for a redesign.
    pub(super) fn render_look_shell(&mut self, ctx: &egui::Context, p: &Palette, actions: &mut Vec<UiAction>) {
        let full = ctx.screen_rect();
        let (look, night) = (self.look(), look::is_night(&self.settings));
        let band = Frame::default().fill(look::wall(look, night, self.look_room));
        let strip = |panel: egui::TopBottomPanel| {
            panel.exact_height(look::WALL).show_separator_line(false).frame(band).show(ctx, |_| {});
        };
        strip(egui::TopBottomPanel::top("look-band-top"));
        strip(egui::TopBottomPanel::bottom("look-band-bottom"));
        for side in [egui::SidePanel::left("look-band-left"), egui::SidePanel::right("look-band-right")] {
            side.exact_width(look::WALL).resizable(false).show_separator_line(false).frame(band).show(ctx, |_| {});
        }
        let target = self.look_menu_width(full.width());
        let width = if self.lantern_animation {
            ctx.animate_value_with_time(egui::Id::new("draftr_look_menu_width"), target, 0.14)
        } else {
            target
        };
        self.render_look_menu(ctx, p, width < 150.0, width, actions);
        let max_w = if matches!(self.page, Page::Meetings | Page::Scratchpad) { 1180.0 } else { 920.0 };
        self.render_room_strip(ctx, p, max_w, actions);
        self.render_central(ctx, p, max_w, Margin { left: 28, right: 28, top: 12, bottom: 22 }, actions);
        look::paint_frame(&ctx.layer_painter(egui::LayerId::background()), full, look, night, self.look_room);
    }

    /// What the engine said, for a moment after your words land while a redesign is on.
    pub(super) fn just_landed(&self) -> Option<&str> {
        let (at, said) = self.helper.landed.as_ref()?;
        (at.elapsed() < HAPPY_FOR).then_some(said)
    }

    /// Plays one of the look's own sounds. Silent in Original, and with sounds switched off.
    pub(super) fn play_look_sound(&self, sound: Sound) {
        if let Some((look, night)) = self.sounding_look().filter(|_| !self.preview()) {
            audio::play_look_sound(look, night, sound);
        }
    }

    /// Turning sounds off also cuts short the one still ringing.
    pub(super) fn set_sounds(&mut self, on: bool) {
        self.settings.sounds = on;
        if !on {
            audio::hush_look_sounds();
        }
    }

    /// The redesign whose own sounds may play right now.
    fn sounding_look(&self) -> Option<(Look, bool)> {
        look::own_sounds(&self.settings).filter(|_| self.settings.sounds && !self.someone_is_listening())
    }

    /// Dictation, a meeting or the microphone check is hearing the room, so nothing decorative plays.
    fn someone_is_listening(&self) -> bool {
        self.snap.phase == Phase::Recording || self.meeting_ui.active || self.mic_quiz.sampling
    }

    /// A soft tap for clicks, a note for each room and a chime for a new style. Runs once a frame,
    /// after the page has acted on what you clicked.
    pub(super) fn click_sounds(&mut self, ctx: &egui::Context) {
        if let Some(sound) = self.next_click_sound(ctx) {
            self.play_look_sound(sound);
        }
    }

    fn next_click_sound(&mut self, ctx: &egui::Context) -> Option<Sound> {
        let picked = std::mem::take(&mut self.helper.picked_look);
        if self.look() == Look::Original {
            return None;
        }
        let room = Room::of(self.page, self.insights_ui.tab);
        let moved = match (self.helper.heard_room, room) {
            (Some(before), Some(now)) if before != now => Some(now),
            _ => None,
        };
        self.helper.heard_room = room.or(self.helper.heard_room);
        self.sounding_look()?;
        if picked {
            return Some(Sound::Yes);
        }
        if let Some(room) = moved {
            return Some(Sound::Room(room));
        }
        let clicked = ctx.output(|o| {
            o.events.iter().any(|e| {
                matches!(e, egui::output::OutputEvent::Clicked(info)
                    if !matches!(info.typ, egui::WidgetType::TextEdit | egui::WidgetType::Label))
            })
        });
        let again = self.helper.tapped.is_some_and(|t| t.elapsed() < Duration::from_millis(70));
        (clicked && !again).then(|| {
            self.helper.tapped = Some(Instant::now());
            Sound::Tap
        })
    }

    /// Moves the character. Costs nothing at rest when Windows animations are off, when the window
    /// is out of sight, or when you are working in another app.
    pub(super) fn tick_helper(&mut self, ctx: &egui::Context) {
        if self.look() == Look::Original {
            // Nothing shows it here, so it must not cost anything either.
            if self.helper.last.is_some() {
                self.helper = Helper::default();
            }
            return;
        }
        let recording = self.snap.phase == Phase::Recording || self.demo_recording;
        let working = self.snap.phase == Phase::Working || self.file_import.active;
        let outcome = self.snap.outcome.as_deref();
        let note = self.helper.note.filter(|n| Instant::now() < n.1);
        if recording || working {
            self.helper.landed = None;
        } else if let Some((_, until)) = note.filter(|n| n.0 == PasteNote::Landed && self.helper.cheered != Some(n.1)) {
            self.helper.cheered = Some(until);
            self.helper.landed = Some((Instant::now(), TEXT_SENT.to_owned()));
            self.play_look_sound(Sound::Done);
        } else if let Some(said) = outcome.filter(|o| self.helper.was_busy && lantern::feeling(o) == Mode::Happy) {
            self.helper.landed = Some((Instant::now(), said.to_owned()));
            self.play_look_sound(Sound::Done);
        }
        self.helper.was_busy = recording || working;
        self.helper.copied = outcome.is_some_and(lantern::is_copied);
        let missed = outcome.is_some_and(is_missed_delivery_outcome)
            && !self.dictate_ui.kept.ids.is_empty()
            && self.dictate_ui.kept.clipboard_hidden_generation != Some(self.snap.generation)
            || note.is_some_and(|n| n.0 == PasteNote::Missed) && !self.runtime.retained.is_empty()
            || self.helper.copied && !self.copied_on_purpose();
        let mode = mood(recording, working, missed, self.helper.landed.as_ref().map(|t| t.0.elapsed()));

        let now = ctx.input(|i| i.time);
        let dt = self.helper.last.replace(now).map_or(0.0, |t| (now - t) as f32);
        let motion = if self.lantern_animation && !self.preview() { Motion::Lively } else { Motion::Still };
        let small = !self.look_shell()
            || self.look_menu_width(ctx.screen_rect().width()) == MENU_FOLDED_W;
        let h = &mut self.helper;
        if h.ink.small != small {
            // Folding the menu swaps in the bolder version that was drawn for small sizes.
            h.ink = Ink::new(small);
        }
        h.lens.voice = (mode == Mode::Listening).then(|| lens::loudness(self.core.level()));
        h.lens.set_mode(mode, motion);
        h.ink.room = self.look_room;
        if mode == Mode::Listening {
            h.ink.hear(&self.snap.live_text);
        }
        let look = ctx.data(|d| d.get_temp::<egui::Pos2>(helper_id())).map_or(egui::Vec2::ZERO, |c| {
            ctx.input(|i| i.pointer.hover_pos()).map_or(egui::Vec2::ZERO, |m| {
                let d = m - c;
                d / d.length().max(1.0) * (d.length() / 320.0).min(1.0)
            })
        });
        h.lens.update(dt, motion, look, false);
        h.ink.update(&h.lens, dt, motion);

        let awake = (mode != Mode::Idle || ctx.input(|i| i.focused)) && ui::main_window_visible(ctx);
        // News goes away by itself, even when nothing moves.
        let news = self.helper.copied || mode == Mode::Stuck;
        if let Some(wait) = next_step(mode, motion, awake).or(news.then_some(Duration::from_millis(300))) {
            ctx.request_repaint_after(wait);
        }
    }

    /// Draws the character and lets a click start or finish talking.
    fn helper_button(&self, ui: &mut Ui, size: egui::Vec2, actions: &mut Vec<UiAction>) {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        ui.ctx().data_mut(|d| d.insert_temp(helper_id(), rect.center()));
        self.paint_helper(ui.painter(), rect);
        let mode = self.helper.lens.mode;
        let label = match mode {
            Mode::Listening => "Finish talking",
            Mode::Stuck if !self.helper.copied => "Show the words I kept",
            _ => "Start talking",
        };
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(2.0_f32, self.palette().accent),
                egui::StrokeKind::Inside,
            );
        }
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        if resp.clicked() {
            match mode {
                Mode::Listening => actions.push(UiAction::FinishDictation),
                Mode::Thinking => {}
                Mode::Stuck if !self.helper.copied => actions.push(UiAction::GoPage(Page::Dictate)),
                Mode::Idle | Mode::Happy | Mode::Stuck => {
                    actions.push(UiAction::GoPage(Page::Dictate));
                    actions.push(UiAction::StartDictation);
                }
            }
        }
    }

    pub(super) fn paint_helper(&self, painter: &egui::Painter, rect: egui::Rect) {
        let night = look::is_night(&self.settings);
        // Both were drawn on a 420 by 380 sheet.
        // The Line uses less than half of its sheet, so its empty top and bottom may hang over.
        let w = match self.look() {
            Look::Line if self.helper.ink.small => rect.width() * 1.3,
            Look::Line => rect.width().min(rect.height() * 1.75),
            _ => rect.width().min(rect.height() * 420.0 / 380.0),
        };
        let small = self.helper.ink.small;
        // The small Line sits low on its sheet, so lift it to the middle.
        let lift = if small && self.look() == Look::Line { w * 0.12 } else { 0.0 };
        let sheet = egui::Rect::from_center_size(rect.center() - vec2(0.0, lift), vec2(w, w * 380.0 / 420.0));
        match self.look() {
            Look::Original => {}
            Look::CommandDeck => {
                look::set_arcs_center(painter.ctx(), sheet.center());
                lens::paint(painter, sheet, &self.helper.lens, night, small);
            }
            Look::Line => ink::paint(
                painter,
                sheet,
                &self.helper.ink,
                &self.helper.lens,
                &look::skin(night, self.look_room),
                self.last_kept_words(),
            ),
        }
    }

    /// The first words of what it is still holding, for the Line's lasso.
    fn last_kept_words(&self) -> &str {
        self.runtime.retained.last().filter(|_| !self.helper.copied).map_or("", |kept| kept.0.as_str())
    }

    /// You picked a snippet with no app to paste it into, so copying it was the whole job.
    pub(super) fn copied_on_purpose(&self) -> bool {
        self.helper.note.is_some_and(|(how, until)| how == PasteNote::Copied && Instant::now() < until)
    }

    fn helper_words(&self) -> (String, &'static str) {
        let deck = self.look() == Look::CommandDeck;
        match self.helper.lens.mode {
            Mode::Listening => ("I'm listening".into(), "Click me to finish"),
            Mode::Thinking => ("Tidying that up".into(), "Your words are safe"),
            Mode::Happy if self.just_landed() == Some(TEXT_SENT) => ("Done".into(), "Sent to your app"),
            Mode::Happy => ("Done".into(), "It's where your cursor was"),
            Mode::Stuck | Mode::Idle if self.helper.copied => ("It's on your clipboard".into(), PASTE_IT),
            Mode::Stuck if self.snap.outcome.as_deref() == Some("Check the original app first") => {
                ("Check that app first".into(), "I kept your words, just in case")
            }
            Mode::Stuck => ("I couldn't paste that".into(), "I'm still holding your words"),
            Mode::Idle => {
                let (hotkey, _) = self.hotkey_display_parts();
                (
                    format!("Hold {hotkey} and talk"),
                    if deck { "or click me" } else { "I type wherever your cursor is" },
                )
            }
        }
    }

    pub(super) fn render_look_menu(
        &self,
        ctx: &egui::Context,
        p: &Palette,
        folded: bool,
        width: f32,
        actions: &mut Vec<UiAction>,
    ) {
        let open_tasks = self.open_tasks_count();
        let pad_x: i8 = if folded { 8 } else { 14 };
        egui::SidePanel::left("look-menu")
            .exact_width(width)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::default().fill(p.nav).inner_margin(Margin::symmetric(pad_x, 12)))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                ui::widgets::paint_nav_backdrop(ui.painter(), rect.expand2(vec2(f32::from(pad_x), 12.0)), p);
                let tall = rect.height();
                let w = ui.available_width();
                if folded {
                    self.helper_button(ui, vec2(w, 54.0), actions);
                } else {
                    let size = if tall >= 740.0 { 142.0 } else if tall >= 640.0 { 112.0 } else { 78.0 };
                    self.helper_button(ui, vec2(w, size), actions);
                    let (title, sub) = self.helper_words();
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(
                            egui::Label::new(
                                RichText::new(title).font(FontId::new(15.0, FontFamily::Name("semibold".into()))).color(p.fg),
                            )
                            .truncate()
                            .selectable(false),
                        );
                        ui.add(egui::Label::new(RichText::new(sub).size(12.0).color(p.muted)).truncate().selectable(false));
                    });
                }
                ui.add_space(6.0);

                let meeting = self.meeting_ui.active || self.meeting_ui.summarizing;
                if meeting && !folded {
                    // The new Meet page has the clock and Stop on it already.
                    if !(self.settings.new_pages() && self.page == Page::Meetings) {
                        self.render_live_meeting_sidebar_card(ui, p, actions);
                        ui.add_space(4.0);
                    }
                } else if !meeting && !self.checklist.dismissed {
                    self.render_sidebar_checklist_card(ui, p, folded, actions);
                    ui.add_space(4.0);
                }

                let footer_h = 8.0 + if folded { DOCK * 5.0 } else { DOCK };
                let mid_h = (ui.available_height() - footer_h).max(110.0);
                egui::ScrollArea::vertical()
                    .id_salt("look_menu_scroll")
                    .max_height(mid_h)
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = if folded { 4.0 } else { 3.0 };
                        for room in ink::ROOMS {
                            self.render_room_row(ui, p, room, folded, open_tasks, actions);
                        }
                        // Home shows the microphone and Quiet mode itself. Its Microphone switch names the speech engine too.
                        if !folded && self.page != Page::Dictate {
                            ui.add_space(8.0);
                            self.render_readout(ui, p, actions);
                        }
                    });

                let base = ui.max_rect();
                let dock = egui::Rect::from_min_max(pos2(base.left(), base.bottom() - footer_h + 8.0), base.right_bottom());
                self.menu_dock(ui, p, dock, folded, actions);
            });
    }

    /// The quiet end of the menu: one plate of symbols, a column when the menu is folded.
    fn menu_dock(&self, ui: &mut Ui, p: &Palette, dock: egui::Rect, folded: bool, actions: &mut Vec<UiAction>) {
        use ui::widgets::Icon;
        let plate = if folded { egui::Rect::from_center_size(dock.center(), vec2(DOCK + 4.0, dock.height())) } else { dock };
        ui.painter().rect_filled(plate, CornerRadius::same(8), p.surface);
        let (arrow, fold, fold_tip) = if folded {
            (Icon::CollapseRight, "Unfold", "Unfold the side menu (Ctrl+B)")
        } else {
            (Icon::CollapseLeft, "Fold up", "Fold the side menu (Ctrl+B)")
        };
        let items = [
            (Icon::Settings, "Settings", "Settings (Ctrl+,)", UiAction::GoPage(Page::Settings)),
            self.sound_switch(),
            (Icon::Help, "Help", "Help and tour", UiAction::GoPage(Page::Help)),
            (arrow, fold, fold_tip, UiAction::ToggleSidebarCollapsed),
            (Icon::Power, "Quit", "Quit Draftr completely", UiAction::RequestQuit),
        ];
        for (i, item) in items.into_iter().enumerate() {
            let step = DOCK * (i as f32 + 0.5);
            let at = if folded {
                pos2(plate.center().x, plate.top() + step)
            } else if i < 3 {
                pos2(plate.left() + step, plate.center().y)
            } else {
                // Folding and quitting sit apart from the rest.
                pos2(plate.right() - DOCK * (4.5 - i as f32), plate.center().y)
            };
            self.dock_symbol(ui, p, i, egui::Rect::from_center_size(at, vec2(DOCK - 4.0, DOCK - 4.0)), item, actions);
        }
    }

    fn sound_switch(&self) -> DockItem {
        use ui::widgets::Icon;
        if self.settings.sounds {
            (Icon::Sound, "Sounds", "Sounds are on. Click to turn them off", UiAction::SetSounds(false))
        } else {
            (Icon::SoundOff, "Sounds", "Sounds are off. Click to turn them on", UiAction::SetSounds(true))
        }
    }

    /// The sound switch for the layouts without a side menu, next to Quit. Original has none.
    pub(super) fn shell_speaker(&self, ui: &mut Ui, p: &Palette, actions: &mut Vec<UiAction>) {
        if self.look() != Look::Original {
            let (body, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            self.dock_symbol(ui, p, 1, body, self.sound_switch(), actions);
        }
    }

    fn dock_symbol(&self, ui: &Ui, p: &Palette, n: usize, body: egui::Rect, item: DockItem, actions: &mut Vec<UiAction>) {
        let (icon, name, tip, action) = item;
        let resp = ui.interact(body, dock_id(n), Sense::click());
        let here = matches!(action, UiAction::GoPage(page) if page == self.page);
        if here || resp.hovered() {
            ui.painter().rect_filled(body, CornerRadius::same(8), if here { p.accent } else { p.surface2 });
        }
        let off = icon == ui::widgets::Icon::SoundOff && !resp.hovered();
        let ink = if here { p.accent_fg } else if off { p.muted } else { p.fg };
        ui::widgets::draw_icon(ui.painter(), egui::Rect::from_center_size(body.center(), vec2(18.0, 18.0)), icon, ink);
        focus_ring(ui, p, &resp, body);
        if let UiAction::GoPage(page) = &action {
            self.tour_registry.track(page.tour_target_id(), &resp);
        }
        let resp = resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| match action {
            UiAction::SetSounds(next) => egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, !next, name),
            _ => egui::WidgetInfo::selected(egui::WidgetType::Button, true, here, name),
        });
        if resp.clicked() {
            actions.push(action);
        }
    }

    fn render_room_row(
        &self,
        ui: &mut Ui,
        p: &Palette,
        room: Room,
        folded: bool,
        open_tasks: usize,
        actions: &mut Vec<UiAction>,
    ) {
        let on = Room::of(self.page, self.insights_ui.tab) == Some(room);
        let line = self.look() == Look::Line;
        let tall = if folded { 38.0 } else if line { 49.0 } else { 44.0 };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::click());
        let painter = ui.painter();
        let solid = on && !line;
        let body = if folded { egui::Rect::from_center_size(rect.center(), vec2(44.0, 38.0)) } else { rect };
        if solid {
            painter.rect_filled(body, CornerRadius::same(8), p.accent);
        } else if resp.hovered() || (on && folded) {
            painter.rect_filled(body, CornerRadius::same(8), if folded && on { p.surface2 } else { p.surface });
        }
        let name_col = if solid { p.accent_fg } else { p.fg };
        let blurb_col = if solid { p.accent_fg } else if on { p.fg } else { p.muted };
        if folded {
            let icon = egui::Rect::from_center_size(body.center(), vec2(18.0, 18.0));
            ui::widgets::draw_icon(painter, icon, room_icon(room), if solid { p.accent_fg } else if on { p.accent } else { p.muted });
        } else {
            let clip = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
            let x = rect.left() + 11.0;
            let name = FontId::new(15.0, FontFamily::Name(if line { "brand" } else { "semibold" }.into()));
            clip.text(pos2(x, rect.top() + 14.0), Align2::LEFT_CENTER, room.name(), name, name_col);
            clip.text(pos2(x, rect.top() + 31.0), Align2::LEFT_CENTER, room.blurb(), FontId::proportional(12.0), blurb_col);
            if on && line {
                let from = pos2(x, rect.top() + 43.0);
                ink::underline(painter, from, 104.0, &look::skin(look::is_night(&self.settings), room));
            }
        }
        self.room_badge(ui, p, room, folded, body, solid, open_tasks);
        focus_ring(ui, p, &resp, body);
        let tip = match room_page(room).shortcut_hint() {
            Some(keys) => format!("{}: {} ({keys})", room.name(), room.blurb()),
            None => format!("{}: {}", room.name(), room.blurb()),
        };
        let resp = resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, room.name()));
        if on {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("active_nav_focus_id"), resp.id));
        }
        for page in room_pages(room) {
            self.tour_registry.track(page.tour_target_id(), &resp);
        }
        if resp.clicked() {
            actions.push(room_page(room).shell_action());
        }
    }

    /// Orange stays free for a paste that failed.
    fn badge_tone(&self, p: &Palette, room: Room, folded: bool, open_tasks: usize) -> Option<egui::Color32> {
        let meeting = self.meeting_ui.active || self.meeting_ui.summarizing;
        match room {
            Room::Meet if meeting => Some(if self.meeting_ui.active { p.rec } else { p.accent }),
            Room::Keep if open_tasks > 0 && folded => Some(p.accent),
            Room::Teach if !self.dictionary.suggestions.is_empty() => Some(p.accent),
            _ => None,
        }
    }

    /// The same signals Original shows next to a page: live meeting, open tasks, suggested words.
    #[allow(clippy::too_many_arguments)]
    fn room_badge(&self, ui: &Ui, p: &Palette, room: Room, folded: bool, body: egui::Rect, solid: bool, open_tasks: usize) {
        let at = if folded { pos2(body.right() - 7.0, body.top() + 7.0) } else { pos2(body.right() - 14.0, body.top() + 14.0) };
        let tone = self.badge_tone(p, room, folded, open_tasks);
        if room == Room::Keep && open_tasks > 0 && !folded {
            let text = if open_tasks > 99 { "99+".to_owned() } else { open_tasks.to_string() };
            let (fill, ink) = if solid { (p.accent_fg, p.accent) } else { (p.accent, p.accent_fg) };
            let pill = egui::Rect::from_center_size(at - vec2(4.0, 0.0), vec2(if text.len() > 2 { 28.0 } else { 21.0 }, 17.0));
            ui.painter().rect_filled(pill, CornerRadius::same(8), fill);
            ui.painter().text(pill.center(), Align2::CENTER_CENTER, text, FontId::proportional(11.0), ink);
        } else if let Some(tone) = tone {
            ui.painter().circle_filled(at, 4.0, if solid { p.accent_fg } else { tone });
        }
    }

    /// Mic, speech engine and Quiet mode at a glance. Each line is a shortcut.
    fn render_readout(&self, ui: &mut Ui, p: &Palette, actions: &mut Vec<UiAction>) {
        use ui::widgets::Icon;
        let mic = self.settings.microphone.trim();
        let mic = if mic.is_empty() { "Windows default" } else { mic };
        let speech = self.settings.speech_engine.label();
        let (status, tone) = self.shell_status_badge(p);
        let mut rows = vec![
            (Icon::Mic, "Mic", mic.to_owned(), p.fg, UiAction::OpenSettingsSection(SettingsSection::VoiceAi)),
            (Icon::Wave, "Listens", speech.to_string(), p.fg, UiAction::OpenSettingsSection(SettingsSection::VoiceAi)),
            (
                Icon::Moon,
                "Quiet",
                if self.settings.quiet_mode { "Quiet mode on".to_owned() } else { "Quiet mode off".to_owned() },
                p.fg,
                UiAction::SetQuietMode(!self.settings.quiet_mode),
            ),
        ];
        if !matches!(status, "Ready" | "Listening" | "Working") {
            let ink = Palette::ensure_text_aa(tone, p.nav, p.fg);
            rows.insert(0, (Icon::ReportIssue, "Status", status.to_owned(), ink, UiAction::OpenSettingsSection(SettingsSection::VoiceAi)));
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        for (icon, name, value, tone, action) in rows {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
            let clip = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            let y = rect.center().y;
            let mark = egui::Rect::from_center_size(pos2(rect.left() + 19.0, y), vec2(14.0, 14.0));
            ui::widgets::draw_icon(&clip, mark, icon, p.muted);
            clip.text(pos2(rect.left() + 36.0, y), Align2::LEFT_CENTER, &value, FontId::proportional(12.0), tone);
            focus_ring(ui, p, &resp, rect);
            let tip = if name == "Quiet" { "Turn Quiet mode on or off".to_owned() } else { format!("{name}: {value}") };
            let resp = resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{name}: {value}")));
            if resp.clicked() {
                actions.push(action);
            }
        }
    }

    /// The strip above a page: the room's own tabs, and one place to find anything.
    fn render_room_strip(&mut self, ctx: &egui::Context, p: &Palette, max_w: f32, actions: &mut Vec<UiAction>) {
        let tabs = room_tabs(self.page, self.insights_ui.tab, self.dictionary_ui.tab, self.settings.dictation_only);
        // Line up with the page below, which keeps room for a scroll bar.
        let gutter = if matches!(self.page, Page::Meetings | Page::Scratchpad) { 0.0 } else { 14.0 };
        let mut open_search = false;
        egui::TopBottomPanel::top("look-strip")
            .exact_height(50.0)
            .show_separator_line(false)
            .frame(Frame::default().fill(p.bg).inner_margin(Margin { left: 28, right: 28, top: 12, bottom: 4 }))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                ui::widgets::paint_canvas_grid(ui.painter(), rect.expand2(vec2(28.0, 12.0)), p);
                let avail = (rect.width() - gutter).max(220.0);
                let wide = avail.min(max_w);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space((avail - wide) * 0.5);
                    let end = ui.cursor().left() + wide;
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (name, on, target, action) in tabs {
                        let label = &match name {
                            "Words" => format!("{name}  {}", self.dictionary.entries.len()),
                            "Snippets" => format!("{name}  {}", self.settings.snippets.len()),
                            _ => name.to_owned(),
                        };
                        let font = FontId::proportional(13.5);
                        let text = ui.fonts(|f| f.layout_no_wrap(label.clone(), font.clone(), p.fg).size().x);
                        let (r, resp) = ui.allocate_exact_size(vec2(text + 26.0, 34.0), Sense::click());
                        let (fill, ink) = if on {
                            (p.fg, p.bg)
                        } else if resp.hovered() {
                            (p.surface2, p.fg)
                        } else {
                            (p.surface, p.fg)
                        };
                        ui.painter().rect_filled(r, CornerRadius::same(8), fill);
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, label, font, ink);
                        focus_ring(ui, p, &resp, r);
                        if let Some(target) = target {
                            self.tour_registry.track(target, &resp);
                        }
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, label));
                        if resp.clicked() && !on {
                            actions.push(action);
                        }
                    }
                    let w = end - ui.cursor().left();
                    if w > 90.0 {
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
                        ui.painter().rect_filled(r, CornerRadius::same(8), if resp.hovered() { p.surface2 } else { p.surface });
                        let clip = ui.painter().with_clip_rect(r.shrink2(vec2(10.0, 0.0)));
                        clip.text(pos2(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, "What do you want to do?", FontId::proportional(14.0), p.muted);
                        if w > 260.0 {
                            clip.text(pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, "Ctrl+K", FontId::proportional(12.0), p.muted);
                        }
                        focus_ring(ui, p, &resp, r);
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Find any page, setting, note or action (Ctrl+K)");
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "What do you want to do? Opens search"));
                        open_search = resp.clicked();
                    }
                });
            });
        if open_search {
            self.palette_open = true;
            self.palette_query.clear();
            self.palette_selected = 0;
        }
    }
}

/// The nth symbol of the dock at the bottom of the menu.
fn dock_id(n: usize) -> egui::Id {
    egui::Id::new(("look-dock", n))
}

/// A symbol, its name, what it does in words, and the action.
type DockItem = (ui::widgets::Icon, &'static str, &'static str, UiAction);

fn helper_id() -> egui::Id {
    egui::Id::new("draftr-look-helper")
}

fn focus_ring(ui: &Ui, p: &Palette, resp: &egui::Response, rect: egui::Rect) {
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(2.0_f32, p.fg), egui::StrokeKind::Inside);
    }
}

/// Where a click on a room goes.
fn room_page(room: Room) -> Page {
    match room {
        Room::Talk => Page::Dictate,
        Room::Write => Page::Lab,
        Room::Meet => Page::Meetings,
        Room::Keep => Page::Scratchpad,
        Room::Teach => Page::Dictionary,
    }
}

/// Every page a room stands for, so the guided tour can always point at something.
fn room_pages(room: Room) -> &'static [Page] {
    match room {
        Room::Talk => &[Page::Dictate],
        Room::Write => &[Page::Lab, Page::Transforms],
        Room::Meet => &[Page::Meetings],
        Room::Keep => &[Page::Scratchpad, Page::Tasks],
        Room::Teach => &[Page::Dictionary, Page::Style, Page::Insights],
    }
}

fn room_icon(room: Room) -> ui::widgets::Icon {
    match room {
        Room::Talk => ui::widgets::Icon::Mic,
        other => ui::widgets::page_icon(room_page(other)),
    }
}

pub(crate) type RoomTab = (&'static str, bool, Option<&'static str>, UiAction);

/// `only_talk` leaves out what Dictation Only hides.
pub(crate) fn room_tabs(page: Page, insights: InsightsTab, words: ui::DictionaryTab, only_talk: bool) -> Vec<RoomTab> {
    use ui::DictionaryTab::{Dictionary, Snippets};
    match Room::of(page, insights) {
        Some(Room::Keep) => vec![
            ("Notes", page == Page::Scratchpad, Some("nav.scratchpad"), UiAction::GoPage(Page::Scratchpad)),
            ("Tasks", page == Page::Tasks, Some("nav.tasks"), UiAction::GoPage(Page::Tasks)),
            ("History", page == Page::Insights, None, UiAction::GoInsightsTab(InsightsTab::History)),
        ],
        Some(Room::Teach) => [
            ("Words", page == Page::Dictionary && words == Dictionary, Some("nav.dictionary"), UiAction::GoDictionaryTab(Dictionary)),
            ("Snippets", page == Page::Dictionary && words == Snippets, None, UiAction::GoDictionaryTab(Snippets)),
            ("Style", page == Page::Style, Some("nav.style"), UiAction::OpenWritingPreferences),
            ("Insights", page == Page::Insights, Some("nav.insights"), UiAction::GoInsightsTab(InsightsTab::Overview)),
        ]
        .into_iter()
        .take(if only_talk { 2 } else { 4 })
        .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_character_follows_what_draftr_is_doing() {
        let ago = |ms| Some(Duration::from_millis(ms));
        assert_eq!(mood(false, false, false, None), Mode::Idle);
        assert_eq!(mood(true, true, true, ago(1)), Mode::Listening);
        assert_eq!(mood(false, true, true, ago(1)), Mode::Thinking);
        // A failed paste is never covered up by an earlier success.
        assert_eq!(mood(false, false, true, ago(1)), Mode::Stuck);
        assert_eq!(mood(false, false, false, ago(100)), Mode::Happy);
        assert_eq!(mood(false, false, false, ago(3000)), Mode::Idle);
    }

    /// One frame of a focused window. Returns how soon the app wants to draw again.
    fn tick(app: &mut DraftrApp, ctx: &egui::Context, time: f64) -> Duration {
        let input = egui::RawInput { time: Some(time), focused: true, ..Default::default() };
        let out = ctx.run(input, |ctx| app.tick_helper(ctx));
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    #[test]
    fn original_never_pays_for_a_character_it_does_not_show() {
        let path = close_policy_tests::test_profile("look-idle-cost");
        let mut app = close_policy_tests::make_test_app(&path);
        for (look, runs) in [(Look::Original, false), (Look::CommandDeck, true), (Look::Line, true), (Look::Original, false)] {
            app.settings.look = look;
            let ctx = egui::Context::default();
            let waits = (0..6).map(|i| tick(&mut app, &ctx, f64::from(i))).last().unwrap();
            assert_eq!(app.helper.last.is_some(), runs, "{look:?}");
            // Sample mode holds still, so at rest nothing asks for another redraw in any look.
            assert_eq!(waits, Duration::MAX, "{look:?}");
        }
        assert_eq!(next_step(Mode::Idle, Motion::Lively, true), Some(Duration::from_millis(33)));
        assert_eq!(next_step(Mode::Idle, Motion::Lively, false), None, "out of sight or in another app");
        assert_eq!(next_step(Mode::Idle, Motion::Still, true), None, "Windows animations are off");
        assert_eq!(next_step(Mode::Happy, Motion::Still, true), Some(Duration::from_millis(300)), "so it ends");
        // Nor is a new one built for every redraw.
        let ctx = egui::Context::default();
        let mark = Instant::now();
        app.helper.tapped = Some(mark);
        tick(&mut app, &ctx, 9.0);
        assert_eq!(app.helper.tapped, Some(mark), "the character was rebuilt");
        // Changing pages repaints nothing extra.
        let key = |s: &crate::storage::Settings, room| crate::app::LookKey::of(s, room);
        assert_eq!(key(&app.settings, Room::Talk), key(&app.settings, Room::Teach));
        app.settings.look = Look::Line;
        assert_ne!(key(&app.settings, Room::Talk), key(&app.settings, Room::Teach), "the Line has a color per room");
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }

    #[test]
    fn a_real_paste_pleases_the_character_for_a_moment() {
        use crate::engine::{PASTE_CONFIRMED, TEXT_SENT};
        let path = close_policy_tests::test_profile("look-landed");
        let mut app = close_policy_tests::make_test_app(&path);
        app.settings.look = Look::Line;
        for (outcome, mode) in [
            (PASTE_CONFIRMED, Mode::Happy),
            (TEXT_SENT, Mode::Happy),
            ("Canceled", Mode::Idle),
            ("No speech heard", Mode::Idle),
            ("Copied · Press Ctrl+V", Mode::Stuck),
        ] {
            let ctx = egui::Context::default();
            app.snap.phase = Phase::Working;
            app.snap.outcome = None;
            tick(&mut app, &ctx, 0.0);
            app.snap.phase = Phase::Idle;
            app.snap.outcome = Some(outcome.into());
            tick(&mut app, &ctx, 0.1);
            assert_eq!(app.helper.lens.mode, mode, "{outcome}");
        }
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }

    #[test]
    fn no_style_sound_reaches_an_open_microphone_or_a_meeting() {
        let path = close_policy_tests::test_profile("look-open-mic");
        let mut app = close_policy_tests::make_test_app(&path);
        (app.settings.look, app.settings.sounds) = (Look::CommandDeck, true);
        assert!(app.sounding_look().is_some());
        app.meeting_ui.active = true;
        assert_eq!(app.sounding_look(), None, "a finished paste must not chime into the meeting");
        app.meeting_ui.active = false;
        app.mic_quiz.sampling = true;
        assert_eq!(app.sounding_look(), None, "the microphone check measures the room, not Draftr");
        app.mic_quiz.sampling = false;
        app.snap.phase = Phase::Recording;
        assert_eq!(app.sounding_look(), None);
        app.snap.phase = Phase::Idle;
        assert!(app.sounding_look().is_some(), "and they come back afterwards");
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }

    #[test]
    fn trying_a_style_gives_high_contrast_back() {
        let path = close_policy_tests::test_profile("look-high-contrast");
        let mut app = close_policy_tests::make_test_app(&path);
        let ctx = egui::Context::default();
        let act = |app: &mut DraftrApp, does: UiAction| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| app.handle_actions(ctx, vec![does.clone()]));
        };
        use crate::theme::ThemeId;
        // Both ways High contrast can be saved: the switch, and the theme older versions wrote.
        for (switch, theme) in [(true, ThemeId::WalnutBrass), (false, ThemeId::HighContrast)] {
            (app.settings.high_contrast, app.settings.theme) = (switch, theme);
            act(&mut app, UiAction::SetLook(Look::CommandDeck));
            assert_eq!(app.settings.effective_look(), Look::CommandDeck);
            act(&mut app, UiAction::SetLook(Look::Line));
            // The promise has to survive closing Draftr.
            app.settings = serde_json::from_str(&serde_json::to_string(&app.settings).unwrap()).unwrap();
            act(&mut app, UiAction::SetLook(Look::Original));
            assert!(app.settings.is_high_contrast(), "{theme:?}: High contrast was lost");
        }
        assert!(app.settings.theme == ThemeId::HighContrast || app.settings.high_contrast);
        // Choosing something else inside a style is a new choice, so nothing comes back by surprise.
        for choice in [UiAction::SetTheme(ThemeId::GildedLedger), UiAction::SetHighContrast(false)] {
            app.settings.high_contrast = true;
            act(&mut app, UiAction::SetLook(Look::Line));
            act(&mut app, choice);
            act(&mut app, UiAction::SetLook(Look::Original));
            assert!(!app.settings.is_high_contrast());
        }
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }

    #[test]
    fn the_character_never_claims_more_than_draftr_knows() {
        let path = close_policy_tests::test_profile("look-honest-words");
        let mut app = close_policy_tests::make_test_app(&path);
        app.settings.look = Look::CommandDeck;
        let ctx = egui::Context::default();
        let until = Instant::now() + Duration::from_secs(9);
        // A dictation that could not be pasted, so it was copied. Draftr is holding nothing.
        app.snap.outcome = Some("Copied · Press Ctrl+V".into());
        tick(&mut app, &ctx, 1.0);
        assert_eq!(app.helper.lens.mode, Mode::Stuck);
        assert_eq!(app.helper_words(), ("It's on your clipboard".into(), PASTE_IT));
        assert_eq!(app.last_kept_words(), "", "not somebody else's words");
        // A snippet picked with no app to paste into. Nothing failed, so nothing looks failed.
        app.helper.note = Some((PasteNote::Copied, until));
        tick(&mut app, &ctx, 2.0);
        assert_eq!(app.helper.lens.mode, Mode::Idle);
        assert_eq!(app.helper_words().0, "It's on your clipboard");
        // Drafts and snippets move the character too.
        app.snap.outcome = None;
        app.helper.note = Some((PasteNote::Landed, until));
        tick(&mut app, &ctx, 3.0);
        assert_eq!(app.helper.lens.mode, Mode::Happy);
        app.helper.landed = None;
        tick(&mut app, &ctx, 4.0);
        assert_eq!(app.helper.lens.mode, Mode::Idle, "one paste, one celebration");
        app.helper.note = Some((PasteNote::Missed, until));
        tick(&mut app, &ctx, 5.0);
        assert_eq!(app.helper.lens.mode, Mode::Idle, "nothing is being held any more");
        app.runtime.retained.push(("Draft text".into(), "Elevated window".into()));
        tick(&mut app, &ctx, 6.0);
        assert_eq!(app.helper.lens.mode, Mode::Stuck);
        assert_eq!(app.last_kept_words(), "Draft text");
        assert_eq!(app.helper_words().1, "I'm still holding your words");
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }

    #[test]
    fn orange_in_the_menu_never_competes_with_a_failed_paste() {
        let path = close_policy_tests::test_profile("look-badges");
        let mut app = close_policy_tests::make_test_app(&path);
        app.meeting_ui.summarizing = true;
        app.dictionary.suggestions = vec![Default::default()];
        for look in [Look::CommandDeck, Look::Line] {
            app.settings.look = look;
            let p = app.palette();
            for room in [Room::Meet, Room::Teach] {
                let tone = app.badge_tone(&p, room, false, 0);
                assert!(tone.is_some(), "the signal itself stays");
                assert_ne!(tone, Some(p.amber), "{look:?} {room:?}");
            }
        }
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }

    #[test]
    fn picking_a_pack_replaces_the_styles_sounds_and_going_back_restores_everything() {
        let path = close_policy_tests::test_profile("look-sound-pack");
        let mut app = close_policy_tests::make_test_app(&path);
        app.settings.sound_pack = "soft".into();
        let ctx = egui::Context::default();
        let act = |app: &mut DraftrApp, does: UiAction| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| app.handle_actions(ctx, vec![does.clone()]));
        };
        let own = |app: &DraftrApp| look::own_sounds(&app.settings).map(|o| o.0);
        assert_eq!(own(&app), None, "Original plays its pack");
        act(&mut app, UiAction::SetLook(Look::CommandDeck));
        assert_eq!(own(&app), Some(Look::CommandDeck));
        // The pack that was saved all along still counts as a choice here.
        act(&mut app, UiAction::SetSoundPack("soft".into()));
        assert_eq!((own(&app), app.settings.sound_pack.as_str()), (None, "soft"));
        act(&mut app, UiAction::SetLookSounds(true));
        assert_eq!(own(&app), Some(Look::CommandDeck));
        act(&mut app, UiAction::SetLook(Look::Original));
        act(&mut app, UiAction::SetSoundPack("crisp".into()));
        assert_eq!((own(&app), app.settings.sound_pack.as_str(), app.settings.look_sounds), (None, "crisp", true));
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }

    #[test]
    fn clicks_and_rooms_sound_only_when_they_should() {
        let path = close_policy_tests::test_profile("look-click-sounds");
        let mut app = close_policy_tests::make_test_app(&path);
        (app.settings.look, app.settings.sounds, app.page) = (Look::Line, true, Page::Dictate);
        // Clicks one widget, then reports the sound for that frame.
        fn click(app: &mut DraftrApp, add: impl Fn(&mut Ui) -> egui::Response) -> Option<Sound> {
            let ctx = egui::Context::default();
            app.helper.tapped = None;
            let (mut at, mut sound) = (egui::Pos2::ZERO, None);
            for step in 0..3 {
                let button = egui::PointerButton::Primary;
                let modifiers = egui::Modifiers::NONE;
                let events = match step {
                    0 => vec![],
                    _ => vec![egui::Event::PointerMoved(at), egui::Event::PointerButton { pos: at, button, pressed: step == 1, modifiers }],
                };
                let _ = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| at = add(ui).rect.center());
                    sound = app.next_click_sound(ctx);
                });
            }
            sound
        }
        let button = |ui: &mut Ui| ui.button("Save");
        let field = |ui: &mut Ui| ui.text_edit_singleline(&mut String::new());
        assert_eq!(click(&mut app, button), Some(Sound::Tap));
        assert_eq!(click(&mut app, field), None, "a text box is quiet");
        assert_eq!(click(&mut app, |ui| ui.label("Plain words")), None, "so is text on the page");
        let once = |app: &mut DraftrApp| {
            let mut sound = None;
            let _ = egui::Context::default().run(egui::RawInput::default(), |ctx| sound = app.next_click_sound(ctx));
            sound
        };
        app.page = Page::Scratchpad;
        assert_eq!(once(&mut app), Some(Sound::Room(Room::Keep)));
        assert_eq!(once(&mut app), None);
        app.page = Page::Settings;
        assert_eq!(once(&mut app), None, "Settings belongs to the room you came from");
        app.helper.picked_look = true;
        assert_eq!(once(&mut app), Some(Sound::Yes));

        app.meeting_ui.active = true;
        assert_eq!(click(&mut app, button), None, "never into a meeting");
        app.meeting_ui.active = false;
        app.snap.phase = Phase::Recording;
        assert_eq!(click(&mut app, button), None, "never into an open microphone");
        app.snap.phase = Phase::Idle;
        app.settings.sounds = false;
        assert_eq!(click(&mut app, button), None);
        app.settings.sounds = true;
        app.settings.look_sounds = false;
        assert_eq!(click(&mut app, button), None, "a sound pack has no clicks");
        app.settings.look_sounds = true;
        app.settings.look = Look::Original;
        assert_eq!(click(&mut app, button), None, "Original stays as it was");
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }

    #[test]
    fn every_page_in_originals_menu_can_be_reached_from_a_room() {
        let mut reach: Vec<Page> = Vec::new();
        for room in ink::ROOMS {
            reach.push(room_page(room));
            for (_, _, _, action) in room_tabs(room_page(room), InsightsTab::Overview, ui::DictionaryTab::Dictionary, false) {
                match action {
                    UiAction::GoPage(page) => reach.push(page),
                    UiAction::GoInsightsTab(_) => reach.push(Page::Insights),
                    UiAction::GoDictionaryTab(_) => reach.push(Page::Dictionary),
                    UiAction::OpenWritingPreferences => reach.push(Page::Style),
                    _ => panic!("a tab must lead to a page"),
                }
            }
        }
        for page in Page::WORKSPACE_GROUP {
            assert!(reach.contains(&page), "{page:?}");
        }
        // The guided tour has something to point at for each of them too.
        for page in Page::WORKSPACE_GROUP {
            assert!(ink::ROOMS.into_iter().any(|room| room_pages(room).contains(&page)), "{page:?}");
        }
    }

    #[test]
    fn the_keyboard_alone_reaches_everything_in_the_menu() {
        let path = close_policy_tests::test_profile("look-keyboard");
        let mut app = close_policy_tests::make_test_app(&path);
        app.settings.layout = crate::theme::LayoutId::Sidebar;
        for (look, folded) in [(Look::CommandDeck, false), (Look::CommandDeck, true), (Look::Line, false), (Look::Line, true)] {
            app.settings.look = look;
            app.settings.sidebar_collapsed = folded;
            app.page = Page::Tasks;
            app.sync_look_room();
            let ctx = egui::Context::default();
            crate::app::install_fonts(&ctx);
            let press = |app: &mut DraftrApp, key: Option<egui::Key>| {
                let mut actions = Vec::new();
                let modifiers = egui::Modifiers::NONE;
                let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
                let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1180.0, 800.0)));
                let out = ctx.run(egui::RawInput { screen_rect, events: events.into_iter().collect(), ..Default::default() }, |ctx| {
                    let p = app.palette();
                    app.render_look_shell(ctx, &p, &mut actions);
                });
                let focus = out.platform_output.events.into_iter().find_map(|e| match e {
                    egui::output::OutputEvent::FocusGained(info) => info.label,
                    _ => None,
                });
                (focus, actions)
            };
            press(&mut app, None);
            let (mut stops, mut opened) = (Vec::new(), Vec::new());
            for _ in 0..40 {
                let now = press(&mut app, Some(egui::Key::Tab)).0;
                let Some(name) = press(&mut app, None).0.or(now) else { continue };
                if stops.contains(&name) {
                    break;
                }
                for action in press(&mut app, Some(egui::Key::Enter)).1 {
                    match action {
                        UiAction::GoPage(page) => opened.push(page),
                        UiAction::OpenWriting => opened.push(Page::Lab),
                        _ => {}
                    }
                }
                stops.push(name);
            }
            let fold = if folded { "Unfold" } else { "Fold up" };
            for name in ["Start talking", fold, "Settings", "Sounds", "Help", "Quit", "What do you want to do? Opens search"] {
                assert!(stops.iter().any(|s| s == name), "{look:?} folded={folded}: Tab never reaches {name}");
            }
            let in_order = |names: &[&str]| {
                let at: Vec<_> = names.iter().map(|n| stops.iter().position(|s| s == n)).collect();
                assert!(at.iter().all(Option::is_some) && at.is_sorted(), "{look:?} folded={folded}: {names:?} in {stops:?}");
            };
            in_order(&["Talk", "Write", "Meet", "Keep", "Teach", "Notes", "Tasks", "History"]);
            let rooms = [Page::Dictate, Page::Dictate, Page::Lab, Page::Meetings, Page::Scratchpad, Page::Dictionary];
            assert!(opened.starts_with(&rooms), "{look:?} folded={folded}: Enter opened {opened:?}");
            assert!(opened.contains(&Page::Settings) && opened.contains(&Page::Help));
        }
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }

    #[test]
    fn one_tidy_dock_holds_the_menu_symbols_and_the_sound_switch() {
        let path = close_policy_tests::test_profile("look-dock");
        let mut app = close_policy_tests::make_test_app(&path);
        app.settings.layout = crate::theme::LayoutId::Sidebar;
        for look in [Look::CommandDeck, Look::Line] {
            for (folded, tall) in [(false, 800.0), (true, 800.0), (false, 560.0), (true, 560.0)] {
                (app.settings.look, app.settings.sidebar_collapsed, app.settings.sounds) = (look, folded, true);
                app.sync_look_room();
                let ctx = egui::Context::default();
                crate::app::install_fonts(&ctx);
                let run = |app: &mut DraftrApp, events: Vec<egui::Event>| {
                    let mut actions = Vec::new();
                    let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1180.0, tall)));
                    let out = ctx.run(egui::RawInput { screen_rect, events, ..Default::default() }, |ctx| {
                        let p = app.palette();
                        app.render_look_shell(ctx, &p, &mut actions);
                    });
                    (out, actions)
                };
                run(&mut app, vec![]);
                let out = run(&mut app, vec![]).0;
                let words: Vec<_> = out.shapes.iter().filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                }).collect();
                for old in ["Settings", "Help", "Quit", "Mic and AI", "Fold up"] {
                    assert!(!words.iter().any(|w| w == old), "{look:?} folded={folded}: {old} is still a word");
                }
                let spots: Vec<_> = (0..5).map(|i| ctx.read_response(dock_id(i)).expect("five symbols").rect).collect();
                let wide = app.look_menu_width(1180.0) + look::WALL;
                for (i, a) in spots.iter().enumerate() {
                    assert!(a.width() >= 32.0 && a.height() >= 32.0, "{look:?} too small to hit: {a:?}");
                    assert!(a.left() >= look::WALL && a.right() <= wide && a.bottom() <= tall - look::WALL, "{look:?} outside: {a:?}");
                    for b in &spots[i + 1..] {
                        assert!(!a.shrink(0.5).intersects(*b), "{look:?} folded={folded}: {a:?} overlaps {b:?}");
                        let aligned = if folded { a.center().x - b.center().x } else { a.center().y - b.center().y };
                        assert!(aligned.abs() < 0.5, "{look:?} folded={folded}: not one line");
                    }
                }
                for was_on in [true, false] {
                    app.settings.sounds = was_on;
                    run(&mut app, vec![]);
                    let (pos, button, modifiers) = (spots[1].center(), egui::PointerButton::Primary, egui::Modifiers::NONE);
                    let press = |pressed| egui::Event::PointerButton { pos, button, pressed, modifiers };
                    run(&mut app, vec![egui::Event::PointerMoved(pos), press(true)]);
                    let does = run(&mut app, vec![press(false)]).1;
                    assert!(matches!(does[..], [UiAction::SetSounds(on)] if on != was_on), "{look:?} folded={folded}");
                    app.handle_actions(&ctx, does);
                    assert_eq!(app.settings.sounds, !was_on, "{look:?} the click has to stick");
                    app.settings.sounds = was_on;
                    let search = if was_on { "Turn sounds off" } else { "Turn sounds on" };
                    assert!(app.build_palette_commands().iter().any(|c| c.1 == search), "search can do it too");
                }
                for (i, spot) in spots.iter().enumerate() {
                    run(&mut app, vec![]);
                    let (pos, button, modifiers) = (spot.center(), egui::PointerButton::Primary, egui::Modifiers::NONE);
                    let press = |pressed| egui::Event::PointerButton { pos, button, pressed, modifiers };
                    run(&mut app, vec![egui::Event::PointerMoved(pos), press(true)]);
                    let does = run(&mut app, vec![press(false)]).1;
                    let right = match (i, &does[..]) {
                        (0, [UiAction::GoPage(page)]) => *page == Page::Settings,
                        (2, [UiAction::GoPage(page)]) => *page == Page::Help,
                        (1, [UiAction::SetSounds(_)]) | (3, [UiAction::ToggleSidebarCollapsed]) | (4, [UiAction::RequestQuit]) => true,
                        _ => false,
                    };
                    assert!(right, "{look:?} folded={folded}: symbol {i} does the wrong thing");
                }
            }
        }
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }

    #[test]
    fn the_sound_switch_is_in_every_layout_and_never_in_original() {
        let path = close_policy_tests::test_profile("look-speaker");
        let mut app = close_policy_tests::make_test_app(&path);
        for look in [Look::CommandDeck, Look::Line, Look::Original] {
            for (layout, short, width) in [
                (crate::theme::LayoutId::Desk, false, 760.0),
                (crate::theme::LayoutId::Desk, false, 1180.0),
                (crate::theme::LayoutId::Compact, false, 480.0),
                (crate::theme::LayoutId::Desk, true, 480.0),
            ] {
                (app.settings.look, app.settings.layout) = (look, layout);
                let ctx = egui::Context::default();
                crate::app::install_fonts(&ctx);
                let run = |app: &mut DraftrApp, events: Vec<egui::Event>| {
                    let mut actions = Vec::new();
                    let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 700.0)));
                    let out = ctx.run(egui::RawInput { screen_rect, events, ..Default::default() }, |ctx| {
                        let p = app.palette();
                        actions = if short { app.render_dictation_only_shell(ctx, &p) } else { app.render_shell(ctx, &p) };
                    });
                    (out, actions)
                };
                run(&mut app, vec![]);
                let out = run(&mut app, vec![]).0;
                let spot = ctx.read_response(dock_id(1)).map(|r| r.rect);
                let name = format!("{look:?} {layout:?} short={short} {width}");
                if look == Look::Original {
                    assert!(spot.is_none(), "{name}: Original stays as it was");
                    continue;
                }
                let spot = spot.expect(&name);
                assert!(spot.width() >= 28.0 && spot.left() >= 0.0 && spot.right() <= width, "{name}: {spot:?}");
                for shape in &out.shapes {
                    if let egui::Shape::Text(t) = &shape.shape {
                        let words = egui::Rect::from_min_size(t.pos, t.galley.size()).intersect(shape.clip_rect);
                        assert!(!words.is_positive() || !words.intersects(spot), "{name}: {:?} runs into the speaker", t.galley.text());
                    }
                }
                let (pos, button, modifiers) = (spot.center(), egui::PointerButton::Primary, egui::Modifiers::NONE);
                let press = |pressed| egui::Event::PointerButton { pos, button, pressed, modifiers };
                run(&mut app, vec![egui::Event::PointerMoved(pos), press(true)]);
                let does = run(&mut app, vec![press(false)]).1;
                let was_on = app.settings.sounds;
                assert!(does.iter().any(|a| matches!(a, UiAction::SetSounds(on) if *on != was_on)), "{name}");
            }
        }
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }

    #[test]
    fn a_short_window_still_has_the_mic_and_quiet_lines() {
        let path = close_policy_tests::test_profile("look-readout");
        let mut app = close_policy_tests::make_test_app(&path);
        (app.settings.layout, app.settings.look, app.checklist.dismissed) = (crate::theme::LayoutId::Sidebar, Look::CommandDeck, false);
        app.settings.sidebar_collapsed = false;
        let ctx = egui::Context::default();
        crate::app::install_fonts(&ctx);
        let mut seen = String::new();
        for wheel in [0.0, 0.0, -900.0, 0.0, 0.0, 0.0] {
            let mut actions = Vec::new();
            let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1180.0, 560.0)));
            let (unit, modifiers) = (egui::MouseWheelUnit::Point, egui::Modifiers::NONE);
            let events = vec![egui::Event::PointerMoved(pos2(120.0, 380.0)), egui::Event::MouseWheel { unit, delta: vec2(0.0, wheel), modifiers }];
            let out = ctx.run(egui::RawInput { screen_rect, events, ..Default::default() }, |ctx| {
                let p = app.palette();
                app.render_look_shell(ctx, &p, &mut actions);
            });
            seen = out.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if s.clip_rect.contains(t.pos) => Some(format!("{}|", t.galley.text())),
                _ => None,
            }).collect();
        }
        assert!(seen.contains("Quiet mode off"), "{seen}");
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }

    #[test]
    fn exactly_one_tab_is_lit() {
        for (page, tab, words) in [
            (Page::Scratchpad, InsightsTab::Overview, ui::DictionaryTab::Dictionary),
            (Page::Tasks, InsightsTab::Overview, ui::DictionaryTab::Dictionary),
            (Page::Insights, InsightsTab::History, ui::DictionaryTab::Dictionary),
            (Page::Insights, InsightsTab::VoiceProfile, ui::DictionaryTab::Dictionary),
            (Page::Dictionary, InsightsTab::Overview, ui::DictionaryTab::Snippets),
        ] {
            let lit = room_tabs(page, tab, words, false).iter().filter(|t| t.1).count();
            assert_eq!(lit, 1, "{page:?}");
        }
        assert!(room_tabs(Page::Settings, InsightsTab::Overview, ui::DictionaryTab::Dictionary, false).is_empty());
    }
}
