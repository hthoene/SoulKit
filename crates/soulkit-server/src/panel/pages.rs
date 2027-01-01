//! The functions of `<id>:panel`, on top of the pages.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use soulkit::message::Message;
use soulkit_api::panel::{
    Apply, Asked, Asks, At, CHOSEN, Change, Changed, Check, Checked, DRAFT, Description, End,
    FILES, JUMP, Limits, List, MOST_NAME, NAME, News, Options, Order, Outcome, PageAsk, Press,
    Pressed, Progress, Read, UNSAVED, VERSION, Verb, Would, not_understood, offer, refused,
};
use soulkit_api::{Called, Event, Offer, Reason, Refused, Threading, Value, Watch};
use soulshale_plugin::calls::{Data, PluginKind};
use soulshale_plugin::scheduler::run_async;
use soulshale_plugin::{Load, Owner, Result as SdkResult, error, info};

use super::earlier::Earlier;
use super::files::{Files, spawn};
use super::requests::{Over, Requests};
use super::speech::{self, Speech, no, told};
use super::values::{Shared, Wrongs};
use super::{All, Applied, Asker, Did, How, No, Page, Unsaved, Works};
use crate::api::{Gate, Tell, version};
use crate::soon::Pass;
use crate::trouble;

/// The pages of a plugin: what is [offered](Self::offer) to others. Without a server it answers as
/// well, so a test can try it with `soulkit_api::panel::testing::Trial`. Clones share everything.
#[derive(Clone)]
pub struct Pages(Arc<Inner>);

struct Inner {
    id: String,
    pages: All,
    shared: Shared,
    requests: Requests,
    works: Option<Works>,
    files: Files,
    /// Empty without a server.
    tell: OnceLock<Tell<News>>,
}

impl fmt::Debug for Pages {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Pages").field(&self.0.id).finish()
    }
}

/// Who calls, and from where.
#[derive(Clone)]
struct Caller {
    plugin: String,
    kind: PluginKind,
    is_on_tick: bool,
    /// Says whether changes are written into the log.
    gate: Option<Gate>,
}

impl Caller {
    fn asker(&self, asked: &Asked) -> Asker {
        Asker::new(self.plugin.clone(), self.kind, asked.by.clone())
    }
}

/// Lets a call in or not. Writing it down is done with the change, since the request itself can
/// hold secrets.
struct Door(Gate);

impl Watch for Door {
    fn before(&self, call: &Called<'_>) -> Result<(), Refused> {
        self.0.before(call)
    }
}

/// What a request has done on all pages.
#[derive(Default)]
struct Whole {
    done: Vec<Changed>,
    counts: Vec<BTreeMap<String, soulkit_api::panel::Counts>>,
    passes: Vec<Pass>,
    unsaved: Vec<Unsaved>,
}

/// What a request wants of one page, each change with its place in the request.
type Part<'a> = (&'a dyn Page, Vec<(usize, Change)>);

/// Why a request was not done.
enum Not {
    No(No),
    /// A part could not be taken back.
    Unclear,
}

impl<N: Into<No>> From<N> for Not {
    fn from(no: N) -> Self {
        Self::No(no.into())
    }
}

impl soulkit_api::panel::Owner for Pages {
    fn answer(&self, function: &str, request: &Data) -> Data {
        let caller = Caller {
            plugin: "trial".to_owned(),
            kind: PluginKind::Native,
            is_on_tick: false,
            gate: None,
        };
        self.answered(function, request, &caller)
    }

    fn has(&self, function: &str) -> bool {
        let is_extra = matches!(function, "list" | "options" | "do" | "import" | "export");
        !is_extra
            || self.0.files.has(function)
            || self.0.pages.iter().any(|page| page.has(function))
    }
}

impl Pages {
    pub(super) fn new(
        id: String,
        shared: Shared,
        pages: Vec<Box<dyn Page>>,
        works: Option<Works>,
        files: Files,
    ) -> Self {
        Self(Arc::new(Inner {
            id,
            pages: pages.into(),
            shared,
            requests: Requests::default(),
            works,
            files,
            tell: OnceLock::new(),
        }))
    }

    #[cfg(test)]
    pub(super) fn files(&self) -> &Files {
        &self.0.files
    }

    /// Offers `<id>:panel` to the plugins the gate lets in, in version 1.0 and in the draft 0.2 for
    /// [older panels](DRAFT). Both are the same pages: a request answered in one is known in the
    /// other. In `load`.
    pub fn offer<P: Send + 'static, M: Threading<P>>(
        &self,
        load: &mut Load<P, M>,
        gate: &Gate,
    ) -> SdkResult<()> {
        if self.0.tell.get().is_none() {
            let name = format!("{}:{}", self.0.id, soulkit_api::panel::CHANGED);
            // Once for each start of the plugin; the server wants it for ever.
            let name: &'static str = Box::leak(name.into_boxed_str());
            let tell = Tell::while_heard(Event::new(name, "Something on a page has changed."))?;
            self.0.tell.get_or_init(|| tell);
        }
        let name = format!("{}:{NAME}", self.0.id);
        self.0.files.clean();
        for version in [VERSION, DRAFT] {
            let functions = Offer::new(load, &name, version)
                .watched(Door(gate.clone()))
                .in_background();
            let (this, gate) = (self.clone(), gate.clone());
            let has = |function: &str| soulkit_api::panel::Owner::has(self, function);
            let functions = offer(functions, has, move |function, ctx, call| {
                let caller = Caller {
                    plugin: call.caller().to_owned(),
                    kind: call.caller_kind(),
                    is_on_tick: !matches!(ctx.owner(), Ok(Owner::Background)),
                    gate: Some(gate.clone()),
                };
                this.answered(function, call.data(), &caller)
            });
            functions.register()?;
        }
        Ok(())
    }

    /// Says that something on a page is another one now, after a command or when files were read
    /// again. Cheap while nobody listens, and from any thread. What came through the panel is told
    /// without this.
    pub fn changed(&self, news: News) {
        let changers = &self.0.shared.changers;
        if changers.is_following() {
            match &news.by {
                Some(by) => {
                    let spot = |path| (news.page.clone(), news.object.clone(), path);
                    let spots = match &news.paths {
                        Some(paths) => paths.iter().cloned().map(|path| spot(Some(path))).collect(),
                        None => vec![spot(None)],
                    };
                    changers.note(by, spots);
                }
                // Rather nobody is named than somebody wrong.
                None => changers.forget(),
            }
        }
        if let Some(tell) = self.0.tell.get() {
            tell.add(news);
        }
    }

    /// Whether anybody wants to know what has changed. For a plugin that has to look for the
    /// difference first, and can do without while this is `false`.
    pub fn is_followed(&self) -> bool {
        self.0.shared.changers.is_following() || self.0.tell.get().is_some_and(Tell::is_heard)
    }

    fn page(&self, id: &str) -> Result<&dyn Page, Refused> {
        let mut pages = self.0.pages.iter();
        let page = pages.find(|page| page.info().id == id);
        let page = page.ok_or_else(|| Refused::not_found(&format!("page {id}")))?;
        Ok(&**page)
    }

    /// Whether a page can be looked at from here.
    fn can_look(&self, page: &str, caller: &Caller) -> Result<(), Refused> {
        if caller.is_on_tick && self.page(page)?.only_from_files() {
            return Err(in_background());
        }
        Ok(())
    }

    fn answered(&self, function: &str, request: &Data, caller: &Caller) -> Data {
        let speech = Speech::new(request, &self.0.shared);
        let _speaking = Speech::begin(Some(speech));
        self.answer(function, request, caller)
            .unwrap_or_else(refused)
    }

    fn answer(&self, function: &str, request: &Data, caller: &Caller) -> Result<Data, Refused> {
        if matches!(function, "read" | "list") {
            self.0.shared.changers.follow();
        }
        Ok(match function {
            "describe" => {
                Asked::read::<()>(request)?;
                self.translated(self.description().into_data())
            }
            "page" => {
                let (_, PageAsk { page }) = Asked::read(request)?;
                self.translated(self.page(&page)?.text().into_data())
            }
            "read" => {
                let (asked, read): (_, Read) = Asked::read(request)?;
                self.can_look(&read.page, caller)?;
                let who = caller.asker(&asked);
                let how = How {
                    is_on_tick: caller.is_on_tick,
                    ..How::new(&who)
                };
                let page = self.page(&read.page)?;
                if read.with.is_some() && !page.can(UNSAVED) {
                    let text = "nothing on this page is worked out of what is typed";
                    return Err(Refused::new(Reason::Invalid, text));
                }
                page.read(&read, how)?.into_data()
            }
            "list" => {
                let (asked, list): (_, List) = Asked::read(request)?;
                self.can_look(&list.page, caller)?;
                let most = asked.limits.most().rows.min(Limits::new().most().rows);
                self.page(&list.page)?
                    .list(list, most, &caller.asker(&asked))?
                    .into_data()
            }
            "options" => {
                let (asked, options): (_, Options) = Asked::read(request)?;
                let page = self.page(&options.page)?;
                let proposals = page.options(&options, &caller.asker(&asked))?;
                proposals.into_data()
            }
            "check" => {
                let (asked, Check { changes }) = Asked::read(request)?;
                let who = caller.asker(&asked);
                let how = How {
                    is_on_tick: caller.is_on_tick,
                    ..How::new(&who)
                };
                self.check(changes, how)?.into_data()
            }
            "order" => {
                let (_, order): (_, Order) = Asked::read(request)?;
                let progress = self.0.requests.progress(&caller.plugin, &order.id);
                let progress = progress.or_else(|| self.work(&caller.plugin, &order));
                let progress = progress.ok_or_else(|| Refused::not_found("such request"))?;
                progress.into_data()
            }
            "apply" => {
                let apply = |asked: &Asked, wanted, id: &str| self.apply(asked, wanted, id, caller);
                self.once(request, caller, apply)?
            }
            "do" => {
                let press = |asked: &Asked, press: Press, id: &str| match &press.file {
                    Some(file) => self.press_file(&press, file, id, asked, caller),
                    None => self.press(asked, &press, caller),
                };
                self.once(request, caller, press)?
            }
            "import" | "export" if caller.is_on_tick => return Err(in_background()),
            "import" => self.0.files.import(request, &caller.plugin, caller.kind)?,
            "export" => self.0.files.export(request, &caller.plugin, caller.kind)?,
            _ => return Err(Refused::not_found(&format!("function {function}"))),
        })
    }

    /// What a page says of itself, in the language of whoever asks.
    fn translated(&self, mut page: Data) -> Data {
        if let Some(speech) = Speech::now() {
            speech.translate(&self.0.id, &mut page);
        }
        page
    }

    /// For a test of a plugin whose pages can be translated: compares `en_us.json` in this folder,
    /// `lang/pages`, with what the pages say of themselves, and with the variable `UPDATE_PAGES` set
    /// writes it. Translations a plugin brings stand beside it, `de.json`, and
    /// `soulkit::testing::check_languages` checks them like all others. A page whose blocks depend on
    /// what is there, such as worlds, is asked with nothing there.
    ///
    /// ```no_run
    /// # fn check(pages: &soulkit_server::panel::Pages) {
    /// pages.check_texts(concat!(env!("CARGO_MANIFEST_DIR"), "/lang/pages"));
    /// # }
    /// ```
    ///
    /// # Panics
    ///
    /// If the file says something else than the pages.
    pub fn check_texts(&self, folder: impl AsRef<Path>) {
        let pages = self.0.pages.iter();
        let mut all: Vec<_> = pages.map(|page| page.text().into_data()).collect();
        all.push(self.description().into_data());
        speech::compare(&self.0.id, all, folder.as_ref());
    }

    fn description(&self) -> Description {
        let page = |page: &dyn Page| {
            let mut info = page.info().clone();
            let hash = version(Some(&self.translated(page.text().into_data())));
            info.hash = Some(hash.as_str().to_owned());
            info
        };
        let pages = self.0.pages.iter().map(|one| page(&**one));
        let mut description = Description::new(pages.collect());
        if self.0.pages.iter().any(|page| page.has("list")) {
            description.can.push(JUMP.to_owned());
        }
        if ["import", "export"]
            .iter()
            .any(|function| self.0.files.has(function))
        {
            description.can.push(FILES.to_owned());
        }
        for ability in [CHOSEN, UNSAVED] {
            if self.0.pages.iter().any(|page| page.can(ability)) {
                description.can.push(ability.to_owned());
            }
        }
        description
    }

    /// Does what has a number, unless it was done before.
    fn once<Q: Value>(
        &self,
        request: &Data,
        caller: &Caller,
        run: impl FnOnce(&Asked, Q, &str) -> Option<Over>,
    ) -> Result<Data, Refused> {
        let requests = &self.0.requests;
        // First of all: what was done is said even if it were not understood by now.
        if let Some(Data::Text(id)) = request.field("id")
            && let Some(answer) = requests.answer(&caller.plugin, id)
        {
            return Ok(answer);
        }
        // What goes on is known to the plugin alone, also after a crash.
        if let Some(Data::Text(id)) = request.field("id")
            && self.work(&caller.plugin, &Order::new(&**id)).is_some()
        {
            return Ok(Outcome::<Data>::Order(id.clone()).into_data());
        }
        let (asked, wanted) = Asked::read::<Q>(request)?;
        let id = match request.field("id") {
            Some(Data::Text(id)) if (1..=MOST_NAME).contains(&id.chars().count()) => id,
            _ => {
                let text = format!("the id has 1 to {MOST_NAME} letters");
                return Err(Refused::new(Reason::Invalid, text));
            }
        };
        if let Some(answer) = requests.begin(&caller.plugin, id)? {
            return Ok(answer);
        }
        Ok(match run(&asked, wanted, id) {
            Some(over) => requests.end(&caller.plugin, id, over),
            // It may have ended by now.
            None => requests
                .answer(&caller.plugin, id)
                .unwrap_or_else(|| Outcome::<Data>::Order(id.clone()).into_data()),
        })
    }

    /// `None`: it goes on in the background.
    fn apply(&self, asked: &Asked, apply: Apply, id: &str, caller: &Caller) -> Option<Over> {
        let who = caller.asker(asked);
        let how = How {
            is_agreed: apply.asked,
            is_waited_for: asked.by.kind != Asks::Agent,
            is_on_tick: caller.is_on_tick,
            ..How::new(&who)
        };
        let changes = apply.changes;
        let is_file = |change: &Change| self.page(&change.page).is_ok_and(Page::touches_files);
        if !(caller.is_on_tick && changes.iter().any(is_file)) {
            return Some(self.applied(changes, how, caller));
        }
        let (this, by, number) = (self.clone(), caller.clone(), id.to_owned());
        let (is_agreed, is_waited_for) = (how.is_agreed, how.is_waited_for);
        let who = who.clone();
        let speech = Speech::now();
        let task = run_async(move || {
            let _speaking = Speech::begin(speech);
            let how = How {
                is_agreed,
                is_waited_for,
                ..How::new(&who)
            };
            let over = this.applied(changes, how, &by);
            this.0.requests.end(&by.plugin, &number, over);
        });
        let problem = task.err()?;
        let message = Message::new("common.panel.not-now").arg(problem.to_string());
        let refused = no(Reason::Closed, &message);
        Some(over_of(refused.into()))
    }

    fn applied(&self, changes: Vec<Change>, how: How<'_>, caller: &Caller) -> Over {
        let whole = match self.all(changes, how) {
            Ok(whole) => whole,
            Err(Not::No(no)) => return over_of(no),
            Err(Not::Unclear) => {
                let answer = Outcome::<Data>::Unclear.into_data();
                let mut over = Over::new(answer, End::Failed);
                over.text = Some(told(&Message::new("common.panel.not-back")));
                return over;
            }
        };
        self.tell(&whole.done, how.who, caller);
        let mut over = Over::new(Data::Null, End::Done);
        (over.passes, over.unsaved) = (whole.passes, whole.unsaved);
        let is_written = over.passes.is_empty();
        if is_written {
            over.settle();
        }
        let is_saved = is_written && over.end == End::Done;
        over.answer = Outcome::done(whole.done, is_saved).into_data();
        over
    }

    /// Tells what has changed, and who it was.
    fn tell(&self, done: &[Changed], who: &Asker, caller: &Caller) {
        let by = who.by();
        for one in done {
            let mut news = News::new(&*one.page);
            news.object.clone_from(&one.object);
            // An object that is new or gone has changed as a whole.
            let is_part = !one.before.is_empty() || !one.values.is_empty();
            news.paths = is_part.then(|| one.values.keys().cloned().collect());
            news.by = Some(by.clone());
            if caller.gate.as_ref().is_some_and(Gate::logs_changes) {
                let object = one.object.as_deref().unwrap_or_default();
                let paths = news.paths.as_deref().unwrap_or_default().join(", ");
                let (plugin, page) = (&caller.plugin, &one.page);
                let person = who.person.name.as_deref().unwrap_or(who.person.kind.word());
                info!(
                    "the plugin {plugin} has changed the page {page} for {person}: {object:?} {paths}"
                );
            }
            self.changed(news);
        }
    }

    fn check(&self, changes: Vec<Change>, how: How<'_>) -> Result<Checked, Refused> {
        let is_file = |change: &Change| self.page(&change.page).is_ok_and(Page::touches_files);
        if how.is_on_tick && changes.iter().any(is_file) {
            return Err(in_background());
        }
        let how = How {
            is_dry: true,
            ..how
        };
        let whole = match self.all(changes, how) {
            Ok(whole) => whole,
            Err(Not::No(No::Refused(refused))) => return Err(refused),
            Err(Not::No(No::Ask(text))) => return Ok(Checked::Ask(text)),
            Err(Not::Unclear) => return Ok(Checked::Unknown),
        };
        let mut counts = whole.counts.into_iter();
        let would = whole.done.into_iter().map(|one| {
            let mut would = Would::new(one.page, one.object);
            would.counts = counts.next().unwrap_or_default();
            would
        });
        Ok(Checked::Fine(would.collect()))
    }

    /// Does the changes on all their pages, or none.
    fn all(&self, changes: Vec<Change>, how: How<'_>) -> Result<Whole, Not> {
        let most = Limits::new().most().changes;
        let count = changes.len();
        if count > most {
            let message = Message::new("common.panel.most-changes").arg(most);
            return Err(no(Reason::Limit, &message)
                .with("limit", count_of(most))
                .into());
        }
        let mut parts: Vec<Part<'_>> = Vec::new();
        for (index, change) in changes.into_iter().enumerate() {
            change.verify().map_err(|wrong| not_understood(&wrong))?;
            let place = || vec![At::new(index)];
            let page = self.page(&change.page);
            let page = page.map_err(|refused| refused.at_places(place()))?;
            let is_change = change.make.is_none() && change.remove.is_none();
            if is_change && !page.info().allows(&Verb::Change) {
                let refused = no(Reason::Invalid, &Message::new("common.panel.page-locked"));
                return Err(refused.at_places(place()).into());
            }
            // Each page sees what those before it have done, so only neighbours belong together.
            // Settings see nothing of the others, and are changed all at once.
            let is_same = |of: &dyn Page| of.info().id == page.info().id;
            let known = if page.touches_files() {
                parts.iter_mut().find(|(of, _)| is_same(*of))
            } else {
                parts.last_mut().filter(|(of, _)| is_same(*of))
            };
            match known {
                Some((_, part)) => part.push((index, change)),
                None => parts.push((page, vec![(index, change)])),
            }
        }
        // What can fail at the disk comes first, while there is little to take back.
        parts.sort_by_key(|(page, _)| !page.touches_files());
        if how.is_dry || parts.len() > 1 {
            let dry = How {
                is_dry: true,
                ..how
            };
            let whole = Self::looked_at(&parts, count, dry)?;
            if how.is_dry {
                return Ok(whole);
            }
        }
        let mut all = Collected::new(count);
        let mut undo = Vec::new();
        for (page, part) in parts {
            let places: Vec<_> = part.iter().map(|(index, _)| *index).collect();
            match page.apply(part, how) {
                Ok(mut applied) => {
                    undo.extend(applied.undo.take().map(|undo| (&page.info().id, undo)));
                    all.add(&places, applied);
                }
                Err(no) => {
                    let mut is_back = true;
                    for (page, undo) in undo.into_iter().rev() {
                        if !undo() {
                            is_back = false;
                            let what = "taking back a change of a panel";
                            trouble::note(what, &"not all of it");
                            error!("a request has failed, and the page {page} was not taken back");
                        }
                    }
                    return Err(if is_back { no.into() } else { Not::Unclear });
                }
            }
        }
        Ok(all.end())
    }

    /// Whether each part would work. What is wrong and what is asked for is put together.
    fn looked_at(parts: &[Part<'_>], count: usize, how: How<'_>) -> Result<Whole, No> {
        let mut all = Collected::new(count);
        let mut asks = Vec::new();
        let mut wrongs = Wrongs::default();
        let mut first = None;
        let mut earlier = Earlier::default();
        for (page, part) in parts {
            let places: Vec<_> = part.iter().map(|(index, _)| *index).collect();
            let how = How {
                earlier: Some(&earlier),
                ..how
            };
            match page.apply(part.clone(), how) {
                Ok(mut applied) => {
                    let planned = applied.planned.take();
                    all.add(&places, applied);
                    if let Some(planned) = planned {
                        earlier.put(&page.info().id, planned);
                    }
                }
                Err(No::Ask(text)) => asks.push(text),
                Err(No::Refused(refused)) => {
                    wrongs.take(&refused);
                    first.get_or_insert(refused);
                }
            }
        }
        if let Some(first) = first {
            // Both of the kinds that name places; any other one stands for itself.
            let is_placed = matches!(first.reason, Reason::Conflict | Reason::Invalid);
            wrongs
                .end()
                .map_err(|all| if is_placed { all } else { first.clone() })?;
            return Err(first.into());
        }
        if !asks.is_empty() {
            return Err(No::Ask(asks.join("\n")));
        }
        Ok(all.end())
    }

    /// How far work is that goes on by itself.
    fn work(&self, plugin: &str, order: &Order) -> Option<Progress> {
        let mut progress = self.0.works.as_ref()?(plugin, order)?;
        if let (Some(end), None) = (&progress.end, &progress.answer) {
            let text = progress.text.clone().unwrap_or_default();
            progress.answer = Some(match end {
                End::Done => Outcome::done(Pressed::text(text), true).into_data(),
                End::Unsaved => Outcome::done(Pressed::text(text), false).into_data(),
                _ => refused(Refused::new(Reason::Other("failed".to_owned()), text)),
            });
        }
        Some(progress)
    }

    /// `None`: it goes on.
    fn press(&self, asked: &Asked, press: &Press, caller: &Caller) -> Option<Over> {
        let who = caller.asker(asked);
        let how = How {
            is_agreed: press.asked,
            is_on_tick: caller.is_on_tick,
            ..How::new(&who)
        };
        let page = self.page(&press.page).map_err(No::from);
        let did = page.and_then(|page| {
            if press.objects.is_some() == page.is_for_chosen(&press.button) {
                page.press(press, how)
            } else {
                Err(which(press).into())
            }
        });
        self.pressed(press, did, caller)
    }

    /// `None`: it goes on, and from here on the plugin says how far it is.
    fn pressed(&self, press: &Press, did: Result<Did, No>, caller: &Caller) -> Option<Over> {
        let did = match did {
            Ok(did) => did,
            Err(no) => return Some(over_of(no)),
        };
        if caller.gate.as_ref().is_some_and(Gate::logs_changes) {
            let (plugin, page, button) = (&caller.plugin, &press.page, &press.button);
            info!("the plugin {plugin} has pressed {button} on the page {page}");
        }
        let Did::Done(pressed) = did else {
            self.0.requests.leave(&caller.plugin, &press.id);
            return None;
        };
        let page = self.page(&press.page);
        let passes: Vec<_> = page.into_iter().filter_map(Page::pending).collect();
        let answer = Outcome::done(pressed, passes.is_empty()).into_data();
        let mut over = Over::new(answer, End::Done);
        over.passes = passes;
        Some(over)
    }

    /// Does what a file would do, now that somebody has agreed. `None`: it goes on in the background.
    fn press_file(
        &self,
        press: &Press,
        file: &str,
        id: &str,
        asked: &Asked,
        caller: &Caller,
    ) -> Option<Over> {
        if caller.is_on_tick {
            return Some(over_of(in_background().into()));
        }
        if press.objects.is_some() {
            return Some(over_of(which(press).into()));
        }
        let agreed = match self.0.files.agreed(&caller.plugin, press, file) {
            Ok(agreed) => agreed,
            Err(refused) => return Some(over_of(refused.into())),
        };
        let (this, press, id) = (self.clone(), press.clone(), id.to_owned());
        let (caller, by) = (caller.clone(), caller.asker(asked).by());
        let (ended, end) = std::sync::mpsc::channel();
        let mut ending = Ending {
            pages: self.clone(),
            plugin: caller.plugin.clone(),
            id,
            over: None,
        };
        spawn(move || {
            let pressed = agreed.run().map(Did::Done).map_err(No::from);
            if pressed.is_ok() {
                let mut news = News::new(&*press.page);
                news.by = Some(by);
                this.changed(news);
            }
            ending.over = this.pressed(&press, pressed, &caller);
            drop(ending);
            // Nobody may wait any more.
            let _ = ended.send(());
        });
        // Most are done in a moment, and whoever waits for it would have to ask again.
        let _ = end.recv_timeout(super::files::PATIENCE);
        None
    }
}

/// Notes in any case how a request has ended, also if the plugin stumbles in it.
struct Ending {
    pages: Pages,
    plugin: String,
    id: String,
    over: Option<Over>,
}

impl Drop for Ending {
    fn drop(&mut self) {
        let stumbled = || {
            let mut over = Over::new(Outcome::<Data>::Unclear.into_data(), End::Failed);
            over.text = Some(told(&Message::new("common.panel.mistake")));
            over
        };
        let over = self.over.take().unwrap_or_else(stumbled);
        self.pages.0.requests.end(&self.plugin, &self.id, over);
    }
}

pub(super) fn in_background() -> Refused {
    let text = "it can take a while: ask in the background";
    Refused::new(Reason::Busy, text)
}

/// The refusal of a button that is for several objects or not, and was pressed as the other one.
fn which(press: &Press) -> Refused {
    let text = match press.objects {
        Some(_) => "this button is not for several objects",
        None => "this button is for several objects: it does not say which",
    };
    Refused::new(Reason::Invalid, text)
}

fn count_of(most: usize) -> u32 {
    u32::try_from(most).unwrap_or(u32::MAX)
}

fn over_of(no: No) -> Over {
    let answer = match no {
        No::Refused(why) => refused(why),
        No::Ask(text) => Outcome::<Data>::Ask(text).into_data(),
    };
    Over::new(answer, End::Refused)
}

/// The answers of all pages, back in the order of the request.
struct Collected {
    done: Vec<Option<(Changed, BTreeMap<String, soulkit_api::panel::Counts>)>>,
    whole: Whole,
}

impl Collected {
    fn new(count: usize) -> Self {
        Self {
            done: (0..count).map(|_| None).collect(),
            whole: Whole::default(),
        }
    }

    fn add(&mut self, places: &[usize], applied: Applied) {
        let mut counts = applied.counts.into_iter();
        for (index, changed) in places.iter().zip(applied.done) {
            if let Some(place) = self.done.get_mut(*index) {
                *place = Some((changed, counts.next().unwrap_or_default()));
            }
        }
        self.whole.passes.extend(applied.passes);
        self.whole.unsaved.extend(applied.unsaved);
    }

    fn end(self) -> Whole {
        let (done, counts) = self.done.into_iter().flatten().unzip();
        Whole {
            done,
            counts,
            ..self.whole
        }
    }
}
