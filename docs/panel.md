# Pages for a panel: the interface `<plugin>:panel`

A plugin can offer its settings and its contents, such as warps or regions, so that somebody can change them in a browser without the plugin knowing the browser. It says which pages it has, what each value may be, and changes them when it is asked to. A panel finds such plugins and draws the pages; a program for AI agents can read the same. Nobody has to know the other one, and without a reader nothing happens.

This page is the agreement, **version 0.1, a draft**. It stands on [the functions plugins call of each other](https://github.com/hthoene/soulshale/blob/dev/docs/plugins-calls.md) and nothing else, so it can be followed in any language: [a whole plugin in Java](#in-java) is at the end. In Rust `soulkit_server::panel` does nearly all of it.

**What draft means:** until version 1.0 the number behind the point can rise with changes that are no additions, and a panel reads only the drafts it was made for. Within one version, and from 1.0 on for good, there are [only additions](#how-it-grows).

## In short

1. The plugin `shop` offers an interface `shop:panel` in version `0.1`. That is the only place where the version stands.
2. `describe` is **open**. All other functions are **restricted**: the server lets only native plugins, plugins in Java and those the operator allows call them.
3. The owner refuses a request with anything in it that it does not know, before anything happens. Only names that begin with `_` are passed over.
4. Whoever reads an answer passes over what it does not know, and never takes it as permission.
5. Each value has a version. A change names the version that was seen; if it is another one by now, nothing changes.
6. All changes of a request happen, or none.
7. `saved` is said when it is on the disk and not before.

```mermaid
sequenceDiagram
    participant S as Plugin "shop"
    participant P as Panel
    P->>S: describe
    S-->>P: { pages }
    P->>S: page { page: "shop" }
    S-->>P: { blocks }
    P->>S: read { page: "shop" }
    S-->>P: { values with versions }
    P->>S: apply { id, changes }
    S-->>P: { done, saved: false }
    P->>S: order { id }
    S-->>P: { end: "done" }
    S--)P: event shop:panel-changed
```

Data are fields with names, lists, texts, numbers, `true` and `false`; here they are written as JSON, plugins send each other the same as CBOR. A `?` behind a name says that the field may be missing.

## Functions

| Function | | Request | Answer |
|---|---|---|---|
| `describe` | needed | nothing | [`pages`, `can?`, `limits?`, `gone?`](#which-pages-there-are) |
| `page` | needed | `page` | [`blocks`, `object?`, `removal?`, `gone?`](#what-a-page-is-made-of) |
| `read` | needed | `page`, `object?`, `paths?`, `after?` | [`values`, `version?`, `title?`, `help?`, `next?`](#values) |
| `apply` | needed | `id`, `changes`, `asked?` | [an outcome](#changing-something) |
| `order` | if something goes on after an answer | `id`, `cancel?` | [how far it is](#what-became-of-it) |
| `list` | with objects | `page`, `count?`, `after?`, `skip?`, `search?`, `where?`, `sort?`, `paths?` | [`rows`, `next?`, `total?`, `more?`](#objects) |
| `check` | | `changes` | [an outcome](#trying-it-first) |
| `options` | with blocks that say `options` | `page`, `object?`, `path`, `text?`, `with?`, `count?` | [`options`, `more?`](#proposals) |
| `do` | with buttons | `id`, `page`, `object?`, `button`, `values?`, `asked?` | [an outcome](#buttons) |

A function that is there can be used; nobody has to say so again.

## Refusals

A no is an answer and not an error, because after an error nobody is sure whether something has happened:

```json
{ "refused": "invalid", "text": "A value is wrong.", "at": [{ "change": 0, "path": "most-items", "text": "it is not from 1 to 1000" }] }
```

**Nothing has changed then.** `refused` is a word for programs, `text` a sentence for people, in the language of `_language` if the plugin has it.

| Word | |
|---|---|
| `not-understood` | something in the request is unknown or cannot be read; `field` names it, such as `changes[0].swap` |
| `not-found` | no such page, object, value, button or request |
| `invalid` | a value is not allowed; `at` says which |
| `conflict` | a value is not as the caller has seen it; `at` says which |
| `exists` | the name is taken |
| `limit` | there is no room for more |
| `not-allowed` | whoever asks may not do this |
| `busy` | not now; the same can be asked for again |
| `not-saved` | it could not be written to the disk, and so it was not done |
| `closed`, `off`, `stopping` | the data are damaged; the operator has switched this off; the plugin stops |
| any other | the plugin's own; the text has to do |

Which word for which case:

| Case | Word | `at` |
|---|---|---|
| a path in `set`, `make`, `where`, `sort` or `paths` that is not there | `not-found` or `invalid` | the change and the path, if it is in a change |
| a value is missing in `make` that has to be there | `invalid` | the change and the path |
| `unset` of a value that is not `optional` | `invalid` | the change and the path |
| a name no object can have | `invalid` | the change, without a path |
| something about the whole object, such as a category that is not empty | `invalid`, or a word of its own | the change, without a path |
| the same value twice in one request | none, if it fits: the second one names the version the first one has made, which nobody knows beforehand, so a panel puts them together | |

A value that is wrong and was changed meanwhile is a `conflict`: whoever has seen something old has to look again in any case.

`at` is a list of places in the request:

| Field | |
|---|---|
| `change` | which change, from 0 on |
| `path?` | the value |
| `text?` | what is wrong with it |
| `value?`, `version?` | in a conflict: what it is now. Not the value of a secret |
| `by?` | in a conflict: who has changed it last, if that is known: `{kind, id?}` with `plugin`, `player`, `console` or `file` |

If `at` would be longer than 256 KiB, the rest is left out, and `left-out` says how many.

## Which pages there are

```json
{ "pages": [{ "id": "shop", "title": "Shop", "help": "Prices and opening hours.", "mark": "normal" }] }
```

| Field of the answer | If missing | |
|---|---|---|
| `pages` | not allowed | in the order of the menu |
| `can` | nothing | [abilities](#how-it-grows) of this plugin. There is one in 0.1: `jump-1` |
| `limits` | [as much as everybody](#numbers) | how much it takes in a request |
| `gone` | | pages that no longer exist: `{"<id>": "why"}` |

| Field of a page | If missing | |
|---|---|---|
| `id` | not allowed | 1 to 64 of `a-z`, `0-9`, `.`, `-`, `_`. For ever |
| `title` | not allowed | for people. It may change any time |
| `help` | | what it is for |
| `kind` | `values` | `values`: always there, such as settings. `objects`: things that come and go |
| `symbol`, `group` | | a picture by its name; pages with the same group stand together |
| `hash` | | is another text as soon as the page is made of something else. Without it the panel asks for the page each time |
| `verbs` | `["change"]` | what can be done: `change`, `make`, `remove` |
| `mark` | `power` | [how much power](#marks) making and removing objects gives |
| `needs-to-see`, `needs-to-change` | nobody has to fulfil anything | [conditions](#marks) |
| `was` | | former ids |

## What a page is made of

```json
{
  "blocks": [
    { "kind": "field", "id": "open", "path": "open", "title": "Open", "shape": { "kind": "yes-no" }, "mark": "normal", "default": true },
    { "kind": "section", "id": "limits", "title": "Limits", "blocks": [
      { "kind": "field", "id": "most-items", "path": "most-items", "title": "Most items", "help": "In one purchase.",
        "shape": { "kind": "whole", "from": 1, "to": 1000 }, "unit": "items", "mark": "normal", "default": 64 }
    ] }
  ]
}
```

| Field of the answer | |
|---|---|
| `blocks` | what the page is made of. On a page with objects: a `table`, and what stands around it |
| `object?` | on a page with objects: the blocks of one of them |
| `removal?` | what it means to remove an object, for the question before it |
| `gone?` | values that no longer exist: `{"<path>": "why"}` |

**Every block can say:**

| Field | If missing | |
|---|---|---|
| `kind` | not allowed | see below |
| `id` | not allowed | once on a page, 1 to 256 letters. For ever |
| `title`, `help` | | for people |
| `mark` | `power` | [how much power it gives](#marks) |
| `needs-to-see`, `needs-to-change` | | [conditions](#marks) |
| `when` | always | shown only while this holds: `{"field": "<path>", "is": [values]}`, `{"not": …}`, `{"all": […]}`, `{"any": […]}`. It hides what does not matter and protects nothing; an unknown condition hides nothing |
| `else` | | a simpler block for whoever does not know this kind. What it does not say is as in this one |
| `was` | | former paths of the value, or former ids of a button |

**A block with `path` and `shape` has a value:**

| Field | If missing | |
|---|---|---|
| `path` | not allowed | the key of the value, once on a page, 1 to 256 letters. For ever, whatever the title says. The key in the file is a good one |
| `shape` | not allowed | [what it may be](#what-a-value-may-be) |
| `default` | | what it is if nobody has set it. Not for a secret |
| `counts` | `now` | when a new value counts: `now`, `reload`, `restart` |
| `unit` | | what a number counts |
| `none`, `none-title` | | the value that means "none", which may lie outside of the shape, and what that is called |
| `secret` | `false` | the value is never sent, only whether there is one |
| `optional` | `false` | it can be taken away with `unset` |
| `options` | `false` | the function `options` has proposals |

**Kinds of blocks:**

| Kind | Has | |
|---|---|---|
| `field` | a value | the panel chooses what edits it from the shape. **This is enough for all settings** |
| `long-text`, `code`, `slider`, `three-way` | a value | the same with a special look |
| `section` | `blocks`, `folded?` | blocks that belong together |
| `flags` | `blocks`, `noun?` | many `optional` values most of which are missing: those that are there are shown, the others can be searched and added |
| `table` | `columns`, `sort?`, `filters?`, `noun?`, `empty?` | the objects of the page, by the function `list` |
| `button` | `blocks?`: fields asked for first | an action. The title says what happens |
| `text` | `text` | an explanation |
| `notice` | `text`, `tone?` | the same, so that it is seen |
| `facts` | `facts`: `[{value, title?, help?}]` | things to know at a glance |
| `link` | `to`: `{plugin?, page, object?, block?}` | another page, also of another plugin. Always fields, never one text |

**A column** has `path`, `title`, `shape`, and `unit?`, `sort?` (the list can be sorted by it), `search?` (the search looks into it), `edit?` (can be changed in the row), `narrow?` (stays on a small screen). `sort` of the table is `{path, down?}`; `filters` lists the paths `where` works for; `noun` is `{one, many}`; `empty` is what stands there without any object.

## What a value may be

`shape` says it apart from the block, so that a panel can check a value whose block it does not know. **The owner checks every value itself in any case.**

| `kind` | Can say | The value |
|---|---|---|
| `yes-no` | | `true` or `false` |
| `whole` | `from?`, `to?` | a whole number, both ends included |
| `decimal` | `from?`, `to?`, `decimals?` | a number with at most so many digits behind the point |
| `text` | `least?`, `most?` | a text with so many characters |
| `word` | `words`: `[{value, title?, help?}]` | one of these |
| `list` | `of`: a shape, `most?` | a list |
| `record` | `fields`: `[{name, shape, title?, help?, unit?, default?, optional?}]` | fields with these names |
| `map` | `of`: a shape, `most?` | fields with names a person chooses |
| `player` | `groups?`, `names?` | a UUID as text. With `groups: true` also a group of players, `g:builders`; with `names: true` also somebody only known by the name, `n:Alex` |
| `world` | | the id of a world, `minecraft:overworld` |
| `position` | | `{x, y, z, world?, yaw?, pitch?}` |
| `area` | | an area as text |
| `id` | `registry?`: `block`, `item` … | the id of something in the game |
| `color` | `bold?` | a colour of the chat, `red` or `#e6b04a`; with `bold` also ` bold` behind it |
| `checked` | | a text only the owner can check, such as a formula |

A shape can have an `else` as well: a simpler shape **that every value of it fits, too**. A secret always has a path of its own; there is none within a list, record or map, because nobody could say later whose secret an entry without one was.

## Values

`read` answers:

```json
{ "values": { "open": { "value": true, "version": "3" }, "most-items": { "value": 64, "version": "1", "from": "default" } } }
```

| Field of a value | |
|---|---|
| `value` | what is in force. Missing if it is not there, secret or too long |
| `version` | 1 to 64 letters. Only the owner knows what they mean; everybody else compares them. `none` is that of a value that is not there |
| `stored?` | what the file has, if that is something else |
| `counts?` | when that counts: `reload`, `restart` |
| `from?` | `default`: nobody has set it. `above`: it is as in what this falls back on |
| `state?` | `saving`: it will be on the disk in a moment. `not-saved`: it could not be written. `text?` says more |
| `set?` | of a secret, instead of the value: whether there is one |
| `long?` | of a value that is too long for the answer: its bytes. It is only shown as that, and never sent back |

- **A version is another one after every change that makes a difference.** It can be made of the content or be a counter. If file and value in force differ, it has to change with either of them, so that nobody writes over an edit by hand unseen.
- **The version of a secret must not help to guess it.** A plain checksum of a weak password does. A counter is fine.
- With `paths` only these are answered. `version` is that of a whole object, which `remove` names. `title` and `help` are the object's.
- An answer that would be longer than 1 MiB ends earlier and has `next`; the next request names that as `after`. Places to go on have 1 to 256 letters and belong to the owner.

## Objects

```json
{ "rows": [{ "object": "spawn", "title": "Spawn", "values": { "world": { "value": "minecraft:overworld", "version": "7" } }, "version": "7" }], "next": "2", "total": 41 }
```

An object has a name for programs, 1 to 256 letters, which may hold any sign. `title?` is the one for people, `help?` says more. `total` is how many there are, `more: true` says that there are even more than that. Missing means that nobody has counted.

| Field of the request | |
|---|---|
| `count` | so many rows at most. The owner may answer fewer |
| `after` | `next` of the answer before |
| `skip` | pass over so many. **Only for an owner that names the ability `jump-1`** |
| `search` | only those with this text in a value that is searched |
| `where` | `[{path, is?, from?, to?}]`: only those where all of it holds. `is` is a list of values, one of which it is; of a value that is a list one entry is enough, such as a member. `from` and `to` are for numbers |
| `sort` | `{path, down?}` |
| `paths` | these values of each; missing: those of the columns |

A condition the owner cannot fulfil is refused, never passed over: a longer list than was asked for would be taken for the right one.

Something that has an order gets a number for it, such as `place`, and the owner lists by that as long as `sort` is missing. 0.1 cannot say more about an order, such as that rows may be dragged.

## Changing something

```json
{ "id": "7f3a…", "changes": [
  { "page": "shop", "set": { "most-items": { "value": 32, "version": "1" } } },
  { "page": "warps", "object": "old", "remove": "7" }
] }
```

`id` has 1 to 64 letters, is made up by whoever asks and used once. A change has `page`, `object?`, and **one of three**:

| | |
|---|---|
| `set`, `unset`, `add`, `take` | other values for something that is there. `set`: `{"<path>": {value, version}}`. `unset`: `{"<path>": version}`, the value goes. `add` and `take`: `{"<path>": [values]}`, into and out of a list that is a set, such as members; they need no version, so two people can do it at once |
| `make` | `{"<path>": value}`: a new object. Its name is `object`, if the owner does not give it one |
| `remove` | the version of the whole object: it goes |

**The owner does, in this order:**

1. It looks whether it knows the `id`, and gives the same answer as before if it does.
2. It refuses what it does not understand.
3. It takes its lock and compares every version. The changes of a page are looked at one after the other, each on top of those before it. An owner may look at each page by itself: then a change that is only possible after one on another page, such as an item in a new category, is refused, and the panel sends the two one after the other.
4. It checks every value.
5. It changes everything at once, or nothing.
6. It answers, writes to the disk, and tells the event.

**The answer has exactly one of these fields.** Should there be several, the first one counts:

| Field | With | |
|---|---|---|
| `refused` | `text`, `at?` | [nothing has changed](#refusals) |
| `ask` | `text` | nothing has changed: a person should agree first. The word is `confirm`. Then the same again with a new `id` and `asked: true` |
| `order` | | it goes on; the text is the `id`, and [`order`](#what-became-of-it) says how far it is |
| `done` | `saved` | it is in force. `saved: true`: and on the disk. `false`: `order` says when |
| none | | **nobody knows.** Never ask for the same again: ask `order`, or read and compare |

`done` is a list with an entry for each change:

| Field | |
|---|---|
| `page`, `object?` | of a new object the name it has got |
| `values` | those that were named, as `read` would give them now. Empty for an object that is gone |
| `before` | `{"<path>": value}`: what they were. Without secrets and what was not there |
| `version?` | of the whole object, `none` if it is gone |

**After a call without an answer** the same holds as for an answer nobody knows. `order` tells what became of the `id`; if that is `not-found`, reading tells it. How many requests an owner remembers is its own business. At least the last few belong there, since the same request can arrive twice.

**A full disk:** an owner that writes first refuses with `not-saved` and has changed nothing. One that writes later says `saved: false`, and `order` goes on without `end`, with the reason in `text`. Both are right. To say `saved: true` is not.

### What became of it

`order` with the `id` of an `apply` or `do` answers `{share?, text?, end?, answer?}`. `share` is from 0 to 1, `text` says what it is doing. Without `end` it goes on. Once it is over, `answer` is what the request was answered, or would have been.

| `end` | |
|---|---|
| `done` | all of it is done and on the disk |
| `unsaved` | it is in force and not on the disk, and nobody tries any more |
| `refused` | nothing has changed |
| `failed`, any other | it is over, and a part may have happened |

With `cancel: true` it shall stop, if it can. An `id` nobody remembers is refused with `not-found`. An owner answers `order` only to the plugin that has made the request.

### Trying it first

`check` gets `changes` as `apply` does, does nothing, and answers `refused` or `ask` as `apply` would, or `checked`: a list with `{page, object?, counts?}` for each change, where `counts` names the values that would count later: `{"<path>": "restart"}`. Without any of these nobody can say beforehand.

### Proposals

`options` answers `{options: [{value, title?, help?}], more?}` for the value `path`. `text` is what was typed so far, `with` other values of the page as they stand there. The panel can send other values than these.

### Buttons

`do` presses one, with what was typed into its fields as `values`. It answers as `apply` does, but `done` is `{text?, values?, link?, blocks?}`: a sentence, values for fields of the page as proposals, an address to go to, blocks to show. Whoever wants to know more reads.

## Marks

Whoever lets people change things asks for more, the more power it gives. The owner says how much that is:

| `mark` | |
|---|---|
| `normal` | harmless, or easy to take back |
| `careful` | can hurt many, or cannot be taken back |
| `power` | can give rights, run commands, load or name files, or open the server to others |
| `private` | tells something about people |
| `locked` | cannot be changed here, only in the file or in the game; the owner refuses it |
| **missing or unknown** | **as `power`** |

`needs-to-see` and `needs-to-change` are lists of words, all of which have to be fulfilled. **Whoever does not know a word does not fulfil it:** what needs it to be seen is not there, what needs it to be changed can only be read. 0.1 has no such word. Everything that makes something stricter will be one.

## Hints

Fields of a request that begin with `_`. Every request can have them, and whoever does not know one passes over it. So a hint never makes a request narrower.

| Hint | |
|---|---|
| `_by` | who asks: `{kind, name?, player?, for?}`. `kind` is `player`, `console`, `guest` or `agent`; missing or unknown it counts as `guest`, and never as more. `player` is a UUID, `for` who has let them in. Any plugin can write this; the server vouches only for the plugin that calls |
| `_can` | abilities of the asking side, with every request. Only then an answer may be of a kind that came with one |
| `_language` | such as `de`, for texts |
| `_limits` | the asking side takes more than everybody has to |

## Numbers

| | | |
|---|---|---|
| **For ever** | names of pages, words, abilities, buttons, `id`, versions: 64 letters. Paths, ids of blocks, objects, places to go on: 256. Blocks and shapes lie at most 8 deep | |
| **At least** | everybody takes 64 `pages`, 400 `blocks` and 262,144 `page-bytes` for a page; 100 `changes` and 262,144 `request-bytes` in a request; 100 `rows` and 50 `options` in an answer | whoever takes more says so with these names: the owner in `limits`, the asking side in `_limits`. A number below these counts as these |

## The event

`<plugin>:panel-changed` with `{page, object?, paths?, by?}`: values are others now, or objects have come or gone, whoever has done it. Without `paths` anything may be different. It has fields, so plugins in every language hear it. A plugin that never tells it is right as well; then the panel asks from time to time.

## How it grows

**Only by additions.** Nothing is taken away, renamed or gets another meaning, no number becomes smaller, and what may be missing never becomes needed.

- **A new field in an answer** can come any time. Whoever does not know it passes over it, and **sends it back unchanged where it is part of a value**: a record of which a panel knows only half keeps the other half. A panel that would lose such a part does not send the change.
- **A new field in a request, or a new function,** gets an ability, a short name such as `jump-1`. It is only sent to an owner that names it in `can`.
- **A new kind of answer** to `apply` or `do` gets one as well, and only goes to a request whose `_can` names it.
- **What is new for convenience** names something simpler in `else`. **What is stricter** is a word in `needs-to-see` or `needs-to-change`.

What an unknown thing means:

| Unknown | Meaning |
|---|---|
| kind of block | its `else`; otherwise with `path` and `shape` a `field`, with `blocks` a `section`; otherwise title and help |
| kind of shape | its `else`; otherwise the value is shown as text and is never part of a change |
| such a part within a list, record or map | it stays as it is while what is known beside it can change |
| mark | `power` |
| word in `needs-…` | not fulfilled |
| verb | not allowed |
| kind of page | its title, and that this panel cannot show it |
| `counts` | nobody knows when it counts |
| `from`, `state`, `tone`, `symbol` | nothing |
| word behind `refused` | refused |
| word behind `ask` | nothing has changed, and nobody here can answer it |
| word behind `end` | over, and a part may have happened |
| kind of answer | see [above](#changing-something) |
| value without `value`, `set` and `long` whose version is not `none` | not known, and not to be changed |
| hint, or field in a hint | passed over |
| **anything else in a request** | **refused** with `not-understood` |

**Names are for ever:** page, path, object, button, word. What is renamed says what it was in `was`; what is gone stands in `gone`.

The whole interface as a list is [`interface.lock`](../crates/soulkit-api/recorded/panel/interface.lock), and beside it are messages of each version. `scripts/interface-lock` compares it with the last release.

## In Java

A whole settings page without any helper; it passes the tests of the kit below. Only the Open Bukkit Layer is needed, which comes with Soulshale.

```java
package shop;

import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Properties;
import java.util.Set;
import java.util.TreeMap;
import java.util.UUID;
import org.openbukkit.apis.Data;

/** The settings of a shop as the interface shop:panel, docs/panel.md of SoulKit. */
final class ShopPanel {
    /** A no: nothing has changed. */
    private static final class Refusal extends Exception {
        final transient Data answer;

        Refusal(String word, String text) {
            answer = new Data().with("refused", word).with("text", text);
        }

        Refusal at(int change, String path, Data more) {
            answer.with("at", List.of(more.with("change", change).with("path", path)));
            return this;
        }
    }

    private final Path file;
    private Map<String, Object> values =
            new TreeMap<>(Map.of("open", true, "most-items", 64L, "greeting", "Welcome!"));
    /** What the last requests were answered, by plugin and id, so that none is carried out twice. */
    private final Map<List<String>, Data> answers = new LinkedHashMap<>() {
        @Override
        protected boolean removeEldestEntry(Map.Entry<List<String>, Data> eldest) {
            return size() > 256;
        }
    };

    ShopPanel(Path file) throws IOException {
        this.file = file;
        if (Files.exists(file)) {
            Properties all = new Properties();
            try (InputStream in = Files.newInputStream(file)) {
                all.load(in);
            }
            values.put("open", !"false".equals(all.getProperty("open")));
            values.put("most-items", Long.valueOf(all.getProperty("most-items", "64")));
            values.put("greeting", all.getProperty("greeting", "Welcome!"));
        }
    }

    synchronized Data answer(String caller, String function, Data request) {
        try {
            return switch (function) {
                case "describe" -> describe();
                case "page" -> page(request);
                case "read" -> read(request);
                case "apply" -> apply(caller, request);
                case "order" -> order(caller, request);
                default -> throw new Refusal("not-found", "There is no function " + function);
            };
        } catch (Refusal no) {
            return no.answer;
        } catch (RuntimeException unreadable) {
            // Something is missing or of another kind.
            return new Refusal("not-understood", "The request cannot be read").answer;
        }
    }

    private static Data describe() {
        return new Data().with("pages", List.of(new Data().with("id", "shop").with("title", "Shop")));
    }

    private static Data page(Data request) throws Refusal {
        only(request, "", "page");
        shop(request);
        return new Data().with("blocks", List.of(
                field("open", "Open", new Data().with("kind", "yes-no")),
                field("most-items", "Most items", new Data().with("kind", "whole").with("from", 1).with("to", 1000)),
                field("greeting", "Greeting", new Data().with("kind", "text").with("most", 100))));
    }

    private static Data field(String path, String title, Data shape) {
        return new Data().with("kind", "field").with("id", path).with("path", path)
                .with("title", title).with("shape", shape).with("mark", "normal");
    }

    private Data read(Data request) throws Refusal {
        only(request, "", "page", "paths");
        shop(request);
        List<?> paths = request.get("paths") == null ? List.copyOf(values.keySet()) : request.list("paths");
        Data all = new Data();
        for (Object path : paths) {
            all.with(known(path), value(known(path)));
        }
        return new Data().with("values", all);
    }

    private Data value(String path) {
        return new Data().with("value", values.get(path)).with("version", version(values.get(path)));
    }

    /** Made of the value, so it is the same after a restart, and another one after an edit by hand. */
    private static String version(Object value) {
        return UUID.nameUUIDFromBytes(value.toString().getBytes(StandardCharsets.UTF_8)).toString();
    }

    private Data apply(String caller, Data request) throws Refusal {
        only(request, "", "id", "changes", "asked");
        List<String> id = List.of(caller, request.text("id"));
        if (answers.containsKey(id)) {
            return answers.get(id);
        }
        Map<String, Object> newValues = new TreeMap<>(values);
        List<Data> before = new ArrayList<>();
        List<?> changes = request.list("changes");
        for (int i = 0; i < changes.size(); i++) {
            Data change = (Data) changes.get(i);
            // This page has nothing that could be taken away or made.
            only(change, "changes[" + i + "].", "page", "set");
            shop(change);
            Data old = new Data();
            for (Map.Entry<String, Object> set : change.data("set").fields().entrySet()) {
                String path = known(set.getKey());
                Data wanted = (Data) set.getValue();
                only(wanted, "changes[" + i + "].set." + path + ".", "value", "version");
                String now = version(newValues.get(path));
                if (!now.equals(wanted.text("version"))) {
                    Data more = new Data().with("value", newValues.get(path)).with("version", now);
                    throw new Refusal("conflict", "Somebody else has changed it").at(i, path, more);
                }
                Object value = wanted.get("value");
                String wrong = wrong(path, value);
                if (wrong != null) {
                    throw new Refusal("invalid", "A value is wrong").at(i, path, new Data().with("text", wrong));
                }
                old.with(path, newValues.put(path, value));
            }
            before.add(old);
        }
        // First on the disk, then in force: so "saved" is always true.
        save(newValues);
        values = newValues;
        List<Data> done = new ArrayList<>();
        for (Data old : before) {
            Data now = new Data();
            old.fields().keySet().forEach(path -> now.with(path, value(path)));
            done.add(new Data().with("page", "shop").with("values", now).with("before", old));
        }
        Data answer = new Data().with("done", done).with("saved", true);
        answers.put(id, answer);
        return answer;
    }

    private Data order(String caller, Data request) throws Refusal {
        only(request, "", "id", "cancel");
        Data answer = answers.get(List.of(caller, request.text("id")));
        if (answer == null) {
            throw new Refusal("not-found", "There is no such request");
        }
        return new Data().with("end", "done").with("answer", answer);
    }

    /** What is wrong with a value, or null. */
    private static String wrong(String path, Object value) {
        return switch (path) {
            case "open" -> value instanceof Boolean ? null : "It is yes or no";
            case "most-items" -> value instanceof Long n && n >= 1 && n <= 1000 ? null : "It is from 1 to 1000";
            default -> value instanceof String s && s.length() <= 100 ? null : "It has at most 100 letters";
        };
    }

    private void save(Map<String, Object> all) throws Refusal {
        Properties lines = new Properties();
        all.forEach((path, value) -> lines.setProperty(path, value.toString()));
        Path part = file.resolveSibling(file.getFileName() + ".part");
        try {
            try (FileOutputStream out = new FileOutputStream(part.toFile())) {
                lines.store(out, null);
                // On the disk, also after a loss of power.
                out.getFD().sync();
            }
            Files.move(part, file, StandardCopyOption.REPLACE_EXISTING);
        } catch (IOException problem) {
            throw new Refusal("not-saved", "The settings cannot be written: " + problem.getMessage());
        }
    }

    /** Refuses everything this plugin does not know, except hints. */
    private static void only(Data data, String place, String... known) throws Refusal {
        for (String name : data.fields().keySet()) {
            if (!Set.of(known).contains(name) && !(place.isEmpty() && name.startsWith("_"))) {
                Refusal refusal = new Refusal("not-understood", "This plugin does not know " + place + name);
                refusal.answer.with("field", place + name);
                throw refusal;
            }
        }
    }

    private static void shop(Data request) throws Refusal {
        if (!"shop".equals(request.get("page"))) {
            throw new Refusal("not-found", "There is no such page");
        }
    }

    private String known(Object path) throws Refusal {
        if (!(path instanceof String known) || !values.containsKey(known)) {
            throw new Refusal("not-found", "There is no value " + path);
        }
        return known;
    }
}
```

And in `onEnable`:

```java
ShopPanel panel = new ShopPanel(getDataFolder().toPath().resolve("shop.properties"));
PluginApis.of(this)
        .offer("shop:panel", 0, 1)
        .openAsync("describe", call -> panel.answer(call.caller(), "describe", call.request()))
        .restrictedAsync("page", call -> panel.answer(call.caller(), "page", call.request()))
        .restrictedAsync("read", call -> panel.answer(call.caller(), "read", call.request()))
        .restrictedAsync("apply", call -> panel.answer(call.caller(), "apply", call.request()))
        .restrictedAsync("order", call -> panel.answer(call.caller(), "order", call.request()))
        .register();
```

- **`restrictedAsync` runs beside the tick,** so a slow disk holds up nobody. `PluginApis.publish`, which tells the event, belongs on the main thread: `getServer().getScheduler().runTask(…)`.
- **A number arrives as `Long` or `Double`,** whatever the shape is: a price of 5 as `Long`, one of 5.5 as `Double`. Read it as `Number` and take `doubleValue()`.
- **The name before `:panel` is the id of the plugin,** which the layer makes of the name in `plugin.yml`: in small letters.
- **An edit of the file by hand** counts here after a restart, and a change before that writes over it. A plugin that has a command to reload reads the file before a change, or refuses while the file is another one than it has written.

### A page with things that come and go

It takes three more things. `describe` says it: `{"id": "items", "title": "Items", "kind": "objects", "verbs": ["change", "make", "remove"], "mark": "careful"}`. `page` answers the table, and under `object` the fields of one of them:

```json
{
  "blocks": [{ "kind": "table", "id": "all", "noun": { "one": "item", "many": "items" }, "empty": "Nothing for sale yet.", "columns": [
    { "path": "price", "title": "Price", "shape": { "kind": "decimal", "from": 0.01, "to": 1000000, "decimals": 2 }, "sort": true }
  ] }],
  "object": [
    { "kind": "field", "id": "price", "path": "price", "title": "Price", "shape": { "kind": "decimal", "from": 0.01, "to": 1000000, "decimals": 2 }, "mark": "normal" }
  ],
  "removal": "Nobody can buy it any more."
}
```

And there is the function `list`, whose answer stands [above](#objects). `read` gets `object` as well and answers `version` for the whole. A new one, a change and a removal in one request, and its answer:

```json
{ "id": "a1", "asked": true, "changes": [
  { "page": "items", "object": "coal", "make": { "price": 5 } },
  { "page": "items", "object": "iron", "set": { "price": { "value": 9.5, "version": "7c1e" } } },
  { "page": "items", "object": "mud", "remove": "03fa" }
] }
```

```json
{ "saved": true, "done": [
  { "page": "items", "object": "coal", "values": { "price": { "value": 5, "version": "e4da" } }, "before": {}, "version": "91b0" },
  { "page": "items", "object": "iron", "values": { "price": { "value": 9.5, "version": "9f12" } }, "before": { "price": 8 }, "version": "5d3c" },
  { "page": "items", "object": "mud", "values": {}, "before": {}, "version": "none" }
] }
```

`make` has no versions: if there is one with this name already, it is refused with `exists`.

## In Rust

With `soulkit-server` a plugin writes none of the above. **A page with settings** is one line, since [`settings!`](architecture.md) says names, ranges, explanations and marks already:

```rust
let pages = Panel::new("warps")
    .settings(Settings::new("settings", "Settings", &state.settings))
    .table(warps)
    .pages();
pages.offer(load, &gate)?; // in `load`; the gate is the section `[api]`
```

A setting gets its mark there: `most_warps: u32 = 100 => Whole(1, 10_000); mark(normal) unit "warps"`. Without one it counts as `power`. `.then(…)` runs after each change what the plugin does after a reload, and `.words(…)` gives the texts for rules of its own.

**A table of contents** needs three things: a `record!` with the values of one object, the trait `Objects`, and what a panel cannot know from the types:

```rust
impl Objects for State {
    type Object = Warp;

    fn list(&self, ask: &Ask) -> Found<Warp> {
        ask.find(self.warps().iter().map(|(name, warp)| (name.clone(), warp.clone())))
    }

    fn get(&self, name: &str) -> Option<Warp> {
        self.warps().get(name).cloned()
    }

    fn apply(&self, step: &mut Step<Warp>) -> Result<(), No> {
        let mut warps = self.warps(); // the lock
        step.compare(|name| warps.get(name).cloned())?;
        // Rules of its own: step.wanted(), step.refuse(…), or No::Ask("Really?".to_owned()).
        for warp in step.take() {
            match warp.after {
                Some(after) => warps.insert(warp.name, after),
                None => warps.remove(&warp.name),
            };
        }
        Ok(())
    }

    fn saving(&self) -> &Soon {
        &self.saving
    }
}

let warps = Table::new("warps", "Warps", state)
    .noun(Noun::new("warp", "warps"), "No warps yet.")
    .mark(&Mark::Normal, ["world", "x", "y", "z"])
    .can_make(Mark::Normal)
    .can_remove("Nobody can travel there any more.");
```

Search, order, filters, pages, versions, conflicts, repeated requests, several pages in one request, "saved" and the event come with it. After a command has changed something, `pages.changed(News::new("warps"))` tells whoever listens. [`examples/warps`](../examples/warps/src/panel.rs) is a whole one.

- **`apply` sees its own page only.** With several pages in a request it is first asked for each of them whether that would work, with nothing carried out, and then for each to do it.
- **Paths, titles and shapes come from the record** and stay as they are while the plugin runs. A text with [`options`](#proposals) is meant for a value that names something else, such as a category. `Table::object` makes the page by hand instead: with sections, and with values that come and go, such as flags of other plugins.
- **A page for tens of thousands** answers `list` with `ask.find_by(…)`, which reads only the values the request is about.
- **Who asks** is in `step.who()`, for a plugin whose own rules say who may do what; `step.forbid(…)` refuses it. `may_see` closes the whole page to somebody.
- **A refusal of the whole object** is `step.refuse(object, "", "it is not empty")`.
- **A file edited by hand** is the plugin's own business with contents: it has to look before it writes over it. `Objects::unsaved` tells whoever changed something that it did not get into the file.

**In a test** `Trial::new(&pages).settled(|| state.saving.finish()).run()` plays a panel, with the feature `testing` of `soulkit-api`: old versions, the same request twice, a wrong value among right ones, unknown fields, a full disk, a stop and an edit by hand. It names what does not keep to this page, and takes a plugin in any language that answers a function.

Without `soulkit-server`, `soulkit_api::panel` has the types of both sides, `Reader` for whoever asks, and the check of a description.
