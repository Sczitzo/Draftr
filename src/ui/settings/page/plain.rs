//! Look, Sound, Talking, Shortcuts, Privacy, and App and updates.
use super::*;
use crate::look_style::{LookPages, LookShade};

pub(super) const LOOK: &[Def] = &[
    def("light", Group::Look, "Day or night", "theme colors dark light high contrast mode palette color scheme", light),
    def("style", Group::Look, "Style", "appearance command deck line original skin new classic pages", style).tour(&["settings.look"]),
    def("text-size", Group::Look, "Text size", "zoom bigger larger smaller scale font display", text_size),
    def("layout", Group::Look, "Window layout", "sidebar writer's desk compact top bar", layout),
    def("fold-menu", Group::Look, "Keep the left menu folded", "sidebar collapsed default narrow icons", fold_menu).full(),
    def("themes", Group::Look, "Original's color themes", "color scheme palette theme gallery shader jewels dark light", themes).tour(&["settings.theme_deck"]),
    def("animation", Group::Look, "Voice animation", "lantern style ring waveform orb prism shader indicator", animation).more(),
];

pub(super) const TALK: &[Def] = &[
    def("sounds", Group::Sound, "Sounds", "chime mute noise cue audio sound cues", sounds),
    def("sound-pack", Group::Sound, "Which sounds", "sound pack default soft crisp minimal chime", sound_pack),
    def("microphone", Group::Talking, "Microphone", "mic input device headset audio recording refresh check", microphone),
    def("destination", Group::Talking, "Where my words go", "after dictation destination last app prompt lab delivery paste", destination).full(),
    def("quiet", Group::Talking, "Quiet Mode", "whisper soft voice office", quiet),
    def("floating-bar", Group::Talking, "Floating bar", "lantern floating card overlay show hide classic dodge move", floating_bar),
    def("clipboard", Group::Talking, "Put my old copy back", "restore clipboard paste previous contents copied", clipboard),
    def("live-words", Group::Talking, "Show words while I talk", "live word preview partial words", live_words).more(),
    def("queue", Group::Talking, "Talk again right away", "stacked queue messages rapid dictation", queue).more(),
    def("music", Group::Talking, "Pause my music", "pause media audio video playback resume", music).more(),
    def("learn", Group::Talking, "Learn from my fixes", "auto-learn auto learn dictionary edits spelling corrections suggestions words", learn).more(),
    def("talk-key", Group::Shortcuts, "Talk key", "hotkey shortcut dictate dictation right ctrl mouse button controller xbox record", talk_key_row).tour(&["settings.dictation_keys"]),
    def("command-key", Group::Shortcuts, "Command Mode key", "hotkey edit highlighted text rewrite shortcut command mode", command_key).full(),
    def("ask-key", Group::Shortcuts, "Ask Screen key", "screen assistant hotkey shortcut picture", ask_key).full().also(Group::AskScreen),
    def("taps", Group::Shortcuts, "Smart Taps", "double tap triple tap hands-free quick menu gestures hold action pill", taps).tour(&["settings.smart_taps"]),
    def("shortcuts", Group::Shortcuts, "All shortcuts", "keyboard shortcuts list ctrl keys cheat sheet", shortcuts).more().tour(&["settings.system_shortcuts"]),
];

pub(super) const APP: &[Def] = &[
    def("permissions", Group::Privacy, "Mac permissions", "permission allow access microphone accessibility device control system app protection override hotkey talk key paste screen audio recording denied blocked macos", mac_permissions).tour(&["settings.permissions"]),
    def("screen-sharing", Group::Privacy, "Hide me from screen sharing", "screen share exclude capture obs zoom teams meet recording privacy", screen_sharing),
    def("clear-drafts", Group::Privacy, "Clear drafts and kept text", "delete remove erase recovery drafts", clear_drafts).full(),
    def("clear-history", Group::Privacy, "Clear history", "delete remove erase dictation history voice profile privacy", clear_history),
    def("clear-logs", Group::Privacy, "Clear logs", "delete diagnostic log files app logs", clear_logs),
    def("dictation-only", Group::App, "Dictation Only", "app mode simple full workspace less focus", dictation_only),
    def("updates", Group::App, "Updates", "version update check release github new download what's new library", updates).tour(&["settings.updates", "settings.update_library"]),
    def("auto-updates", Group::App, "Look for updates when I start", "auto check updates launch banner", auto_updates),
    def("start-hidden", Group::App, "Start hidden", "start minimized to tray startup launch quiet", start_hidden),
    def("quit", Group::App, "Quit Draftr", "exit close stop tray", quit),
    def("summary", Group::App, "Copy a problem summary", "diagnostics report bug crash troubleshooting version comment feedback", summary).more(),
];

fn light(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let night = crate::look::is_night(cx.view.settings);
    let list = [(Some(false), "Day"), (Some(true), "Night"), (None, "High contrast")];
    match cx.choose(ui, "Day or night", "High contrast has the clearest colors. It uses Original's pages", &list, Some(night)) {
        Some(Some(night)) => cx.out.push(UiAction::SetLookShade(if night { LookShade::Night } else { LookShade::Day })),
        Some(None) => cx.out.push(UiAction::SetHighContrast(true)),
        None => {}
    }
}

fn style(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    ui.add_space(11.0);
    ui.label(RichText::new("Style").font(semibold(15.0)).color(cx.p.fg));
    note(ui, cx.p, "Every feature works in all three. Original is always here to come back to");
    ui.add_space(8.0);
    ui.scope(|ui| crate::ui::style_picker::cards(ui, cx.p, cx.view.settings, cx.out));
    let list = LookPages::ALL.map(|pages| (pages, pages.label()));
    if let Some(pages) = cx.choose(ui, "Pages", "New is drawn for this style. Classic is Original's pages in these colors", &list, cx.view.settings.look_pages) {
        cx.out.push(UiAction::SetLookPages(pages));
    }
}

fn text_size(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let applied = cx.view.settings.zoom.clamp(0.85, 1.60);
    let mut zoom = cx.st.zoom_draft.unwrap_or(applied).clamp(0.85, 1.60);
    let resets = (zoom - 1.0).abs() > 0.005 || (applied - 1.0).abs() > 0.005;
    let reset = if resets { row_width(ui, &["Reset"]) + GAP } else { 0.0 };
    cx.row(ui, "Text size", "From 85% to 160%", 200.0 + reset, |ui, cx| {
        let resp = slider(ui, cx.p, &mut zoom, 0.85..=1.60, "Text size");
        ui.label(RichText::new(format!("{}%", (zoom * 100.0).round() as i32)).size(14.5).color(cx.p.fg));
        if let Some(size) = slider_commit_on_release(ui, &resp, zoom, &mut cx.st.zoom_draft, applied, |a, b| (a - b).abs() > 0.001) {
            cx.out.push(UiAction::SetZoom(size));
        }
        if resets && cx.button(ui, "Reset", "Reset the text size", true, "").clicked() {
            cx.st.zoom_draft = None;
            cx.out.push(UiAction::SetZoom(1.0));
        }
    });
    if let Some(preview) = cx.st.zoom_draft {
        render_zoom_preview_strip(ui, cx.p, preview, applied);
        ui.add_space(11.0);
    }
}

/// A slider as tall as the buttons beside it, that moves in steps of 5%.
pub(super) fn slider(ui: &mut Ui, p: &Palette, value: &mut f32, range: std::ops::RangeInclusive<f32>, name: &str) -> Response {
    let resp = compact_slider_scope(ui, p, |ui| {
        ui.spacing_mut().slider_width = 140.0;
        ui.visuals_mut().widgets.inactive.bg_fill = p.line;
        ui.add(Slider::new(value, range).step_by(0.05).show_value(false).trailing_fill(true))
    });
    look::name_it(ui, resp.id, name);
    resp
}

fn layout(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if cx.view.settings.dictation_only {
        let label = "Turn off Dictation Only";
        return cx.row(ui, "Window layout", "Dictation Only has one slim layout of its own", row_width(ui, &[label]), |ui, cx| {
            if cx.button(ui, label, label, true, "").clicked() {
                cx.out.push(UiAction::SetDictationOnly(false));
            }
        });
    }
    let list = LayoutId::ALL.map(|l| (l, l.label()));
    if let Some(layout) = cx.choose(ui, "Window layout", "Ctrl+L goes to the next one", &list, cx.view.settings.layout) {
        cx.out.push(UiAction::SetLayout(layout));
    }
}

fn fold_menu(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if let Some(on) = cx.toggle(ui, "Keep the left menu folded", "More room for the page. Ctrl+B folds and unfolds it too", cx.view.settings.sidebar_collapsed) {
        cx.out.push(UiAction::SetSidebarCollapsed(on));
    }
}

fn themes(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let open = cx.st.page.themes;
    let label = if open { "Hide" } else { "Show" };
    cx.row(ui, "Original's color themes", "Picking one takes you back to Original", row_width(ui, &[label]), |ui, cx| {
        if cx.button(ui, label, &format!("{label} Original's color themes"), true, "").clicked() {
            cx.st.page.themes = !open;
        }
    });
    if !open {
        return;
    }
    buttons(ui, |ui| {
        use crate::ui::ThemeFilter::{All, Dark, Light};
        for filter in [All, Dark, Light] {
            if look::choice(ui, cx.p, &theme_filter_button_label(filter), cx.st.theme_filter == filter, "").clicked() {
                cx.st.theme_filter = filter;
            }
        }
    });
    ui.add_space(10.0);
    let across = if ui.available_width() >= 420.0 { 4 } else { 2 };
    let width = ((ui.available_width() - 10.0 * (across as f32 - 1.0)) / across as f32).floor().min(150.0);
    for row in filtered_themes(cx.st.theme_filter).chunks(across) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for &theme in row {
                let (rect, resp) = ui.allocate_exact_size(vec2(width, 88.0), Sense::click());
                let picture = Rect::from_min_size(rect.min, vec2(width, 62.0));
                widgets::paint_shader_jewel(ui.painter(), picture, theme, false, resp.hovered(), cx.p);
                let name = look::fit(ui, theme.label(), FontId::proportional(13.5), cx.p.fg, width);
                ui.painter().galley(pos2(rect.left(), picture.bottom() + 5.0), name, cx.p.fg);
                if resp.has_focus() {
                    ui.painter().rect_stroke(picture, CornerRadius::same(9), Stroke::new(2.0_f32, cx.p.fg), StrokeKind::Outside);
                }
                let shade = if theme.palette().dark { "Dark" } else { "Light" };
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{} ({shade})", theme.label())));
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(theme.subtitle()).clicked() {
                    cx.out.push(UiAction::SetTheme(theme));
                }
            }
        });
        ui.add_space(10.0);
    }
}

fn animation(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let now = cx.view.settings.lantern_style;
    let (energy, time, animated) = lantern_preview_step(ui, cx.st, now);
    let (mut step, mut to, mut zone) = (0, None, Rect::NOTHING);
    cx.row(ui, "Voice animation", "For Original's floating bar. The style you use now has its own", 180.0 + (look::SYMBOL + GAP) * 2.0, |ui, cx| {
        zone = look::pick(ui, cx.p, "settings-animation", "Voice animation", now.label(), 180.0, |ui| {
            for style in LanternStyle::ALL {
                if ui.selectable_label(style == now, style.label()).clicked() && style != now {
                    to = Some(style);
                }
            }
        })
        .rect;
        for (icon, name, by) in [(widgets::Icon::ChevronLeft, "Previous voice animation", -1), (widgets::Icon::ChevronRight, "Next voice animation", 1)] {
            if look::symbol(ui, cx.p, icon, name, None, true).clicked() {
                step += by;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
        cx.st.lantern_preview.draw(ui.painter(), rect.center(), 84.0, now, energy, time as f32, animated, &VoicePalette::from_theme(cx.p));
        resp.on_hover_text("Scroll here to go through them");
        zone = zone.union(rect);
        note(ui, cx.p, now.description());
    });
    ui.add_space(11.0);
    step += lantern_wheel_step(ui, cx.st, ui.rect_contains_pointer(zone), time);
    if step != 0 {
        to = Some(now.step(step));
    }
    if let Some(style) = to {
        cx.st.lantern_preview.reset();
        cx.out.push(UiAction::SetLanternStyle(style));
        ui.ctx().request_repaint();
    }
}

fn sounds(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if let Some(on) = cx.toggle(ui, "Sounds", "I stay silent while your microphone is open", cx.view.settings.sounds) {
        cx.out.push(UiAction::SetSounds(on));
    }
}

fn sound_pack(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let on = cx.view.settings.sounds;
    let (list, now) = sound_choices(cx.view.settings);
    let small = if on { "Pick one to hear it" } else { "Sounds are off. Picking one turns them on" };
    if let Some(pack) = cx.choose(ui, "Which sounds", small, &list, if on { now } else { "" }) {
        if !on {
            cx.out.push(UiAction::SetSounds(true));
        }
        cx.out.push(pick_sounds(pack));
    }
}

/// The microphone in use.
pub(super) fn mic_name(view: &UiView<'_>) -> String {
    match view.settings.microphone.as_str() {
        "" => "Windows default".to_owned(),
        name => name.to_owned(),
    }
}

fn microphone(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let view = cx.view;
    let small = if view.settings.dictation_only { "Used when you talk" } else { "Used when you talk and in meetings" };
    let labels = ["Look again", "Check it"];
    cx.row(ui, "Microphone", small, 200.0 + GAP + row_width(ui, &labels), |ui, cx| {
        look::pick(ui, cx.p, "settings-microphone", "Microphone", &mic_name(view), 200.0, |ui| {
            for (value, label) in std::iter::once(("", DEFAULT_MIC_LABEL)).chain(view.mics.iter().filter(|m| !m.is_empty()).map(|m| (m.as_str(), m.as_str()))) {
                let on = view.settings.microphone == value;
                if ui.selectable_label(on, label).clicked() && !on {
                    cx.out.push(UiAction::SetMicrophone(value.to_owned()));
                }
            }
        });
        if cx.button(ui, labels[0], "Look for microphones again", true, "").clicked() {
            cx.out.push(UiAction::RefreshMics);
        }
        if cx.button(ui, labels[1], "Check my microphone", true, "").clicked() {
            cx.out.push(UiAction::MicQuizOpen);
        }
    });
    if view.mics.is_empty() {
        let words = "I can't find a microphone. Plug one in or check Windows sound settings, then press Look again.";
        cx.warn(ui, crate::permissions::no_mics(cx.st.permissions.as_ref(), words));
    }
}

fn destination(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let list = [(Destination::LastApp, "The app I was using"), (Destination::Workspace, "My Prompt Lab draft")];
    if let Some(to) = cx.choose(ui, "Where my words go", "", &list, cx.view.settings.destination) {
        cx.out.push(UiAction::SetDestination(to));
    }
}

fn quiet(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if let Some(on) = cx.toggle(ui, "Quiet Mode", "Picks up soft speech and whispers", cx.view.settings.quiet_mode) {
        cx.out.push(UiAction::SetQuietMode(on));
    }
}

fn floating_bar(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let s = cx.view.settings;
    if let Some(on) = cx.toggle(ui, "Show the floating bar", "Off hides it while you use other apps", s.floating_card) {
        cx.out.push(UiAction::SetFloatingCard(on));
    }
    if s.floating_card {
        cx.line(ui);
        if let Some(on) = cx.toggle(ui, "Move out of the way", "It slides aside when your mouse comes near. Off means you drag it", s.lantern_dodge) {
            cx.out.push(UiAction::SetLanternDodge(on));
        }
    }
}

fn clipboard(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if let Some(on) = cx.toggle(ui, "Put my old copy back", "After I paste your words, whatever you copied before is ready again", cx.view.settings.restore_clipboard) {
        cx.out.push(UiAction::SetRestoreClipboard(on));
    }
}

fn live_words(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if let Some(on) = cx.toggle(ui, "Show words while I talk", crate::models::no_live_words_note(&cx.view.model_status.active_speech_id).unwrap_or("Off means your text appears when you finish"), cx.view.settings.live_preview) {
        cx.out.push(UiAction::SetLivePreview(on));
    }
}

fn queue(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if let Some(on) = cx.toggle(ui, "Talk again right away", "Start the next one while I finish the last. They paste in order", cx.view.settings.stacked_messages) {
        cx.out.push(UiAction::SetStackedMessages(on));
    }
}

fn music(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let s = cx.view.settings;
    if let Some(on) = cx.toggle(ui, "Pause my music while I talk", "Audio or video that is playing stops until you finish", s.auto_pause_media) {
        cx.out.push(UiAction::SetAutoPauseMedia(on));
    }
    if s.auto_pause_media {
        cx.line(ui);
        if let Some(on) = cx.toggle(ui, "Start it again after", "Only what I paused", s.auto_resume_media) {
            cx.out.push(UiAction::SetAutoResumeMedia(on));
        }
    }
}

fn learn(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if let Some(on) = cx.toggle(ui, "Learn from my fixes", "I look at what you change after I paste and suggest words. I skip password boxes", cx.view.settings.auto_learn_edits) {
        cx.out.push(UiAction::SetAutoLearnEdits(on));
    }
}

/// The key you talk with.
pub(super) fn talk_key<'a>(view: &'a UiView<'_>) -> &'a str {
    match view.hotkey_display {
        "" if cfg!(target_os = "macos") => "Right Option",
        "" => "Right Ctrl",
        key => key,
    }
}

const CAP: f32 = 14.0;

fn caps(key: &str) -> impl Iterator<Item = &str> {
    key.split('+').map(str::trim).filter(|k| !k.is_empty())
}

fn caps_width(ui: &Ui, key: &str) -> f32 {
    caps(key).map(|k| look::fit(ui, k, semibold(CAP), Color32::PLACEHOLDER, 200.0).size().x.ceil() + 26.0).sum()
}

/// Keys drawn as keys. A screen reader hears them as one.
fn key_caps(ui: &mut Ui, p: &Palette, key: &str) {
    let (rect, resp) = ui.allocate_exact_size(vec2(caps_width(ui, key) - 6.0, 30.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, key));
    let mut x = rect.left();
    for part in caps(key) {
        let text = look::fit(ui, part, semibold(CAP), p.fg, 200.0);
        let cap = Rect::from_min_size(pos2(x, rect.top()), vec2(text.size().x.ceil() + 20.0, 30.0));
        ui.painter().rect(cap, CornerRadius::same(6), look::quiet(ui, p), Stroke::new(1.0_f32, p.muted), StrokeKind::Inside);
        ui.painter().hline(cap.x_range().shrink(3.0), cap.bottom() - 2.0, Stroke::new(2.0_f32, p.muted));
        ui.painter().galley(cap.center() - text.size() * 0.5 - vec2(0.0, 1.0), text, p.fg);
        x = cap.right() + 6.0;
    }
}

fn talk_key_row(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let key = talk_key(cx.view);
    let keys = caps_width(ui, key) - 6.0 + GAP + row_width(ui, &["Change"]);
    cx.row(ui, "Talk key", "Hold it to talk, or tap it twice to go hands-free", keys, |ui, cx| {
        key_caps(ui, cx.p, key);
        let change = cx.button(ui, "Change", "Change the talk key", true, "");
        if change.clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(Id::new("hotkey_modal_opener_id"), change.id));
            cx.out.push(UiAction::OpenHotkeyPicker);
        }
    });
}

/// A dropdown of keys. The ones another shortcut has are there, but can't be picked.
fn key_pick(ui: &mut Ui, cx: &mut Cx<'_, '_>, name: &str, small: &str, now: Option<Hotkey>, slot: crate::settings_bridge::HotkeySlot) -> Option<Option<Hotkey>> {
    let mut picked = None;
    cx.row(ui, name, small, 180.0, |ui, cx| {
        look::pick(ui, cx.p, name, name, now.map_or("Off", Hotkey::label), 180.0, |ui| {
            if ui.selectable_label(now.is_none(), "Off").clicked() && now.is_some() {
                picked = Some(None);
            }
            for &key in Hotkey::platform_all() {
                let used = secondary_hotkey_conflict_label(key, cx.view.settings, slot);
                let label = used.map_or(key.label().to_owned(), |by| format!("{} ({by})", key.label()));
                ui.add_enabled_ui(used.is_none(), |ui| {
                    if ui.selectable_label(now == Some(key), label).clicked() && now != Some(key) {
                        picked = Some(Some(key));
                    }
                });
            }
        });
    });
    picked
}

fn command_key(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let s = cx.view.settings;
    let small = "Highlight text in any app, press it, and say what to change. Three taps of the talk key work too";
    if let Some(key) = key_pick(ui, cx, "Command Mode key", small, s.command_hotkey, crate::settings_bridge::HotkeySlot::CommandMode) {
        cx.out.push(UiAction::SetCommandHotkey(key));
    }
    if s.command_hotkey.is_some() && s.registered_hotkey.as_deref().is_some_and(|k| k.eq_ignore_ascii_case("ctrl+c")) {
        cx.warn(ui, "Command Mode is paused while Ctrl+C is your talk key.");
    }
}

pub(super) fn ask_key(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let small = "I take one picture when you press it, then answer. I never watch";
    if let Some(key) = key_pick(ui, cx, "Ask Screen key", small, cx.view.settings.assistant_hotkey, crate::settings_bridge::HotkeySlot::ScreenAssistant) {
        cx.out.push(UiAction::SetAssistantHotkey(key));
    }
}

/// Keys on the left and what they do on the right.
fn key_list(ui: &mut Ui, p: &Palette, rows: &[(&str, &str)]) {
    let left = (ui.available_width() * 0.36).clamp(110.0, 190.0);
    for (key, does) in rows {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.allocate_ui_with_layout(vec2(left, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left);
                ui.add(egui::Label::new(RichText::new(*key).font(semibold(14.5)).color(p.fg)).wrap());
            });
            ui.add(egui::Label::new(RichText::new(*does).size(14.5).color(p.muted)).wrap());
        });
        ui.add_space(5.0);
    }
}

fn taps(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    ui.add_space(11.0);
    ui.label(RichText::new("Smart Taps").font(semibold(15.0)).color(cx.p.fg));
    note(ui, cx.p, &format!("What {} does", talk_key(cx.view)));
    ui.add_space(8.0);
    let menu = if cx.view.settings.dictation_only { "Quick menu, or paste your last words again" } else { "Quick menu, with Command Mode and Ask Screen" };
    key_list(ui, cx.p, &[
        ("Hold", "Talk, then let go for cleaned text"),
        ("Tap twice", "Start hands-free"),
        ("Then tap once", "Finish with cleaned text"),
        ("Then tap twice", "Finish with plain text"),
        ("Tap 3 times", menu),
        ("Esc", "Throw it away"),
    ]);
    ui.add_space(6.0);
}

fn shortcuts(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    ui.add_space(11.0);
    ui.label(RichText::new("All shortcuts").font(semibold(15.0)).color(cx.p.fg));
    ui.add_space(8.0);
    key_list(ui, cx.p, &shortcut_rows(cx.view));
    ui.add_space(6.0);
}

/// Every shortcut there is now, and what it does.
pub(crate) fn shortcut_rows<'a>(view: &'a UiView<'_>) -> Vec<(&'a str, &'static str)> {
    let s = view.settings;
    let (talk, command, ask) = (talk_key(view), s.command_hotkey.map_or("Off", Hotkey::label), s.assistant_hotkey.map_or("Off", Hotkey::label));
    let mut rows = vec![(talk, "Talk"), ("Esc", "Throw a recording away, or go back"), ("Ctrl+K", "Find anything"), ("Ctrl+F", "Search this page"), ("Ctrl+,", "Options for this page, then Settings"), ("Ctrl+T", "Day or night"), ("Ctrl+L", "Next window layout"), ("Ctrl+Shift+S", "Quick snippets")];
    if s.dictation_only {
        rows.push(("Ctrl+1 to 3", "Talk, Words and Snippets, Settings"));
    } else {
        rows.splice(1..1, [(command, "Command Mode"), (ask, "Ask Screen")]);
        rows.extend([
            ("Ctrl+1", "Talk"),
            ("Ctrl+2", "Prompt Lab"),
            ("Ctrl+3", "Meetings"),
            ("Ctrl+4", "Notes"),
            ("Ctrl+5", "Tasks"),
            ("Ctrl+6", "Insights"),
            ("Ctrl+7", "Rewrite"),
            ("Ctrl+8", "Words and Snippets"),
            ("Ctrl+9", "Style"),
            ("Ctrl+B", "Fold or unfold the left menu"),
            ("Ctrl+Enter", "Check or improve your prompt in Prompt Lab"),
            ("Ctrl+Shift+Enter", "Paste your prompt from Prompt Lab"),
        ]);
    }
    rows
}

/// What macOS lets Draftr do, with a way to change each answer.
fn mac_permissions(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    use crate::ui::permission_notice::{next_steps, rows, steps, OPEN};
    let Some(now) = cx.st.permissions else { return };
    for (i, row) in rows(&now, cx.view.settings.dictation_only).into_iter().enumerate() {
        if i > 0 {
            cx.line(ui);
        }
        let labels: Vec<&str> = row.ask.into_iter().chain(row.open.then_some(OPEN)).collect();
        cx.row(ui, row.name, &row.now, row_width(ui, &labels), |ui, cx| {
            if let Some(ask) = row.ask {
                if cx.button(ui, ask, &format!("{ask}: {}", row.name), true, "").clicked() {
                    cx.out.push(UiAction::AskPermission(row.need));
                }
            }
            if row.open && cx.button(ui, OPEN, &format!("Open settings: {}", row.name), true, "").clicked() {
                cx.out.push(UiAction::OpenPermissionSettings(row.need));
            }
        });
    }
    if let Some(next) = next_steps(&now) {
        note(ui, cx.p, &next.says);
        steps(ui, &next.steps, 13.5, cx.p.fg);
        ui.add_space(11.0);
    }
}

fn screen_sharing(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if let Some(on) = cx.toggle(ui, "Hide me from screen sharing", "Others in Zoom, Teams, Meet or OBS will not see Draftr or the floating bar", cx.view.settings.exclude_from_capture) {
        cx.out.push(UiAction::SetExcludeFromCapture(on));
    }
}

/// A row that clears something for good, once you say yes. `on` says if the question is open.
fn clear(ui: &mut Ui, cx: &mut Cx<'_, '_>, (name, small): (&str, &str), (title, warning): (&str, &str), can: bool, on: fn(&mut SettingsUiState) -> &mut bool, does: UiAction) {
    if !can {
        *on(cx.st) = false;
    }
    if *on(cx.st) {
        match cx.sure(ui, title, warning, "Clear for good") {
            Some(yes) => {
                *on(cx.st) = false;
                if yes {
                    cx.out.push(does);
                }
            }
            None => {}
        }
        return;
    }
    cx.row(ui, name, small, row_width(ui, &["Clear"]), |ui, cx| {
        if cx.button(ui, "Clear", name, can, "").clicked() {
            *on(cx.st) = true;
        }
    });
}

fn clear_drafts(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let words = ("Clear drafts and kept text", "Notes, tasks and calls stay");
    let ask = ("Clear all drafts and kept text?", "This removes your drafts, the archived ones, and all the text I'm holding for you. You can't undo it.");
    clear(ui, cx, words, ask, true, |st| &mut st.confirm_clear_drafts, UiAction::ClearDrafts);
}

fn clear_history(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let view = cx.view;
    let busy = view.snap.phase != crate::engine::Phase::Idle || view.stacked_in_flight > 0 || view.file_import.active;
    let small = if busy {
        "I'm still working on your words. Try again when I'm done".to_owned()
    } else if view.history.is_empty() {
        "Nothing saved".to_owned()
    } else {
        format!("{} on this PC", look::plural(view.history.len(), "dictation"))
    };
    let ask = ("Clear all history?", "This removes your dictation history, Voice Profile, app pictures and paste records. You can't undo it. Drafts, notes, tasks and calls stay.");
    // It stays there with nothing saved, so you can try again when a file was in use.
    clear(ui, cx, ("Clear history", &small), ask, !busy, |st| &mut st.confirm_clear_history, UiAction::ClearHistory);
}

fn clear_logs(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let words = ("Clear logs", "Notes I keep about my own errors. Never your words");
    let ask = ("Clear the logs?", "They help fix problems. You can't undo it.");
    clear(ui, cx, words, ask, true, |st| &mut st.confirm_clear_logs, UiAction::ClearLogs);
}

fn dictation_only(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let small = "Shows only Talk, Words, Snippets and Settings. Everything else is kept and comes back";
    if let Some(on) = cx.toggle(ui, "Dictation Only", small, cx.view.settings.dictation_only) {
        cx.out.push(UiAction::SetDictationOnly(on));
    }
}

fn updates(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    use crate::updater::{UpdatePhase, CURRENT_VERSION};
    let status = cx.view.update_status;
    let mac = cfg!(target_os = "macos");
    let mb = |bytes: u64| bytes as f64 / (1024.0 * 1024.0);
    let (title, small) = match &status.phase {
        UpdatePhase::Idle => (format!("Draftr {CURRENT_VERSION}"), "Checking needs the internet. Your speech models are kept".to_owned()),
        UpdatePhase::Checking => ("Looking for a new version".to_owned(), "Asking GitHub".to_owned()),
        UpdatePhase::UpToDate => ("You're up to date".to_owned(), format!("Draftr {CURRENT_VERSION} is the latest one")),
        UpdatePhase::Available(u) if u.notes.is_empty() => (format!("Draftr {} is ready", u.version), format!("{:.1} MB. Signed by the developer. Your speech models are kept", mb(u.size))),
        UpdatePhase::Available(u) => (format!("Draftr {} is ready", u.version), format!("{:.1} MB. {}", mb(u.size), u.notes)),
        UpdatePhase::Downloading { update, .. } => (format!("Downloading Draftr {}", update.version), "I check its signature before I replace anything".to_owned()),
        UpdatePhase::ReadyToApply { update, .. } => (
            format!("Draftr {} is checked and ready", update.version),
            status.restart_block_reason.map_or("I restart as soon as your work is done".to_owned(), |why| format!("Waiting to restart: {why}")),
        ),
        UpdatePhase::Error(why) => ("The update did not finish".to_owned(), format!("{why} Your Draftr was not changed.")),
    };
    // What each phase lets you do.
    let does: &[(&str, UiAction)] = match &status.phase {
        UpdatePhase::Checking => &[],
        UpdatePhase::Available(_) => &[(if mac { "Open Releases" } else { "Update and restart" }, UiAction::InstallAppUpdate), ("Check again", UiAction::CheckAppUpdates)],
        UpdatePhase::Downloading { .. } | UpdatePhase::ReadyToApply { .. } => &[("Cancel", UiAction::CancelAppUpdate)],
        UpdatePhase::Error(_) => &[("Try again", UiAction::CheckAppUpdates)],
        UpdatePhase::Idle | UpdatePhase::UpToDate => &[("Check now", UiAction::CheckAppUpdates)],
    };
    let labels: Vec<&str> = does.iter().map(|d| d.0).collect();
    cx.row(ui, &title, &small, row_width(ui, &labels), |ui, cx| {
        for (label, does) in does {
            let kind = if matches!(does, UiAction::InstallAppUpdate) { Kind::Main } else { Kind::Plain };
            if look::button(ui, cx.p, label, kind, true, "").clicked() {
                cx.out.push(does.clone());
            }
        }
    });
    if let UpdatePhase::Downloading { downloaded, total, .. } = &status.phase {
        let done = if *total > 0 { (*downloaded as f32 / *total as f32).clamp(0.0, 1.0) } else { 0.0 };
        progress(ui, cx.p, done, &format!("{:.0}%", done * 100.0));
    }
    buttons(ui, |ui| {
        if cx.button(ui, "What's new", "What's new", true, "").clicked() {
            cx.out.push(UiAction::OpenWhatsNew);
        }
        if cx.button(ui, "Earlier versions", "Earlier versions", true, "See what each one brought, and take its tour").clicked() {
            cx.out.push(UiAction::OpenUpdateLibrary);
        }
    });
    ui.add_space(11.0);
}

/// How far something is, with a few words under it.
pub(super) fn progress(ui: &mut Ui, p: &Palette, done: f32, says: &str) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, true, says));
    ui.painter().rect_filled(rect, CornerRadius::same(3), p.surface2);
    ui.painter().rect_filled(rect.with_max_x(rect.left() + rect.width() * done.clamp(0.0, 1.0)), CornerRadius::same(3), p.accent);
    ui.add_space(4.0);
    note(ui, p, says);
    ui.add_space(8.0);
}

fn auto_updates(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if let Some(on) = cx.toggle(ui, "Look for updates when I start", "I tell you, and you choose when to install", cx.view.settings.auto_check_updates) {
        cx.out.push(UiAction::SetAutoCheckUpdates(on));
    }
}

fn start_hidden(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if let Some(on) = cx.toggle(ui, "Start hidden", "I wait near the clock until you press your talk key", cx.view.settings.start_minimized_to_tray) {
        cx.out.push(UiAction::SetStartMinimizedToTray(on));
    }
}

fn quit(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    if cx.st.page.ask_quit {
        let warning = "Your talk key stops working until you open me again. Closing the window only hides me.";
        if let Some(yes) = cx.sure(ui, "Quit Draftr?", warning, "Quit") {
            cx.st.page.ask_quit = false;
            if yes {
                cx.out.push(UiAction::RequestQuit);
            }
        }
        return;
    }
    cx.row(ui, "Quit Draftr", "Closing the window only hides me", row_width(ui, &["Quit"]), |ui, cx| {
        if cx.button(ui, "Quit", "Quit Draftr", true, "").clicked() {
            cx.st.page.ask_quit = true;
        }
    });
}

fn summary(ui: &mut Ui, cx: &mut Cx<'_, '_>) {
    let small = if cx.st.has_recent_crash {
        "I saved a crash report. This has the version, Windows and recent errors. Never your words or keys".to_owned()
    } else if cx.st.recent_error_count > 0 {
        format!("{} lately. This has the version, Windows and errors. Never your words or keys", look::plural(cx.st.recent_error_count, "error"))
    } else {
        "Version, Windows and recent errors. Never your words or keys".to_owned()
    };
    let see = if cx.st.page.summary { "Hide it" } else { "See it" };
    cx.row(ui, "Copy a problem summary", &small, row_width(ui, &["Copy", see]), |ui, cx| {
        if cx.button(ui, "Copy", "Copy a problem summary", true, "").clicked() {
            cx.out.push(UiAction::CopyDiagnosticsReport);
        }
        if cx.button(ui, see, &format!("{see}: the problem summary"), true, "").clicked() {
            cx.st.page.summary = !cx.st.page.summary;
        }
    });
    if cx.st.page.summary {
        let text = match cx.st.diagnostics_summary.trim() {
            "" => "Nothing to show yet.",
            text => text,
        };
        look::reading(ui, cx.p, "settings-summary", text, 13.5, 220.0);
        ui.add_space(10.0);
    }
    buttons(ui, |ui| {
        if cx.button(ui, "Report a problem", "Report a problem", true, "").clicked() {
            cx.out.push(UiAction::OpenBugReport);
        }
        if !cx.view.settings.dictation_only && cx.button(ui, "Leave a comment", "Leave a comment", true, "").clicked() {
            cx.out.push(UiAction::FocusHelpFeedback);
        }
    });
    ui.add_space(11.0);
}
