//! The page that describes an interface for authors, whatever language they use.

use soulkit::testing::{Reference, code};

use crate::events::Event;
use crate::function::{Access, Function};
use crate::value::{Form, Value};

/// Writes the functions and events of an interface into a [`Reference`], from the descriptions both
/// sides use. A test compares the page with the file in the repository:
///
/// ```
/// use soulkit::testing::Reference;
/// use soulkit_api::testing::Interface as _;
/// use soulkit_api::{Event, Function, record};
///
/// record! {
///     /// Which animal is meant.
///     pub struct Animal {
///         /// Its name.
///         name: String,
///     }
/// }
/// const HUNGER: Function<Animal, u32> = Function::open("animal.hunger", "From 0 to 10.");
/// const BORN: Event<Animal> = Event::new("zoo:born", "An animal was born.");
///
/// let mut page = Reference::plain("Interface of the zoo", "Version 1.0.");
/// page.section("Functions", "");
/// page.function(&HUNGER);
/// page.section("Events", "");
/// page.event(&BORN);
/// // page.check("docs/api.md");
/// ```
pub trait Interface {
    /// Describes a function.
    fn function<Q: Value, A: Value>(&mut self, function: &Function<Q, A>);

    /// Describes an event with fields.
    fn event<E: Value>(&mut self, event: &Event<E>);
}

impl Interface for Reference<'_> {
    fn function<Q: Value, A: Value>(&mut self, function: &Function<Q, A>) {
        let access = match function.access() {
            Access::Open => "Open: every plugin may call it.",
            Access::Restricted => "Restricted.",
            Access::Change => "Restricted. It changes something.",
        };
        let name = code(function.name());
        self.text(&format!(
            "\n### {name}\n\n{} {access}",
            function.about().trim()
        ));
        self::form(self, "Request", &Q::form());
        self::form(self, "Answer", &A::form());
    }

    fn event<E: Value>(&mut self, event: &Event<E>) {
        let (name, about) = (code(event.name()), event.about().trim());
        self.text(&format!("\n### {name}\n\n{about}"));
        self::form(self, "Fields", &E::form());
    }
}

/// A row of the table of fields.
type Row = [String; 4];

fn form(page: &mut Reference<'_>, title: &str, form: &Form) {
    if form.fields.1.is_empty() {
        page.text(&format!("\n{title}: {}.", form.text));
        words(page, "", form);
        return;
    }
    // Fields alone are no news.
    let what = match form.text.as_str() {
        "fields" => String::new(),
        text => format!(" {text}"),
    };
    page.text(&format!("\n{title}:{what}"));
    let (mut rows, mut with_words) = (Vec::new(), Vec::new());
    // What stands before the names of the first fields has no name itself.
    let before = form.fields.0.trim_start_matches('.');
    fields(before, form, (&mut rows, &mut with_words));
    page.table(["Field", "Form", "If missing", "What it says"], rows);
    for (field, form) in with_words {
        words(page, &field, form);
    }
}

fn fields<'a>(
    before: &str,
    form: &'a Form,
    (rows, with_words): (&mut Vec<Row>, &mut Vec<(String, &'a Form)>),
) {
    for field in &form.fields.1 {
        let name = format!("{before}{}", field.name);
        let missing = match field.missing.as_deref() {
            None => "not allowed".to_owned(),
            Some("") => String::new(),
            Some(default) => code(default),
        };
        let about = field.about.split_whitespace().collect::<Vec<_>>().join(" ");
        rows.push([code(&name), field.form.text.clone(), missing, about]);
        if !field.form.words.is_empty() {
            with_words.push((name.clone(), &field.form));
        }
        let inside = format!("{name}{}", field.form.fields.0);
        fields(&inside, &field.form, (rows, with_words));
    }
}

fn words(page: &mut Reference<'_>, field: &str, form: &Form) {
    if form.words.is_empty() {
        return;
    }
    let of = if field.is_empty() {
        String::new()
    } else {
        format!(" of {}", code(field))
    };
    page.text(&format!("\nWords{of}; later versions may have more:\n"));
    for (word, about) in form.words {
        let about = about.split_whitespace().collect::<Vec<_>>().join(" ");
        page.text(&format!("- {}: {about}", code(word)));
    }
}
