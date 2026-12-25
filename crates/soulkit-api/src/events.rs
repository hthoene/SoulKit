//! Events plugins tell each other.

use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;

use soulshale_plugin::{Ctx, Event as _, Load, Mode, Result as SdkResult, Subscription};

use crate::value::{Fields, Unknown, Value, Wrong};

/// An event of a plugin: its name and what it says (`E`). The crate for others holds it as a
/// constant, and the plugin itself publishes the same one.
///
/// ```no_run
/// use soulkit_api::{Event, record};
/// use soulshale_plugin::prelude::*;
///
/// record! {
///     /// An animal was born.
///     pub struct Born {
///         /// What kind.
///         kind: String,
///     }
/// }
///
/// const BORN: Event<Born> = Event::new("zoo:born", "An animal was born.");
///
/// struct News;
///
/// impl Plugin for News {
///     fn load(load: &mut Load<Self>) -> Result<Self> {
///         BORN.listen(load, |_, _, born| {
///             soulshale_plugin::info!("a little {}!", born.kind);
///             Ok(())
///         })?;
///         Ok(Self)
///     }
/// }
/// # fn main() {}
/// ```
///
/// There are two forms, and a listener sees no difference:
///
/// | | [`new`](Self::new) | [`of_lines`](Self::of_lines) |
/// |---|---|---|
/// | data | fields | lines of `key=value` |
/// | told with | [`publish`](Self::publish) | `LineEvent` of `soulkit-server` |
///
/// The second one is for events that were there before the server knew fields. Of both only genuine
/// ones are heard: those of the plugin whose id the name begins with.
///
/// Plugins in Java and other languages read fields only. So an event with lines can have a second name
/// under which it is told [with fields](Self::and_fields) as well.
pub struct Event<E> {
    name: &'static str,
    about: &'static str,
    /// Reads the lines, if it has some.
    lines: Option<Read<E>>,
    /// The name under which an event with lines is told with fields.
    fields: Option<&'static str>,
    _type: PhantomData<fn() -> E>,
}

/// Reads an event from its lines.
type Read<E> = fn(&Lines<'_>) -> Result<E, Wrong>;

impl<E> Clone for Event<E> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<E> Copy for Event<E> {}

impl<E> fmt::Debug for Event<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Event").field(&self.name).finish()
    }
}

impl<E: Fields> Event<E> {
    /// An event with fields.
    pub const fn new(name: &'static str, about: &'static str) -> Self {
        Self {
            name,
            about,
            lines: None,
            fields: None,
            _type: PhantomData,
        }
    }

    /// The same event with lines, which is told with fields under this name as well:
    /// `BothForms` of `soulkit-server` does both. A plugin listens to one of the two.
    #[must_use]
    pub const fn and_fields(self, name: &'static str) -> Self {
        Self {
            fields: Some(name),
            ..self
        }
    }
}

impl<E> Event<E> {
    /// An event with lines, and how to read them.
    pub const fn of_lines(name: &'static str, about: &'static str, read: Read<E>) -> Self {
        Self {
            name,
            about,
            lines: Some(read),
            fields: None,
            _type: PhantomData,
        }
    }

    /// Its name, `zoo:born`.
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The event an event with lines is under its [other name](Self::and_fields), if it has one.
    #[must_use]
    pub const fn with_fields(&self) -> Option<Self> {
        match self.fields {
            Some(name) => Some(Self {
                name,
                lines: None,
                fields: None,
                ..*self
            }),
            None => None,
        }
    }

    /// What these lines say, if it is an event with lines.
    pub fn read(&self, lines: &Lines<'_>) -> Result<E, Wrong> {
        let read = self.lines.ok_or_else(|| Wrong::new("it has no lines"))?;
        read(lines)
    }

    /// When it comes.
    pub const fn about(&self) -> &'static str {
        self.about
    }
}

impl<E: Value + 'static> Event<E> {
    /// Hears the event. In `load`. What a call of this plugin causes in the other one is not told:
    /// the answer of the call says it.
    pub fn listen<P: Send + 'static, M: Mode<P>>(
        &self,
        load: &mut Load<P, M>,
        handler: impl Fn(M::This<'_>, &Ctx<'_>, &mut Heard<E>) -> SdkResult<()> + Send + Sync + 'static,
    ) -> SdkResult<Subscription> {
        let Some(read) = self.lines else {
            return load.on_plugin_event(self.name, move |this, ctx, event| {
                let says = E::read(event.data(), Unknown::Skipped)?;
                let mut heard = Heard::new(says, event.is_cancelled());
                let done = handler(this, ctx, &mut heard);
                if heard.cancels {
                    event.cancel();
                }
                done
            });
        };
        let on = load.on_custom(self.name)?;
        let name = self.name;
        on.handle(move |this, ctx, event| {
            if !is_genuine(name, event.source()) {
                return Ok(());
            }
            let says = read(&Lines::new(event.data())?)?;
            let mut heard = Heard::new(says, event.is_cancelled());
            let done = handler(this, ctx, &mut heard);
            if heard.cancels {
                event.cancel();
            }
            done
        })
    }

    /// Tells an event with fields to all who listen, on this thread. Answers whether somebody has
    /// cancelled it. Its name has to begin with the plugin's id. Never with a lock held.
    pub fn publish(&self, ctx: &Ctx<'_>, says: E) -> SdkResult<bool> {
        ctx.publish(self.name, says.into_data())
    }
}

/// Whether an event comes from the plugin whose id its name begins with. The server says who fired it.
fn is_genuine(name: &str, source: &str) -> bool {
    name.split_once(':').is_some_and(|(id, _)| id == source)
}

/// An event that has come. It gives the fields of what was said.
#[derive(Debug)]
pub struct Heard<E> {
    says: E,
    was_cancelled: bool,
    cancels: bool,
}

impl<E> Heard<E> {
    const fn new(says: E, was_cancelled: bool) -> Self {
        Self {
            says,
            was_cancelled,
            cancels: false,
        }
    }

    /// Cancels it. What that means says the plugin that asks.
    pub const fn cancel(&mut self) {
        self.cancels = true;
    }

    /// Whether somebody has cancelled it.
    pub const fn is_cancelled(&self) -> bool {
        self.was_cancelled || self.cancels
    }
}

impl<E> Deref for Heard<E> {
    type Target = E;

    fn deref(&self) -> &E {
        &self.says
    }
}

/// The data of an event with lines of `key=value`. In a value `\n` stands for the end of a line and
/// `\\` for `\`.
///
/// ```
/// use soulkit_api::Lines;
///
/// let lines = Lines::new(b"region=spawn\nflag.pvp=deny\nflag.greeting=Hello\\nthere\n")?;
/// assert_eq!(lines.get("region").as_deref(), Some("spawn"));
/// assert_eq!(lines.need("world").unwrap_err().to_string(), "the field world: it is missing");
/// let flags: Vec<_> = lines.behind("flag.").collect();
/// assert_eq!(flags[1], ("greeting", "Hello\nthere".to_owned()));
/// # Ok::<(), soulkit_api::Wrong>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Lines<'a>(&'a str);

impl<'a> Lines<'a> {
    /// The lines in the data of an event.
    pub fn new(data: &'a [u8]) -> Result<Self, Wrong> {
        let text = str::from_utf8(data);
        text.map(Self).map_err(|_| Wrong::new("it is no text"))
    }

    /// All keys and values, in their order.
    pub fn iter(&self) -> impl Iterator<Item = (&'a str, String)> + use<'a> {
        let lines = self.0.lines().filter_map(|line| line.split_once('='));
        lines.map(|(key, value)| (key, unescaped(value)))
    }

    /// The value of a key, if it is there.
    pub fn get(&self, key: &str) -> Option<String> {
        self.iter()
            .find_map(|(known, value)| (known == key).then_some(value))
    }

    /// The value of a key that has to be there.
    pub fn need(&self, key: &str) -> Result<String, Wrong> {
        let value = self.get(key);
        value.ok_or_else(|| Wrong::new("it is missing").within(key))
    }

    /// The keys that begin like this, without the beginning, and their values.
    pub fn behind(&self, start: &str) -> impl Iterator<Item = (&'a str, String)> {
        self.iter()
            .filter_map(move |(key, value)| Some((key.strip_prefix(start)?, value)))
    }
}

fn unescaped(value: &str) -> String {
    let mut plain = String::with_capacity(value.len());
    let mut letters = value.chars();
    while let Some(letter) = letters.next() {
        plain.push(match letter {
            '\\' => match letters.next() {
                Some('n') => '\n',
                Some(other) => other,
                None => '\\',
            },
            letter => letter,
        });
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record;

    record! {
        /// An animal was fed.
        struct Fed {
            /// Its name.
            animal: String,
        }
    }

    const FED: Event<Fed> = Event::of_lines("zoo:fed", "", |lines| {
        let animal = lines.need("animal")?;
        Ok(Fed { animal })
    })
    .and_fields("zoo:fed-fields");

    #[test]
    fn lines_have_a_second_name_with_fields() {
        let fields = FED.with_fields().unwrap();
        assert_eq!((FED.name(), fields.name()), ("zoo:fed", "zoo:fed-fields"));
        assert!(fields.with_fields().is_none());
        let lines = Lines::new(b"animal=lion\n").unwrap();
        assert_eq!(FED.read(&lines).unwrap().animal, "lion");
        assert!(fields.read(&lines).is_err());
    }

    #[test]
    fn only_the_plugin_in_the_name_is_believed() {
        assert!(is_genuine("zoo:fed", "zoo"));
        for (name, source) in [
            ("zoo:fed", "zoo-2"),
            ("zoo:fed", ""),
            ("zoo", "zoo"),
            (":fed", "zoo"),
        ] {
            assert!(!is_genuine(name, source), "{name} {source}");
        }
    }
}
