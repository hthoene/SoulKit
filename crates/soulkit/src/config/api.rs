//! What an operator decides about the functions a plugin offers to other plugins.

/// The settings every plugin has that offers functions to others. [`api_settings!`] makes them.
///
/// [`api_settings!`]: crate::api_settings
pub trait ApiSettings: Send + Sync + 'static {
    /// Whether other plugins may use the functions at all.
    fn is_enabled(&self) -> bool;

    /// Whether the plugin with this id is shut out.
    fn denies(&self, plugin: &str) -> bool;

    /// How many orders of a plugin may be open.
    fn most_open_orders(&self) -> usize;

    /// Whether a change another plugin makes is a line in the log.
    fn logs_changes(&self) -> bool;
}

/// Declares the settings of the section `[api]`: those of [`ApiSettings`], the same in every plugin,
/// and behind them what this plugin has besides, written as for [`settings!`](crate::settings).
///
/// ```
/// use soulkit::api_settings;
/// use soulkit::config::{ApiSettings, Section, Whole};
/// use soulkit::settings;
///
/// api_settings! {
///     /// What other plugins may do with the zoo.
///     pub struct Api {
///         /// How many animals another plugin may bring.
///         most_animals: u32 = 40 => Whole(0, 1000),
///     }
/// }
///
/// settings! {
///     /// Settings of the zoo.
///     pub struct Settings {
///         api: Api,
///     }
/// }
///
/// let text = "[api]\ndenied-plugins = ['thief']\nmost-animals = 3";
/// let (settings, problems) = Settings::parse("config.toml", text);
/// assert!(problems.is_empty() && settings.api.most_animals == 3);
/// assert!(settings.api.denies("thief") && !settings.api.denies("jobs"));
/// assert_eq!(settings.api.most_open_orders(), 64);
/// ```
///
/// [`Api`] is the section for a plugin that has nothing besides.
#[macro_export]
macro_rules! api_settings {
    ($(#[doc = $about:literal])* $vis:vis struct $name:ident { $($more:tt)* }) => {
        $crate::settings! {
            $(#[doc = $about])*
            $vis struct $name {
                /// Whether other plugins may use the functions of this one, and add things to it.
                /// Without them it still answers whether something is allowed, fills in
                /// placeholders and tells its events.
                enabled: bool = true => $crate::config::Switch; mark(power),
                /// The ids of plugins that may not, each in quotes.
                denied_plugins: ::std::vec::Vec<::std::string::String> = ::std::vec::Vec::new()
                    => $crate::config::List($crate::config::Text, 1000); mark(power),
                /// How many orders of one plugin may wait or run at a time. An order is what takes
                /// longer than a moment.
                max_open_orders: u32 = 64 => $crate::config::Whole(1, 10_000); mark(careful),
                /// Whether each change another plugin makes is a line in the log.
                log_changes: bool = false => $crate::config::Switch; mark(normal),
                $($more)*
            }
        }

        impl $crate::config::ApiSettings for $name {
            fn is_enabled(&self) -> bool {
                self.enabled
            }

            fn denies(&self, plugin: &str) -> bool {
                self.denied_plugins.iter().any(|denied| denied == plugin)
            }

            fn most_open_orders(&self) -> usize {
                ::std::convert::TryFrom::try_from(self.max_open_orders).unwrap_or(usize::MAX)
            }

            fn logs_changes(&self) -> bool {
                self.log_changes
            }
        }
    };
}

api_settings! {
    /// What other plugins may do with this one.
    pub struct Api {}
}
