use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CompactRecoveryAction {
    #[default]
    None,
    Copy(u64),
    Dismiss(u64),
    Next,
    ClearNotices,
    RestorePrevious,
    KeepCurrent,
    Hide,
}

/// Drawing this card never modifies the clipboard or retained storage.
pub struct CompactRecoveryCard<'a> {
    pub generation: u64,
    pub items: &'a [RecoveryItem],
    pub selected: usize,
    pub pending: bool,
    pub copied: bool,
    pub feedback: &'a str,
}

impl State {
    pub fn size_compact_recovery(&mut self, work: Vec2, card: &CompactRecoveryCard<'_>) -> Vec2 {
        let height: f32 = if card.pending { if card.feedback.is_empty() { 146.0 } else { 190.0 } } else if card.items.len() > 1 { 186.0 } else { 150.0 };
        self.height = height.min((work.y - MARGIN * 2.0).max(1.0));
        vec2(WIDTH.min((work.x - MARGIN * 2.0).max(1.0)), self.height)
    }

    pub fn draw_compact_recovery(&self, ctx: &egui::Context, card: &CompactRecoveryCard<'_>) -> CompactRecoveryAction {
        use CompactRecoveryAction::*;
        let mut action = None;
        let pal = LanternPalette::resolve(self.theme_palette, self.high_contrast);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let rect = ui.max_rect().shrink(1.0);
            let painter = ui.painter().clone();
            draw_card_surface(&painter, rect, std::option::Option::None, &pal);
            let left = rect.left() + 16.0;
            let right = rect.right() - 16.0;
            let width = right - left;
            let item = card.items.get(card.selected);
            let title = if card.pending {
                "Clipboard recovery needed".to_owned()
            } else if card.items.len() > 1 {
                format!("{} undelivered dictations", card.items.len())
            } else {
                "Paste not confirmed".to_owned()
            };
            let button = |ui: &mut egui::Ui, bounds: Rect, label: &str, primary: bool, quiet: bool, event: CompactRecoveryAction| {
                let fg = if primary { pal.accent_fg } else { pal.text };
                let bg = if primary { pal.accent } else if quiet { pal.bg } else { pal.chip_bg };
                let stroke = if quiet { Stroke::NONE } else { Stroke::new(1.0_f32, if primary { pal.accent } else { pal.border }) };
                let scope = card.items.iter().map(|i| i.id).collect::<Vec<_>>();
                let id = egui::Id::new((card.generation, &scope, card.selected, card.pending, event));
                let response = ui.push_id(id, |ui| ui.put(bounds,
                    egui::Button::new(egui::RichText::new(label).size(13.5).color(fg))
                        .fill(bg).stroke(stroke).corner_radius(7))).inner
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.hovered() || response.has_focus() {
                    painter.rect_stroke(bounds, 7, Stroke::new(1.5_f32, fg), StrokeKind::Inside);
                }
                clicked_cancel_for_recording(ctx, ui, &response, id.value())
                    || (response.clicked() && !ui.input(|i| i.pointer.any_released()))
            };
            if width < 298.0 || rect.height() < 120.0 { return; }
            painter.text(pos2(left, rect.top()+23.0), Align2::LEFT_CENTER, title,
                FontId::proportional(15.0), pal.text);
            let close = Rect::from_min_size(pos2(right-32.0, rect.top()+7.0), vec2(32.0, 32.0));
            let id = egui::Id::new((card.generation, "compact-hide"));
            let resp = ui.interact(close, id, egui::Sense::click()).on_hover_text("Hide; keep all text");
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Hide; keep all text"));
            let c = close.center();
            for sign in [-1.0, 1.0] {
                painter.line_segment([c+vec2(-5.0, -5.0*sign), c+vec2(5.0, 5.0*sign)], Stroke::new(1.6_f32, pal.muted));
            }
            if resp.hovered() || resp.has_focus() {
                painter.rect_stroke(close, 7, Stroke::new(1.5_f32, pal.text), StrokeKind::Inside);
            }
            if clicked_cancel_for_recording(ctx, ui, &resp, id.value()) ||
                (resp.clicked() && !ui.input(|i| i.pointer.any_released())) { action = Hide; }

            if card.pending {
                let message = if card.feedback.is_empty() {
                    "Keep current discards the saved previous clipboard."
                } else { card.feedback };
                let bounds = Rect::from_min_max(pos2(left,rect.top()+42.0),pos2(right,rect.bottom()-55.0));
                ui.put(bounds, egui::Label::new(egui::RichText::new(message).size(13.5).color(pal.muted)).wrap());
                let y = rect.bottom()-49.0;
                let half = (width-8.0)/2.0;
                if button(ui, Rect::from_min_size(pos2(left,y), vec2(half,34.0)), "Restore previous", true,false,RestorePrevious) { action=RestorePrevious; }
                if button(ui, Rect::from_min_size(pos2(left+half+8.0,y), vec2(half,34.0)), "Keep current", false,false,KeepCurrent) { action=KeepCurrent; }
                return;
            }
            let Some(item) = item else { return; };
            let bottom = if card.items.len()>1 { rect.bottom()-39.0 } else { rect.bottom()-3.0 };
            let body=Rect::from_min_max(pos2(left,rect.top()+42.0),pos2(right,bottom-52.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                ui.set_clip_rect(body);
                ui.spacing_mut().scroll.bar_width=4.0;
                egui::ScrollArea::vertical().id_salt(("compact-recovery",card.generation,item.id))
                    .max_height(body.height()).auto_shrink([false,false]).show(ui, |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(&item.text).font(transcript_font()).color(pal.text)).wrap().selectable(false));
                    });
            });
            let y=bottom-43.0;
            let copy=if card.copied { "Copied" } else { "Copy text" };
            if button(ui,Rect::from_min_size(pos2(left,y),vec2(136.0,34.0)),copy,true,false,Copy(item.id)) { action=Copy(item.id); }
            if button(ui,Rect::from_min_size(pos2(left+144.0,y),vec2(108.0,34.0)),"Dismiss",false,true,Dismiss(item.id)) { action=Dismiss(item.id); }
            if !card.feedback.is_empty() {
                let feedback_rect=Rect::from_min_max(pos2(left,body.top()),pos2(right,body.bottom()));
                painter.rect_filled(feedback_rect,0.0,pal.bg);
                ui.put(feedback_rect,egui::Label::new(egui::RichText::new(card.feedback).size(13.5).color(pal.text)).wrap());
            }
            if card.items.len()>1 {
                let y=rect.bottom()-35.0;
                painter.hline(left..=right, y-2.0, Stroke::new(1.0_f32,pal.border));
                let remaining=format!("View other {} ({}/{})",card.items.len()-1,card.selected+1,card.items.len());
                if button(ui,Rect::from_min_size(pos2(left,y),vec2(200.0,29.0)),&remaining,false,true,Next) { action=Next; }
                if button(ui,Rect::from_min_size(pos2(right-86.0,y),vec2(86.0,29.0)),"Clear all",false,true,ClearNotices) { action=ClearNotices; }
            }
        });
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn render(ctx: &egui::Context, state: &mut State, card: &CompactRecoveryCard<'_>, events: Vec<egui::Event>) -> (CompactRecoveryAction, Vec<(String, Rect)>) {
        let size = state.size_compact_recovery(vec2(480.0,760.0),card);
        let screen = Rect::from_min_size(Pos2::ZERO,size);
        let mut action = CompactRecoveryAction::None;
        let output = ctx.run(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() },
            |ctx| action=state.draw_compact_recovery(ctx,card));
        let labels=output.shapes.iter().filter_map(|shape| {
            if let egui::epaint::Shape::Text(t) = &shape.shape {
                let r=Rect::from_min_size(t.pos,t.galley.size());
                if shape.clip_rect.contains(r.center()) && screen.contains(r.center()) {
                    return Some((t.galley.text().to_owned(),r));
                }
            }
            None
        }).collect();
        (action,labels)
    }
    fn context() -> egui::Context {
        let ctx=egui::Context::default();
        let mut fonts=egui::FontDefinitions::default();
        let f=fonts.families[&FontFamily::Proportional].clone();
        fonts.families.insert(FontFamily::Name("lantern-transcript".into()),f);
        ctx.set_fonts(fonts);
        ctx
    }
    fn click(ctx: &egui::Context, state: &mut State, card: &CompactRecoveryCard<'_>, label: &str) -> CompactRecoveryAction {
        let (_,labels)=render(ctx,state,card,vec![]);
        let pos=labels.iter().find(|(s,_)|s==label).unwrap_or_else(||panic!("Missing {label}: {labels:?}")).1.center();
        render(ctx,state,card,vec![egui::Event::PointerMoved(pos)]);
        let event=|pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        render(ctx,state,card,vec![event(true)]);
        render(ctx,state,card,vec![event(false)]).0
    }
    #[test]
    fn compact_recovery_actions_and_privacy_across_themes() {
        let items=[10,20,30].map(|id|RecoveryItem{id,label:"Missed".into(),text:format!("Sample private {id}")});
        let mut card=CompactRecoveryCard{generation:1,items:&items,selected:0,pending:false,copied:false,feedback:""};
        for theme in crate::theme::ThemeId::ALL {
            let ctx=context();
            let mut state=State::default();
            state.set_high_contrast(theme==crate::theme::ThemeId::HighContrast);
            state.set_theme_palette(theme.is_textured().then(||theme.palette()));
            let (_,labels)=render(&ctx,&mut state,&card,vec![]);
            let has=|s:&str|labels.iter().any(|(v,_)|v.contains(s));
            assert!(has("Sample private 10") && has("Clear all") && !has("Sample private 20") && !has("Sample private 30"), "{theme:?}: {labels:?}");
            assert_eq!(click(&ctx,&mut state,&card,"Copy text"),CompactRecoveryAction::Copy(10));
            assert_eq!(click(&ctx,&mut state,&card,"Dismiss"),CompactRecoveryAction::Dismiss(10));
            assert_eq!(click(&ctx,&mut state,&card,"Clear all"),CompactRecoveryAction::ClearNotices);
            card.pending=true;
            let (_,labels)=render(&ctx,&mut state,&card,vec![]);
            assert!(!labels.iter().any(|(v,_)|v.contains("Sample private") || v=="Clear all"));
            assert_eq!(click(&ctx,&mut state,&card,"Restore previous"),CompactRecoveryAction::RestorePrevious);
            assert_eq!(click(&ctx,&mut state,&card,"Keep current"),CompactRecoveryAction::KeepCurrent);
            card.pending=false;
        }
    }
}
