use super::{egui, lantern, ui, DraftrApp};

pub(super) struct LanternPreview {
    visible: bool,
    pill_state: lantern::ActionPillState,
    feedback: String,
    recovery: Option<RecoveryPreview>,
}
impl Default for LanternPreview {
    fn default() -> Self {
        let mut pill_state = lantern::ActionPillState::default();
        pill_state.open_for_target(None);
        pill_state.target_label = "Brave".to_owned();
        Self {
            visible: true,
            pill_state,
            feedback: "Click any chip, voice orb, or Reply... below — zero focus steal.".to_owned(),
            recovery: None,
        }
    }
}
impl LanternPreview {
    pub(super) fn new(recovery: bool) -> Self {
        let mut p = Self::default();
        p.recovery = recovery.then(RecoveryPreview::default);
        p
    }
}
impl DraftrApp {
    pub(super) fn render_lantern_preview(&mut self, ctx: &egui::Context) {
        if self.lantern_preview.as_ref().is_some_and(|p| p.recovery.is_some()) {
            self.render_recovery_preview(ctx);
            return;
        }
        let mut eff_theme = self.settings.effective_theme();
        let palette = eff_theme.palette();
        let t = ctx.input(|i| i.time);
        let animated = lantern::animations_enabled();
        let mut inline_action = lantern::ActionPillAction::None;
        let mut theme_changed = false;
        let is_screenshot = self.screenshot.is_some();

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.bg)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let preview = self.lantern_preview.as_mut().expect("Lantern preview mode");
                    ui.horizontal(|ui| {
                        ui::widgets::brand_mark(ui, &palette, 24.0);
                        ui::widgets::brand_wordmark(ui, &palette, 19.0);
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION"), " · Isolated Preview"))
                                .size(12.0)
                                .color(palette.accent),
                        );
                    });
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Single-Key Capture + Candidate A (Lantern Voice & Action Pill)")
                            .size(15.0)
                            .strong()
                            .color(palette.fg),
                    );
                    ui.label(
                        egui::RichText::new("Isolated preview profile — live G:\\Apps\\Draftr and %APPDATA%\\Draftr are untouched.")
                            .size(12.0)
                            .color(palette.muted),
                    );
                    ui.add_space(8.0);

                    // Top simulator & theme controls
                    ui.horizontal_wrapped(|ui| {
                        let old_theme = eff_theme;
                        egui::ComboBox::from_id_salt("v1280_preview_theme")
                            .selected_text(eff_theme.label())
                            .show_ui(ui, |ui| {
                                for theme in crate::theme::ThemeId::CURATED {
                                    ui.selectable_value(&mut eff_theme, theme, theme.label());
                                }
                                ui.selectable_value(
                                    &mut eff_theme,
                                    crate::theme::ThemeId::HighContrast,
                                    crate::theme::ThemeId::HighContrast.label(),
                                );
                            });
                        if old_theme != eff_theme {
                            if eff_theme == crate::theme::ThemeId::HighContrast {
                                self.settings.high_contrast = true;
                            } else {
                                self.settings.high_contrast = false;
                                self.settings.theme = eff_theme;
                            }
                            theme_changed = true;
                        }
                        let toggle_lbl = if preview.visible {
                            "Hide floating Pill"
                        } else {
                            "Simulate 3x Right Ctrl"
                        };
                        if ui.button(toggle_lbl).clicked() {
                            preview.visible = !preview.visible;
                            if preview.visible {
                                preview.pill_state.open_for_target(None);
                                preview.pill_state.target_label = "Brave".to_owned();
                                preview.feedback = "3x Right Ctrl opened Lantern Action Pill (Brave target kept).".into();
                            }
                        }
                        let voice_lbl = if preview.pill_state.speaking_demo {
                            "Stop Voice Demo"
                        } else {
                            "Test 5-Bar Voice"
                        };
                        if ui.button(voice_lbl).clicked() {
                            preview.visible = true;
                            preview.pill_state.reply_draft = None;
                            preview.pill_state.speaking_demo = !preview.pill_state.speaking_demo;
                            preview.feedback = if preview.pill_state.speaking_demo {
                                "Holding Right Ctrl: 5-bar formant equalizer + 0:04 timer active.".into()
                            } else {
                                "Voice command stopped — ready.".into()
                            };
                        }
                        if ui.button("Test Safe Reply Review").clicked() {
                            preview.visible = true;
                            preview.pill_state.open_reply_review(
                                "Thanks Jessica! Friday is tight — let's aim for next Tuesday at 7pm.".into(),
                                None,
                            );
                            preview.feedback = "Safe AI Reply Review opened inside Lantern (incoming email untouched).".into();
                        }
                    });

                    ui.add_space(10.0);

                    // Inline pure-Rust egui::Painter showcase of Candidate A (384x114)
                    ui::widgets::frame_titled(
                        ui,
                        &palette,
                        "Lantern Voice & Action Pill",
                        Some("WS_EX_NOACTIVATE · 0% email covered"),
                        false,
                        |ui| {
                            inline_action = lantern::draw_action_pill_in_ui(
                                ui,
                                &palette,
                                &preview.pill_state,
                                "Right Ctrl",
                                self.settings.quiet_mode,
                                t,
                                if preview.pill_state.speaking_demo { 0.68 } else { 0.0 },
                            );
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(&preview.feedback)
                                    .size(12.0)
                                    .color(palette.accent),
                            );
                        },
                    );

                    ui.add_space(10.0);

                    // Single-Key Capture & Gestures Card (live native widgets)
                    ui::widgets::frame_titled(
                        ui,
                        &palette,
                        "Home Options · Capture",
                        Some("Clean & Paste key retired"),
                        false,
                        |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Dictate & Quick Actions key")
                                        .size(13.0)
                                        .strong()
                                        .color(palette.fg),
                                );
                                ui.add_space(8.0);
                                let _ = ui::widgets::shortcut_well(
                                    ui,
                                    &palette,
                                    "Right Ctrl",
                                    ui::widgets::KeycapStyle::STANDARD,
                                    Some(150.0),
                                );
                            });
                            ui.add_space(6.0);
                            ui::settings::single_key_gestures_and_pill_preview_for_hotkey(
                                ui,
                                &palette,
                                "Right Ctrl",
                                false,
                            );
                            ui.add_space(6.0);
                            let mut dest = self.settings.destination;
                            let sel_lbl = dest.label();
                            let opts = [
                                (crate::storage::Destination::LastApp, crate::storage::Destination::LastApp.label()),
                                (crate::storage::Destination::Workspace, crate::storage::Destination::Workspace.label()),
                            ];
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("After dictation").size(12.5).color(palette.fg));
                                ui.add_space(8.0);
                                if ui::widgets::styled_combo(
                                    ui,
                                    "preview_dest_combo",
                                    &mut dest,
                                    sel_lbl,
                                    240.0,
                                    &opts,
                                ) {
                                    self.settings.destination = dest;
                                }
                            });
                        },
                    );
                });
            });

        if theme_changed {
            crate::theme::apply(ctx, &self.settings.effective_theme().palette(), 1.0);
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if let Some(preview) = self.lantern_preview.as_mut() {
                preview.visible = false;
                preview.feedback = "Esc dismissed floating Action Pill.".into();
            }
        }

        let mut viewport_action = lantern::ActionPillAction::None;
        let show_floating = !is_screenshot
            && self.lantern_preview.as_ref().is_some_and(|p| p.visible);
        if show_floating {
            let title = self.lantern.window_title();
            let cur_theme = self.settings.effective_theme();
            let cur_palette = cur_theme.palette();
            let quiet_mode = self.settings.quiet_mode;
            let state_clone = self.lantern_preview.as_ref().unwrap().pill_state.clone();
            self.lantern.set_demo_mode(true);
            self.lantern
                .set_high_contrast(self.settings.is_high_contrast());
            self.lantern
                .set_theme_palette(cur_theme.is_textured().then_some(cur_palette));
            viewport_action = ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("draftr-lantern"),
                egui::ViewportBuilder::default()
                    .with_title(&title)
                    .with_inner_size(egui::vec2(lantern::ACTION_PILL_WIDTH, lantern::ACTION_PILL_HEIGHT))
                    .with_decorations(false)
                    .with_transparent(true)
                    .with_always_on_top()
                    .with_resizable(false)
                    .with_taskbar(false)
                    .with_active(false)
                    .with_visible(false),
                |ctx, class| {
                    if class == egui::ViewportClass::Embedded {
                        return lantern::ActionPillAction::None;
                    }
                    let _ak_focus_guard = ui::AccessKitFocusGuard::new(ctx);
                    let pointer_down = ctx.input(|i| i.pointer.primary_down());
                    if !self.lantern.show_without_focus(
                        &title,
                        self.hwnd,
                        ctx.pixels_per_point(),
                        false,
                        true,
                        t,
                        animated,
                        pointer_down,
                    ) {
                        return lantern::ActionPillAction::None;
                    }
                    ctx.request_repaint_after(self.lantern.repaint_delay(false));
                    lantern::draw_action_pill_viewport(
                        ctx,
                        &cur_palette,
                        &state_clone,
                        "Right Ctrl",
                        quiet_mode,
                        t,
                        if state_clone.speaking_demo { 0.68 } else { 0.0 },
                    )
                },
            );
            ctx.request_repaint_after(self.lantern.repaint_delay(false));
        } else {
            self.lantern.clear();
        }

        let effective_action = if inline_action != lantern::ActionPillAction::None {
            inline_action
        } else {
            viewport_action
        };
        if effective_action != lantern::ActionPillAction::None {
            if let Some(preview) = self.lantern_preview.as_mut() {
                match effective_action {
                    lantern::ActionPillAction::None => {}
                    lantern::ActionPillAction::StartVoice => {
                        preview.pill_state.speaking_demo = !preview.pill_state.speaking_demo;
                        preview.feedback = if preview.pill_state.speaking_demo {
                            "0 ms: Voice Command active (5-bar formant meter · Brave keeps focus).".into()
                        } else {
                            "Voice Command finished — ready.".into()
                        };
                    }
                    lantern::ActionPillAction::Preset { label, review_only: true, .. } => {
                        preview.pill_state.open_reply_review(
                            "Thanks Jessica! Friday is tight — let's aim for next Tuesday at 7pm.".into(),
                            None,
                        );
                        preview.feedback = format!("0 ms: {label} opened inline Safe Reply Review.");
                    }
                    lantern::ActionPillAction::Preset { label, .. } => {
                        preview.feedback = format!("0 ms (MA_NOACTIVATE): Simulated {label} on highlighted text.");
                    }
                    lantern::ActionPillAction::AskScreen => {
                        preview.feedback = "0 ms: Simulated Ask Screen launch (clipboard untouched).".into();
                    }
                    lantern::ActionPillAction::FlipPage(pg) => {
                        preview.pill_state.page = pg;
                        preview.feedback = format!("Flipped to Page {} inside steady 384×114 bounds.", pg + 1);
                    }
                    lantern::ActionPillAction::OpenPage(pg) => {
                        preview.feedback = format!("0 ms: Would open Draftr -> {pg:?}.");
                    }
                    lantern::ActionPillAction::OpenSnippetLauncher => {
                        preview.feedback = "0 ms: Would open floating Quick Snippet Launcher.".into();
                    }
                    lantern::ActionPillAction::SendToLab => {
                        preview.feedback = "0 ms: Would open Prompt Lab.".into();
                    }
                    lantern::ActionPillAction::ToggleQuiet => {
                        self.settings.quiet_mode = !self.settings.quiet_mode;
                        preview.feedback = if self.settings.quiet_mode {
                            "Toggled Quiet Mode ON in place (zero focus steal).".into()
                        } else {
                            "Toggled Quiet Mode OFF in place.".into()
                        };
                    }
                    lantern::ActionPillAction::CopyReplyDraft => {
                        preview.pill_state.reply_draft = None;
                        preview.feedback = "Simulated Copy Draft (system clipboard untouched in preview).".into();
                    }
                    lantern::ActionPillAction::InsertReplyDraft => {
                        preview.pill_state.reply_draft = None;
                        preview.feedback = "Simulated Insert at Cursor in Brave.".into();
                    }
                    lantern::ActionPillAction::CloseReplyReview => {
                        preview.pill_state.reply_draft = None;
                        preview.feedback = "Closed Safe Reply Review.".into();
                    }
                    lantern::ActionPillAction::Dismiss => {
                        preview.visible = false;
                        preview.feedback = "Dismissed floating Action Pill.".into();
                    }
                }
            }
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
