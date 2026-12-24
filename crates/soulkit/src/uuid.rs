//! UUIDs as texts. Everywhere else they are numbers.

/// A UUID with its hyphens, as the server names its files.
///
/// ```
/// use soulkit::uuid;
///
/// let text = uuid::write(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
/// assert_eq!(text, "01234567-89ab-cdef-0123-456789abcdef");
/// assert_eq!(uuid::read(&text), Some(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef));
/// assert_eq!(uuid::read("01234567-89ab"), None);
/// ```
pub fn write(uuid: u128) -> String {
    let hex = format!("{uuid:032x}");
    [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ]
    .join("-")
}

/// The UUID of a text with or without hyphens.
pub fn read(text: &str) -> Option<u128> {
    let hyphens = text.match_indices('-').map(|(at, _)| at);
    let is_usual = hyphens.eq([8, 13, 18, 23]);
    let digits = if is_usual {
        text.replace('-', "")
    } else {
        text.to_owned()
    };
    let is_whole = digits.len() == 32 && digits.bytes().all(|b| b.is_ascii_hexdigit());
    is_whole.then(|| u128::from_str_radix(&digits, 16).ok())?
}
