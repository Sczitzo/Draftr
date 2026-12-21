//! Local opt-in catalog. A selection is not a write. All changes go through the app.
use super::{widgets, DictionaryTab, DictionaryUiState, UiAction, UiView};
use crate::{
    dictionary::{DictSource, DictionaryEntry, DictionaryStore},
    snippets::{self, Snippet, SnippetFormat},
    theme::Palette,
};
use eframe::egui::*;
use std::{collections::BTreeSet, sync::OnceLock};

#[derive(Default, serde::Deserialize, Debug)]
#[serde(default)]
struct Item {
    id: String,
    name: String,
    group: String,
    cue: String,
    text: String,
    alone: bool,
    words: Vec<String>,
}
fn catalog() -> &'static [Item] {
    static ALL: OnceLock<Vec<Item>> = OnceLock::new();
    ALL.get_or_init(|| {
        serde_json::from_str(include_str!("presets.json")).expect("bundled preset catalog")
    })
}
fn item(id: &str) -> Option<&'static Item> {
    catalog().iter().find(|c| c.id == id)
}
fn normalized(t: &str) -> String {
    t.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn installed<'a>(s: &'a [Snippet], id: &str) -> Option<&'a Snippet> {
    s.iter().find(|x| x.preset_id == id)
}
fn exists(d: &DictionaryStore, t: &str) -> bool {
    let key = normalized(t);
    d.entries.iter().any(|e| {
        normalized(&e.right) == key || (!e.wrong.is_empty() && normalized(&e.wrong) == key)
    })
}
fn removable(e: &DictionaryEntry, id: &str) -> bool {
    !id.is_empty()
        && e.preset_pack == id
        && !e.starred
        && e.wrong.is_empty()
        && !e.case_sensitive
        && item(id).is_some_and(|i| i.words.contains(&e.right))
}
fn same_rule(a: &DictionaryEntry, b: &DictionaryEntry) -> bool {
    a.id == b.id
        && a.right == b.right
        && a.wrong == b.wrong
        && a.created_unix == b.created_unix
        && a.case_sensitive == b.case_sensitive
        && a.preset_pack == b.preset_pack
        && a.starred == b.starred
}
fn same_snippet(a: &Snippet, b: &Snippet) -> bool {
    a.trigger == b.trigger
        && a.expansion == b.expansion
        && a.enabled == b.enabled
        && a.category == b.category
        && a.format == b.format
        && a.preset_id == b.preset_id
        && a.created_unix == b.created_unix
        && a.standalone_only == b.standalone_only
}
#[derive(Clone, Debug)]
pub enum Change {
    Save {
        value: Snippet,
        expected: Option<Snippet>,
    },
    Words {
        pack: String,
        terms: Vec<String>,
    },
    Remove(Vec<DictionaryEntry>),
    UndoWords,
    UndoSnippet,
}
#[derive(Clone, Debug)]
enum WordUndo {
    Added(Vec<DictionaryEntry>),
    Removed(Vec<DictionaryEntry>),
}
#[derive(Clone, Debug, Default)]
pub struct State {
    popup: Option<Picker>,
    words: Option<WordUndo>,
    snippet: Option<(Snippet, Option<Snippet>)>,
    notice: Option<String>,
    scroll: bool,
}
impl State {
    pub fn preview(&mut self, dict: bool, query: &str) {
        self.popup = Some(Picker {
            dict,
            q: query.into(),
            focus: true,
            ..Default::default()
        });
    }
    pub fn is_open(&self) -> bool {
        self.popup.is_some()
    }
    pub fn invalidate_words(&mut self) {
        self.words = None;
    }
    pub fn invalidate_snippet(&mut self) {
        self.snippet = None;
    }
    pub fn error(&mut self, msg: String) {
        if let Some(d) = &mut self.popup {
            d.error = msg
        } else {
            self.notice = Some(msg)
        }
    }
    fn success(&mut self) {
        self.popup = None;
        self.notice = None;
        self.scroll = true;
    }
    pub fn change_words(&mut self, d: &mut DictionaryStore, change: Change) -> Result<(), String> {
        // Stage first, even for the in-memory preview. Reject stale removals as a unit.
        let mut next = d.clone();
        let stale = "The dictionary changed. Review it again.";
        let undo = match change {
            Change::Words { pack, terms } => {
                let mut added = vec![];
                for t in terms {
                    if exists(&next, &t) {
                        continue;
                    }
                    let id = next.add_entry("", &t, false, DictSource::Manual)?;
                    let entry = next.entries.iter_mut().find(|e| e.id == id).ok_or(stale)?;
                    if item(&pack).is_some_and(|i| i.words.contains(&entry.right)) {
                        entry.preset_pack = pack.clone();
                    }
                    added.push(entry.clone());
                }
                if added.is_empty() {
                    return Err("No new words to add.".into());
                }
                Some(WordUndo::Added(added))
            }
            Change::Remove(rows) => {
                if rows.is_empty() {
                    return Err(stale.into());
                }
                let mut removed = vec![];
                for r in rows {
                    let pos = next
                        .entries
                        .iter()
                        .position(|e| same_rule(e, &r) && removable(e, &r.preset_pack))
                        .ok_or(stale)?;
                    removed.push(next.entries.remove(pos));
                }
                Some(WordUndo::Removed(removed))
            }
            Change::UndoWords => {
                match self.words.as_ref().ok_or(stale)? {
                    WordUndo::Added(rows) => {
                        for r in rows {
                            let pos = next
                                .entries
                                .iter()
                                .position(|e| same_rule(e, r))
                                .ok_or(stale)?;
                            next.entries.remove(pos);
                        }
                    }
                    WordUndo::Removed(rows) => {
                        for r in rows {
                            if exists(&next, &r.right) || next.entries.iter().any(|e| e.id == r.id)
                            {
                                return Err(stale.into());
                            }
                            next.add_entry("", &r.right, false, DictSource::Manual)?;
                            *next.entries.last_mut().ok_or(stale)? = r.clone();
                        }
                    }
                }
                None
            }
            _ => return Err(stale.into()),
        };
        *d = next;
        self.words = undo;
        self.success();
        Ok(())
    }
    pub fn change_snippet(
        &mut self,
        s: &mut Vec<Snippet>,
        dict: &DictionaryStore,
        change: Change,
    ) -> Result<(), String> {
        let stale = "The saved snippet changed. Reopen Presets.";
        match change {
            Change::Save { value, expected } => {
                validate(&value, s, dict)?;
                let current = installed(s, &value.preset_id);
                match (current, expected.as_ref()) {
                    (Some(now), Some(old)) if same_snippet(now, old) => {}
                    (None, None) => {}
                    _ => return Err(stale.into()),
                }
                let i = if let Some(i) = s.iter().position(|x| x.preset_id == value.preset_id) {
                    i
                } else {
                    snippets::add_snippet(
                        s,
                        &value.trigger,
                        &value.expansion,
                        &value.category,
                        SnippetFormat::Plain,
                    )?;
                    s.len() - 1
                };
                let mut new = value;
                new.trigger = snippets::validate_snippet(&new.trigger, &new.expansion)?.trigger;
                new.created_unix = s[i].created_unix;
                new.use_count = s[i].use_count;
                s[i] = new.clone();
                self.snippet = Some((new, expected));
            }
            Change::UndoSnippet => {
                let (added, old) = self.snippet.as_ref().ok_or(stale)?;
                let i = s.iter().position(|x| same_snippet(x, added)).ok_or(stale)?;
                if let Some(old) = old {
                    let uses = s[i].use_count;
                    s[i] = old.clone();
                    s[i].use_count = uses;
                } else {
                    s.remove(i);
                }
                self.snippet = None
            }
            _ => return Err(stale.into()),
        }
        self.success();
        Ok(())
    }
}
fn validate(v: &Snippet, s: &[Snippet], d: &DictionaryStore) -> Result<(), String> {
    snippets::validate_snippet(&v.trigger, &v.expansion)?;
    let def = item(&v.preset_id)
        .filter(|i| !i.cue.is_empty())
        .ok_or("Unknown preset.")?;
    if v.trigger.split_whitespace().count() < 2 || v.trigger.chars().any(char::is_control) {
        return Err("Choose a distinctive phrase with at least two words.".into());
    }
    if v.expansion.contains("{{") {
        return Err("Use plain text here. Dynamic fields belong in the full editor.".into());
    }
    if def.text.is_empty() {
        let t = v.expansion.trim();
        if t.to_ascii_lowercase().contains("example.com") {
            return Err("Replace example details with your own.".into());
        }
        if def.id == "S01"
            && (!t.split_once('@').is_some_and(|(a, b)| {
                !a.is_empty()
                    && b.contains('.')
                    && !b.starts_with('.')
                    && !b.ends_with('.')
                    && !b.contains('@')
            }) || t.contains(char::is_whitespace))
        {
            return Err("Enter your email address.".into());
        }
        if matches!(def.id.as_str(), "S03" | "S18")
            && !t.split_whitespace().any(|w| {
                w.strip_prefix("https://").is_some_and(|u| {
                    let host = u.split('/').next().unwrap_or_default();
                    host.contains('.')
                        && !host.starts_with('.')
                        && !host.ends_with('.')
                        && !host.contains('@')
                })
            })
        {
            return Err("Include your full https link.".into());
        }
    }
    if exists(d, &v.trigger)
        || !crate::dictionary::apply_replacements(&v.trigger, &d.entries)
            .1
            .is_empty()
    {
        return Err("A dictionary entry uses or changes this phrase. Choose another.".into());
    }
    for x in s.iter().filter(|x| x.preset_id != v.preset_id) {
        let overlaps = |a: &Snippet, b: &Snippet| {
            !a.standalone_only
                && snippets::expand_with_stats(&b.trigger, std::slice::from_ref(a), None).matched
        };
        if snippets::triggers_equal(&x.trigger, &v.trigger) || overlaps(v, x) || overlaps(x, v) {
            return Err(format!(
                "Already used by \"{}\". Choose a different phrase.",
                x.trigger
            ));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
enum Choice {
    Snippet(String),
    Pack(String),
    Word(String),
    Paste,
}
impl Choice {
    fn title(&self) -> &str {
        match self {
            Self::Snippet(s) | Self::Pack(s) => &item(s).unwrap().name,
            Self::Word(t) => t,
            Self::Paste => "Paste a list",
        }
    }
    fn section(&self) -> &str {
        match self {
            Self::Snippet(s) => &item(s).unwrap().group,
            Self::Pack(_) => "Collections",
            Self::Word(_) => "Words",
            Self::Paste => "Personal",
        }
    }
}
fn results(dict: bool, q: &str) -> Vec<Choice> {
    let q = normalized(q);
    let hits = |s: &str| q.split_whitespace().all(|k| s.to_lowercase().contains(k));
    let mut list = vec![];
    if dict {
        if !q.is_empty() {
            for it in catalog() {
                for w in &it.words {
                    if hits(w) {
                        list.push(Choice::Word(w.clone()));
                    }
                }
            }
            list.sort_by_key(|w| normalized(w.title()) != q);
        }
        for it in catalog().iter().filter(|i| !i.words.is_empty()) {
            if hits(&it.name) || it.words.iter().any(|w| hits(w)) {
                list.push(Choice::Pack(it.id.clone()))
            }
        }
        if !q.is_empty() && hits("paste a list") {
            list.push(Choice::Paste)
        }
    } else {
        for group in ["Replies", "Personal", "AI prompts"] {
            for it in catalog().iter().filter(|i| i.group == group) {
                if hits(&format!("{} {} {} {}", group, it.name, it.cue, it.text)) {
                    list.push(Choice::Snippet(it.id.clone()))
                }
            }
        }
    }
    list
}
fn draft(it: &Item) -> Snippet {
    Snippet {
        trigger: it.cue.clone(),
        expansion: it.text.clone(),
        category: it.group.clone(),
        standalone_only: it.alone,
        preset_id: it.id.clone(),
        ..Default::default()
    }
}
#[derive(Clone, Debug)]
enum Editor {
    Snippet(Snippet, Option<Snippet>),
    Pack(String, BTreeSet<String>),
    Paste(String),
    Word(String),
    Remove(Vec<DictionaryEntry>),
}
#[derive(Clone, Debug, Default)]
struct Picker {
    dict: bool,
    q: String,
    idx: usize,
    focus: bool,
    editor: Option<Editor>,
    error: String,
    discard: bool,
}
fn info(ui: &mut Ui, p: &Palette, s: &str) {
    ui.label(RichText::new(s).size(13.).color(p.muted));
}
fn label(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(14.).strong());
}
fn field(ui: &mut Ui, label: &str, s: &mut String, multi: bool) {
    let name = ui.label(RichText::new(label).strong());
    let edit = if multi {
        TextEdit::multiline(s).desired_rows(4)
    } else {
        TextEdit::singleline(s)
    };
    ui.add(
        edit.desired_width(f32::INFINITY)
            .margin(Margin::symmetric(8, 6)),
    )
    .labelled_by(name.id);
}
fn short(s: &str) -> String {
    if s.chars().count() > 23 {
        "Add word".into()
    } else {
        format!("Add {s}")
    }
}
fn count(n: usize) -> String {
    format!("{n} word{}", if n == 1 { "" } else { "s" })
}
fn allowed_words<'a>(v: &UiView<'_>, words: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    words
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|t| {
            !t.is_empty()
                && seen.insert(normalized(t))
                && !exists(v.dictionary, t)
                && !v
                    .settings
                    .snippets
                    .iter()
                    .any(|s| snippets::triggers_equal(&s.trigger, t))
        })
        .collect()
}
impl Picker {
    fn back(&mut self) -> bool {
        self.error.clear();
        if self.editor.is_none() {
            return true;
        }
        if matches!(
            self.editor,
            Some(Editor::Snippet(..) | Editor::Word(_) | Editor::Paste(_))
        ) && !self.discard
        {
            self.discard = true;
            return false;
        }
        self.editor = None;
        self.focus = true;
        self.discard = false;
        false
    }
    fn browse(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        v: &UiView<'_>,
        height: f32,
        actions: &mut Vec<UiAction>,
    ) {
        let id = Id::new("preset-search");
        // Modal areas have an initial sizing pass that cannot own keyboard focus.
        if ui.is_enabled()
            && (self.focus || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)))
        {
            ui.memory_mut(|m| m.request_focus(id));
            self.focus = false;
        }
        let focused = ui.memory(|m| m.has_focus(id) || m.focused().is_none());
        let press = |key| focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let delta = if press(Key::ArrowDown) {
            1
        } else if press(Key::ArrowUp) {
            -1
        } else {
            0
        };
        let mut changed = false;
        ui.horizontal(|ui| {
            let trailing = if self.dict { 110. } else { 68. };
            let w = ui.available_width() - trailing;
            let r = ui.add(
                TextEdit::singleline(&mut self.q)
                    .id(id)
                    .hint_text("Search presets")
                    .desired_width(w.max(80.))
                    .margin(Margin::symmetric(9, 8)),
            );
            if ui.is_enabled() && ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
            if r.has_focus() {
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(
                        id,
                        EventFilter {
                            vertical_arrows: true,
                            horizontal_arrows: true,
                            ..Default::default()
                        },
                    )
                });
            }
            r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Search presets"));
            changed = r.changed();
            if self.dict {
                if widgets::secondary_btn(ui, p, "Paste a list", true).clicked() {
                    self.editor = Some(Editor::Paste(String::new()));
                }
            } else if self.q.is_empty() {
                ui.label(RichText::new("Ctrl+F").color(p.muted))
                    .on_hover_text("Search presets");
            } else if ui.button("Clear").clicked() {
                self.q.clear();
                changed = true;
                self.focus = true;
            }
        });
        let list = results(self.dict, &self.q);
        if changed {
            self.idx = 0;
            self.error.clear()
        }
        if list.is_empty() {
            info(ui, p, "No matching presets.");
            if widgets::secondary_btn(ui, p, "Clear search", true).clicked() {
                self.q.clear();
                self.focus = true
            }
            return;
        }
        if delta != 0 {
            self.idx = (self.idx as isize + delta).rem_euclid(list.len() as isize) as usize;
            self.focus = true;
            ui.ctx().request_repaint();
        }
        self.idx = self.idx.min(list.len() - 1);
        let mut group = "";
        let list_h = (height * 0.5).max(110.);
        ScrollArea::vertical()
            .id_salt(("presets", self.dict))
            .max_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                for (n, row) in list.iter().enumerate() {
                    if group != row.section() {
                        group = row.section();
                        ui.add_space(3.);
                        label(ui, group)
                    }
                    let (status, added) = match row {
                        Choice::Snippet(k) if installed(&v.settings.snippets, k).is_some() => {
                            ("Added".into(), true)
                        }
                        Choice::Snippet(k) if item(k).unwrap().text.is_empty() => {
                            ("Set up".into(), false)
                        }
                        Choice::Pack(k) => (
                            format!("Review {}", count(item(k).unwrap().words.len())),
                            false,
                        ),
                        Choice::Word(w) if exists(v.dictionary, w) => ("Added".into(), true),
                        _ => (String::new(), false),
                    };
                    let sel = n == self.idx;
                    let (rect, r) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
                    r.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::SelectableLabel,
                            true,
                            sel,
                            format!("{} {}", row.title(), status),
                        )
                    });
                    let paint = ui.painter();
                    if sel || r.hovered() {
                        paint.rect_filled(rect, 6., if sel { p.accent_soft() } else { p.bg });
                    }
                    if sel {
                        paint.rect_filled(
                            Rect::from_min_size(rect.min, vec2(3., 32.)),
                            1.,
                            p.accent,
                        );
                    }
                    if r.has_focus() {
                        paint.rect_stroke(
                            rect,
                            5.,
                            Stroke::new(2_f32, p.accent),
                            StrokeKind::Inside,
                        );
                    }
                    paint.text(
                        rect.left_center() + vec2(12., 0.),
                        Align2::LEFT_CENTER,
                        row.title(),
                        FontId::proportional(14.),
                        p.fg,
                    );
                    let right = paint.text(
                        rect.right_center() - vec2(10., 0.),
                        Align2::RIGHT_CENTER,
                        status,
                        FontId::proportional(13.),
                        p.fg,
                    );
                    if added {
                        let c = right.left_center() - vec2(11., 0.);
                        paint.add(Shape::line(
                            vec![c + vec2(-4., 0.), c + vec2(-1., 3.), c + vec2(5., -4.)],
                            Stroke::new(1.7_f32, p.fg),
                        ));
                    }
                    if sel && (delta != 0 || changed) {
                        r.scroll_to_me(None)
                    }
                    if r.clicked() {
                        self.idx = n;
                        self.error.clear()
                    }
                }
            });
        widgets::hline_soft(ui, p);
        let current = &list[self.idx];
        let mut cmd = None;
        let mut edit = None;
        let mut open = None;
        let mut title = String::new();
        ScrollArea::vertical().id_salt(("preset-info",self.dict,self.idx)).max_height((height-list_h-85.).max(70.)).auto_shrink([false,false]).show(ui,|ui|{
            match current{
                Choice::Snippet(k)=>{
                    let def=item(k).unwrap();
                    let old=installed(&v.settings.snippets,k).cloned();
                    let val=old.clone().unwrap_or_else(||draft(def));
                    ui.horizontal_wrapped(|ui|{label(ui,"Say");ui.label(&val.trigger);});
                    if val.expansion.is_empty(){info(ui,p,"Set up your own details before adding this snippet.")}
                    else{label(ui,"Inserts");ui.label(&val.expansion);}
                    info(ui,p,if val.standalone_only{"Spoken on its own"}else{"Also works inside a sentence"});
                    let editor=Editor::Snippet(val.clone(),old.clone());
                    if old.is_some(){title="Edit snippet".into();open=Some(editor)}
                    else if val.expansion.is_empty(){title="Set up".into();open=Some(editor)}
                    else if let Err(e)=validate(&val,&v.settings.snippets,v.dictionary){ui.colored_label(p.rec,e);title="Edit phrase".into();open=Some(editor)}
                    else{title="Add snippet".into();edit=Some(editor);cmd=Some(Change::Save{value:val,expected:None})}
                }
                Choice::Word(t)=>{
                    label(ui,t);
                    if allowed_words(v,std::iter::once(t.as_str())).is_empty(){info(ui,p,"Already in use. You can edit the original in your saved list.");title="Added".into()}
                    else{info(ui,p,"Only this spelling will be added. Recognition depends on the speech model.");title=short(t);
                    edit=Some(Editor::Word(t.clone()));cmd=Some(Change::Words{pack:String::new(),terms:vec![t.clone()]})}
                }
                Choice::Pack(k)=>{
                    let def=item(k).unwrap();
                    label(ui,&def.name);ui.label(def.words.join(", "));
                    info(ui,p,"Review the list and choose which spellings to add.");
                    title="Review words".into();open=Some(Editor::Pack(k.clone(),Default::default()))
                }
                Choice::Paste=>{info(ui,p,"Paste your own names or terms, one per line. Duplicates are skipped.");title="Paste a list".into();open=Some(Editor::Paste(String::new()))}
            }
        });
        widgets::hline_soft(ui, p);
        ui.horizontal(|ui| {
            if ui.available_width() > 420. {
                info(ui, p, "Up / Down   Navigate      Esc   Close")
            } else if ui.available_width() > 330. {
                info(ui, p, "Up / Down     Esc   Close")
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = widgets::primary_btn(ui, p, &title, cmd.is_some() || open.is_some());
                #[cfg(test)]
                ui.ctx()
                    .data_mut(|m| m.insert_temp(Id::new("preset-primary"), button.rect));
                if button.clicked() {
                    if let Some(c) = cmd {
                        actions.push(UiAction::Preset(c))
                    } else {
                        self.editor = open
                    }
                }
                if edit.is_some() && widgets::secondary_btn(ui, p, "Edit", true).clicked() {
                    self.editor = edit
                }
            });
        });
    }
    fn editor(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        v: &UiView<'_>,
        height: f32,
        actions: &mut Vec<UiAction>,
    ) {
        let mut cmd = None;
        let mut title = String::from("Add snippet");
        let mut remove = None;
        let mut open = None;
        ScrollArea::vertical()
            .max_height((height - 65.).max(120.))
            .id_salt("preset-editor")
            .auto_shrink([false, false])
            .show(ui, |ui| match self.editor.as_mut().unwrap() {
                Editor::Snippet(val, old) => {
                    let def = item(&val.preset_id).unwrap();
                    label(ui, &def.name);
                    field(ui, "Say this phrase", &mut val.trigger, false);
                    let setup = match def.id.as_str() {
                        "S01" => "Your email address",
                        "S02" => "Your signature",
                        "S03" => "Booking link with https://",
                        "S18" => "Project link with https://",
                        _ => "Draftr will type",
                    };
                    field(ui, setup, &mut val.expansion, def.id != "S01");
                    ui.checkbox(
                        &mut val.standalone_only,
                        "Only expand when I say this phrase by itself.",
                    );
                    if old.is_some() {
                        title = "Save changes".into()
                    }
                    if !val.expansion.trim().is_empty() {
                        match validate(val, &v.settings.snippets, v.dictionary) {
                            Ok(()) => {
                                if old.as_ref() != Some(val) {
                                    cmd = Some(Change::Save {
                                        value: val.clone(),
                                        expected: old.clone(),
                                    })
                                }
                            }
                            Err(e) => {
                                ui.colored_label(p.rec, e);
                                if let Some(other) = v.settings.snippets.iter().find(|x| {
                                    x.preset_id != val.preset_id
                                        && snippets::triggers_equal(&x.trigger, &val.trigger)
                                }) {
                                    label(ui, "Existing text");
                                    ui.label(&other.expansion);
                                }
                            }
                        }
                    }
                }
                Editor::Pack(k, excluded) => {
                    let it = item(k).unwrap();
                    label(ui, &it.name);
                    info(
                        ui,
                        p,
                        "Existing words are skipped. Deselect any you don’t need.",
                    );
                    let fresh = allowed_words(v, it.words.iter().map(String::as_str));
                    for w in &it.words {
                        if !fresh.contains(w) {
                            info(ui, p, &format!("{w}   •   Already used"));
                            continue;
                        }
                        let mut on = !excluded.contains(w);
                        if ui.checkbox(&mut on, w).changed() {
                            if on {
                                excluded.remove(w);
                            } else {
                                excluded.insert(w.clone());
                            }
                        }
                    }
                    let terms: Vec<_> = fresh
                        .into_iter()
                        .filter(|w| !excluded.contains(w))
                        .collect();
                    title = format!("Add {}", count(terms.len()));
                    if !terms.is_empty() {
                        cmd = Some(Change::Words {
                            pack: k.clone(),
                            terms,
                        })
                    } else {
                        title = "No new words".into()
                    }
                    let owned: Vec<_> = v
                        .dictionary
                        .entries
                        .iter()
                        .filter(|e| removable(e, k))
                        .cloned()
                        .collect();
                    if !owned.is_empty()
                        && widgets::secondary_btn(
                            ui,
                            p,
                            &format!("Remove {} from this collection", count(owned.len())),
                            true,
                        )
                        .clicked()
                    {
                        remove = Some(owned)
                    }
                }
                Editor::Remove(rows) => {
                    label(ui, "Remove these words?");
                    ui.label(
                        rows.iter()
                            .map(|x| x.right.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                    info(
                        ui,
                        p,
                        "Your original, edited and starred entries will stay.",
                    );
                    title = format!("Remove {}", count(rows.len()));
                    cmd = Some(Change::Remove(rows.clone()));
                }
                Editor::Paste(s) => {
                    field(ui, "Paste one word or phrase per line", s, true);
                    let terms = allowed_words(v, s.lines());
                    let n = terms.len();
                    title = if n == 0 {
                        "Add words".into()
                    } else {
                        format!("Add {}", count(n))
                    };
                    info(
                        ui,
                        p,
                        &format!(
                            "{} new, {} skipped",
                            n,
                            s.lines().filter(|x| !x.trim().is_empty()).count() - n
                        ),
                    );
                    if s.contains(',') {
                        ui.colored_label(p.rec, "Use one entry per line, without commas.");
                    } else if n > 0 {
                        ui.label(terms.join(", "));
                        cmd = Some(Change::Words {
                            pack: String::new(),
                            terms,
                        })
                    }
                }
                Editor::Word(t) => {
                    field(ui, "Preferred spelling", t, false);
                    title = "Add word".into();
                    let terms = allowed_words(v, std::iter::once(t.as_str()));
                    if !terms.is_empty() && !t.contains(',') {
                        cmd = Some(Change::Words {
                            pack: String::new(),
                            terms,
                        })
                    } else {
                        info(ui, p, "Enter one new spelling.")
                    }
                }
            });
        if let Some(rows) = remove {
            open = Some(Editor::Remove(rows))
        }
        widgets::hline_soft(ui, p);
        if self.discard {
            ui.horizontal_wrapped(|ui| {
                label(ui, "Discard edits?");
                if widgets::secondary_btn(ui, p, "Keep editing", true).clicked() {
                    self.discard = false
                }
                if widgets::secondary_btn(ui, p, "Discard", true).clicked() {
                    self.back();
                }
            });
        } else {
            ui.horizontal(|ui| {
                if widgets::secondary_btn(ui, p, "Back", true).clicked() {
                    self.back();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::primary_btn(ui, p, &title, cmd.is_some()).clicked() {
                        if let Some(c) = cmd {
                            actions.push(UiAction::Preset(c));
                        }
                    }
                });
            });
        }
        if let Some(e) = open {
            self.editor = Some(e)
        }
    }
}
pub fn trigger(ui: &mut Ui, p: &Palette, state: &mut DictionaryUiState) {
    let r = widgets::secondary_btn(ui, p, "Presets", true);
    if r.clicked() {
        state.presets.popup = Some(Picker {
            dict: state.tab == DictionaryTab::Dictionary,
            focus: true,
            ..Default::default()
        });
    }
}
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    v: &UiView<'_>,
    state: &mut DictionaryUiState,
    actions: &mut Vec<UiAction>,
) {
    let dict = state.tab == DictionaryTab::Dictionary;
    let st = &mut state.presets;
    let message = if dict {
        st.words.as_ref().map(|w| match w {
            WordUndo::Added(r) => format!("Added {}", count(r.len())),
            WordUndo::Removed(r) => format!("Removed {}", count(r.len())),
        })
    } else {
        st.snippet.as_ref().map(|(s, old)| {
            format!(
                "{} {}",
                if old.is_some() { "Updated" } else { "Added" },
                item(&s.preset_id).map_or("snippet", |i| &i.name)
            )
        })
    };
    if let Some(msg) = message {
        ui.horizontal_wrapped(|ui| {
            label(ui, &msg);
            if widgets::secondary_btn(ui, p, "Undo", true).clicked() {
                actions.push(UiAction::Preset(if dict {
                    Change::UndoWords
                } else {
                    Change::UndoSnippet
                }));
            }
        });
    }
    if let Some(msg) = &st.notice {
        ui.colored_label(p.rec, msg);
    }
    let Some(d) = &mut st.popup else { return };
    if d.dict != dict {
        st.popup = None;
        return;
    }
    let ctx = ui.ctx().clone();
    let screen = ctx.screen_rect();
    let mut back = false;
    let modal = Modal::new(Id::new("preset-picker"))
        .frame(
            Frame::new()
                .fill(p.surface)
                .corner_radius(12)
                .stroke(Stroke::new(1_f32, p.line))
                .inner_margin(17),
        )
        .show(&ctx, |ui| {
            ui.set_width((screen.width() - 62.).clamp(220., 510.));
            ui.spacing_mut().item_spacing = vec2(8., 8.);
            let h = (screen.height() - 148.).clamp(210., 525.);
            ui.horizontal(|ui| {
                widgets::page_title(
                    ui,
                    p,
                    if dict {
                        "Dictionary presets"
                    } else {
                        "Snippet presets"
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::secondary_btn(
                        ui,
                        p,
                        if d.editor.is_some() {
                            "Cancel"
                        } else {
                            "Close"
                        },
                        true,
                    )
                    .clicked()
                    {
                        back = true
                    }
                });
            });
            if !d.error.is_empty() {
                ui.colored_label(p.rec, &d.error);
            }
            if d.editor.is_some() {
                d.editor(ui, p, v, h, actions)
            } else {
                d.browse(ui, p, v, h, actions)
            }
        });
    if (back || modal.should_close()) && d.back() {
        st.popup = None
    }
}
impl State {
    pub fn mark(&mut self, ui: &mut Ui, p: &Palette, word: Option<u64>, snip: Option<&Snippet>) {
        let yes = match (word, snip) {
            (Some(id), _) => {
                matches!(&self.words,Some(WordUndo::Added(rows)) if rows.iter().any(|e|e.id==id))
            }
            (_, Some(s)) => self
                .snippet
                .as_ref()
                .is_some_and(|(x, _)| same_snippet(x, s)),
            _ => false,
        };
        if yes {
            let r = ui.label(
                RichText::new("From presets")
                    .small()
                    .strong()
                    .background_color(p.accent_soft())
                    .color(p.fg),
            );
            if self.scroll {
                r.scroll_to_me(Some(Align::Center));
                self.scroll = false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Page,
        storage::Settings,
        theme::{self, ThemeId},
    };
    #[test]
    fn catalog_roundtrip_and_activation() {
        let mut snips = vec![];
        let mut dict = DictionaryStore::default();
        let mut state = State::default();
        let mut ids = BTreeSet::new();
        for i in catalog() {
            assert!(ids.insert(&i.id));
            if i.words.is_empty() {
                let mut v = draft(i);
                if i.text.is_empty() {
                    assert!(validate(&v, &snips, &dict).is_err());
                    v.expansion = match i.id.as_str() {
                        "S01" => "demo@localhost.test",
                        "S02" => "Regards,\nTest User",
                        "S03" | "S18" => "https://localhost.test/calendar",
                        _ => panic!(),
                    }
                    .into();
                }
                state
                    .change_snippet(
                        &mut snips,
                        &dict,
                        Change::Save {
                            value: v,
                            expected: None,
                        },
                    )
                    .unwrap();
            } else {
                state
                    .change_words(
                        &mut dict,
                        Change::Words {
                            pack: i.id.clone(),
                            terms: i.words.clone(),
                        },
                    )
                    .unwrap();
            }
        }
        assert_eq!((snips.len(), dict.entries.len()), (20, 76));
        let stored: Vec<Snippet> =
            serde_json::from_slice(&serde_json::to_vec(&snips).unwrap()).unwrap();
        assert_eq!(stored, snips);
        for s in &stored {
            let exact = snippets::expand_with_stats(&s.trigger, &stored, None);
            assert!(exact.standalone, "{}", s.trigger);
            assert_eq!(exact.text, s.expansion);
            assert!(snippets::expand_with_stats(&format!("{}.", s.trigger), &stored, None).matched);
            let neg = snippets::expand_with_stats(
                &format!("Do not say {} here", s.trigger),
                &stored,
                None,
            );
            assert_eq!(neg.matched, !s.standalone_only, "{}", s.trigger);
            if s.standalone_only {
                assert!(
                    !snippets::expand_with_stats(
                        &s.trigger,
                        &snippets::eligible_for_pass(&stored, false),
                        None
                    )
                    .matched
                )
            }
        }
        let old: Snippet =
            serde_json::from_str(r#"{"trigger":"old phrase","expansion":"works"}"#).unwrap();
        assert!(!old.standalone_only && old.preset_id.is_empty());
        assert!(snippets::expand_with_stats("an old phrase here", &[old], None).matched);
    }
    #[test]
    fn protect_user_data_and_undo() {
        let mut state = State::default();
        let mut d = DictionaryStore::default();
        let mut s = vec![];
        let v = draft(item("S06").unwrap());
        let request = Change::Save {
            value: v.clone(),
            expected: None,
        };
        state.change_snippet(&mut s, &d, request.clone()).unwrap();
        assert!(state.change_snippet(&mut s, &d, request).is_err());
        let mut other = draft(item("S04").unwrap());
        other.trigger = v.trigger.to_uppercase();
        assert!(validate(&other, &s, &d).is_err());
        let before = s[0].clone();
        let mut edit = before.clone();
        edit.expansion = "Revised reply".into();
        state
            .change_snippet(
                &mut s,
                &d,
                Change::Save {
                    value: edit,
                    expected: Some(before.clone()),
                },
            )
            .unwrap();
        state
            .change_snippet(&mut s, &d, Change::UndoSnippet)
            .unwrap();
        assert_eq!(s[0], before);
        d.add_entry("", "GitHub", false, DictSource::Manual)
            .unwrap();
        let clean = d.clone();
        assert!(state
            .change_words(
                &mut d,
                Change::Words {
                    pack: String::new(),
                    terms: vec!["Good".into(), "bad\0word".into()]
                }
            )
            .is_err());
        assert_eq!(d, clean);
        state
            .change_words(
                &mut d,
                Change::Words {
                    pack: "D03".into(),
                    terms: item("D03").unwrap().words.clone(),
                },
            )
            .unwrap();
        assert_eq!(d.entries.len(), 10);
        let id = d.entries[1].id;
        d.update_entry(id, "", "My GitLab", false).unwrap();
        d.entries[2].starred = true;
        let mut reload: DictionaryStore =
            serde_json::from_slice(&serde_json::to_vec(&d).unwrap()).unwrap();
        let rows = reload
            .entries
            .iter()
            .filter(|e| removable(e, "D03"))
            .cloned()
            .collect();
        state
            .change_words(&mut reload, Change::Remove(rows))
            .unwrap();
        assert_eq!(reload.entries.len(), 3);
        assert_eq!(reload.entries[0].right, "GitHub");
        assert_eq!(reload.entries[1].right, "My GitLab");
        state.change_words(&mut reload, Change::UndoWords).unwrap();
        assert_eq!(reload.entries.len(), 10);
        assert!(matches!(&results(true,"github")[0],Choice::Word(w) if w=="GitHub"));
    }
    #[test]
    fn popup_keyboard_and_layout() {
        let c = Context::default();
        crate::app::install_fonts(&c);
        let settings = Settings::default();
        let view = super::super::make_test_view(Page::Dictionary, &settings);
        for th in ThemeId::ALL {
            let p = th.palette();
            theme::apply(&c, &p, 1.);
            for width in [480., 1140.] {
                let mut state = DictionaryUiState::default();
                let mut actions = vec![];
                for dict in [false, true] {
                    state.tab = if dict {
                        DictionaryTab::Dictionary
                    } else {
                        DictionaryTab::Snippets
                    };
                    state.presets.preview(dict, "");
                    let frame = |st: &mut DictionaryUiState,
                                 events: Vec<Event>,
                                 out: &mut Vec<UiAction>| {
                        let _ = c.run(
                            RawInput {
                                screen_rect: Some(Rect::from_min_size(
                                    Pos2::ZERO,
                                    vec2(width, 760.),
                                )),
                                events,
                                ..Default::default()
                            },
                            |ctx| {
                                CentralPanel::default()
                                    .show(ctx, |ui| show(ui, &p, &view, st, out));
                            },
                        );
                    };
                    for _ in 0..3 {
                        frame(&mut state, vec![], &mut actions)
                    }
                    let key = |key| Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    };
                    frame(&mut state, vec![key(Key::ArrowDown)], &mut actions);
                    assert_eq!(
                        state.presets.popup.as_ref().unwrap().idx,
                        1,
                        "{width} {dict} {:?}",
                        c.memory(|m| m.focused())
                    );
                    let q = if dict { "github" } else { "earlier" };
                    frame(&mut state, vec![Event::Text(q.into())], &mut actions);
                    assert_eq!(state.presets.popup.as_ref().unwrap().q, q);
                    frame(&mut state, vec![], &mut actions);
                    let rect = c
                        .data(|m| m.get_temp::<Rect>(Id::new("preset-primary")))
                        .unwrap();
                    assert!(
                        rect.left() >= 0. && rect.right() <= width && rect.bottom() <= 760.,
                        "{rect:?}"
                    );
                    for pressed in [true, false] {
                        frame(
                            &mut state,
                            vec![
                                Event::PointerMoved(rect.center()),
                                Event::PointerButton {
                                    pos: rect.center(),
                                    button: PointerButton::Primary,
                                    pressed,
                                    modifiers: Modifiers::NONE,
                                },
                            ],
                            &mut actions,
                        );
                    }
                    assert!(
                        matches!(actions.pop(), Some(UiAction::Preset(_))),
                        "No add action at {width} {dict}"
                    );
                    frame(&mut state, vec![key(Key::Escape)], &mut actions);
                    assert!(!state.presets.is_open());
                    assert!(actions.is_empty())
                }
            }
        }
    }
}
