use super::{egui, lantern, ui, DraftrApp};

pub(super) struct LanternPreview {
    visible: bool,
    recovery: Option<RecoveryPreview>,
}
impl Default for LanternPreview {
    fn default() -> Self {
        Self { visible: true, recovery: None }
    }
}
impl LanternPreview {
    pub(super) fn new(recovery: bool) -> Self {
        Self { visible: true, recovery: recovery.then(RecoveryPreview::default) }
    }
}
impl DraftrApp {
    pub(super) fn render_lantern_preview(&mut self, ctx: &egui::Context) {
        if self.lantern_preview.as_ref().is_some_and(|p| p.recovery.is_some()) {
            self.render_recovery_preview(ctx);
            return;
        }
        let preview = self.lantern_preview.as_mut().expect("Lantern preview mode");
        let eff_theme = self.settings.effective_theme();
        let palette = eff_theme.palette();
        let mut settings_toggle = false;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.bg)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui::widgets::brand_mark(ui, &palette, 24.0);
                    ui::widgets::brand_wordmark(ui, &palette, 19.0);
                });
                ui.add_space(8.0);
                ui.heading("Lantern comparison");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.settings.lantern_dodge, false, "Drag only");
                    ui.selectable_value(&mut self.settings.lantern_dodge, true, "Classic dodge");
                    let label = if preview.visible {
                        "Reset position"
                    } else {
                        "Show Lantern"
                    };
                    if ui.button(label).clicked() {
                        preview.visible = true;
                        self.lantern.reset_preview_position();
                    }
                });
                ui.add_space(8.0);
                ui.label("Classic dodge moves the Lantern aside and then returns it.");
                ui.label("Grab the grip to move it, or open the gear for settings.");
                if self.lantern.card_settings_open() {
                    settings_toggle = ui.button("Close Lantern settings").clicked();
                } else if preview.visible {
                    settings_toggle = ui.button("Open Lantern settings").clicked();
                }
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Sample dictation").strong());
                ui.label(lantern::SAMPLE_TEXT);
            });

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.lantern.card_settings_open() {
                settings_toggle = true;
            } else {
                preview.visible = false;
            }
        }
        if preview.visible {
            let card = lantern::Card {
                generation: 1,
                recording: true,
                recovery: false,
                show_lab_action: false,
                speaking: false,
                caption: "Sample dictation",
                text: lantern::SAMPLE_TEXT,
                status: "Listening",
            };
            self.lantern.set_demo_mode(true);
            self.lantern
                .set_high_contrast(self.settings.is_high_contrast());
            self.lantern
                .set_theme_palette(eff_theme.is_textured().then_some(palette));
            let t = ctx.input(|i| i.time);
            let animated = lantern::animations_enabled();
            self.lantern.update(&card, t, 0.09, animated);
            self.lantern
                .use_regular_recording_design(&card, self.settings.lantern_dodge);
            if settings_toggle {
                self.lantern.toggle_card_settings();
            }
            match self
                .lantern
                .show_recording_viewport(ctx, &card, self.hwnd, t, animated)
            {
                lantern::Action::Cancel | lantern::Action::Finish => {
                    preview.visible = false;
                    self.lantern.clear();
                    ctx.request_repaint();
                }
                lantern::Action::SetLanternDodge(value) => self.settings.lantern_dodge = value,
                _ => {}
            }
        } else {
            self.lantern.clear();
        }
        self.screenshot_step(ctx);
    }
}

struct RecoveryPreview {
    proposed: bool,
    scenario: usize,
    items: Vec<lantern::RecoveryItem>,
    retained: Vec<lantern::RecoveryItem>,
    pending: bool,
    selected: usize,
    expanded: Option<u64>,
    more: Option<u64>,
    copied: Option<u64>,
    visible: bool,
    generation: u64,
    feedback: String,
}

impl Default for RecoveryPreview {
    fn default() -> Self {
        let mut p = Self {
            proposed: true, scenario: 0, items: vec![], retained: vec![],
            pending: false, selected: 0, expanded: None, more: None, copied: None,
            visible: true, generation: 0, feedback: String::new(),
        };
        p.reset();
        p
    }
}

impl RecoveryPreview {
    fn reset(&mut self) {
        let samples = [
            ("Paste not confirmed", "Let's schedule that for tomorrow afternoon, and send Alex the updated release notes."),
            ("Paste not confirmed", "Please review the Windows installer before we publish the release."),
            ("Paste not confirmed", "Add the design feedback to our next planning session."),
        ];
        self.retained = samples.iter().take(if self.scenario == 2 { 3 } else { 1 })
            .enumerate().map(|(i,(label,text))| lantern::RecoveryItem {
                id: i as u64+1, label: (*label).into(), text: (*text).into(),
            }).collect();
        self.items = self.retained.clone();
        self.pending = self.scenario == 1;
        self.selected = 0;
        self.expanded = self.items.first().map(|i| i.id);
        self.more = None;
        self.copied = None;
        self.visible = true;
        self.generation += 1;
        self.feedback = "Try an action on the floating Lantern.".into();
    }

    fn compact_action(&mut self, action: lantern::CompactRecoveryAction) {
        use lantern::CompactRecoveryAction::*;
        match action {
            None => return,
            Copy(id) => {
                self.copied = Some(id);
                self.feedback = "Copy simulated. Text is still kept; system clipboard untouched.".into();
            }
            Dismiss(id) => {
                self.items.retain(|i| i.id != id);
                self.selected = self.selected.min(self.items.len().saturating_sub(1));
                self.visible = !self.items.is_empty();
                self.feedback = "Notice dismissed. Dictation remains in the preview's kept text.".into();
            }
            Next => {
                self.selected = (self.selected + 1) % self.items.len().max(1);
                self.feedback = "Showing another dictation; no text removed.".into();
            }
            ClearNotices => {
                self.items.clear();
                self.visible = false;
                self.selected = 0;
                self.feedback = "All notices cleared. All dictations are still kept.".into();
            }
            RestorePrevious | KeepCurrent => {
                self.pending = false;
                self.feedback = if action == RestorePrevious {
                    "Previous clipboard restored (simulated). Your dictation remains kept."
                } else {
                    "Current clipboard kept (simulated). Your dictation remains kept."
                }.into();
            }
            Hide => {
                self.visible = false;
                self.feedback = "Lantern hidden; all recovery data remains kept.".into();
            }
        }
    }

    fn original_action(&mut self, action: lantern::RecoveryAction) {
        use lantern::RecoveryAction::*;
        match action {
            None => {},
            Copy(id) => self.compact_action(lantern::CompactRecoveryAction::Copy(id)),
            Hide => self.compact_action(lantern::CompactRecoveryAction::Hide),
            Reveal(id) => { self.expanded = if self.expanded == Some(id) { std::option::Option::None } else { Some(id) }; self.more = std::option::Option::None; }
            More(id) => self.more = if self.more == Some(id) { std::option::Option::None } else { Some(id) },
            ResolveClipboard | Review | Dismiss(_) | SendToLab(_) => {
                self.visible = false;
                self.feedback = "Current flow opens the main Draftr window for the next decision (simulated).".into();
            }
        }
    }
}

impl DraftrApp {
    fn render_recovery_preview(&mut self, ctx: &egui::Context) {
        let preview = self.lantern_preview.as_mut().unwrap().recovery.as_mut().unwrap();
        let mut eff_theme = self.settings.effective_theme();
        let palette = eff_theme.palette();
        let mut reset = false;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(palette.bg).inner_margin(egui::Margin::same(16))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui::widgets::brand_mark(ui, &palette, 24.0);
                ui::widgets::brand_wordmark(ui, &palette, 19.0);
            });
            ui.add_space(8.0);
            ui.heading("Paste recovery comparison");
            ui.label("Isolated sample only — never touches your clipboard or saved history.");
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                reset |= ui.selectable_value(&mut preview.proposed, false, "Current").changed();
                reset |= ui.selectable_value(&mut preview.proposed, true, "Proposed").changed();
                if ui.button("Reset sample").clicked() { reset = true; }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                reset |= ui.selectable_value(&mut preview.scenario, 0, "One missed paste").changed();
                reset |= ui.selectable_value(&mut preview.scenario, 1, "Clipboard recovery").changed();
                reset |= ui.selectable_value(&mut preview.scenario, 2, "Three missed pastes").changed();
            });
            ui.add_space(6.0);
            let old_theme = eff_theme;
            egui::ComboBox::from_id_salt("recovery-preview-theme").selected_text(eff_theme.label()).show_ui(ui, |ui| {
                for theme in crate::theme::ThemeId::ALL {
                    ui.selectable_value(&mut eff_theme, theme, theme.label());
                }
            });
            if old_theme != eff_theme {
                if eff_theme == crate::theme::ThemeId::HighContrast {
                    self.settings.high_contrast = true;
                } else {
                    self.settings.high_contrast = false;
                    self.settings.theme = eff_theme;
                }
                crate::theme::apply(ctx, &eff_theme.palette(), 1.0);
            }
            ui.add_space(12.0);
            ui.label(egui::RichText::new(&preview.feedback).color(palette.fg));
            ui.add_space(8.0);
            ui.label(format!("Kept text: {}   |   Active notices: {}",
                preview.retained.len(), preview.items.len()));
            if !preview.visible && !preview.items.is_empty() {
                if ui.button("Show Lantern").clicked() { preview.visible = true; }
            }
            egui::CollapsingHeader::new("Inspect preserved text").show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(100.0).show(ui, |ui| {
                    for entry in &preview.retained { ui.label(&entry.text); }
                });
            });
        });
        if reset {
            preview.reset();
            self.lantern.clear();
        }
        if !preview.visible || preview.items.is_empty() {
            self.lantern.clear();
            return;
        }

        let t = ctx.input(|i| i.time);
        let animated = lantern::animations_enabled();
        let compact = lantern::CompactRecoveryCard {
            generation: preview.generation, items: &preview.items, selected: preview.selected,
            pending: preview.pending, copied: preview.copied == preview.items.get(preview.selected).map(|i| i.id),
            feedback: "",
        };
        let current = lantern::RecoveryCard {
            generation: preview.generation, items: &preview.items, show_lab_action: true,
            total: preview.items.len(), expanded: preview.expanded, more: preview.more,
            pending: preview.pending, copied: preview.copied,
        };
        let final_theme = self.settings.effective_theme();
        self.lantern.set_demo_mode(true);
        self.lantern.set_high_contrast(self.settings.is_high_contrast());
        self.lantern.set_theme_palette(final_theme.is_textured().then(|| final_theme.palette()));
        self.lantern.update(&lantern::Card {
            generation: preview.generation, recording: false, recovery: true, show_lab_action: true,
            speaking: false, caption: "", text: &preview.items[0].text, status: "Paste not confirmed",
        }, t, 0.0, animated);
        let title = self.lantern.window_title();
        let work = lantern::work_area_size(ctx, self.hwnd);
        let size = if preview.proposed { self.lantern.size_compact_recovery(work, &compact) }
            else { self.lantern.size_recovery_stack(ctx, work, &preview.items) };
        let mut next = lantern::CompactRecoveryAction::None;
        let mut original = lantern::RecoveryAction::None;
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("draftr-recovery-preview"),
            egui::ViewportBuilder::default().with_title(&title).with_inner_size(size)
                .with_decorations(false).with_transparent(true).with_always_on_top()
                .with_resizable(false).with_taskbar(false).with_active(false).with_visible(false),
            |ctx, class| {
                if class == egui::ViewportClass::Embedded { return; }
                let _guard = ui::AccessKitFocusGuard::new(ctx);
                if !self.lantern.show_without_focus(&title, self.hwnd, ctx.pixels_per_point(), false, true,
                    t, animated, ctx.input(|i| i.pointer.primary_down())) { return; }
                ctx.request_repaint_after(self.lantern.repaint_delay(false));
                if preview.proposed { next = self.lantern.draw_compact_recovery(ctx, &compact); }
                else { original = self.lantern.draw_recovery_stack(ctx, &current, false); }
            });
        preview.compact_action(next);
        preview.original_action(original);
        ctx.request_repaint_after(self.lantern.repaint_delay(false));
    }
}

#[cfg(test)]
mod recovery_preview_tests {
    use super::*;
    #[test]
    fn clear_and_dismiss_preserve_all_text_and_do_not_clear_clipboard_state() {
        let mut p = RecoveryPreview::default();
        p.scenario = 2;
        p.reset();
        p.compact_action(lantern::CompactRecoveryAction::Dismiss(1));
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.retained.len(), 3);
        p.compact_action(lantern::CompactRecoveryAction::ClearNotices);
        assert!(!p.visible);
        assert_eq!(p.items.len(), 0);
        assert_eq!(p.retained.len(), 3);
        p.scenario = 1;
        p.reset();
        p.compact_action(lantern::CompactRecoveryAction::Hide);
        assert!(p.pending);
        p.compact_action(lantern::CompactRecoveryAction::RestorePrevious);
        assert!(!p.pending);
        assert_eq!(p.retained.len(), 1);
    }
}
