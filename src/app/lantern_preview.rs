use super::{egui, lantern, ui, DraftrApp};

pub(super) struct LanternPreview {
    visible: bool,
}
impl Default for LanternPreview {
    fn default() -> Self {
        Self { visible: true }
    }
}
impl DraftrApp {
    pub(super) fn render_lantern_preview(&mut self, ctx: &egui::Context) {
        let preview = self.lantern_preview.as_mut().expect("Lantern preview mode");
        let palette = self.settings.theme.palette();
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
                .set_high_contrast(self.settings.theme == crate::theme::ThemeId::HighContrast);
            self.lantern
                .set_theme_palette(self.settings.theme.is_textured().then_some(palette));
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
