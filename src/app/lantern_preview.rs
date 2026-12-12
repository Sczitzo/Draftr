use super::{egui, lantern, ui, DraftrApp};

pub(super) struct LanternPreview {
    chase: bool,
    visible: bool,
}
impl Default for LanternPreview {
    fn default() -> Self {
        Self {
            chase: true,
            visible: true,
        }
    }
}
impl DraftrApp {
    pub(super) fn render_lantern_preview(&mut self, ctx: &egui::Context) {
        let preview = self.lantern_preview.as_mut().expect("Lantern preview mode");
        let palette = self.settings.theme.palette();
        let original_mode = preview.chase;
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
                    ui.selectable_value(&mut preview.chase, false, "Classic");
                    ui.selectable_value(&mut preview.chase, true, "Chase");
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
                ui.label("Move toward it slowly and it slips away. Move at a normal pace to catch it.");
                ui.label("Grab the grip to move it, or open the gear for settings.");
                if self.lantern.card_settings_open() {
                    ui.horizontal(|ui| {
                        settings_toggle = ui.button("Close Lantern settings").clicked();
                        if let Some(motion) = self.lantern.card_motion_enabled() {
                            ui.checkbox(motion, "Dodge slow pointers");
                        }
                    });
                } else if preview.chase && preview.visible {
                    settings_toggle = ui.button("Open Lantern settings").clicked();
                }
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Sample dictation").strong());
                ui.label(lantern::SAMPLE_TEXT);
            });

        if preview.chase != original_mode {
            self.lantern.clear();
            preview.visible = true;
        }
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
                .set_high_contrast(self.settings.theme == crate::theme::ThemeId::HighContrast);
            self.lantern
                .set_theme_palette(self.settings.theme.is_textured().then_some(palette));
            let t = ctx.input(|i| i.time);
            let animated = lantern::animations_enabled();
            self.lantern.update(&card, t, 0.09, animated);
            if preview.chase {
                self.lantern.use_regular_recording_design(&card, self.settings.live_preview);
            }
            if settings_toggle {
                self.lantern.toggle_card_settings();
            }
            if self
                .lantern
                .show_recording_viewport(ctx, &card, self.hwnd, t, animated)
                == lantern::Action::Cancel
            {
                preview.visible = false;
                self.lantern.clear();
                ctx.request_repaint();
            }
        } else {
            self.lantern.clear();
        }
        self.screenshot_step(ctx);
    }
}
