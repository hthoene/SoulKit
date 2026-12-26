//! What in the texts gives way to arguments: the placeholders of other plugins that an admin has
//! written, `{luckperms_prefix}`, and what stands between backticks and can be typed, and the
//! dots between parts of a line, which have a colour of their own.
//!
//! Each of them becomes an argument behind those of the message, `%33$s`, and its value is sent as
//! that argument. So the server goes on choosing the language, a value is shown as it is, and what
//! somebody has typed is never searched for placeholders. Of a text with several sentences the
//! first one and the others get keys of their own, for messages that show a reason in another
//! colour than the way out.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::sync::{Arc, PoisonError, RwLock};

use soulkit::files::Problem;
use soulkit::language::{Form, Language};
use soulkit::marks::{Piece, arguments, has_typed_arguments, numbered, pieces, reason};
use soulkit::message::Message;
use soulkit::texts::{self, Overrides};
use soulshale_plugin::{Result, Uuid, services};

use crate::locales::{ENGLISH, Locales, Place, Spoken};
use crate::trouble;

/// The arguments a message can have of its own; those behind them are fillers.
pub const FIRST: usize = 32;

/// What the key of the first sentence has behind that of the text, and what that of the others.
pub const REASON: &str = "#reason";
pub const WAY_OUT: &str = "#way-out";

/// What an argument behind those of the message stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filler {
    /// A placeholder of another plugin, without its braces. Only in the texts of an admin.
    Placeholder(String),
    /// Something to type; it can hold arguments of the message.
    Typed(String),
    /// A dot between parts of the line.
    Dot,
}

/// A text of the language files as it is sent.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// The English pattern with its fillers as arguments, in each form it has.
    english: Vec<(Option<Form>, String)>,
    /// What the arguments from [`FIRST`] on stand for.
    pub fillers: Vec<Filler>,
    /// Whether [`REASON`] and [`WAY_OUT`] have texts.
    pub is_split: bool,
    /// The other languages that have this text, each with its forms.
    others: Vec<Other>,
}

/// A text in another language than English.
#[derive(Debug, PartialEq, Eq)]
struct Other {
    place: Place,
    language: Language,
    /// Empty for a text without forms.
    forms: Vec<Form>,
}

impl Taken {
    /// The English pattern for this many.
    pub fn english(&self, count: Option<u64>) -> &str {
        let form = count.map(|count| Language::ENGLISH.form(count));
        let one = self.english.iter().find(|(own, _)| *own == form);
        // The general form is the last one.
        let one = one.or(self.english.last());
        one.map_or("", |(_, pattern)| pattern)
    }

    /// How this text counts and writes numbers for somebody: as its own language does, which is
    /// English where the text is missing in theirs.
    pub fn language(&self, reader: Option<Spoken>) -> Language {
        self.for_reader(reader).1
    }

    /// The form of the text for this many. `None` if it has no forms.
    pub fn form(&self, count: Option<u64>, reader: Option<Spoken>) -> Option<Form> {
        if matches!(self.english[..], [] | [(None, _)]) {
            return None;
        }
        let (other, language) = self.for_reader(reader);
        let form = count.map_or(Form::Other, |count| language.form(count));
        let has = other.is_none_or(|other| other.forms.contains(&form));
        Some(if has { form } else { Form::Other })
    }

    fn for_reader(&self, reader: Option<Spoken>) -> (Option<&Other>, Language) {
        let found = reader.and_then(|reader| {
            let mut places = reader.places();
            places.find_map(|place| Some((self.others.iter().find(|o| o.place == place)?, reader)))
        });
        match found {
            // Swiss players read de.json, but numbers as they know them.
            Some((other, reader)) if reader.speaks(other.place) => {
                let language = other.language.with_numbers_of(reader.language);
                (Some(other), language)
            }
            Some((other, _)) => (Some(other), other.language),
            None => (None, Language::ENGLISH),
        }
    }
}

/// Texts by their keys, for the server.
pub type Patterns = BTreeMap<String, String>;

/// The language files as the server has them.
pub trait Files {
    /// The pattern players with this language get, which may be that of another one.
    fn pattern(&self, key: &str, locale: &str) -> Option<String>;

    /// Puts patterns in place of those of the package.
    fn register(&self, locale: &str, patterns: &Patterns) -> Result<()>;

    /// Which language stands in for missing ones.
    fn set_default(&self, locale: &str) -> Result<()>;

    /// The library's own texts in a language, by their whole keys.
    fn library(&self, locale: &str) -> Patterns;
}

/// The texts that were asked for so far, and who reads which language.
#[derive(Debug, Default)]
pub struct Fillers(RwLock<State>);

#[derive(Debug, Default)]
struct State {
    /// By their whole keys, without forms.
    taken: HashMap<String, Arc<Taken>>,
    /// What the package has where the server has something else now, by keys. `None` if the
    /// package has no such text in this language.
    originals: HashMap<String, Vec<(Place, Option<String>)>>,
    changed: Overrides,
    locales: Locales,
}

/// A text as the files have it in one language.
struct Variant {
    place: Place,
    form: Option<Form>,
    text: String,
    /// Whether an admin has written it.
    is_changed: bool,
    /// Whether it is the English one, which the server does not find for this language.
    is_copy: bool,
}

/// A text in all languages anybody reads, English first.
struct Found {
    variants: Vec<Variant>,
    others: Vec<Other>,
}

impl Fillers {
    /// Without any.
    pub fn new() -> Self {
        Self::default()
    }

    /// The text with this key; `None` without one.
    pub fn text(&self, key: &str, files: &impl Files) -> Option<Arc<Taken>> {
        {
            let state = self.0.read().unwrap_or_else(PoisonError::into_inner);
            if let Some(taken) = state.taken.get(key) {
                return Some(Arc::clone(taken));
            }
        }
        let mut state = self.0.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(taken) = state.taken.get(key) {
            return Some(Arc::clone(taken));
        }
        let found = state.find(key, files)?;
        let (taken, patterns) = take(key, found.others, &found.variants);
        state.keep_originals(key, found.variants, &patterns);
        let taken = Arc::new(taken);
        state.taken.insert(key.to_owned(), Arc::clone(&taken));
        state.register(&patterns, files);
        Some(taken)
    }

    /// The language of a player; `None` for English and while nobody knows it.
    pub fn spoken(&self, player: Uuid) -> Option<Spoken> {
        let state = self.0.read().unwrap_or_else(PoisonError::into_inner);
        state.locales.of(player.to_u128())
    }

    /// How somebody who is no player reads this language; `None` for English.
    pub fn speak(&self, locale: &str, files: &impl Files) -> Option<Spoken> {
        let mut state = self.0.write().unwrap_or_else(PoisonError::into_inner);
        let place = state.add(locale, files)?;
        state.locales.spoken(place)
    }

    /// The name of a player's language, as their client gave it.
    pub fn locale(&self, player: Uuid) -> String {
        let state = self.0.read().unwrap_or_else(PoisonError::into_inner);
        let spoken = state.locales.of(player.to_u128());
        let name = spoken.map_or(ENGLISH, |spoken| state.locales.name(spoken.place()));
        name.to_owned()
    }

    /// A player's client says its language. With the first player of a language its texts are
    /// taken apart, those at once that are in use already.
    pub fn arrive(&self, player: Uuid, locale: &str, files: &impl Files) {
        let player = player.to_u128();
        {
            let state = self.0.read().unwrap_or_else(PoisonError::into_inner);
            if state.locales.is_known(player, locale) {
                return;
            }
        }
        let mut state = self.0.write().unwrap_or_else(PoisonError::into_inner);
        let place = state.add(locale, files);
        state.locales.set(player, place);
    }

    /// A player has left.
    pub fn leave(&self, player: Uuid) {
        let mut state = self.0.write().unwrap_or_else(PoisonError::into_inner);
        state.locales.set(player.to_u128(), None);
    }

    /// Sets the language of players whose own has no texts.
    pub fn use_default(&self, locale: &str, files: &impl Files) {
        let mut state = self.0.write().unwrap_or_else(PoisonError::into_inner);
        let place = state.add(locale, files);
        if state.locales.set_default(place) {
            state.taken.clear();
            let name = place.map_or(ENGLISH, |place| state.locales.name(place));
            // Fails only for what is no name of a language.
            if let Err(error) = files.set_default(name) {
                trouble::note("setting the language", &error);
            }
        }
    }

    /// Takes over the texts an admin has changed, in place of the earlier ones, and answers with
    /// what is wrong with them. `is_own` says whether a key is one of this plugin.
    pub fn change(
        &self,
        changed: Overrides,
        is_own: impl Fn(&str) -> bool,
        files: &impl Files,
    ) -> Result<Vec<Problem>> {
        let mut state = self.0.write().unwrap_or_else(PoisonError::into_inner);
        let (mut kept, mut problems) = (Overrides::new(), Vec::new());
        for (locale, texts) in changed {
            let place = if locale == ENGLISH {
                Some(Place::ENGLISH)
            } else {
                state.add(&locale, files)
            };
            let Some(place) = place else {
                let what = Message::new("common.config.not-language");
                problems.push(Problem::of(format!("lang/{locale}.json"), what));
                continue;
            };
            let texts = state.in_forms(place, texts, files);
            let mut fitting = BTreeMap::new();
            for (key, text) in texts {
                let original = state.english(&key, place, files).filter(|_| is_own(&key));
                let problem = match original {
                    None => texts::unknown(&locale, &key),
                    Some(original) if !fits(&text, &original) => Problem {
                        key,
                        ..Problem::of(
                            format!("lang/{locale}.json"),
                            Message::new("common.config.unfitting-text").arg(original),
                        )
                    },
                    Some(_) => {
                        state.keep_original(&key, place, files);
                        fitting.insert(key, text);
                        continue;
                    }
                };
                problems.push(problem);
            }
            problems.extend(state.missing_forms(place, &fitting, files));
            kept.insert(locale, fitting);
        }
        let before = std::mem::replace(&mut state.changed, kept);
        let mut patterns = state.taken_back(&before, files);
        for (locale, texts) in &state.changed {
            let of_locale = patterns.entry(locale.clone()).or_default();
            of_locale.extend(texts.clone());
        }
        state.taken.clear();
        for (locale, patterns) in patterns.iter().filter(|(_, texts)| !texts.is_empty()) {
            files.register(locale, patterns)?;
        }
        Ok(problems)
    }
}

impl State {
    /// The place of a language, new or not. `None` for English and for what is no language.
    fn add(&mut self, locale: &str, files: &impl Files) -> Option<Place> {
        let (place, new) = self.locales.add(locale)?;
        for &place in &new {
            let name = self.locales.name(place);
            let mut library = files.library(name);
            library.retain(|key, _| self.lacks_library(key, place, files));
            if !library.is_empty()
                && let Err(error) = files.register(name, &library)
            {
                trouble::note("registering texts", &error);
            }
        }
        if !new.is_empty() {
            self.take_again(&new, files);
        }
        Some(place)
    }

    /// Whether the plugin says this text of the library as the library does, and has it not in
    /// this language itself.
    fn lacks_library(&self, key: &str, place: Place, files: &impl Files) -> bool {
        let short = key.split_once('.').map_or(key, |(_, short)| short);
        let general = |key: &str| {
            let (key, _) = Form::split(key)?;
            Some(format!("{key}{}", Form::Other.suffix()))
        };
        let own = texts::own(short).or_else(|| texts::own(&general(short)?));
        let english = self.original(key, files);
        let english = english.or_else(|| self.original(&general(key)?, files));
        own.is_some()
            && english.as_deref() == own
            && self
                .own(key, place, &self.locales.behind(place), files)
                .is_none()
    }

    /// Takes the texts in use apart in new languages as well.
    fn take_again(&mut self, new: &[Place], files: &impl Files) {
        let mut all: BTreeMap<Place, Patterns> = BTreeMap::new();
        let keys: Vec<_> = self.taken.keys().cloned().collect();
        for key in keys {
            let Some(found) = self.find(&key, files) else {
                continue;
            };
            let (taken, mut patterns) = take(&key, found.others, &found.variants);
            let before = self.taken.get(&key);
            if before.is_some_and(|before| before.is_split == taken.is_split) {
                // The fillers of the languages before are where they were.
                patterns.retain(|place, _| new.contains(place));
            }
            self.keep_originals(&key, found.variants, &patterns);
            for (place, patterns) in patterns {
                all.entry(place).or_default().extend(patterns);
            }
            self.taken.insert(key, Arc::new(taken));
        }
        self.register(&all, files);
    }

    fn register(&self, patterns: &BTreeMap<Place, Patterns>, files: &impl Files) {
        for (&place, patterns) in patterns {
            // Fails only if the server has no place for more texts; it shows the keys then.
            if let Err(error) = files.register(self.locales.name(place), patterns) {
                trouble::note("registering texts", &error);
            }
        }
    }

    /// What is known of a text of the package that the server has in another form.
    fn kept(&self, key: &str, place: Place) -> Option<&Option<String>> {
        let kept = self.originals.get(key)?.iter();
        kept.clone()
            .find(|(of, _)| *of == place)
            .map(|(_, text)| text)
    }

    fn keep(&mut self, key: &str, place: Place, text: Option<String>) {
        if self.kept(key, place).is_none() {
            let originals = self.originals.entry(key.to_owned()).or_default();
            originals.push((place, text));
        }
    }

    /// Remembers what [`take`] puts another form in the place of.
    fn keep_originals(
        &mut self,
        key: &str,
        variants: Vec<Variant>,
        patterns: &BTreeMap<Place, Patterns>,
    ) {
        for variant in variants {
            let key = in_form(key, variant.form);
            let has_other = patterns.get(&variant.place);
            if has_other.is_some_and(|patterns| patterns.contains_key(&key)) {
                let text = (!variant.is_copy).then_some(variant.text);
                self.keep(&key, variant.place, text);
            }
        }
    }

    /// The same before an admin's text takes its place.
    fn keep_original(&mut self, key: &str, place: Place, files: &impl Files) {
        if self.kept(key, place).is_none() {
            let text = if place == Place::ENGLISH {
                files.pattern(key, ENGLISH)
            } else {
                self.own(key, place, &self.locales.behind(place), files)
            };
            self.keep(key, place, text);
        }
    }

    /// The English text of the package.
    fn original(&self, key: &str, files: &impl Files) -> Option<String> {
        match self.kept(key, Place::ENGLISH) {
            Some(text) => text.clone(),
            None => files.pattern(key, ENGLISH),
        }
    }

    /// The same for a form that this language may have and English does not.
    fn english(&self, key: &str, place: Place, files: &impl Files) -> Option<String> {
        self.original(key, files).or_else(|| {
            let (key, form) = Form::split(key)?;
            let has_form = self.locales.language(place).forms().contains(&form);
            has_form.then(|| self.original(&in_form(key, Some(Form::Other)), files))?
        })
    }

    /// The text of the package in a language, if it is neither the English one nor that of the
    /// `others`, which stand in for it.
    fn own(&self, key: &str, place: Place, others: &[Place], files: &impl Files) -> Option<String> {
        if let Some(kept) = self.kept(key, place) {
            return kept.clone();
        }
        let of = |place| files.pattern(key, self.locales.name(place));
        let text = of(place)?;
        let others = others.iter().copied();
        let others = others.chain(self.locales.foreign_default(place));
        let mut others = others.chain([Place::ENGLISH]);
        let is_own = others.all(|other| of(other).as_ref() != Some(&text));
        is_own.then_some(text)
    }

    /// What stands in for a text that a language does not have, and whether an admin has written
    /// it.
    fn stand_in(&self, key: &str, place: Place, files: &impl Files) -> Option<(String, bool)> {
        let changed = |place| {
            let texts = self.changed.get(self.locales.name(place))?;
            Some((texts.get(key)?.clone(), true))
        };
        let own = |place| Some((self.own(key, place, &[], files)?, false));
        let mut behind = self.locales.behind(place).into_iter();
        behind
            .find_map(|place| changed(place).or_else(|| own(place)))
            .or_else(|| changed(Place::ENGLISH))
            .or_else(|| Some((self.english(key, place, files)?, false)))
    }

    /// A text in all languages.
    fn find(&self, key: &str, files: &impl Files) -> Option<Found> {
        let changed = |key: &str, place| {
            let texts = self.changed.get(self.locales.name(place))?;
            texts.get(key).cloned()
        };
        let variant = |form, place, text, is_changed| Variant {
            place,
            form,
            text,
            is_changed,
            is_copy: false,
        };
        let english = |form| {
            let key = in_form(key, form);
            let own = changed(&key, Place::ENGLISH).map(|text| (text, true));
            let (text, is_changed) = own.or_else(|| Some((self.original(&key, files)?, false)))?;
            Some(variant(form, Place::ENGLISH, text, is_changed))
        };
        let mut variants: Vec<_> = english(None).into_iter().collect();
        let is_counted = variants.is_empty();
        if is_counted {
            let forms = Language::ENGLISH.forms().iter();
            variants.extend(forms.filter_map(|&form| english(Some(form))));
        }
        if variants.is_empty() {
            return None;
        }
        let mut others: Vec<Other> = Vec::new();
        for place in self.locales.places() {
            let language = self.locales.language(place);
            let forms = language.forms().iter().copied().map(Some);
            let forms: Vec<_> = if is_counted {
                forms.collect()
            } else {
                vec![None]
            };
            let needs_english = self.locales.needs_english(place);
            // Those behind it that have the text themselves.
            let mut behind = self.locales.behind(place);
            behind.retain(|place| others.iter().any(|other| other.place == *place));
            // Of what is not its own: a form English has as well, "1 plot" is also Dutch.
            let (mut there, mut as_others) = (Vec::new(), Vec::new());
            let (mut has_own, mut is_of_package) = (false, false);
            for form in forms {
                let key = in_form(key, form);
                let text = changed(&key, place).map(|text| (text, true));
                let own = || Some((self.own(&key, place, &behind, files)?, false));
                if let Some((text, is_changed)) = text.or_else(own) {
                    has_own = true;
                    is_of_package |= !is_changed;
                    variants.push(variant(form, place, text, is_changed));
                    there.extend(form);
                } else if needs_english || matches!(self.kept(&key, place), Some(None)) {
                    // Or an admin has taken a text back, and the server still has one here.
                    let (text, is_changed) = self.stand_in(&key, place, files)?;
                    variants.push(Variant {
                        is_copy: needs_english,
                        ..variant(form, place, text, is_changed)
                    });
                } else if files.pattern(&key, self.locales.name(place)).is_some() {
                    as_others.extend(form);
                }
            }
            if has_own {
                let has = |place, form| {
                    let mut others = others.iter();
                    others.any(|o: &Other| o.place == place && o.forms.contains(&form))
                };
                as_others.retain(|&form| is_of_package || behind.iter().any(|&b| has(b, form)));
                there.append(&mut as_others);
                others.push(Other {
                    place,
                    language,
                    forms: there,
                });
            }
        }
        Some(Found { variants, others })
    }

    /// An admin's text under a key that has forms now counts for each of them.
    fn in_forms(&self, place: Place, texts: Patterns, files: &impl Files) -> Patterns {
        let mut all = texts.clone();
        for (key, text) in texts {
            let is_counted = self.original(&key, files).is_none()
                && self
                    .original(&in_form(&key, Some(Form::Other)), files)
                    .is_some();
            if is_counted {
                all.remove(&key);
                for form in self.locales.language(place).forms() {
                    let key = in_form(&key, Some(*form));
                    all.entry(key).or_insert_with(|| text.clone());
                }
            }
        }
        all
    }

    /// Which forms an admin's texts leave out, each text once.
    fn missing_forms(&self, place: Place, texts: &Patterns, files: &impl Files) -> Vec<Problem> {
        let mut problems: Vec<Problem> = Vec::new();
        if place == Place::ENGLISH {
            return problems;
        }
        let alone = self.locales.name(place).split('_').next();
        let mut places = self.locales.behind(place);
        places.retain(|&place| Some(self.locales.name(place)) == alone);
        places.push(place);
        for key in texts.keys() {
            let Some((key, _)) = Form::split(key) else {
                continue;
            };
            if problems.last().is_some_and(|problem| problem.key == key) {
                continue;
            }
            let forms = self.locales.language(place).forms().iter();
            let is_own = |form: &&Form| {
                let key = in_form(key, Some(**form));
                let mut places = places.iter();
                places.any(|&place| {
                    let behind = self.locales.behind(place);
                    self.own(&key, place, &behind, files).is_some()
                })
            };
            // The package is complete, or its own check would say so.
            if forms.clone().any(|form| is_own(&form)) {
                continue;
            }
            let has = |form| texts.contains_key(&in_form(key, Some(form)));
            let missing = forms.filter(|form| !has(**form));
            let missing: Vec<_> = missing.map(|form| form.suffix()).collect();
            if !missing.is_empty() {
                let what = Message::new("common.config.missing-forms").arg(missing.join(", "));
                let file = format!("lang/{}.json", self.locales.name(place));
                problems.push(Problem {
                    key: key.to_owned(),
                    ..Problem::of(file, what)
                });
            }
        }
        problems
    }

    /// What the server has to show again where an admin's text is gone, by language.
    fn taken_back(&self, before: &Overrides, files: &impl Files) -> Overrides {
        let mut texts = Overrides::new();
        for (key, originals) in &self.originals {
            for (place, original) in originals {
                let locale = self.locales.name(*place);
                let has = |changed: &Overrides| {
                    let texts = changed.get(locale);
                    texts.is_some_and(|texts| texts.contains_key(key))
                };
                // What stands in for a missing text can be another one by now.
                if has(&self.changed) || original.is_some() && !has(before) {
                    continue;
                }
                let stand_in = || Some(self.stand_in(key, *place, files)?.0);
                if let Some(text) = original.clone().or_else(stand_in) {
                    let of_locale = texts.entry(locale.to_owned()).or_default();
                    of_locale.insert(key.clone(), text);
                }
            }
        }
        texts
    }
}

/// The key of a text in one of its forms.
fn in_form(key: &str, form: Option<Form>) -> String {
    format!("{key}{}", form.map_or("", Form::suffix))
}

/// Whether an admin's text can stand in the place of another one: it may leave arguments out, but
/// not ask for others.
fn fits(text: &str, original: &str) -> bool {
    let (Some(takes), mut fillers) = (arguments(original), Vec::new()) else {
        return true;
    };
    let pattern = without(text, true, &mut fillers);
    match arguments(pattern.as_deref().unwrap_or(text)) {
        Some(own) => own.iter().all(|at| *at >= FIRST || takes.contains(at)),
        // Without arguments it is shown as it stands.
        None => takes.is_empty(),
    }
}

/// The value of a placeholder; one that nobody knows stays as it was written. Calls other
/// plugins.
pub fn value(name: &str, player: Option<Uuid>) -> String {
    let (namespace, params) = name.split_once('_').unwrap_or((name, ""));
    let value = services::placeholder(namespace, params, player);
    value
        .ok()
        .flatten()
        .unwrap_or_else(|| format!("{{{name}}}"))
}

/// Takes the fillers out of a text in all its languages and forms, and gives what the server has to
/// know.
fn take(key: &str, others: Vec<Other>, variants: &[Variant]) -> (Taken, BTreeMap<Place, Patterns>) {
    let mut taken = Taken {
        others,
        ..Taken::default()
    };
    let mut all = Vec::with_capacity(variants.len());
    for variant in variants {
        let pattern = without(&variant.text, variant.is_changed, &mut taken.fillers);
        let pattern = pattern.unwrap_or_else(|| variant.text.clone());
        let sentences = reason(&pattern);
        taken.is_split |= sentences.is_some();
        if variant.place == Place::ENGLISH {
            taken.english.push((variant.form, pattern.clone()));
        }
        all.push((variant, pattern, sentences));
    }
    let mut patterns: BTreeMap<Place, Patterns> = BTreeMap::new();
    for (variant, pattern, sentences) in all {
        let key = in_form(key, variant.form);
        let is_other = variant.is_copy || pattern != variant.text;
        if !is_other && !taken.is_split {
            continue;
        }
        let own = patterns.entry(variant.place).or_default();
        if taken.is_split {
            let (reason, way_out) = sentences.unwrap_or_else(|| (pattern.clone(), String::new()));
            own.insert(format!("{key}{REASON}"), reason);
            own.insert(format!("{key}{WAY_OUT}"), way_out);
        }
        if is_other {
            own.insert(key, pattern);
        }
    }
    (taken, patterns)
}

/// The pattern with arguments for its fillers, which are added to `fillers`; placeholders only if
/// an admin `is_free` to write some. `None` if it has none, or if it is shown as it stands because
/// of a `%` that is no argument.
fn without(pattern: &str, is_free: bool, fillers: &mut Vec<Filler>) -> Option<String> {
    let mut all = fillers.clone();
    let mut out = String::with_capacity(pattern.len());
    let counted = has_typed_arguments(pattern).then(|| numbered(pattern));
    let pieces = pieces(counted.as_deref().unwrap_or(pattern));
    let mut put = |filler: Filler, out: &mut String| {
        let known = all.iter().position(|one| *one == filler);
        let at = known.unwrap_or_else(|| {
            all.push(filler);
            all.len() - 1
        });
        // A text takes whatever is written.
        let _ = write!(out, "%{}$s", FIRST + at + 1);
    };
    for piece in pieces {
        let mut rest = match piece {
            Piece::Typed(typed) => {
                put(Filler::Typed(typed.to_owned()), &mut out);
                continue;
            }
            Piece::Dot => {
                put(Filler::Dot, &mut out);
                continue;
            }
            Piece::Text(text) => text,
        };
        while let Some((before, after)) = rest.split_once('{') {
            out.push_str(before);
            if let Some(name) = name(after).filter(|_| is_free) {
                put(Filler::Placeholder(name.to_owned()), &mut out);
                rest = &after[name.len() + 1..];
            } else {
                out.push('{');
                rest = after;
            }
        }
        out.push_str(rest);
    }
    (out != pattern && arguments(&out).is_some()).then(|| {
        *fillers = all;
        out
    })
}

/// The placeholder a text begins with, up to the brace that closes it. Others may stand in it,
/// but no arguments: these can be anything.
fn name(text: &str) -> Option<&str> {
    let mut depth = 1;
    let end = text.find(|sign| {
        depth += i32::from(sign == '{') - i32::from(sign == '}');
        depth == 0
    })?;
    let name = &text[..end];
    let (namespace, params) = name.split_once('_')?;
    let is_namespace = |sign: char| sign.is_ascii_alphanumeric() || "-.".contains(sign);
    let is_name = !namespace.is_empty()
        && namespace.chars().all(is_namespace)
        && !params.is_empty()
        && !params.contains("%s")
        && !params.contains("$s");
    is_name.then_some(name)
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    fn placeholder(name: &str) -> Filler {
        Filler::Placeholder(name.to_owned())
    }

    #[test]
    fn placeholders_become_arguments_behind_those_of_the_message() {
        let mut names = Vec::new();
        for (text, expected) in [
            ("{rank_prefix} %s set", Some("%33$s %s set")),
            ("{a_b}{rank_prefix}: %2$s%%", Some("%34$s%33$s: %2$s%%")),
            ("{math_{a_b}*5%3} {", Some("%35$s {")),
            ("%s · %s·", Some("%s%36$s%s·")),
            // What was typed must not become part of a placeholder.
            ("{a_%s} {%s} {a_%1$s}", None),
            ("chest{Items:[]} {} {_x} {a_} {a b_c} {x", None),
            // Shown as it stands anyway.
            ("100 % {a_b}", None),
            ("{a_b} %", None),
            ("{a_b} %5", None),
        ] {
            let found = without(text, true, &mut names);
            assert_eq!(found.as_deref(), expected, "{text}");
        }
        let expected = ["rank_prefix", "a_b", "math_{a_b}*5%3"].map(placeholder);
        assert_eq!(names[..3], expected);
        assert_eq!(names[3..], [Filler::Dot]);
        // The package's own braces are text.
        assert_eq!(without("{a_b}", false, &mut names), None);
    }

    #[test]
    fn arguments_beside_and_in_what_can_be_typed_keep_their_order() {
        let mut fillers = Vec::new();
        let text = "%s of %s are missing. `/zoo find %s` brings %s back at 5 %%.";
        let found = without(text, false, &mut fillers).unwrap();
        assert_eq!(
            found,
            "%1$s of %2$s are missing. %33$s brings %4$s back at 5 %%."
        );
        assert_eq!(fillers, [Filler::Typed("/zoo find %3$s".to_owned())]);
    }

    /// The language files of a server, looked through as it does.
    #[derive(Default)]
    struct Server {
        package: RefCell<BTreeMap<String, Patterns>>,
        default: RefCell<Option<String>>,
        library: BTreeMap<String, Patterns>,
        asked: Cell<usize>,
        registered: RefCell<Vec<(String, String)>>,
    }

    impl Files for Server {
        fn pattern(&self, key: &str, locale: &str) -> Option<String> {
            self.asked.set(self.asked.get() + 1);
            let package = self.package.borrow();
            let default = self.default.borrow();
            let alone = locale.split('_').next();
            let places = [Some(locale), alone, default.as_deref(), Some("en_us")];
            let mut places = places.into_iter().flatten();
            places.find_map(|place| package.get(place)?.get(key).cloned())
        }

        fn register(&self, locale: &str, patterns: &Patterns) -> Result<()> {
            let keys = patterns.keys().map(|key| (locale.to_owned(), key.clone()));
            self.registered.borrow_mut().extend(keys);
            let mut package = self.package.borrow_mut();
            let texts = package.entry(locale.to_owned()).or_default();
            texts.extend(patterns.clone());
            Ok(())
        }

        fn set_default(&self, locale: &str) -> Result<()> {
            *self.default.borrow_mut() = Some(locale.to_owned());
            Ok(())
        }

        fn library(&self, locale: &str) -> Patterns {
            self.library.get(locale).cloned().unwrap_or_default()
        }
    }

    fn overrides(texts: &[(&str, &str, &str)]) -> Overrides {
        let mut all = Overrides::new();
        for &(locale, key, text) in texts {
            let of_locale = all.entry(locale.to_owned()).or_default();
            of_locale.insert(format!("zoo.{key}"), text.to_owned());
        }
        all
    }

    fn server(texts: &[(&str, &str, &str)]) -> Server {
        Server {
            package: RefCell::new(overrides(texts)),
            ..Server::default()
        }
    }

    const ANNA: Uuid = Uuid::from_u128(1);

    /// The pattern a player with this language gets for a text, with the fillers of the text.
    fn shown(fillers: &Fillers, server: &Server, locale: &str, key: &str, count: u64) -> String {
        fillers.arrive(ANNA, locale, server);
        let taken = fillers.text(key, server).unwrap();
        let form = taken.form(Some(count), fillers.spoken(ANNA));
        let mut text = server.pattern(&in_form(key, form), locale).unwrap();
        for (at, filler) in taken.fillers.iter().enumerate() {
            let filler = match filler {
                Filler::Typed(typed) => format!("<{typed}>"),
                Filler::Placeholder(name) => format!("[{name}]"),
                Filler::Dot => " | ".to_owned(),
            };
            text = text.replace(&format!("%{}$s", FIRST + at + 1), &filler);
        }
        text
    }

    fn change(fillers: &Fillers, server: &Server, texts: &[(&str, &str, &str)]) -> Vec<String> {
        let is_own = |key: &str| key.starts_with("zoo.");
        let problems = fillers.change(overrides(texts), is_own, server).unwrap();
        let problems = problems.into_iter();
        problems.map(|p| format!("{} {}", p.file, p.key)).collect()
    }

    const FED: [(&str, &str, &str); 9] = [
        ("en_us", "fed_one", "%s animal · `/feed`"),
        ("en_us", "fed_other", "%s animals · `/feed`"),
        ("de", "fed_one", "%s Tier · `/feed`"),
        ("de", "fed_other", "%s Tiere · `/feed`"),
        ("ru", "fed_one", "%s зверь"),
        ("ru", "fed_few", "%s зверя"),
        ("ru", "fed_many", "%s зверей"),
        ("ru", "fed_other", "%s зверя"),
        ("en_us", "how", "No. Type `/feed`."),
    ];

    #[test]
    fn each_player_gets_the_form_of_the_language_the_text_is_in() {
        let (fillers, server) = (Fillers::new(), server(&FED));
        let fed = |locale, count| shown(&fillers, &server, locale, "zoo.fed", count);
        assert_eq!(fed("en_us", 1), "%s animal | </feed>");
        assert_eq!(fed("de_at", 1), "%s Tier | </feed>");
        assert_eq!(fed("de_at", 21), "%s Tiere | </feed>");
        assert_eq!(
            [1, 21, 3, 5].map(|n| fed("ru_ru", n)).concat(),
            "%s зверь%s зверь%s зверя%s зверей"
        );
        // Nobody has translated it: 21 counts as in English, and English as before.
        assert_eq!(fed("uk_ua", 21), "%s animals | </feed>");
        assert_eq!(fed("en_us", 2), "%s animals | </feed>");
        // Without a language the general forms are asked for.
        fillers.leave(ANNA);
        let taken = fillers.text("zoo.fed", &server).unwrap();
        assert_eq!(taken.form(Some(5), None), Some(Form::Other));
        assert_eq!(taken.english(Some(1)), "%s animal%33$s%34$s");
        assert_eq!(fillers.text("zoo.gone", &server), None);
    }

    #[test]
    fn numbers_are_those_of_the_text_and_of_the_country() {
        let (fillers, server) = (Fillers::new(), server(&FED));
        let number = |locale: &str, key: &str| {
            fillers.arrive(ANNA, locale, &server);
            let taken = fillers.text(key, &server).unwrap();
            taken.language(fillers.spoken(ANNA)).whole(12_345)
        };
        assert_eq!(number("de_de", "zoo.fed"), "12.345");
        assert_eq!(number("de_ch", "zoo.fed"), "12'345");
        assert_eq!(number("de_de", "zoo.how"), "12,345");
        fillers.use_default("de", &server);
        assert_eq!(number("fr_fr", "zoo.fed"), "12.345");
    }

    #[test]
    fn a_language_costs_nothing_until_somebody_reads_it() {
        let (fillers, server) = (Fillers::new(), server(&FED));
        let reads = |key: &str| fillers.text(key, &server);
        assert!(reads("zoo.how").unwrap().is_split);
        let asked = server.asked.get();
        fillers.arrive(ANNA, "en_us", &server);
        for _ in 0..3 {
            reads("zoo.how");
        }
        assert_eq!(server.asked.get(), asked);
        let count = |locale: &str| {
            let registered = server.registered.borrow();
            registered.iter().filter(|(of, _)| of == locale).count()
        };
        let english = count("en_us");
        assert_eq!(count("de"), 0);
        reads("zoo.fed");
        // The texts in use come at once, for the language alone and only once.
        fillers.arrive(ANNA, "de_de", &server);
        assert_eq!((count("de"), count("de_de")), (2, 0));
        fillers.arrive(Uuid::from_u128(2), "de_at", &server);
        assert_eq!((count("de"), count("de_at")), (2, 0));
        assert_eq!(count("en_us"), english + 2);
    }

    #[test]
    fn a_sentence_more_in_a_new_language_splits_the_text_for_all() {
        let files = server(&[("en_us", "no", "No"), ("de", "no", "Nein. Nie.")]);
        let fillers = Fillers::new();
        assert!(!fillers.text("zoo.no", &files).unwrap().is_split);
        fillers.arrive(ANNA, "de_de", &files);
        assert!(fillers.text("zoo.no", &files).unwrap().is_split);
        let of = |key, locale| files.pattern(key, locale).unwrap();
        assert_eq!(of("zoo.no#reason", "en_us"), "No");
        assert_eq!(of("zoo.no#way-out", "en_us"), "");
        assert_eq!(of("zoo.no#way-out", "de_de"), " Nie.");
    }

    #[test]
    fn texts_of_an_admin_count_for_all_forms_and_can_be_taken_back() {
        let (fillers, server) = (Fillers::new(), server(&FED));
        let fed = |locale, count| shown(&fillers, &server, locale, "zoo.fed", count);
        assert_eq!(fed("de_de", 1), "%s Tier | </feed>");
        // Written before the text had forms.
        let old = [("de", "fed", "Satt: %s"), ("en_us", "fed", "{a_b}Fed: %s")];
        assert_eq!(change(&fillers, &server, &old), [""; 0]);
        assert_eq!(fed("de_de", 1), "Satt: %s");
        assert_eq!(fed("en_us", 7), "[a_b]Fed: %s");
        assert_eq!(fed("ru_ru", 7), "%s зверей");
        // A language the package does not have, without its form for 1.
        let polish = [("pl", "fed_other", "%s zwierząt"), ("pl", "how", "Nie.")];
        assert_eq!(change(&fillers, &server, &polish), ["lang/pl.json zoo.fed"]);
        assert_eq!([1, 3].map(|n| fed("pl_pl", n)), ["%s zwierząt"; 2]);
        assert_eq!(fed("de_de", 1), "%s Tier | </feed>");
        assert_eq!(change(&fillers, &server, &[]), [""; 0]);
        assert_eq!(fed("pl_pl", 1), "%s animal | </feed>");
        assert_eq!(fed("en_us", 7), "%s animals | </feed>");
        assert_eq!(
            shown(&fillers, &server, "pl_pl", "zoo.how", 1),
            "No. Type </feed>."
        );
    }

    #[test]
    fn an_admins_text_that_cannot_be_filled_in_is_named_and_left_out() {
        let (fillers, server) = (Fillers::new(), server(&FED));
        let wrong = [
            ("de", "fed_one", "Ein Tier von %s in %s"),
            ("de", "fed_other", "%s Tiere, 100%"),
            ("de", "how", "Nein. {math_{a_b}*5%3} 100%"),
            ("de", "gone", "Weg"),
            ("d e", "how", "Nein"),
        ];
        let named = [
            "lang/d e.json ",
            "lang/de.json zoo.fed_one",
            "lang/de.json zoo.fed_other",
            "lang/de.json zoo.gone",
        ];
        assert_eq!(change(&fillers, &server, &wrong), named);
        let fed = shown(&fillers, &server, "de_de", "zoo.fed", 2);
        assert_eq!(fed, "%s Tiere | </feed>");
    }

    #[test]
    fn another_language_stands_in_for_missing_ones() {
        let files = server(&[&FED[..], &[("pt_br", "how", "Não. Digite `/feed`.")]].concat());
        let fillers = Fillers::new();
        let how = |locale| shown(&fillers, &files, locale, "zoo.how", 1);
        assert_eq!(how("fr_fr"), "No. Type </feed>.");
        fillers.use_default("de", &files);
        assert_eq!(
            shown(&fillers, &files, "fr_fr", "zoo.fed", 1),
            "%s Tier | </feed>"
        );
        assert_eq!(how("fr_fr"), "No. Type </feed>.");
        // German does not hide that a form is missing here.
        let polish = [("pl", "fed_other", "%s zwierząt")];
        assert_eq!(change(&fillers, &files, &polish), ["lang/pl.json zoo.fed"]);
        let austrian = [("de_at", "fed_other", "%s Viecher")];
        assert_eq!(change(&fillers, &files, &austrian), [""; 0]);
        change(&fillers, &files, &[]);
        fillers.use_default("pt_br", &files);
        for locale in ["fr_fr", "pt_br", "pt_pt"] {
            assert_eq!(how(locale), "Não. Digite </feed>.");
        }
        fillers.use_default("en_us", &files);
        assert_eq!(how("fr_fr"), "No. Type </feed>.");
    }

    #[test]
    fn every_english_reads_english_whatever_the_default_is() {
        let files = server(&FED);
        let fillers = Fillers::new();
        let read = |locale, count| {
            let how = shown(&fillers, &files, locale, "zoo.how", 1);
            assert_eq!(how, "No. Type </feed>.", "{locale}");
            shown(&fillers, &files, locale, "zoo.fed", count)
        };
        let (english, german) = ("%s animals | </feed>", "%s Tiere | </feed>");
        for (default, french) in [("en_us", english), ("de", german), ("en_us", english)] {
            fillers.use_default(default, &files);
            for locale in ["en_us", "en_gb", "en_au", "enp", "enws", "lol_us"] {
                assert_eq!(read(locale, 2), english, "{locale}, {default}");
                assert_eq!(
                    read(locale, 1),
                    "%s animal | </feed>",
                    "{locale}, {default}"
                );
            }
            assert_eq!(read("de_at", 2), german, "{default}");
            assert_eq!(read("fr_fr", 2), french, "{default}");
        }
    }

    #[test]
    fn an_admins_english_counts_for_every_english() {
        let (fillers, server) = (Fillers::new(), server(&FED));
        fillers.use_default("de", &server);
        let fed = |locale| shown(&fillers, &server, locale, "zoo.fed", 2);
        assert_eq!(fed("en_gb"), "%s animals | </feed>");
        let texts = [("en_us", "fed", "{a_b}Fed: %s"), ("en_gb", "fed", "Fed up")];
        assert_eq!(change(&fillers, &server, &texts), [""; 0]);
        assert_eq!(
            ["en_us", "en_gb", "en_au", "fr_fr"].map(fed),
            [
                "[a_b]Fed: %s",
                "Fed up",
                "[a_b]Fed: %s",
                "%s Tiere | </feed>"
            ]
        );
        assert_eq!(change(&fillers, &server, &texts[..1]), [""; 0]);
        assert_eq!(fed("en_gb"), "[a_b]Fed: %s");
        assert_eq!(change(&fillers, &server, &[]), [""; 0]);
        assert_eq!(fed("en_gb"), "%s animals | </feed>");
    }

    #[test]
    fn the_librarys_translations_leave_a_plugins_own_words_alone() {
        let mut files = server(&[
            ("en_us", "common.usage", "Usage: %s"),
            ("en_us", "common.surplus", "Not that much!"),
            ("en_us", "common.unclosed", "This never closes."),
            ("de", "common.unclosed", "Hier fehlt das Ende."),
        ]);
        let german = ["usage", "surplus", "unclosed"];
        let german = german.map(|key| (format!("zoo.common.{key}"), "Deutsch".to_owned()));
        files.library.insert("de".to_owned(), german.into());
        let fillers = Fillers::new();
        fillers.arrive(ANNA, "de_de", &files);
        let of = |key: &str| {
            files
                .pattern(&format!("zoo.common.{key}"), "de_de")
                .unwrap()
        };
        assert_eq!(of("usage"), "Deutsch");
        assert_eq!(of("surplus"), "Not that much!");
        assert_eq!(of("unclosed"), "Hier fehlt das Ende.");
    }

    #[test]
    fn a_client_cannot_make_up_languages_without_end() {
        let (fillers, server) = (Fillers::new(), server(&FED));
        for n in 0..500 {
            fillers.arrive(ANNA, &format!("x{n}_y"), &server);
        }
        assert!(fillers.spoken(ANNA).is_none());
        fillers.arrive(ANNA, "no language", &server);
        assert!(fillers.spoken(ANNA).is_none());
    }
}
