# Translating

Each player reads the language their game is set to. This page is for everybody who brings a language into one of our plugins, or into a plugin of their own built with SoulKit. You need no Rust: a language is a text file.

**A language ships when somebody who speaks it has read it,** in the game if possible. A translation nobody of us can read stays out until then, however complete it is.

## In short

1. Find the folders with an `en_us.json`: below `lang` of the plugin, one for each area, and `crates/soulkit/lang` for the texts all plugins share.
2. Copy each `en_us.json` to `<language>.json` beside it, and translate what stands on the right.
3. Look at it on a server.
4. Run the tests, and open a pull request that says who has read it.

A translation may be incomplete. Players read English where a text is missing, so leave out what you do not know rather than guess. Leave out what would be the same as English, too.

## The name of the file

The language alone: `de.json`, `fr.json`, `pl.json`. Players from all its countries read it, `de_at` as well as `de_de`. A file with a country, `pt_br.json`, holds only what differs there. Chinese is written in two ways and has a file for each: `zh_cn.json`, `zh_tw.json`.

English is `en_us.json`, and players with British, Australian or any other English read it too, whatever the server's `default-language` is. That setting is for players whose language has no file.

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

If your language needs forms where English has none, say so in the pull request: the code then has to hand over a count, which is a small change. The same holds for a text that cannot be said in your language because English puts it together from pieces. We rather change the English than have you write something odd.

Numbers get the separators of the language by themselves, `1,204` or `1.204`.

## Pages in the browser

`lang/pages` holds what the pages of a panel say: titles, explanations of the settings, choices. Translate it like the rest, with these differences:

- The keys are made of the English words. Never change one. When the English changes, the key does too, and the test names your old text as one English does not have: read the new one and move yours there if it still fits.
- Each text stands there once, wherever a page shows it.
- A single lower-case word such as `fast` is a value of a setting. With a translation the page shows that instead of the word; leave it out if people type the word in the game or in the file and should recognise it.
- On a page there is room for whole sentences, and titles are short.

Which language a page has is chosen on the website and not in the game. The configuration file stays English.

## Style

- Speak to one player as a friend would. In German that is "du", in French "tu".
- Short, natural sentences. Say what the text means, not what its words are.
- As long as English or shorter, above all what appears above the hotbar, in menus and in lists.
- The same word for the same thing everywhere. Write down which ones you chose, as [below for German](#german).
- Words players of your language say in English anyway stay English.
- No exclamation marks, no emojis, no colours. The [chat design](chat-design.md) does the rest.
- Quotation marks as your language has them, `„Text“`, `« texte »`.
- Your own words. Do not copy the translation of another plugin.

## Trying it

Put your file into the folder of the plugin on a server, `plugins/<plugin>/lang/<language>.json`, with the texts of all areas in it, and type the command that reads it again, such as `/rg reload`. Set your game to the language. No build is needed.

In the repository a test goes through all files:

```sh
cargo test language
```

It finds texts English does not have, values and commands that got lost, forms that are missing and wrong names of files, and prints how much of each language is there. In a plugin of your own the test is one line:

```rust
#[test]
fn languages_fit() {
    soulkit::testing::check_languages(concat!(env!("CARGO_MANIFEST_DIR"), "/lang"));
}
```

When an English text changes its meaning, whoever changes it takes the translated one out, or changes it if they speak the language.

## German

One word for each thing, in all plugins. A translation that needs a new one adds it here.

| English | German | Note |
| --- | --- | --- |
| region | Region | |
| parent, child (region) | übergeordnete, untergeordnete Region | |
| plot | das Plot, die Plots | |
| flag | die Flag, die Flags | of a region or plot; `-x` behind a command is an "Option" |
| claim | claimen | |
| merge, unlink (plots) | verbinden, trennen | |
| road, wall, floor | Straße, Mauer, Boden | |
| to clear, to give away (a plot) | leeren, verschenken | |
| owner | Besitzer | |
| member | Mitglied | of a region |
| added, trusted, denied | hinzugefügt, vertraut, ausgesperrt | the three lists of a plot |
| area (plots) | Gebiet | |
| selection | Auswahl | |
| wand | Auswahlwerkzeug | |
| box, cuboid | Quader | |
| brush | Pinsel | |
| tool | Werkzeug | |
| pattern | Muster | |
| mask | Maske | |
| transform | Transformation | |
| clipboard | Zwischenablage | |
| schematic | die Schematic, die Schematics | |
| edit | Bearbeitung | |
| history, undo, redo | Verlauf, rückgängig machen, wiederholen | |
| side effects | Nebenwirkungen | |
| snapshot, backup | Snapshot, Backup | |
| world anchor | Anker | |
| link (worlds) | Verknüpfung | |
| share (worlds) | der Share, die Shares | what worlds of a group have in common |
| kept world | aufbewahrte Welt | |
| respawn point | Wiedereinstiegspunkt | as the game says |
| spawn, biome, chunk, seed | Spawn, Biom, Chunk, Seed | |
| being | Wesen | |
| entity | das Entity, die Entities | |
| item | Gegenstand | as the game says |
| main hand, off hand | Haupthand, Zweithand | |
| permission | Berechtigung | |
| setting | Einstellung | |
| to repair (a file) | berichtigen | |
| page (of the panel) | Seite | |
| session, guest, proposal, role (panel) | Sitzung, Gast, Vorschlag, Rolle | |
| key, level, lock (of an agent) | Schlüssel, Stufe, Sperre | |
| setting of its own | eigene Einstellung | |
| default | Standardwert | |
| everybody | alle | as a group: „Alle“ |
| limit | Limit, die Limits | |
| to take effect, to be in force | gelten | |
| is typed | tippen | "Tippe …", not "Gib … ein" |
