//! A check over all settings of a plugin.

use crate::config::Section;

/// Checks that every setting is explained and that the file with the defaults, read again, gives
/// the defaults.
///
/// # Panics
///
/// If anything is wrong.
pub fn check_settings<S: Section>() {
    let defaults = S::default();
    let parts = defaults.parts("");
    for part in &parts {
        let place = &part.path;
        let is_explained = !part.about.trim().is_empty() || part.entries.is_empty();
        assert!(is_explained, "[{place}] is not explained");
        for entry in &part.entries {
            let name = &entry.name;
            assert!(
                !entry.about.trim().is_empty(),
                "[{place}] {name} is not explained"
            );
        }
    }
    let (read, problems) = S::parse("", &defaults.text());
    assert_eq!(problems, []);
    assert_eq!(read.parts(""), parts);
}
