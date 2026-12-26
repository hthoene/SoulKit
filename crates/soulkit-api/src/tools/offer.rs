//! Offering functions to agents.

use std::collections::BTreeSet;
use std::fmt;

use soulshale_plugin::calls::{ApiHandle, Call, Data, PluginKind};
use soulshale_plugin::{Ctx, Load, Mode, Result as SdkResult, Serialized};

use super::more::{Follows, HAPPENED, More, reads};
use super::{
    Bound, By, Caller, Description, Feed, Follow, Instead, Kind, MOST_BYTES, MOST_GUIDE, MOST_MORE,
    MOST_TOOLS, NAME, ORDER, Progress, Prompt, Resource, Tool, Unsigned, VERSION, is_text,
    plain_name, unsigned,
};
use crate::extension::{DESCRIBE, name};
use crate::function::Access;
use crate::offer::{Offer, Threading, Watch};
use crate::refused::Refused;
use crate::value::{Fields, Unknown, Value, Wrong};

/// The functions a plugin is about to offer to agents, each with what it does. In `load`. Without
/// anybody who reads them nothing happens.
///
/// Who may call a function follows from its [class](Tool::access), so nobody can forget it.
#[must_use = "functions are offered only once `register` is called"]
pub struct Tools<'l, P: 'static, M: Mode<P> = Serialized> {
    offer: Offer<'l, P, M>,
    description: Description,
    /// The first mistake.
    wrong: Option<Wrong>,
}

impl<P: 'static, M: Mode<P>> fmt::Debug for Tools<'_, P, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.description.fmt(f)
    }
}

impl<'l, P: Send + 'static, M: Threading<P>> Tools<'l, P, M> {
    /// Functions of the plugin with this id, which is this one.
    pub fn new(load: &'l mut Load<P, M>, plugin: &str) -> Self {
        Self {
            offer: Offer::new(load, &name(plugin, NAME), VERSION),
            description: Description {
                tools: Vec::new(),
                guide: None,
                resources: Vec::new(),
                prompts: Vec::new(),
                events: Vec::new(),
            },
            wrong: None,
        }
    }

    /// Says how the functions work together, in at most 4000 letters.
    pub fn guide(mut self, guide: impl Into<String>) -> Self {
        self.description.guide = Some(guide.into());
        self
    }

    /// Sees every call of the functions added from now on.
    pub fn watched(mut self, watch: impl Watch) -> Self {
        self.offer = self.offer.watched(watch);
        self
    }

    /// Answers in the background, as [`Offer::in_background`]: for functions that take their time.
    pub fn in_background(mut self) -> Self {
        self.offer = self.offer.in_background();
        self
    }

    /// Adds a function. The fields of `I` and `O` with their comments become the description of what
    /// it takes and answers. It answers at once: no files, no waiting.
    pub fn add<I: Fields, O: Fields>(
        mut self,
        tool: Tool,
        run: impl Fn(M::This<'_>, &Ctx<'_>, I) -> Result<O, Instead> + Send + Sync + 'static,
    ) -> Self {
        if tool.preview || !tool.heeds.is_empty() {
            let wrong = Wrong::new("a function with a preview or bounds is added with `add_by`");
            self.wrong.get_or_insert(wrong.within(&tool.name));
        }
        self.add_by(tool, move |this, ctx, _, input| run(this, ctx, input))
    }

    /// Adds a function that wants to know who calls, or whether a person has agreed.
    pub fn add_by<I: Fields, O: Fields>(
        mut self,
        tool: Tool,
        run: impl Fn(M::This<'_>, &Ctx<'_>, &Caller<'_>, I) -> Result<O, Instead>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        let tool = tool.of::<I, O>();
        let knows = Knows::of(&tool);
        self.offer = self
            .offer
            .named(&tool.name, tool.access(), move |this, ctx, call| {
                let (caller, input) = asked(call, &knows)?;
                Ok(run(this, ctx, &caller, input)?.into_data())
            });
        self.description.tools.push(tool);
        self
    }

    /// Says how far the orders are that the functions have answered with [`Instead::Order`], and stops
    /// one if [`Follow::cancel`] is set. An id it does not know is refused with
    /// [`Refused::not_found`]. Whoever follows an order asks about once a second, and once more for
    /// its end, so keep that for some minutes. Whether the one who asks may know of the order is for
    /// the plugin to say; nobody in a sandbox gets here unless the operator allows it.
    pub fn orders(
        mut self,
        run: impl Fn(M::This<'_>, &Ctx<'_>, &Caller<'_>, Follow) -> Result<Progress, Instead>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        self.offer = self
            .offer
            .named(ORDER, Access::Change, move |this, ctx, call| {
                let (caller, follow) = asked(call, &Knows::nothing(Access::Change))?;
                Ok(run(this, ctx, &caller, follow)?.into_data())
            });
        self
    }

    /// Adds something to read by an address, which one of the functions answers.
    pub fn resource(mut self, resource: Resource) -> Self {
        self.description.resources.push(resource);
        self
    }

    /// Adds a ready-made task.
    pub fn prompt(mut self, prompt: Prompt) -> Self {
        self.description.prompts.push(prompt);
        self
    }

    /// Lets agents wait for events of these kinds, which the plugin tells the feed. Whoever asks for
    /// them is a reader that lets each agent hear only what it may.
    pub fn events(mut self, kinds: impl IntoIterator<Item = Kind>, feed: &Feed) -> Self {
        let feed = feed.clone();
        let news = move |_: M::This<'_>, _: &Ctx<'_>, call: &Call<'_>| {
            let follows = Follows::read(call.data(), Unknown::Skipped)?;
            Ok(feed.news(follows.after).into_data())
        };
        self.offer = self.offer.named(HAPPENED, Access::Restricted, news);
        self.description.events.extend(kinds);
        self
    }

    /// Offers the functions, until the plugin stops or withdraws them. A mistake in a description
    /// is an error here, so that its author sees it first.
    pub fn register(self) -> SdkResult<ApiHandle> {
        let Self {
            offer,
            description,
            wrong,
        } = self;
        wrong.map_or(Ok(()), Err)?;
        verify(&description)?;
        // Seldom asked for, and as `Data` it takes several times the memory.
        let description = description.into_data().encode()?.into_boxed_slice();
        let describe =
            move |_: M::This<'_>, _: &Ctx<'_>, _: &Call<'_>| Ok(Data::decode(&description)?);
        offer.named(DESCRIBE, Access::Open, describe).register()
    }
}

/// What a function understands of who asks.
pub(super) struct Knows {
    pub access: Access,
    pub preview: bool,
    pub heeds: Vec<Bound>,
}

impl Knows {
    fn of(tool: &Tool) -> Self {
        Self {
            access: tool.access(),
            preview: tool.preview,
            heeds: tool.heeds.clone(),
        }
    }

    const fn nothing(access: Access) -> Self {
        Self {
            access,
            preview: false,
            heeds: Vec::new(),
        }
    }

    /// Refuses what the function would pass over.
    fn check(&self, by: &By, later: Option<&str>) -> Result<(), Refused> {
        if by.preview && !self.preview {
            let text = "this function cannot say beforehand what it would do";
            return Err(Refused::new("no-preview".into(), text));
        }
        let bounds = [
            (Bound::Player, by.player.is_some()),
            (Bound::Area, by.area.is_some()),
            (Bound::Blocks, by.blocks.is_some()),
        ];
        let mut unknown = bounds.into_iter();
        let unknown = unknown.find(|(bound, is_set)| *is_set && !self.heeds.contains(bound));
        let unknown = unknown.as_ref().map(|(bound, _)| bound.word()).or(later);
        unknown.map_or(Ok(()), |word| {
            let text = format!("this function cannot keep to the {word} of a call");
            Err(Refused::new("not-heeded".into(), text))
        })
    }
}

/// Who calls, and what for.
fn asked<'c, I: Value>(call: &'c Call<'_>, knows: &Knows) -> Result<(Caller<'c>, I), Instead> {
    // The server lets a sandbox call everything open, so its word counts for nothing there.
    let is_trusted = knows.access != Access::Open || call.caller_kind() != PluginKind::Sandboxed;
    let (by, input) = read(call.data(), is_trusted, knows)?;
    let caller = Caller {
        plugin: call.caller(),
        agent: by.agent,
        confirmed: by.confirmed,
        preview: by.preview,
        player: by.player,
        area: by.area,
        blocks: by.blocks,
    };
    Ok((caller, input))
}

pub(super) fn read<I: Value>(
    request: &Data,
    is_trusted: bool,
    knows: &Knows,
) -> Result<(By, I), Instead> {
    let Some(Unsigned { input, by, later }) = unsigned(request)? else {
        return Ok((By::agent(None), I::read(request, Unknown::Refused)?));
    };
    knows.check(&by, later.as_deref())?;
    let by = if is_trusted {
        by
    } else {
        // What bounds a call counts from everybody.
        By {
            agent: None,
            confirmed: false,
            player: None,
            ..by
        }
    };
    Ok((by, I::read(&input, Unknown::Refused)?))
}

/// What is wrong with a description of ours.
pub(super) fn verify(description: &Description) -> Result<(), Wrong> {
    let Description {
        tools,
        guide,
        resources,
        prompts,
        events,
    } = description;
    let mut names = BTreeSet::new();
    for tool in tools {
        let checked = tool.verify().and_then(|()| {
            let is_new = names.insert(tool.plain_name());
            is_new.then_some(()).ok_or_else(twice)
        });
        checked.map_err(|wrong| wrong.within(&tool.name))?;
    }
    verify_more(resources, tools)?;
    verify_more(prompts, tools)?;
    verify_more(events, tools)?;
    if let Some(guide) = guide {
        is_text(guide, MOST_GUIDE).map_err(|wrong| wrong.within("guide"))?;
    }
    if tools.len() > MOST_TOOLS {
        let count = tools.len();
        return Err(Wrong::new(format!(
            "{count} functions, at most {MOST_TOOLS}"
        )));
    }
    is_small(description.size())
}

fn verify_more<T: More>(all: &[T], tools: &[Tool]) -> Result<(), Wrong> {
    let mut names = BTreeSet::new();
    for one in all {
        let checked = one.verify(&reads(tools)).and_then(|()| {
            let is_new = names.insert(plain_name(one.name()));
            is_new.then_some(()).ok_or_else(twice)
        });
        checked.map_err(|wrong| wrong.within(one.name()).within(T::LIST))?;
    }
    if all.len() > MOST_MORE {
        return Err(too_many().within(T::LIST));
    }
    Ok(())
}

pub(super) fn too_many() -> Wrong {
    Wrong::new(format!("a plugin has at most {MOST_MORE}"))
}

pub(super) fn twice() -> Wrong {
    Wrong::new("another one has this name; for agents `.`, `-` and `_` are the same")
}

pub(super) fn is_small(bytes: usize) -> Result<(), Wrong> {
    if bytes > MOST_BYTES {
        let what = format!("the description has {bytes} bytes, at most {MOST_BYTES}");
        return Err(Wrong::new(what));
    }
    Ok(())
}
