# Adding a language

Our plugins come in English. Each player reads the language their game is set to if the server has a file for it, and **you can add any language to your own server:** one text file for each plugin, no build and no Rust.

## In short

1. Take the English texts: a `.soul` package is a ZIP archive, and `lang/en_us.json` in it has all texts of the plugin.
2. Save it as `plugins/<plugin>/lang/<language>.json` on the server, such as `plugins/soulguard/lang/fr.json`.
3. Translate what stands on the right of each line. What stands on the left is the key and stays.
4. Type the command that reads settings and texts again: `/souledit reload`, `/soulguard reload`, `/soulplots reload` and so on. Set your game to the language and look.

**A file may be incomplete.** Players read English where a text is missing, so begin with what they see most, and take out the lines you leave in English.

**You may share such files freely,** also changed and with other servers. Whoever gets one puts it into the same folder.

The texts all plugins share, such as "Not a number.", are not in the package. They stand in [SoulKit](../crates/soulkit/lang/en_us.json). Put the ones you want into the same file, with the id of the plugin in front: `common.not-number` becomes `soulguard.common.not-number`.

## The name of the file

The language alone: `de.json`, `fr.json`, `pl.json`. Players from all its countries read it, `de_at` as well as `de_de`. A file with a country, `pt_br.json`, holds only what differs there. Chinese is written in two ways and has a file for each: `zh_cn.json`, `zh_tw.json`.

Players with British, Australian or any other English read English, whatever the server's `default-language` is. That setting, in `[messages]` of `config.toml`, is for players whose language has no file: with `default-language = "de"` they read German.

An `en_us.json` in the same folder changes the English texts themselves. It needs only the texts you change.

## What stands in a text

| In English | In your language |
| --- | --- |
| `%s` | A value: a name, a number. All of them have to be there. |
| `%1$s`, `%2$s` | The first and the second value. Use them when your sentence needs another order: `"%s of %s"` can become `"%2$s: %1$s"`. |
| `%%` | A percent sign. |
| `` `/rg info %s` `` | What can be typed. Everything between backticks stays as it is, values too. |
| `<name>`, `[page]` | Between backticks part of the command, so it stays. |
| The first sentence of a refusal | The reason. It is red and the rest grey, so keep the reason in front. |
| `…_one`, `…_other` | Forms for counts, see below. |

Never translate names of commands, arguments, settings, flags and permissions: players type them. The names of blocks, items and biomes come from the game by themselves.

## Counts

Where a number changes the sentence, there is a text for each form:

```json
"soulworlds.example.found_one": "%s chunk is loaded.",
"soulworlds.example.found_other": "%s chunks are loaded."
```

Which forms a language has says the [table of the Unicode CLDR](https://www.unicode.org/cldr/charts/latest/supplemental/language_plural_rules.html): German `_one` and `_other`, Polish `_one`, `_few`, `_many` and `_other`, Japanese only `_other`. Write all that yours has. A form for exactly one may leave the number out.

Numbers get the separators of the language by themselves, `1,204` or `1.204`.

## Pages in the browser

What the pages of a panel say stands in the same file: titles, explanations of the settings, choices. Their keys begin with `<plugin>.pages.`. Translate them like the rest, with these differences:

- The keys are made of the English words. When the English changes, the key does too, and the console names your old text as one that does not exist: read the new one and move yours there if it still fits.
- Each text stands there once, wherever a page shows it.
- A single lower-case word such as `fast` is a value of a setting. With a translation the page shows that instead of the word; leave it out if people type the word in the game or in the file and should recognise it.
- On a page there is room for whole sentences, and titles are short.

SoulPanel asks for the first language of the browser. Its website itself comes in English, and so do the configuration files.

## Style

- Speak to one player as a friend would.
- Short, natural sentences. Say what the text means, not what its words are.
- As long as English or shorter, above all what appears above the hotbar, in menus and in lists.
- The same word for the same thing everywhere, in all plugins.
- No colours and no emojis. The [chat design](chat-design.md) does the rest.

## When something is wrong

The console says so after the reload, with the file and the key, and players read English there:

- a file that is no proper JSON, with the line,
- a text that does not exist, or no longer after an update,
- a text that asks for values the English one does not have,
- a form for counts that is missing.

After an update of a plugin compare your file with the new `en_us.json`: new texts are in English until you translate them.

If a text cannot be said well in your language, because English puts it together from pieces or has no form for a count, open an issue at the plugin: we rather change the English.

## In a plugin of your own

A plugin built with SoulKit can bring languages itself: `<language>.json` beside its `en_us.json`. A test goes through all files. It finds what the console would name, commands that got lost and wrong names of files, and prints how much of each language is there:

```rust
#[test]
fn languages_fit() {
    soulkit::testing::check_languages(concat!(env!("CARGO_MANIFEST_DIR"), "/lang"));
}
```
