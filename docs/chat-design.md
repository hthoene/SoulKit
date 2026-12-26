# Chat design

One look for everything Soulshale and its plugins say in the chat. It applies to answers of commands, to refusals and to messages a plugin sends by itself.

```
SoulEdit » 1,204 blocks changed in 0.3 s.
SoulGuard » You are not allowed to build here.
SoulEdit » There is no block stoen. Did you mean stone?
SoulEdit » This edit is large. Type //confirm to start it.
SoulPlots » Your plots · page 1 of 3
  3;-1 · trusted: Alex, Steve
  5;2 · trusted: nobody
  ‹ next page ›
```

## Colours

| Part | Colour |
|---|---|
| Name in front, and everything that can be clicked or typed | `#e6b04a`, the gold of Soulshale |
| `»`, `·`, `‹`, `›` | `dark_gray` |
| Text | `gray` |
| Values: numbers, names, places, titles of lists | `white` |
| Refusals and mistakes | `red`; the faulty word underlined |

There are no others. In particular, green does not stand for success, and a value is coloured only when it is a problem: then it is red.

## Rules

1. **Each message begins with the name of who speaks,** a space, `»` and a space: `SoulEdit » …`. The name is written as the product writes it, without brackets, and is no part of the translated text.
2. **The text is grey, the values in it are white.** Units and punctuation belong to the text.
3. **Gold in the text is a promise:** it can be clicked, or typed as it stands. A click that changes something only puts the command into the chat field; one that shows something or turns a page may run it. Pointing at it says in grey what the click does.
4. **Refusals and mistakes are red,** with the faulty word underlined. The way out behind it is grey again, with the command in gold.
5. **Lists and answers of several lines:** only the first line has the name. It is the title in white, with the page behind it if there is more than one. The lines below are indented by two spaces. Parts of a line are separated by ` · `. No frames and no lines of dashes. An answer with several sections may have subtitles, in white and indented like the other lines.
6. **Pages:** a last line with `‹ previous page · next page ›`, only with what exists.
7. **Above the hotbar** stands only the short text, without the name.
8. **One message is one short sentence** in plain words. No bold or italic text, no capitals for emphasis, no brackets around words, no exclamation marks, no emojis. Two uses of brackets are fine: usage lines keep `<name>` for what is required and `[name]` for what is optional, and round brackets may hold a short addition to a value in a status page.
9. **What people write stays as they wrote it:** the chat, greetings, texts of operators. Messages of the game itself (Vanilla) stay as they are.
10. **The console and logs** get the same text without colours, and without the name where the log line names the plugin already. Answers of the server itself keep `Soulshale »` there, as their log line names nobody.
11. **Colours and name can be changed** in the configuration; these are the defaults.

## In a plugin with SoulKit

SoulKit does most of this by itself; `Texts::send` is the only way to an answer.

- **Name:** `Kit::new(…).named("SoulEdit")`, or the setting `[messages] prefix` from `message_settings!`, given to `Texts::use_name`. `Texts::text` never writes it: for the place above the hotbar, menus and titles.
- **Colours:** the default is right. `color_settings!` makes the section `[colors]`, and `Texts::use_palette` takes its `palette()`.
- **Values:** what is put into a `%s` is white by itself. A whole sentence as an argument has to be `Tone::Quiet`.
- **Refusals:** `Tone::Error`. The first sentence is red, all behind it grey. So the reason comes first and the way out behind it, both in one text of the language file.
- **The faulty word:** `Tone::Marked` for the argument. For mistakes in arguments of a command SoulKit does it.
- **What can be typed** stands between backticks in the language file: ``Type `/rg load` to try again.`` Arguments can stand in it: `` `/rg info %s` ``. It is gold, and what begins with a slash goes into the chat field at a click.
- **Numbers:** `Message::count` for how many, with a text for each form (`_one`, `_other`), `Message::decimal` for others, `Message::span` for lengths of time (`3 d 4 h`), `Message::item` for names of items. What can be typed again, ids and coordinates are plain arguments.
- **Lists:** `Message::heading` for the title, `command::page` for pages, `Message::dotted` or ` · ` in the language file between parts of a line, `Tone::Accent` for entries that can be clicked.
- An answer with several lines gets its indentation by itself.
