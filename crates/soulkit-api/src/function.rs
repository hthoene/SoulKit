//! What a function is called, takes and answers: one description for both sides.

use std::fmt;
use std::marker::PhantomData;

use crate::value::Fields;

/// Who may call a function, and what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// It tells what everybody may know, or describes or computes something. Every plugin may call
    /// it.
    Open,
    /// It tells what not everybody may know. A WASM plugin needs the consent of the operator.
    Restricted,
    /// It changes something. As [`Restricted`](Self::Restricted), and not from within a call that the
    /// plugin itself is making.
    Change,
}

/// A function of a plugin: its name, what it takes (`Q`) and what it answers (`A`). The crate for
/// callers holds it as a constant, and the plugin itself offers the same one.
///
/// ```
/// use soulkit_api::{Function, record};
///
/// record! {
///     /// Which animal is meant.
///     pub struct Animal {
///         /// Its name.
///         name: String,
///     }
/// }
///
/// record! {
///     /// How hungry it is.
///     pub struct Hunger {
///         /// From 0 to 10.
///         hunger: u32,
///     }
/// }
///
/// /// How hungry an animal is.
/// pub const HUNGER: Function<Animal, Hunger> =
///     Function::open("animal.hunger", "How hungry an animal is.");
/// ```
///
/// Both have [fields](Fields), so that every language can use them; `()` is for none.
pub struct Function<Q, A> {
    name: &'static str,
    about: &'static str,
    access: Access,
    _types: PhantomData<fn(Q) -> A>,
}

impl<Q: Fields, A: Fields> Function<Q, A> {
    /// A function every plugin may call.
    pub const fn open(name: &'static str, about: &'static str) -> Self {
        Self::new(name, about, Access::Open)
    }

    /// A function that tells what not everybody may know.
    pub const fn restricted(name: &'static str, about: &'static str) -> Self {
        Self::new(name, about, Access::Restricted)
    }

    /// A function that changes something.
    pub const fn change(name: &'static str, about: &'static str) -> Self {
        Self::new(name, about, Access::Change)
    }

    const fn new(name: &'static str, about: &'static str, access: Access) -> Self {
        Self {
            name,
            about,
            access,
            _types: PhantomData,
        }
    }
}

impl<Q, A> Function<Q, A> {
    /// Its name, `animal.hunger`.
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// What it does.
    pub const fn about(&self) -> &'static str {
        self.about
    }

    /// Who may call it.
    pub const fn access(&self) -> Access {
        self.access
    }
}

impl<Q, A> fmt::Debug for Function<Q, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Function").field(&self.name).finish()
    }
}
