//! Finished texts, for what the server does not translate: the names and descriptions of items.

use serde_json::{Value, json};

/// Puts the patterns of a language in place of their keys. A key without one is Minecraft's, which
/// clients know.
pub fn finish(component: &mut Value, pattern: &impl Fn(&str) -> Option<String>) {
    let fields = match component {
        Value::Array(parts) => return parts.iter_mut().for_each(|part| finish(part, pattern)),
        Value::Object(fields) => fields,
        _ => return,
    };
    for parts in ["with", "extra"] {
        if let Some(parts) = fields.get_mut(parts) {
            finish(parts, pattern);
        }
    }
    let key = fields.get("translate").and_then(Value::as_str);
    let Some(pattern) = key.and_then(pattern) else {
        return;
    };
    fields.remove("translate");
    let mut list = |name| match fields.remove(name) {
        Some(Value::Array(parts)) => parts,
        _ => Vec::new(),
    };
    let (args, behind) = (list("with"), list("extra"));
    let mut parts = filled(&pattern, &args).unwrap_or_else(|| vec![json!(pattern)]);
    parts.extend(behind);
    fields.insert("text".to_owned(), "".into());
    if !parts.is_empty() {
        fields.insert("extra".to_owned(), parts.into());
    }
}

/// The words of a finished text. What only clients can translate is in English.
pub fn words(component: &Value) -> String {
    let mut words = String::new();
    write(component, &mut words);
    words
}

fn write(component: &Value, words: &mut String) {
    match component {
        Value::String(text) => words.push_str(text),
        Value::Array(parts) => parts.iter().for_each(|part| write(part, words)),
        Value::Object(fields) => {
            let own = fields.get("text").or_else(|| fields.get("fallback"));
            let own = own.or_else(|| fields.get("translate"));
            own.into_iter()
                .chain(fields.get("extra"))
                .for_each(|part| write(part, words));
        }
        other => words.push_str(&other.to_string()),
    }
}

/// A pattern with its arguments, as Minecraft reads it: `%s` is the next one, `%1$s` the first and
/// `%%` a percent sign. `None` if it has any other `%` or lacks an argument: then it is shown as it
/// is written.
fn filled(pattern: &str, args: &[Value]) -> Option<Vec<Value>> {
    let mut parts = Vec::new();
    let mut words = String::new();
    let mut next = 0;
    let mut rest = pattern;
    while let Some((before, behind)) = rest.split_once('%') {
        words.push_str(before);
        if let Some(behind) = behind.strip_prefix('%') {
            words.push('%');
            rest = behind;
            continue;
        }
        let at = if let Some(behind) = behind.strip_prefix('s') {
            rest = behind;
            next += 1;
            next - 1
        } else {
            let (number, behind) = behind.split_once("$s")?;
            rest = behind;
            number.parse::<usize>().ok()?.checked_sub(1)?
        };
        let arg = args.get(at)?;
        if !words.is_empty() {
            parts.push(std::mem::take(&mut words).into());
        }
        parts.push(arg.clone());
    }
    words.push_str(rest);
    if !words.is_empty() {
        parts.push(words.into());
    }
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_take_the_place_of_keys_and_looks_stay() {
        let pattern = |key: &str| match key {
            "price" => Some("%2$s: 5%% of %s".to_owned()),
            "wrong" => Some("100% of %s".to_owned()),
            "none" => Some("Nothing".to_owned()),
            _ => None,
        };
        let finished = |mut component: Value| {
            finish(&mut component, &pattern);
            component
        };
        let none = json!({ "translate": "none", "color": "white" });
        let price = json!({ "translate": "price", "with": ["$9", none], "extra": ["!"] });
        let none = json!({ "text": "", "extra": ["Nothing"], "color": "white" });
        let words = json!({ "text": "", "extra": [none, ": 5% of ", "$9", "!"] });
        assert_eq!(finished(price), words);
        let written = json!({ "text": "", "extra": ["100% of %s"] });
        let wrong = json!({ "translate": "wrong", "with": [1] });
        assert_eq!(finished(wrong), written);
        let known = json!({ "translate": "block.minecraft.stone" });
        assert_eq!(finished(known.clone()), known);
    }
}
