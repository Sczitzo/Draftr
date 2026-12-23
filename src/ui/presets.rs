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
    pilot: bool,
    aliases: Vec<String>,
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
fn fold_punct(t: &str) -> String {
    t.chars()
        .filter(|c| !matches!(c, '-' | '‐' | '‑' | '\'' | '’' | '_'))
        .flat_map(char::to_lowercase)
        .collect()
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
    scroll_frames: u8,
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
    pub fn take_scroll_to_top(&mut self, ctx: &Context) -> bool {
        if self.scroll_frames == 0 {
            return false;
        }
        self.scroll_frames -= 1;
        ctx.request_repaint();
        self.scroll_frames == 1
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
        self.scroll_frames = 2;
    }
    pub fn change_words(
        &mut self,
        d: &mut DictionaryStore,
        snips: &[Snippet],
        change: Change,
    ) -> Result<(), String> {
        // Stage first, even for the in-memory preview. Reject stale removals as a unit.
        let mut next = d.clone();
        let stale = "The dictionary changed. Review it again.";
        let conflicts_with_snippet = |term: &str| {
            snips
                .iter()
                .find(|s| snippets::triggers_equal(&s.trigger, term))
                .map(|s| {
                    format!(
                        "Conflicts with voice snippet \"{}\". Choose a different word or edit that snippet first.",
                        s.trigger
                    )
                })
        };
        let undo = match change {
            Change::Words { pack, terms } => {
                let mut added = vec![];
                for t in terms {
                    if exists(&next, &t) {
                        continue;
                    }
                    if let Some(msg) = conflicts_with_snippet(&t) {
                        return Err(msg);
                    }
                    let id = next.add_entry("", &t, false, DictSource::Manual)?;
                    let entry = next.entries.iter_mut().find(|e| e.id == id).ok_or(stale)?;
                    if pack == "_word" || item(&pack).is_some_and(|i| i.words.contains(&entry.right)) {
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
                            if let Some(msg) = conflicts_with_snippet(&r.right) {
                                return Err(msg);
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
                    validate(old, s, dict)?;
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
    let ci_entries: Vec<DictionaryEntry> = d
        .entries
        .iter()
        .filter(|e| !e.wrong.trim().is_empty())
        .map(|e| {
            let mut copy = e.clone();
            copy.case_sensitive = false;
            copy
        })
        .collect();
    if exists(d, &v.trigger)
        || !crate::dictionary::apply_replacements(&v.trigger, &ci_entries)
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
    Starter(String),
    Snippet(String),
    Pack(String),
    Word(String),
    Paste,
}
impl Choice {
    fn title(&self) -> &str {
        match self {
            Self::Starter(s) | Self::Snippet(s) | Self::Pack(s) => &item(s).unwrap().name,
            Self::Word(t) => t,
            Self::Paste => "Paste a list",
        }
    }
    fn section(&self) -> &str {
        match self {
            Self::Starter(_) => "Recommended starters",
            Self::Snippet(s) => &item(s).unwrap().group,
            Self::Pack(_) => "Collections",
            Self::Word(_) => "Words",
            Self::Paste => "Personal",
        }
    }
}
fn results(dict: bool, q: &str) -> Vec<Choice> {
    let q_norm = normalized(q);
    let q_tokens: Vec<(String, String)> = q_norm
        .split_whitespace()
        .map(|k| (k.to_owned(), fold_punct(k)))
        .collect();
    let hits = |s: &str| {
        if q_tokens.is_empty() {
            return true;
        }
        let low = s.to_lowercase();
        let folded = fold_punct(s);
        q_tokens
            .iter()
            .all(|(k, kf)| low.contains(k.as_str()) || (!kf.is_empty() && folded.contains(kf.as_str())))
    };
    let mut list = vec![];
    if dict {
        if q_norm.is_empty() {
            list.push(Choice::Paste);
        } else {
            for it in catalog() {
                for w in &it.words {
                    if hits(w) {
                        list.push(Choice::Word(w.clone()));
                    }
                }
            }
            let q_fold = fold_punct(&q_norm);
            list.sort_by_key(|w| {
                let exact = normalized(w.title()) == q_norm || fold_punct(w.title()) == q_fold;
                !exact
            });
        }
        for it in catalog().iter().filter(|i| !i.words.is_empty()) {
            let alias_str = it.aliases.join(" ");
            if hits(&format!("{} {}", it.name, alias_str)) || it.words.iter().any(|w| hits(w)) {
                list.push(Choice::Pack(it.id.clone()))
            }
        }
        if !q_norm.is_empty() && hits("paste a list import names") {
            list.push(Choice::Paste)
        }
    } else if q_norm.is_empty() {
        for it in catalog().iter().filter(|i| i.words.is_empty() && i.pilot) {
            list.push(Choice::Starter(it.id.clone()));
        }
        for group in ["Replies", "Personal", "Chat prompts"] {
            for it in catalog()
                .iter()
                .filter(|i| i.group == group && !i.pilot)
            {
                list.push(Choice::Snippet(it.id.clone()));
            }
        }
    } else {
        for group in ["Replies", "Personal", "Chat prompts"] {
            for it in catalog().iter().filter(|i| i.group == group) {
                let alias_str = it.aliases.join(" ");
                if hits(&format!("{} {} {} {} {}", group, it.name, it.cue, it.text, alias_str)) {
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
        let activate_enter = press(Key::Enter);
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
                        Choice::Starter(k) | Choice::Snippet(k)
                            if installed(&v.settings.snippets, k).is_some() =>
                        {
                            ("Added".into(), true)
                        }
                        Choice::Starter(k) | Choice::Snippet(k)
                            if item(k).unwrap().text.is_empty() =>
                        {
                            ("Set up".into(), false)
                        }
                        Choice::Pack(k) => {
                            let words = &item(k).unwrap().words;
                            let installed_n =
                                words.iter().filter(|w| exists(v.dictionary, w)).count();
                            if installed_n == words.len() && !words.is_empty() {
                                ("Added".into(), true)
                            } else if installed_n > 0 {
                                (format!("{installed_n}/{} added", words.len()), false)
                            } else {
                                (format!("Review {}", count(words.len())), false)
                            }
                        }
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
                    let title_right_limit = (right.left() - if added { 22. } else { 8. })
                        .max(rect.left() + 40.);
                    let title_clip = Rect::from_min_max(
                        rect.min,
                        pos2(title_right_limit, rect.max.y),
                    );
                    paint.with_clip_rect(title_clip).text(
                        rect.left_center() + vec2(12., 0.),
                        Align2::LEFT_CENTER,
                        row.title(),
                        FontId::proportional(14.),
                        p.fg,
                    );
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
                Choice::Starter(k) | Choice::Snippet(k)=>{
                    let def=item(k).unwrap();
                    let old=installed(&v.settings.snippets,k).cloned();
                    let val=old.clone().unwrap_or_else(||draft(def));
                    ui.horizontal_wrapped(|ui|{label(ui,"Say");ui.label(&val.trigger);});
                    if val.expansion.is_empty(){info(ui,p,"Set up your own details before adding this snippet.")}
                    else{label(ui,"Inserts");ui.label(&val.expansion);}
                    if def.group == "Chat prompts" {
                        info(ui, p, "Inserts prompt text into your target app — does not run Draftr AI.");
                    }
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
                    else{info(ui,p,"Guides spelling cleanup; Whisper biases speech up to 500 chars (shared with Cloud Prompt Lab when enabled).");title=short(t);
                    edit=Some(Editor::Word(t.clone()));cmd=Some(Change::Words{pack:"_word".into(),terms:vec![t.clone()]})}
                }
                Choice::Pack(k)=>{
                    let def=item(k).unwrap();
                    label(ui,&def.name);ui.label(def.words.join(", "));
                    info(ui,p,"Guides spelling cleanup; Whisper biases speech up to 500 chars (shared with Cloud Prompt Lab when enabled).");
                    title="Review words".into();open=Some(Editor::Pack(k.clone(),Default::default()))
                }
                Choice::Paste=>{info(ui,p,"Paste your own names or terms, one per line. Duplicates are skipped.");title="Paste a list".into();open=Some(Editor::Paste(String::new()))}
            }
        });
        widgets::hline_soft(ui, p);
        ui.horizontal(|ui| {
            if ui.available_width() > 420. {
                info(ui, p, "Up / Down   Navigate      Enter   Select      Esc   Close")
            } else if ui.available_width() > 330. {
                info(ui, p, "Up / Down   Enter   Esc")
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = widgets::primary_btn(ui, p, &title, cmd.is_some() || open.is_some());
                #[cfg(test)]
                ui.ctx()
                    .data_mut(|m| m.insert_temp(Id::new("preset-primary"), button.rect));
                if button.clicked() || (activate_enter && (cmd.is_some() || open.is_some())) {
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
                            pack: "_word".into(),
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
        open(state);
    }
}
pub fn open(state: &mut DictionaryUiState) {
    state.presets.popup = Some(Picker {
        dict: state.tab == DictionaryTab::Dictionary,
        focus: true,
        ..Default::default()
    });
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
    let message = st.said(dict);
    if let Some(msg) = message {
        let mut clear_undo = false;
        widgets::tinted_action_banner(
            ui,
            p,
            p.accent,
            CornerRadius::same(8),
            Margin::symmetric(12, 8),
            &msg,
            true,
            true,
            |ui, rtl| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let undo_action = if dict {
                    Change::UndoWords
                } else {
                    Change::UndoSnippet
                };
                if rtl {
                    if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                        clear_undo = true;
                    }
                    if widgets::secondary_btn(ui, p, "Undo", true).clicked() {
                        actions.push(UiAction::Preset(undo_action));
                    }
                } else {
                    if widgets::secondary_btn(ui, p, "Undo", true).clicked() {
                        actions.push(UiAction::Preset(undo_action));
                    }
                    if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                        clear_undo = true;
                    }
                }
            },
        );
        if clear_undo {
            st.forget(dict);
        }
        ui.add_space(8.0);
    }
    if let Some(msg) = &st.notice {
        ui.colored_label(p.rec, msg);
    }
    picker(ui, p, v, state, actions);
}
pub fn picker(
    ui: &mut Ui,
    p: &Palette,
    v: &UiView<'_>,
    state: &mut DictionaryUiState,
    actions: &mut Vec<UiAction>,
) {
    let dict = state.tab == DictionaryTab::Dictionary;
    let st = &mut state.presets;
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
    /// What was just added or removed.
    pub fn said(&self, dict: bool) -> Option<String> {
        if dict {
            self.words.as_ref().map(|w| match w {
                WordUndo::Added(r) => format!("Added {}", count(r.len())),
                WordUndo::Removed(r) => format!("Removed {}", count(r.len())),
            })
        } else {
            self.snippet.as_ref().map(|(s, old)| {
                format!(
                    "{} {}",
                    if old.is_some() { "Updated" } else { "Added" },
                    item(&s.preset_id).map_or("snippet", |i| &i.name)
                )
            })
        }
    }
    pub fn forget(&mut self, dict: bool) {
        if dict {
            self.words = None;
        } else {
            self.snippet = None;
        }
        self.notice = None;
    }
    pub fn problem(&self) -> Option<&str> {
        self.notice.as_deref()
    }
    pub fn mark(
        &self,
        ui: &mut Ui,
        p: &Palette,
        entry: Option<&DictionaryEntry>,
        snip: Option<&Snippet>,
    ) {
        if self.made(entry, snip) {
            widgets::badge(ui, p, "From presets", Some(p.accent));
        }
    }
    /// Presets made this word or snippet.
    pub fn made(&self, entry: Option<&DictionaryEntry>, snip: Option<&Snippet>) -> bool {
        let persistent = entry.is_some_and(|e| !e.preset_pack.is_empty())
            || snip.is_some_and(|s| !s.preset_id.is_empty());
        let is_recent = match (entry, snip) {
            (Some(e), _) => {
                matches!(&self.words, Some(WordUndo::Added(rows)) if rows.iter().any(|r| r.id == e.id))
            }
            (_, Some(s)) => self
                .snippet
                .as_ref()
                .is_some_and(|(x, _)| same_snippet(x, s)),
            _ => false,
        };
        persistent || is_recent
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
                        &snips,
                        Change::Words {
                            pack: i.id.clone(),
                            terms: i.words.clone(),
                        },
                    )
                    .unwrap();
            }
        }
        assert_eq!((snips.len(), dict.entries.len()), (19, 76));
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
                &s,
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
                &s,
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
            .change_words(&mut reload, &s, Change::Remove(rows))
            .unwrap();
        assert_eq!(reload.entries.len(), 3);
        assert_eq!(reload.entries[0].right, "GitHub");
        assert_eq!(reload.entries[1].right, "My GitLab");
        state.change_words(&mut reload, &s, Change::UndoWords).unwrap();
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
            for (width, zoom) in [(480., 1.0_f32), (480., 1.6_f32), (1140., 1.0_f32)] {
                theme::apply(&c, &p, zoom);
                c.set_pixels_per_point(zoom);
                let logical_w = width / zoom;
                let logical_h = 760. / zoom;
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
                                    vec2(logical_w, logical_h),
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
                        "{width}x{zoom} {dict} {:?}",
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
                        rect.left() >= 0. && rect.right() <= logical_w && rect.bottom() <= logical_h,
                        "{rect:?} outside {logical_w}x{logical_h} (zoom={zoom})"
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

    #[test]
    fn s01_personal_presets_default_standalone_and_chat_prompts_relabel() {
        for pid in ["S01", "S02", "S03", "S18"] {
            let it = item(pid).unwrap_or_else(|| panic!("missing personal preset {pid}"));
            assert!(
                it.alone,
                "personal preset {pid} must default to standalone_only (alone: true) to prevent PII disclosure"
            );
        }
        assert!(
            catalog().iter().all(|i| i.group != "AI prompts"),
            "AI prompts group must be relabeled to Chat prompts to avoid confusion with Draftr Writing AI"
        );
        assert!(
            item("S20").is_none(),
            "S20 Natural wording must be consolidated into S04 Plain language"
        );
        let snip_count = catalog().iter().filter(|i| i.words.is_empty()).count();
        let word_count: usize = catalog().iter().map(|i| i.words.len()).sum();
        assert_eq!((snip_count, word_count), (19, 76));
        let pilot_ids: Vec<&str> = catalog()
            .iter()
            .filter(|i| i.pilot)
            .map(|i| i.id.as_str())
            .collect();
        for pid in ["S06", "S04", "S02"] {
            assert!(
                pilot_ids.contains(&pid),
                "focused pilot must flag {pid}: {pilot_ids:?}"
            );
        }
    }

    #[test]
    fn forty_case_standalone_negation_mention_and_substitution_matrix() {
        let mut snips = Vec::new();
        let dict = DictionaryStore::default();
        let mut state = State::default();
        for (id, custom) in [
            ("S01", Some("demo@localhost.test")),
            ("S02", Some("Best,\nDemo User")),
            ("S04", None),
            ("S06", None),
        ] {
            let mut v = draft(item(id).unwrap());
            if let Some(exp) = custom {
                v.expansion = exp.into();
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
        }
        assert_eq!(snips.len(), 4);

        // 10 positive standalone cases (exact & ASR trailing `.`/`,`) -> 10/10 must expand
        let positives: [(&str, &str); 10] = [
            ("my email address", "demo@localhost.test"),
            ("my email address.", "demo@localhost.test"),
            ("My email address,", "demo@localhost.test"),
            ("my email signature", "Best,\nDemo User"),
            ("my email signature.", "Best,\nDemo User"),
            ("plain language prompt", "Rewrite this in plain"),
            ("plain language prompt.", "Rewrite this in plain"),
            ("follow-up reply", "Just following up on my earlier message."),
            ("follow-up reply.", "Just following up on my earlier message."),
            ("Follow-up reply,", "Just following up on my earlier message."),
        ];
        for (utterance, expected_prefix) in positives {
            let res = snippets::expand_with_stats(utterance, &snips, None);
            assert!(
                res.matched && res.standalone && res.text.starts_with(expected_prefix),
                "positive standalone failed for '{utterance}': {res:?}"
            );
        }

        // 30 inline / negated / quoted / meta-mention cases -> 0/30 unintended expansions
        let negatives: [&str; 30] = [
            "Do not share my email address publicly.",
            "Please never post my email address online.",
            "Can you confirm my email address is updated?",
            "I forgot to update my email address in settings.",
            "Do not put my email address on the invoice.",
            "Send the draft to my email address later.",
            "He asked about my email address yesterday.",
            "Keep my email address private in this report.",
            "Update my email signature before Friday.",
            "Do not include my email signature on SMS.",
            "Check whether my email signature looks right.",
            "Remove the phone number from my email signature.",
            "My email signature needs a new title.",
            "I wrote a plain language prompt for the guide.",
            "Do not use plain language prompt on legal text.",
            "The plain language prompt should stay concise.",
            "Let us review the plain language prompt today.",
            "Avoid calling plain language prompt by mistake.",
            "We tested plain language prompt yesterday.",
            "Never trigger follow-up reply inside a note.",
            "Draft a gentle follow-up reply for Jessica.",
            "I mentioned follow-up reply in the audit.",
            "We renamed the follow-up reply trigger.",
            "Please check the follow-up reply wording.",
            "Do not send a follow-up reply yet.",
            "Quoted \"my email address\" should not expand.",
            "Quoted \"follow-up reply\" stays literal.",
            "In meetings say my email address carefully.",
            "This doc explains my email signature format.",
            "Remember why plain language prompt is static.",
        ];
        let mut false_triggers = 0usize;
        for utterance in negatives {
            let res = snippets::expand_with_stats(utterance, &snips, None);
            if res.matched {
                false_triggers += 1;
            }
        }
        assert_eq!(
            false_triggers, 0,
            "expected 0/30 unintended expansions across inline/negated/mention matrix"
        );
    }

    fn collect_texts(shape: &epaint::Shape, out: &mut Vec<String>) {
        match shape {
            epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            epaint::Shape::Vec(v) => {
                for s in v {
                    collect_texts(s, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn from_presets_badge_persists_across_multiple_adds_and_reload() {
        let mut snips = Vec::new();
        let mut dict = DictionaryStore::default();
        let mut state = State::default();
        for id in ["S06", "S04"] {
            state
                .change_snippet(
                    &mut snips,
                    &dict,
                    Change::Save {
                        value: draft(item(id).unwrap()),
                        expected: None,
                    },
                )
                .unwrap();
        }
        snippets::add_snippet(&mut snips, "manual phrase", "Manual text", "", SnippetFormat::Plain)
            .unwrap();
        for pack in ["D03", "D02"] {
            state
                .change_words(
                    &mut dict,
                    &snips,
                    Change::Words {
                        pack: pack.into(),
                        terms: item(pack).unwrap().words[..2].to_vec(),
                    },
                )
                .unwrap();
        }
        // Individual catalog word added via Choice::Word / Editor::Word must also keep From presets badge.
        state
            .change_words(
                &mut dict,
                &snips,
                Change::Words {
                    pack: "_word".into(),
                    terms: vec!["Kubernetes".into()],
                },
            )
            .unwrap();
        dict.add_entry("", "CustomWord", false, DictSource::Manual).unwrap();

        // Simulate restart / reload: fresh State::default() with zero transient undo memory.
        let reloaded_snips: Vec<Snippet> =
            serde_json::from_slice(&serde_json::to_vec(&snips).unwrap()).unwrap();
        let reloaded_dict: DictionaryStore =
            serde_json::from_slice(&serde_json::to_vec(&dict).unwrap()).unwrap();

        let c = Context::default();
        crate::app::install_fonts(&c);
        let p = ThemeId::ClassicBlueprint.palette();
        theme::apply(&c, &p, 1.0);

        let mut fresh = State::default();
        let render_has_badge = |st: &mut State, entry: Option<&DictionaryEntry>, snip: Option<&Snippet>| -> bool {
            let out = c.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 200.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        st.mark(ui, &p, entry, snip);
                    });
                },
            );
            let mut texts = Vec::new();
            for clipped in &out.shapes {
                collect_texts(&clipped.shape, &mut texts);
            }
            texts.iter().any(|t| t == "From presets")
        };

        assert!(render_has_badge(&mut fresh, None, Some(&reloaded_snips[0])));
        assert!(render_has_badge(&mut fresh, None, Some(&reloaded_snips[1])));
        assert!(!render_has_badge(&mut fresh, None, Some(&reloaded_snips[2])));
        assert!(render_has_badge(&mut fresh, Some(&reloaded_dict.entries[0]), None));
        assert!(render_has_badge(&mut fresh, Some(&reloaded_dict.entries[2]), None));
        let k8s_entry = reloaded_dict
            .entries
            .iter()
            .find(|e| e.right == "Kubernetes")
            .unwrap();
        assert!(
            render_has_badge(&mut fresh, Some(k8s_entry), None),
            "individually added catalog word must persist From presets badge across restart"
        );
        assert!(
            !removable(k8s_entry, "D03"),
            "individually added catalog word must not be removed when removing pack D03"
        );
        assert!(!render_has_badge(&mut fresh, reloaded_dict.entries.last(), None));
    }

    #[test]
    fn keyboard_enter_activates_selected_row_and_search_folds_punctuation_and_shows_paste() {
        let unfiltered_dict = results(true, "");
        assert!(
            matches!(unfiltered_dict.first(), Some(Choice::Paste)),
            "unfiltered dictionary browse must show Paste a list first under Personal: {unfiltered_dict:?}"
        );
        assert!(
            results(false, "followup").iter().any(|c| matches!(c, Choice::Snippet(id) if id == "S06")),
            "punctuation-folded search 'followup' must match S06"
        );
        assert!(
            results(true, "broll").iter().any(|c| matches!(c, Choice::Word(w) if w == "B-roll")),
            "punctuation-folded search 'broll' must match B-roll"
        );
        assert!(
            results(true, "finetuning").iter().any(|c| matches!(c, Choice::Word(w) if w == "fine-tuning")),
            "punctuation-folded search 'finetuning' must match fine-tuning"
        );
        assert!(
            results(false, "calendly").iter().any(|c| matches!(c, Choice::Snippet(id) if id == "S03")),
            "alias search 'calendly' must match S03"
        );
        assert!(
            results(false, "tldr").iter().any(|c| matches!(c, Choice::Snippet(id) if id == "S05")),
            "alias search 'tldr' must match S05"
        );
        assert!(
            results(false, "natural wording").iter().any(|c| matches!(c, Choice::Snippet(id) if id == "S04")),
            "alias search 'natural wording' must match consolidated S04"
        );

        // Keyboard Enter in Picker::browse must activate the selected row without Tab-traversing.
        let c = Context::default();
        crate::app::install_fonts(&c);
        let settings = Settings::default();
        let view = super::super::make_test_view(Page::Dictionary, &settings);
        let p = ThemeId::ClassicBlueprint.palette();
        theme::apply(&c, &p, 1.0);
        let mut state = DictionaryUiState {
            tab: DictionaryTab::Snippets,
            ..Default::default()
        };
        state.presets.preview(false, "followup");
        let mut actions = Vec::new();
        for _ in 0..3 {
            let _ = c.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 760.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| show(ui, &p, &view, &mut state, &mut actions));
                },
            );
        }
        let _ = c.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 760.))),
                events: vec![Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| show(ui, &p, &view, &mut state, &mut actions));
            },
        );
        assert!(
            matches!(actions.pop(), Some(UiAction::Preset(Change::Save { .. }))),
            "pressing Enter on a ready snippet row must emit UiAction::Preset(Change::Save)"
        );
    }

    #[test]
    fn pack_progress_and_engine_honest_disclosure_render() {
        let c = Context::default();
        crate::app::install_fonts(&c);
        let p = ThemeId::ClassicBlueprint.palette();
        theme::apply(&c, &p, 1.0);
        let settings = Settings::default();
        let mut dict = DictionaryStore::default();
        for w in &item("D03").unwrap().words[..4] {
            dict.add_entry("", w, false, DictSource::Manual).unwrap();
        }
        for w in &item("D02").unwrap().words {
            dict.add_entry("", w, false, DictSource::Manual).unwrap();
        }
        let mut view = super::super::make_test_view(Page::Dictionary, &settings);
        view.dictionary = &dict;

        let mut state = DictionaryUiState {
            tab: DictionaryTab::Dictionary,
            ..Default::default()
        };
        state.presets.preview(true, "");
        let mut actions = Vec::new();
        for _ in 0..3 {
            let _ = c.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520., 760.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| show(ui, &p, &view, &mut state, &mut actions));
                },
            );
        }
        // Select D03 pack (index 1 after Choice::Paste) so its preview renders too
        state.presets.popup.as_mut().unwrap().idx = 1;
        let out_dict = c.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520., 760.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| show(ui, &p, &view, &mut state, &mut actions));
            },
        );
        let mut dict_texts = Vec::new();
        for clipped in &out_dict.shapes {
            collect_texts(&clipped.shape, &mut dict_texts);
        }
        assert!(
            dict_texts.iter().any(|t| t == "4/10 added"),
            "D03 partial install must show '4/10 added', got: {dict_texts:?}"
        );
        assert!(
            dict_texts.iter().any(|t| t == "Added"),
            "D02 full install must show 'Added', got: {dict_texts:?}"
        );
        assert!(
            dict_texts.iter().any(|t| t.contains("500 chars")),
            "dictionary preview must include honest Whisper 500-char / cleanup disclosure: {dict_texts:?}"
        );

        // Chat prompts snippet preview must clarify it does not run Draftr AI.
        state.tab = DictionaryTab::Snippets;
        state.presets.preview(false, "plain language");
        let mut out_snip = None;
        for _ in 0..3 {
            out_snip = Some(c.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520., 760.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| show(ui, &p, &view, &mut state, &mut actions));
                },
            ));
        }
        let mut snip_texts = Vec::new();
        for clipped in &out_snip.unwrap().shapes {
            collect_texts(&clipped.shape, &mut snip_texts);
        }
        assert!(
            snip_texts
                .iter()
                .any(|t| t.contains("does not run Draftr AI")),
            "Chat prompts preview must disclose that it inserts prompt text without running Draftr AI: {snip_texts:?}"
        );
    }
}
