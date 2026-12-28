//! The files that are on their way.

use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, HashMap};
use std::fmt::{self, Write as _};
use std::fs::{self, File, OpenOptions};
use std::hash::BuildHasher as _;
use std::io::{self, BufWriter, Read, Seek as _, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use sha2::{Digest as _, Sha256};
use soulkit::message::Message;
use soulkit_api::panel::{
    self, Asked, Given, Incoming, MOST_NAME, MOST_PIECE, Outgoing, Piece, Press, Pressed, Preview,
    Taken, Whole, not_understood,
};
use soulkit_api::{Bytes, Reason, Refused, Value as _};
use soulshale_plugin::calls::{Data, PluginKind};
use soulshale_plugin::{Owner, scheduler};

use super::super::Asker;
use super::super::speech::{Speech, no, told};
use super::{Buttons, Download, Export, Import, Plan, Upload, bounds, folder, unwritten};
use crate::target::by_target;

/// So many are on their way at the same time.
const MOST: usize = 16;
/// So long one is kept that nobody asks for.
const KEPT: Duration = Duration::from_hours(1);
/// A file that is given has at most so many bytes.
const MOST_GIVEN: u64 = 256 << 20;
/// How long an answer waits for the plugin, before it says that the plugin is still at it. In the
/// sandbox the plugin does nothing while it waits.
pub(in crate::panel) const PATIENCE: Duration = by_target(Duration::from_secs(1), Duration::ZERO);
const TICK: Duration = Duration::from_millis(50);
/// What our files end with.
const ENDING: &str = ".part";

/// The plugin that asks, and the number it has given.
type Name = (String, String);
/// A page and a block on it.
type Spot = (String, String);

/// All files on their way, and the buttons they are for. Clones share them. [`Panel`](crate::panel::Panel)
/// has one; this is for a plugin that answers the functions of its pages by hand. Nothing of it is
/// for a tick.
///
/// ```no_run
/// # use soulkit_api::{Refused, panel::{Mark, Pressed, Press}};
/// # use soulkit_server::panel::{Buttons, Files, Import, Plan};
/// # use soulkit_server::sdk::calls::{Data, PluginKind};
/// # fn answer(files: &Files, function: &str, request: &Data, press: &Press) -> Result<Data, Refused> {
/// # fn prices(_: String) -> Plan { unimplemented!() }
/// // Once: the button, and its block for the page.
/// let mut buttons = Buttons::default();
/// let block = buttons.import(
///     Import::new("bring", "Import prices", ["csv"], 1 << 20, |file| Ok(prices(file.text()?)))
///         .mark(Mark::Careful),
/// );
/// let files = Files::new([("prices".to_owned(), buttons)], None);
/// // For each call:
/// match function {
///     "import" => files.import(request, "soulpanel", PluginKind::Native),
///     "export" => files.export(request, "soulpanel", PluginKind::Native),
///     // `do` with `file`, once for each number.
///     _ => files.press(press, "soulpanel").map(|_| Data::Null),
/// }
/// # }
/// ```
#[derive(Clone)]
pub struct Files(Arc<Inner>);

struct Inner {
    imports: BTreeMap<Spot, Import>,
    exports: BTreeMap<Spot, Export>,
    /// Where they lie, if that is not in the folder of the plugin.
    folder: Option<PathBuf>,
    /// Ours begin with it, so that those of an earlier start can be told apart.
    start: String,
    state: Mutex<State>,
    /// Told when a plugin has read or made a file.
    ready: Condvar,
}

#[derive(Default)]
struct State {
    all: HashMap<Name, Transfer>,
    count: u64,
    /// Whether a task will look for those that are too old.
    has_task: bool,
}

/// A file on the disk that is deleted when nobody needs it any more.
#[derive(Debug)]
pub(super) struct Temp(PathBuf);

impl Temp {
    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        // What stays behind goes at the next start.
        let _ = fs::remove_file(&self.0);
    }
}

struct Transfer {
    touched: Instant,
    /// Page, object and block.
    place: (String, Option<String>, String),
    /// Of one that comes in: its name and size.
    name: String,
    bytes: u64,
    who: Asker,
    step: Step,
}

enum Step {
    Coming {
        file: File,
        sum: Sha256,
        at: u64,
        temp: Arc<Temp>,
    },
    /// The plugin reads it, with this checksum.
    Reading(String),
    Read(String, Box<Plan>, Upload),
    Making,
    Made(
        File,
        Whole,
        #[expect(dead_code, reason = "it is deleted with this")] Arc<Temp>,
    ),
    /// It came to nothing. Whoever asks again hears the same.
    Failed(Refused),
}

impl fmt::Debug for Files {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let spots = self.0.imports.keys().chain(self.0.exports.keys());
        f.debug_list().entries(spots).finish()
    }
}

impl Files {
    /// The buttons of each page. The files lie in this folder while they are on their way, or in
    /// `.files` in that of the plugin.
    pub fn new(
        pages: impl IntoIterator<Item = (String, Buttons)>,
        folder: Option<PathBuf>,
    ) -> Self {
        let (mut imports, mut exports) = (BTreeMap::new(), BTreeMap::new());
        for (page, buttons) in pages {
            let of = |block| (page.clone(), block);
            imports.extend(buttons.imports.into_iter().map(|(id, one)| (of(id), one)));
            exports.extend(buttons.exports.into_iter().map(|(id, one)| (of(id), one)));
        }
        Self(Arc::new(Inner {
            imports,
            exports,
            folder,
            start: format!("{:016x}-", RandomState::new().hash_one(())),
            state: Mutex::default(),
            ready: Condvar::new(),
        }))
    }

    /// Whether it needs `import`, `export` or `do`.
    pub fn has(&self, function: &str) -> bool {
        match function {
            "import" | "do" => !self.0.imports.is_empty(),
            "export" => !self.0.exports.is_empty(),
            _ => false,
        }
    }

    /// Deletes what a crash has left behind, in the background. In `load`.
    pub fn clean(&self) {
        if self.0.imports.is_empty() && self.0.exports.is_empty() {
            return;
        }
        let inner = Arc::clone(&self.0);
        spawn(move || {
            let Ok(all) = inner
                .folder()
                .and_then(|folder| fs::read_dir(folder).map_err(|why| unwritten(&why)))
            else {
                return;
            };
            for file in all.flatten() {
                let name = file.file_name();
                let name = name.to_string_lossy();
                if name.ends_with(ENDING) && !name.starts_with(&inner.start) {
                    // The next start tries again.
                    let _ = fs::remove_file(file.path());
                }
            }
        });
    }

    /// The answer of `import`, away from the tick.
    pub fn import(&self, request: &Data, plugin: &str, kind: PluginKind) -> Result<Data, Refused> {
        let (asked, import): (_, panel::Import) = Asked::read(request)?;
        import.verify().map_err(|wrong| not_understood(&wrong))?;
        let who = Asker::new(plugin.to_owned(), kind, asked.by);
        let name = (who.plugin.clone(), number(import.id)?);
        if let Some(file) = import.begin {
            return self.begin(name, file, who).map(Taken::into_data);
        }
        if let Some(piece) = import.piece {
            return self.piece(&name, &piece).map(Taken::into_data);
        }
        if let Some(checksum) = import.checksum {
            return self.end(&name, &checksum).map(Taken::into_data);
        }
        self.0.state().all.remove(&name);
        Ok(Taken::new(0).into_data())
    }

    /// The answer of `export`, away from the tick.
    pub fn export(&self, request: &Data, plugin: &str, kind: PluginKind) -> Result<Data, Refused> {
        let (asked, export): (_, panel::Export) = Asked::read(request)?;
        export.verify().map_err(|wrong| not_understood(&wrong))?;
        let who = Asker::new(plugin.to_owned(), kind, asked.by);
        let name = (who.plugin.clone(), number(export.id)?);
        if let Some(file) = export.begin {
            self.make(name, file, who)?;
            return Ok(Given::new().into_data());
        }
        if let Some(at) = export.at {
            return self.give(&name, at).map(Given::into_data);
        }
        self.0.state().all.remove(&name);
        Ok(Given::new().into_data())
    }

    fn begin(&self, name: Name, file: Incoming, who: Asker) -> Result<Taken, Refused> {
        if let Some(transfer) = self.0.state().all.get(&name) {
            return transfer.taken();
        }
        let import = self.0.imports.get(&(file.page.clone(), file.block.clone()));
        let import = import.ok_or_else(|| Refused::not_found(&format!("block {}", file.block)))?;
        let is_odd = |letter: char| letter.is_control() || bounds::turns(letter);
        if file.name.chars().count() > 255 || file.name.contains(is_odd) {
            return Err(no(Reason::Invalid, &Message::new("common.panel.file.name")));
        }
        import
            .block
            .check_file(&file.name, file.bytes)
            .map_err(|why| no(Reason::Invalid, &why))?;
        let (temp, on_disk) = self.0.temp()?;
        let step = Step::Coming {
            file: on_disk,
            sum: Sha256::new(),
            at: 0,
            temp: Arc::new(temp),
        };
        let place = (file.page, file.object, file.block);
        self.add(
            name,
            Transfer::new(place, (file.name, file.bytes), who, step),
        )?;
        Ok(Taken::new(0))
    }

    fn piece(&self, name: &Name, piece: &Piece) -> Result<Taken, Refused> {
        let mut state = self.0.state();
        let transfer = state.get(name)?;
        let announced = transfer.bytes;
        let Step::Coming { file, sum, at, .. } = &mut transfer.step else {
            return transfer.taken();
        };
        // Sent twice, since the answer was lost, or out of turn: whoever sends goes on from here.
        if piece.at != *at {
            return Ok(Taken::new(*at));
        }
        let bytes = &piece.bytes.0;
        let after = *at + u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let failure = if bytes.is_empty() || bytes.len() > MOST_PIECE {
            let text = format!("a piece has 1 to {MOST_PIECE} bytes");
            return Err(Refused::new(Reason::Invalid, text));
        } else if after > announced {
            no(Reason::Invalid, &Message::new("common.panel.file.more"))
        } else if let Err(why) = file.write_all(bytes) {
            unwritten(&why)
        } else {
            sum.update(bytes);
            *at = after;
            return Ok(Taken::new(after));
        };
        transfer.step = Step::Failed(failure.clone());
        Err(failure)
    }

    fn end(&self, name: &Name, checksum: &str) -> Result<Taken, Refused> {
        let mut state = self.0.state();
        let transfer = state.get(name)?;
        let invalid = |key: &'static str| no(Reason::Invalid, &Message::new(key));
        match &mut transfer.step {
            Step::Coming { at, .. } if *at < transfer.bytes => {
                return Err(invalid("common.panel.file.missing"));
            }
            Step::Coming { sum, temp, .. } => {
                let found = hex(&std::mem::take(sum).finalize());
                if !found.eq_ignore_ascii_case(checksum) {
                    let failure = invalid("common.panel.file.damaged");
                    transfer.step = Step::Failed(failure.clone());
                    return Err(failure);
                }
                let (page, object, block) = &transfer.place;
                let upload = Upload {
                    name: transfer.name.clone(),
                    bytes: transfer.bytes,
                    object: object.clone(),
                    who: transfer.who.clone(),
                    temp: Arc::clone(temp),
                };
                let import = self.0.imports.get(&(page.clone(), block.clone()));
                let import = import.ok_or_else(|| Refused::not_found("such block"))?;
                let reads = Arc::clone(&import.reads);
                // This closes the file.
                transfer.step = Step::Reading(found.clone());
                let ending = Ending::new(Arc::clone(&self.0), name.clone());
                drop(state);
                spawn(move || {
                    ending.end(match reads(&upload) {
                        Ok(plan) => Step::Read(found, Box::new(plan), upload),
                        Err(refused) => Step::Failed(refused),
                    });
                });
            }
            Step::Reading(sum) | Step::Read(sum, ..) if !sum.eq_ignore_ascii_case(checksum) => {
                return Err(invalid("common.panel.file.other"));
            }
            _ => drop(state),
        }
        self.wait(name).get(name)?.taken()
    }

    /// Waits a moment for the plugin, if it is at work on this file.
    fn wait(&self, name: &Name) -> MutexGuard<'_, State> {
        let is_at_work = |state: &mut State| {
            let transfer = state.all.get(name);
            transfer.is_some_and(|one| matches!(one.step, Step::Reading(_) | Step::Making))
        };
        let waited = self
            .0
            .ready
            .wait_timeout_while(self.0.state(), PATIENCE, is_at_work);
        waited.unwrap_or_else(PoisonError::into_inner).0
    }

    /// Does what a file would do, now that a person has agreed: the answer of a `do` with `file`. It
    /// can be asked for once, so the plugin remembers what the number of the request was answered.
    pub fn press(&self, press: &Press, plugin: &str) -> Result<Pressed, Refused> {
        let file = press.file.as_deref();
        let file = file.ok_or_else(|| Refused::new(Reason::Invalid, "it needs a file"))?;
        self.agreed(plugin, press, file)?.run()
    }

    /// The plan of a file that was agreed to. It is out of here then, and gone after that.
    pub(in crate::panel) fn agreed(
        &self,
        plugin: &str,
        press: &Press,
        id: &str,
    ) -> Result<Agreed, Refused> {
        let mut state = self.0.state();
        let name = (plugin.to_owned(), id.to_owned());
        let transfer = state.get(&name)?;
        let (page, object, block) = &transfer.place;
        if (page, object, block) != (&press.page, &press.object, &press.button) {
            return Err(gone());
        }
        if !press.values.is_empty() {
            return Err(Refused::new(Reason::Invalid, "this button has no fields"));
        }
        match &transfer.step {
            Step::Read(..) => {}
            Step::Failed(refused) => return Err(refused.clone()),
            _ => {
                return Err(no(Reason::Busy, &Message::new("common.panel.file.unseen")));
            }
        }
        match state.all.remove(&name).map(|transfer| transfer.step) {
            Some(Step::Read(_, plan, upload)) => Ok(Agreed(*plan, upload)),
            _ => Err(gone()),
        }
    }

    fn make(&self, name: Name, file: Outgoing, who: Asker) -> Result<(), Refused> {
        if self.0.state().all.contains_key(&name) {
            return Ok(());
        }
        let export = self.0.exports.get(&(file.page.clone(), file.block.clone()));
        let export = export.ok_or_else(|| Refused::not_found(&format!("block {}", file.block)))?;
        let writes = Arc::clone(&export.writes);
        let title = export.name.clone();
        let object = file.object.clone();
        let place = (file.page, file.object, file.block);
        let transfer = Transfer::new(place, (String::new(), 0), who.clone(), Step::Making);
        self.add(name.clone(), transfer)?;
        let ending = Ending::new(Arc::clone(&self.0), name);
        spawn(move || {
            let made = ending.inner.temp().and_then(|(temp, file)| {
                let mut file = Counted::new(BufWriter::new(file));
                let mut download = Download {
                    file: &mut file,
                    object: object.as_deref(),
                    who: &who,
                };
                writes(&mut download)?;
                let (file, bytes, checksum) = file.end().map_err(|why| unwritten(&why))?;
                let whole = Whole {
                    name: title,
                    bytes,
                    checksum,
                };
                Ok(Step::Made(file, whole, Arc::new(temp)))
            });
            ending.end(made.unwrap_or_else(Step::Failed));
        });
        Ok(())
    }

    fn give(&self, name: &Name, at: u64) -> Result<Given, Refused> {
        let mut state = self.wait(name);
        let (file, whole) = match &mut state.get(name)?.step {
            Step::Made(file, whole, _) => (file, whole),
            Step::Failed(refused) => return Err(refused.clone()),
            Step::Making => return Ok(Given::new()),
            _ => return Err(gone()),
        };
        let mut piece = Vec::new();
        if at < whole.bytes {
            let read = file.seek(SeekFrom::Start(at)).and_then(|_| {
                let most = u64::try_from(MOST_PIECE).unwrap_or(u64::MAX);
                Read::by_ref(file).take(most).read_to_end(&mut piece)
            });
            read.map_err(|why| {
                let message = Message::new("common.panel.file.unread").arg(why.to_string());
                no(Reason::Closed, &message)
            })?;
        }
        let mut given = Given::new();
        (given.file, given.piece) = (Some(whole.clone()), Some(Bytes(piece)));
        Ok(given)
    }

    fn add(&self, name: Name, transfer: Transfer) -> Result<(), Refused> {
        let mut state = self.0.state();
        state.sweep(Instant::now());
        if state.all.len() >= MOST {
            return Err(no(Reason::Busy, &Message::new("common.panel.file.many")));
        }
        state.all.insert(name, transfer);
        let has_task = std::mem::replace(&mut state.has_task, true);
        drop(state);
        if !has_task {
            self.0.look_later(KEPT);
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn sweep(&self, now: Instant) {
        self.0.state().sweep(now);
    }
}

/// What a file would do, now that a person has agreed.
pub(in crate::panel) struct Agreed(Plan, Upload);

impl Agreed {
    pub(in crate::panel) fn run(self) -> Result<Pressed, Refused> {
        (self.0.run)(&self.1)
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn folder(&self) -> Result<PathBuf, Refused> {
        self.folder.clone().map_or_else(folder, Ok)
    }

    /// A new file under a name of our own.
    fn temp(&self) -> Result<(Temp, File), Refused> {
        let folder = self.folder()?;
        let count = {
            let mut state = self.state();
            state.count += 1;
            state.count
        };
        let path = folder.join(format!("{}{count}{ENDING}", self.start));
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        // Other users of the machine have no part in it, whatever may be in there.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let made = fs::create_dir_all(&folder).and_then(|()| options.open(&path));
        Ok((Temp(path), made.map_err(|why| unwritten(&why))?))
    }

    /// The plugin is done with a file, unless that was given up meanwhile.
    fn ended(&self, name: &Name, step: Step) {
        if let Some(transfer) = self.state().all.get_mut(name) {
            transfer.step = step;
            transfer.touched = Instant::now();
        }
        self.ready.notify_all();
    }

    fn look_later(self: &Arc<Self>, delay: Duration) {
        let ticks = u64::try_from(delay.as_millis() / TICK.as_millis()).unwrap_or(u64::MAX) + 1;
        let this = Arc::downgrade(self);
        let task = scheduler::run_on(Owner::Background, ticks, move |_| {
            if let Some(this) = this.upgrade() {
                let next = {
                    let mut state = this.state();
                    let next = state.sweep(Instant::now());
                    state.has_task = next.is_some();
                    next
                };
                if let Some(delay) = next {
                    this.look_later(delay);
                }
            }
            Ok(())
        });
        if task.is_err() {
            // The next file tries again, and those that are too old go then as well.
            self.state().has_task = false;
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        let state = self.state.get_mut().unwrap_or_else(PoisonError::into_inner);
        if state.count > 0 {
            state.all.clear();
            if let Ok(folder) = self.folder() {
                // Only if nothing is in it.
                let _ = fs::remove_dir(folder);
            }
        }
    }
}

impl State {
    /// One that somebody asks for, which keeps it.
    fn get(&mut self, name: &Name) -> Result<&mut Transfer, Refused> {
        let transfer = self.all.get_mut(name);
        let transfer = transfer.ok_or_else(gone)?;
        transfer.touched = Instant::now();
        Ok(transfer)
    }

    /// Lets go of those nobody has asked for in a long time. Answers when to look again.
    fn sweep(&mut self, now: Instant) -> Option<Duration> {
        let age = |one: &Transfer| now.saturating_duration_since(one.touched);
        self.all.retain(|_, one| age(one) < KEPT);
        let oldest = self.all.values().map(age).max()?;
        Some(KEPT.saturating_sub(oldest))
    }
}

impl Transfer {
    fn new(
        place: (String, Option<String>, String),
        (name, bytes): (String, u64),
        who: Asker,
        step: Step,
    ) -> Self {
        Self {
            touched: Instant::now(),
            place,
            name,
            bytes,
            who,
            step,
        }
    }

    fn taken(&self) -> Result<Taken, Refused> {
        match &self.step {
            Step::Coming { at, .. } => Ok(Taken::new(*at)),
            Step::Reading(_) => Ok(Taken::new(self.bytes)),
            Step::Read(_, plan, _) => {
                let mut taken = Taken::new(self.bytes);
                taken.preview = Some(Preview::clone(&plan.preview));
                Ok(taken)
            }
            Step::Failed(refused) => Err(refused.clone()),
            Step::Making | Step::Made(..) => Err(gone()),
        }
    }
}

/// Runs this on another thread, or at once where there is no server.
pub(in crate::panel) fn spawn(job: impl FnOnce() + Send + 'static) {
    let speech = Speech::now();
    let job = move || {
        let _speaking = Speech::begin(speech);
        job();
    };
    let job = Arc::new(Mutex::new(Some(job)));
    let later = Arc::clone(&job);
    if scheduler::run_async(move || run(&later)).is_err() {
        run(&job);
    }
}

fn run(job: &Mutex<Option<impl FnOnce()>>) {
    let job = job.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(job) = job {
        job();
    }
}

/// Says in any case that the plugin is done with a file, also if it stumbles over what is in it.
struct Ending {
    inner: Arc<Inner>,
    name: Name,
    step: Option<Step>,
}

impl Ending {
    const fn new(inner: Arc<Inner>, name: Name) -> Self {
        let step = None;
        Self { inner, name, step }
    }

    fn end(mut self, step: Step) {
        self.step = Some(step);
    }
}

impl Drop for Ending {
    fn drop(&mut self) {
        let mistake = || {
            Step::Failed(no(
                Reason::Closed,
                &Message::new("common.panel.file.mistake"),
            ))
        };
        let step = self.step.take().unwrap_or_else(mistake);
        self.inner.ended(&self.name, step);
    }
}

/// The file is not on its way any more, or was meant for something else.
fn gone() -> Refused {
    let mut refused = Refused::not_found("such file");
    refused.text = told(&Message::new("common.panel.file.gone"));
    refused
}

fn number(id: String) -> Result<String, Refused> {
    if (1..=MOST_NAME).contains(&id.chars().count()) {
        return Ok(id);
    }
    let text = format!("the id has 1 to {MOST_NAME} letters");
    Err(Refused::new(Reason::Invalid, text))
}

pub(super) fn hex(bytes: &[u8]) -> String {
    let mut text = String::new();
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// Counts what is written, and makes its checksum.
struct Counted {
    file: BufWriter<File>,
    sum: Sha256,
    bytes: u64,
}

impl Counted {
    fn new(file: BufWriter<File>) -> Self {
        Self {
            file,
            sum: Sha256::new(),
            bytes: 0,
        }
    }

    fn end(self) -> io::Result<(File, u64, String)> {
        let file = self
            .file
            .into_inner()
            .map_err(io::IntoInnerError::into_error)?;
        Ok((file, self.bytes, hex(&self.sum.finalize())))
    }
}

impl Write for Counted {
    fn write(&mut self, content: &[u8]) -> io::Result<usize> {
        let count = self.file.write(content)?;
        self.sum.update(content.get(..count).unwrap_or(content));
        self.bytes += u64::try_from(count).unwrap_or(u64::MAX);
        if self.bytes > MOST_GIVEN {
            return Err(io::Error::other("it is too long"));
        }
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}
