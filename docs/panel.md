# Pages for a panel: the interface `<plugin>:panel`

A plugin can offer its settings and its contents, such as warps or regions, so that somebody can change them in a browser without the plugin knowing the browser. It says which pages it has, what each value may be, and changes them when it is asked to. A panel finds such plugins and draws the pages; a program for AI agents can read the same. Nobody has to know the other one, and without a reader nothing happens.

This page is the agreement, **version 1.0**. It stands on [the functions plugins call of each other](https://github.com/hthoene/soulshale/blob/dev/docs/plugins-calls.md) and nothing else, so it can be followed in any language: [a whole one in Java](#in-java) is at the end. In Rust `soulkit_server::panel` does nearly all of it.

**Versions:** from 1.0 on there are [only additions](#how-it-grows), for good: whatever follows is a 1.x that every panel for 1.0 reads. 1.0 itself is the draft 0.2 with additions, so whoever reads 1.0 reads 0.2 as well, for as long as there is a 1.x, and a plugin that offers only 0.2 stays readable. 0.1 was never published.

**Whoever asks looks for the interface in version 1.0, and for 0.2 if that is not there,** never for the newest one it knows: the server does not find an offer whose second number is lower than the one asked for. That number only says which page the author has read. What a plugin can do beyond 1.0 stands in `can` and in the list of its functions.

**A plugin offers 1.0.** SoulPanel 0.1 and SoulMCP 0.2 to 0.4 look for 0.2 alone. Who wants to be seen by them, too, offers both with the same functions behind them: the server keeps one offer for each first number side by side, and everybody takes the newest one they read. The requests are the same, so a request answered in one version is known in the other. SoulKit does so by itself until 30 June 2027; the first version after that offers 1.x alone.

## In short

1. The plugin `shop` offers an interface `shop:panel` in version `1.0`. That is the only place where the version stands.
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
| `page` | needed | `page` | [`blocks`, `object?`, `removal?`, `making?`, `gone?`](#what-a-page-is-made-of) |
| `read` | needed | `page`, `object?`, `paths?`, `after?`, `with?` | [`values`, `version?`, `title?`, `help?`, `next?`](#values) |
| `apply` | needed | `id`, `changes`, `asked?` | [an outcome](#changing-something) |
| `order` | if something goes on after an answer, or `saved` can be `false`; [useful for all](#changing-something) | `id`, `cancel?` | [how far it is](#what-became-of-it) |
| `list` | with objects | `page`, `count?`, `after?`, `skip?`, `search?`, `where?`, `sort?`, `paths?` | [`rows`, `next?`, `total?`, `more?`](#objects) |
| `check` | | `changes` | [an outcome](#trying-it-first) |
| `options` | with blocks that say `options` | `page`, `object?`, `path`, `text?`, `with?`, `count?` | [`options`, `more?`](#proposals) |
| `do` | with buttons | `id`, `page`, `object?`, `button`, `values?`, `asked?`, `file?`, `objects?` | [an outcome](#buttons) |
| `import` | with blocks `import` | `id` and one of `begin`, `piece`, `checksum`, `cancel` | [`at`, `preview?`](#files) |
| `export` | with blocks `export` | `id` and one of `begin`, `at`, `cancel` | [`file?`, `piece?`](#files) |

A function that is there can be used; nobody has to say so again.

## Refusals

A no is an answer and not an error, because after an error nobody is sure whether something has happened:

```json
{ "refused": "invalid", "text": "Most items: it is not from 1 to 1000.", "at": [{ "change": 0, "path": "most-items", "text": "it is not from 1 to 1000" }] }
```

**Nothing has changed then.** `refused` is a word for programs, `text` a sentence for people, never missing and in the language of `_language` if the plugin has it. It is what somebody reads first, so if there is one reason, it says that one, and not only that a value is wrong.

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
| `not-loaded`, `offline` | the world is not loaded; the player is not in the game |
| `unreadable` | a text cannot be read, such as a formula or a file |
| `refused-by-plugin` | another plugin has forbidden it |
| any other | the plugin's own, [with a point in it](#how-it-grows), such as `shop.sold-out`; the text has to do |

Which word for which case:

| Case | Word | `at` |
|---|---|---|
| a path in `set`, `make`, `where`, `sort` or `paths` that is not there | `not-found` or `invalid` | the change and the path, if it is in a change |
| a value is missing in `make` that has to be there | `invalid` | the change and the path |
| `unset` of a value that is not `optional` | `invalid` | the change and the path |
| a name no object can have | `invalid` | the change, without a path |
| a value that is `locked`, or that [needs `nobody`](#marks) to be changed | `invalid` | the change and the path |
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
| `can` | nothing | [abilities](#how-it-grows) of this plugin. In 1.0 there are `jump-1`, `file-1`, `chosen-1` and `unsaved-1` |
| `limits` | [as much as everybody](#numbers) | how much it takes in a request |
| `gone` | | pages that no longer exist: `{"<id>": "why"}` |

| Field of a page | If missing | |
|---|---|---|
| `id` | not allowed | 1 to 64 of `a-z`, `0-9`, `.`, `-`, `_`. For ever |
| `title` | not allowed | for people. It may change any time |
| `help` | | what it is for |
| `kind` | `values` | `values`: always there, such as settings. `objects`: things that come and go |
| `symbol`, `group` | | a picture by its name, but there are no names for it yet; pages with the same group stand together |
| `hash` | | is another text as soon as the page is made of something else. Without it the panel asks for the page each time |
| `verbs` | `["change"]` | what can be done: `change`, `make`, `remove` |
| `mark` | `power` | [how much power](#marks) making and removing objects gives |
| `needs-to-see`, `needs-to-change` | nobody has to fulfil anything | [conditions](#marks) |
| `settings` | `false` | of a page with `objects`: they are settings as well, such as limits for each group. A panel that saves all settings of a plugin as a text takes them along, besides all pages with `values` |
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
| `making?` | what somebody has to know who makes one: `{title?, help?, options?}`. `title` is what its name is called, such as "World", `help` what it may be. `options` is the path of a value of the objects, also of a locked one: its [proposals](#proposals), asked for without an `object`, are the names there can be |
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
| `counts` | `now` | when a new value counts: `now`, `reload`, `restart`. Of a secret as well |
| `unit` | | what a number counts |
| `none`, `none-title` | | the value that means "none", which may lie outside of the shape, and what that is called |
| `secret` | `false` | the value is never sent, only whether there is one |
| `optional` | `false` | it can be taken away with `unset` |
| `above-title` | | without a value of its own it [comes from above](#values), and this is what that is called, such as "the server". Such a value is `optional` as well, or there is no way back. What comes from above counts then, and not the `default` |
| `options` | `false` | the function `options` has proposals |
| `size` | the panel chooses | how much room it needs: `short` for a few letters, `half` so that two stand side by side, `full`. Only a hint; an unknown word is none |
| `with` | it stands for itself | the paths of the values it is worked out of, on the same page and none of them secret. Whoever types another one can [ask what it would be](#what-is-typed-and-not-saved) |

**Kinds of blocks:**

| Kind | Has | |
|---|---|---|
| `field` | a value | the panel chooses what edits it from the shape, for a text one line. **This is enough for all settings** |
| `long-text`, `code`, `slider`, `three-way` | a value | the same with a special look; a `long-text` has several lines |
| `section` | `blocks`, `folded?` | blocks that belong together |
| `flags` | `blocks`, `noun?` | many `optional` values most of which are missing: those that are there are shown, the others can be searched and added |
| `table` | `columns`, `sort?`, `order?`, `filters?`, `noun?`, `empty?`, `chosen?` | the objects of the page, by the function `list` |
| `button` | `blocks?`: fields asked for first; `asks?`: it [asks by itself](#buttons) | an action. The title says what happens |
| `import` | `kinds`: endings such as `csv`, in small letters and without a dot; `most`: how many bytes; `several?`: more than one can be chosen, each for itself | a button that takes a [file](#files) |
| `export` | | a button that gives a [file](#files) |
| `text` | `text` | an explanation |
| `notice` | `text`, `tone?`: `info`, `good`, `warning` or `bad` | the same, so that it is seen. Without a tone it is `info` |
| `facts` | `facts`: `[{value, title?, help?}]` | things to know at a glance |
| `link` | `to`: `{plugin?, page, object?, block?}` | another page, also of another plugin. Always fields, never one text |

**What a text can look like:** the `text` of the blocks `text` and `notice` can have paragraphs, `#` headings, lists, `**bold**`, `` `code` `` and `[links](https://…)`. Whoever cannot draw them shows the signs. Every other text for people is shown letter by letter.

**A panel may know more kinds and fields than these,** such as a chart. They belong to that panel and not to this agreement, and can change with it. Whoever uses such a kind names an `else`, or gives it a `path` and a `shape`.

**A column** has `path`, `title`, `shape`, and `unit?`, `sort?` (the list can be sorted by it), `search?` (the search looks into it), `edit?` (can be changed in the row), `narrow?` (stays on a small screen). `sort` of the table says how it is sorted at first, `[{path, down?}]`; [`order`](#an-order-people-give) that its objects can be moved; `filters` lists the paths `where` works for; `noun` is `{one, many}`; `empty` is what stands there without any object; `chosen` is a list of blocks `button` that are pressed [for several objects at once](#buttons).

## What a value may be

`shape` says it apart from the block, so that a panel can check a value whose block it does not know. **The owner checks every value itself in any case,** everything its shape says and what no shape can say:

- **Whether something exists,** such as a world, a player or an id. A shape only says what it looks like.
- **Two values that depend on each other,** such as `max-threads` that is at least `threads`: the owner looks at both as they would be after the change, and refuses with `invalid`. `at` names the one that was changed, or both, and `text` the rule. If somebody else has changed the other one meanwhile, that is `invalid` as well and no `conflict`: the request does not name it.
- **A choice that changes while the plugin runs,** such as the category of an item: a `text` with [`options`](#proposals), whose proposals have titles. A `word` is for words that are always the same.

| `kind` | Can say | The value |
|---|---|---|
| `yes-no` | | `true` or `false` |
| `whole` | `from?`, `to?` | a whole number, both ends included |
| `decimal` | `from?`, `to?`, `decimals?` | a number with at most so many digits behind the point |
| `text` | `least?`, `most?`, `markup?` | a text with so many characters. `markup` says how colours are written in it, so that a panel can show what it looks like: `minimessage` for `<gold>Name`, `legacy` for `&6Name` and `&#e6b04aName`. Whoever does not know the word shows the text as it is. [More about texts](#texts) |
| `word` | `words`: `[{value, title?, help?}]` | one of these |
| `list` | `of`: a shape, `most?` | a list |
| `record` | `fields`: `[{name, shape, title?, help?, unit?, default?, optional?}]` | fields with these names |
| `map` | `of`: a shape, `most?` | fields with names a person chooses |
| `player` | `groups?`, `names?` | a UUID as text. With `groups: true` also a group of players, `g:builders`; with `names: true` also somebody only known by the name, `n:Alex` |
| `world` | | the id of a world, `minecraft:overworld` |
| `position` | | `{x, y, z, world?, yaw?, pitch?}`, numbers and the id of a world |
| `area` | | an area as text: `cuboid <world> x,y,z x,y,z` or `poly2d <world> min-y max-y x,z x,z x,z …` |
| `id` | `registry?`: `block`, `item` … | the id of something in the game, `minecraft:stone` or `stone` |
| `color` | `bold?` | a colour of the chat, `red` or `#e6b04a`; with `bold` also ` bold` behind it, and `none bold` for bold alone |
| `checked` | | a text only the owner can check, such as a formula |

<a id="texts"></a>**Texts:** `least` and `most` count every letter that is typed, also those of `<gold>`. A line break is `\n`; an owner that cannot use one refuses it. A tag nobody knows is no mistake. **Tags such as `<click:run_command:…>` give power:** the plugin leaves them out when it shows the text, or the value has the mark `power`.

**The forms of `area`, `player`, `color` and `position` stay as they are.** A new form, such as a round area, comes as a new shape. A value that does not fit its shape all the same, also one in a list, is shown as it is. It can be replaced by one that fits, and is never sent back.

A shape can have an `else` as well: a simpler shape **that every value of it fits, too**. A secret always has a path of its own; there is none within a list, record or map, because nobody could say later whose secret an entry without one was.

## Values

`read` answers:

```json
{ "values": {
  "open": { "value": true, "version": "3" },
  "most-items": { "value": 64, "version": "1", "from": "default" },
  "view": { "value": 10, "stored": 12, "counts": "restart", "version": "8" },
  "passengers": { "value": 20, "from": "above", "version": "none" },
  "map-key": { "set": false, "set-stored": true, "counts": "restart", "version": "f31c-2" }
} }
```

`view` was 10 when the server started, and somebody has set 12 since. `passengers` has no value of its own and is as many as the server has. `map-key` is a secret: there was none, a new one is saved, and it counts after a restart.

| Field of a value | |
|---|---|
| `value` | what is in force. Missing if it is not there, secret or too long |
| `version` | 1 to 64 letters. Only the owner knows what they mean; everybody else compares them. `none` is that of a value with nothing of its own. With a `value` beside it there is one all the same |
| `stored?` | what the file has, if that is something else |
| `counts?` | when what is stored counts, if that is not now: `reload`, `restart`. A secret has it without `stored`, which would tell it |
| `from?` | `default`: nobody has set it. Its `version` is one like any other, or `none`; both are right. `above`: it is as in what this falls back on. `value` is that then, and `version` is `none`, because nothing of its own is there: `set` gives it one, `unset` takes it away again. What is above can change without a conflict here |
| `state?` | `saving`: it will be on the disk in a moment. `not-saved`: it could not be written. `text?` says more |
| `set?` | of a secret, instead of the value: whether there is one in force |
| `set-stored?` | of a secret: whether the file has one. Only together with `counts`, as long as the file has something else than what is in force. Without it nobody knows which, and only `counts` says that a change waits |
| `long?` | of a value that is too long for the answer: its bytes. It is only shown as that, and never sent back |

- **A version is another one after every change that makes a difference.** It can be made of the content or be a counter. If file and value in force differ, it has to change with either of them, so that nobody writes over an edit by hand unseen.
- **A value that was taken away and still counts until a restart** has a version of its own, or `none` already. Both are right: `none` does not say that nothing is in force.
- **The version of a secret must not help to guess it.** A plain checksum of a weak password does. A counter is fine if it is kept, or has something in front that is new at every start: one that begins at 1 again takes an old page for a new one.
- With `paths` only these are answered. `version` is that of a whole object, which `remove` names. `title` and `help` are the object's.
- An answer that would be longer than 1 MiB ends earlier and has `next`; the next request names that as `after`. Places to go on have 1 to 256 letters and belong to the owner.

### What is typed and not saved

A value with `with` is worked out of others, such as a sum. While somebody types another price, the panel can ask what the sum would be: `read` with `with: {"price": 12}` answers the values it asks for in `paths` as they would be then, and `null` stands for a value that is not there. **Only for an owner that names the ability `unsaved-1`.**

- Only what is worked out changes. Every other value, and each `version`, is as it stands.
- Nothing is kept and nothing is done, and it is no permission to save it.
- The owner checks these values like those of a change and refuses with `invalid`. A secret is refused in any case.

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
| `sort` | `[{path, down?}]`: by the first one, what is equal there by the next one, and so on |
| `paths` | these values of each; missing: those of the columns, and those [`order`](#an-order-people-give) names |

A condition the owner cannot fulfil is refused, never passed over: a longer list than was asked for would be taken for the right one.

### An order people give

Things that have an order, such as the items of a shop, get a number for it, and the table says so with `order`: `{path, within?}`.

```json
{ "kind": "table", "id": "all", "columns": [], "order": { "path": "place", "within": "category" } }
```

- `path` is the number, the lowest comes first. With `within` each value there has an order of its own, and what is moved to another one gets that value as well.
- **The owner lists by it as long as `sort` is missing:** what belongs together stands together, and there the lowest number comes first. Which category comes first is up to the owner.
- **Moving is a change like any other.** A panel gives what was moved a number between its neighbours. If there is none left, those behind it get new ones in the same request, which holds [100 changes](#numbers) at least. So leave gaps: 10, 20, 30.
- Two objects with the same number are no mistake: the owner lists them in an order that stays the same.
- A panel that does not know `order` shows the number as a field.

## Changing something

```json
{ "id": "7f3a…", "changes": [
  { "page": "shop", "set": { "most-items": { "value": 32, "version": "1" } } },
  { "page": "warps", "object": "old", "remove": "7" }
] }
```

`id` has 1 to 64 letters, is made up by whoever asks and used once. A change has `page`, `object?`, and one line of **these three**:

| | |
|---|---|
| `set`, `unset`, `add`, `take` | other values for something that is there. `set`: `{"<path>": {value, version}}`. `unset`: `{"<path>": version}`, the value goes. `add` and `take`: `{"<path>": [values]}`, into and out of a list that is a set, such as members; they need no version, so two people can do it at once. All four can stand in one change, each path in one of them |
| `make` | `{"<path>": value}`: a new object. Its name is `object`, if the owner does not give it one |
| `remove` | the version of the whole object: it goes |

A new secret, and a value that is taken from above again:

```json
{ "page": "ships", "set": { "map-key": { "value": "…", "version": "f31c-2" } }, "unset": { "passengers": "5" } }
```

**The owner does, in this order:**

1. It looks whether it knows the `id`, and gives the same answer as before if it does.
2. It refuses what it does not understand.
3. It takes its lock and compares every version. The changes are looked at one after the other, each on top of those before it, also of those on other pages: a new category and an item in it can be one request, and so can the last item of a category and the category itself.
4. It checks every value.
5. It changes everything at once, or nothing.
6. It answers, writes to the disk, and tells the event.

**The answer has exactly one of these fields.** Should there be several, the first one counts:

| Field | With | |
|---|---|---|
| `refused` | `text`, `at?` | [nothing has changed](#refusals) |
| `ask` | `text` | nothing has changed: a person should agree first, to what the `text` says. The word is `confirm`. Then the same again with a new `id` and `asked: true` |
| `order` | | it goes on; the text is the `id`, and [`order`](#what-became-of-it) says how far it is |
| `done` | `saved` | it is in force, or will be as soon as `counts` of the value says. `saved: true`: and on the disk. `false`: `order` says when |
| none | | **nobody knows.** Never ask for the same again: ask `order`, or read and compare |

`done` is a list with an entry for each change:

| Field | |
|---|---|
| `page`, `object?` | of a new object the name it has got |
| `values` | those that were named, as `read` would give them now. Empty for an object that is gone |
| `before` | `{"<path>": value}`: what they were. Without secrets, and without what had no value of its own, such as one from above |
| `version?` | of the whole object, `none` if it is gone |

**After a call without an answer** the same holds as for an answer nobody knows. `order` tells what became of the `id`; if that is `not-found`, reading tells it. How many requests an owner remembers is its own business. At least the last few belong there, since the same request can arrive twice.

**A full disk:** an owner that writes first refuses with `not-saved` and has changed nothing. One that writes later says `saved: false`, and `order` goes on without `end`, with the reason in `text`. Both are right. To say `saved: true` is not.

### What became of it

`order` with the `id` of an `apply` or `do` answers `{share?, text?, end?, answer?, cancel?}`. `share` is from 0 to 1, `text` says what it is doing. Without `end` it goes on. Once it is over, `answer` is what the request was answered, or would have been.

| `end` | |
|---|---|
| `done` | all of it is done and on the disk |
| `unsaved` | it is in force and not on the disk, and nobody tries any more |
| `refused` | nothing has changed |
| `failed`, any other | it is over, and a part may have happened |

With `cancel: true` in the request it shall stop, if it can. In the answer `cancel` says whether it would stop now: only with `true` a panel offers "stop", and without the field it says that the work cannot be stopped. It may change while the work goes on, for instance once something has begun that cannot be left half done. A plugin that ignores the wish leaves the field out. An `id` nobody remembers is refused with `not-found`. An owner answers `order` only to the plugin that has made the request.

### Trying it first

`check` gets `changes` as `apply` does, does nothing, and answers `refused` or `ask` as `apply` would, or `checked`: a list with `{page, object?, counts?}` for each change, where `counts` names the values that would count later: `{"<path>": "restart"}`. Without any of these nobody can say beforehand.

### Proposals

`options` answers `{options: [{value, title?, help?}], more?}` for the value `path`. `text` is what was typed so far, `with` other values of the page as they stand there. The panel can send other values than these.

### Buttons

`do` presses one, with what was typed into its fields as `values`. It answers as `apply` does, but `done` is `{text?, values?, link?, blocks?}`: a sentence, values for fields of the page as proposals, an address to go to, blocks to show. Whoever wants to know more reads.

**A button that asks by itself** says `asks: true`. It is a promise: without `asked` it never does anything, but always answers `ask`, with all that would happen in the `text`, or a refusal. A panel that asks a person before a button with the mark `power` leaves its own question out then, and shows what was typed together with that of the owner, so that they are asked once. Without `asks` nobody knows beforehand whether a question comes, and both ask.

**For several objects at once:** the buttons in `chosen` of a `table` are for objects somebody has chosen in it. `do` has `objects` then and no `object`. **Only for an owner that names the ability `chosen-1`.**

```json
{ "id": "k3", "page": "animals", "button": "feed", "objects": [{ "object": "max", "version": "4" }, { "object": "eve", "version": "2" }] }
```

- `version` is that of the whole object as it was seen, from `list` or `read`.
- There is at least one, none twice, and at most as many as a request has [changes](#numbers); otherwise nothing is done and the whole request is refused.
- **Each stands for itself:** what cannot be done to one is done to the others. `done.objects` says it for each, in the order of the request, also if it was done to none: `{object, refused?, text?, version?}`. `refused` is a word as [above](#refusals), such as `not-found` or `conflict`, with the reason in `text`. Without it, it was done. `version` is that of the object now.
- `ask` is one question for all of them, `mark` holds as for any button, and `order` says how far longer work is.

A button that is not in `chosen` refuses `objects`, and one that is refuses to be pressed without.

### Files

A plugin takes files with a block `import` and gives some with `export`. It names the ability `file-1` then. A file travels in pieces of at most 65,536 bytes, as bytes and not as text, each after the answer to the one before.

**Into the plugin.** Nothing changes until a person has seen what the file would do:

```mermaid
sequenceDiagram
    participant P as Panel
    participant S as Plugin "shop"
    P->>S: import { id: "f1", begin: { page, object?, block, name, bytes } }
    S-->>P: { at: 0 }
    P->>S: import { id: "f1", piece: { at: 0, bytes } }
    S-->>P: { at: 65536 }
    P->>S: import { id: "f1", checksum }
    S-->>P: { at: 90000, preview: { text: "212 prices, 30 change", blocks?, mark? } }
    P->>S: do { id: "p1", page, object?, button: block, file: "f1" }
    S-->>P: { done, saved }
```

- `id` is made up like that of `apply`, once for each file, and has nothing to do with that of `do`.
- `begin` asks whether the file would be taken, by its name and size. `name` is what it is called where it comes from: **a text to show, which can be anything, also `../../ops.json`**. It is never a path.
- `at` in an answer is how many bytes are there, and the next piece begins there, whatever was sent. So a piece that was sent twice does no harm, and after a lost connection `begin` with the same `id` says where to go on.
- `checksum` is the SHA-256 of the whole in hexadecimal digits. Without `preview` in the answer the plugin still reads the file, and the same is asked again.
- `mark` in a preview says that this file gives more power than others, such as one with commands in it. The stronger one of it and that of the block counts. **What a file does beyond what one would think stands in `blocks`.**
- `do` with `file` does it. The file is used up then, also if that was refused. The same `id` of the `do` again gets the same answer, as always.
- `cancel` gives it up. After a refusal nothing of the file is left, and the plugin forgets one nobody has asked for in an hour, and all when it stops.

**Out of the plugin:** `export` with `begin: {page, object?, block}` makes the file, then `at: 0` answers `{file: {name, bytes, checksum}, piece}`, and so on until all bytes are there. Without `file` in the answer the plugin is still at it, and the same is asked again. `cancel` says that it was received.

**Every file is hostile.** The plugin counts bytes itself and believes no `bytes` of somebody else, writes under a name of its own, unpacks only up to a limit, and follows no path in an archive. In Rust all of that [is there](#in-rust).

## Marks

Whoever lets people change things asks for more, the more power it gives. The owner says how much that is:

| `mark` | |
|---|---|
| `normal` | harmless, or easy to take back |
| `careful` | can hurt many, or cannot be taken back |
| `power` | can give rights, run commands, load or name files, or open the server to others |
| `private` | tells something about people |
| `locked` | cannot be changed here, only in the file or in the game; the owner refuses it. `help` says why, and where it can be changed |
| **missing or unknown** | **as `power`** |

**A value that is private and cannot be changed here** has the mark `private` and `needs-to-change: ["nobody"]`, since `locked` would take the place of `private`. `nobody` is a word nobody ever fulfils, and the owner refuses a change of it as with `locked`.

`needs-to-see` and `needs-to-change` are lists of words, all of which have to be fulfilled. **Whoever does not know a word does not fulfil it:** what needs it to be seen is not there, what needs it to be changed can only be read. 1.0 has no word but `nobody`. Everything that makes something stricter will be one.

## Hints

Fields of a request that begin with `_`. Every request can have them, and whoever does not know one passes over it. So a hint never makes a request narrower.

| Hint | |
|---|---|
| `_by` | who asks: `{kind, name?, player?, for?}`. `kind` is `player`, `console`, `guest` or `agent`; missing or unknown it counts as `guest`, and never as more. `player` is a UUID, `for` who has let them in. Any plugin can write this; the server vouches only for the plugin that calls |
| `_can` | abilities of the asking side, with every request. Only then an answer may be of a kind that came with one |
| `_language` | such as `de` or `pt-BR`: [the language for texts](#languages). Missing: English |
| `_limits` | the asking side takes more than everybody has to |

## Languages

`_language` stands in every request, and **every text for people in its answer** can be in that language: titles, explanations and choices of `describe` and `page`, the `text` of refusals, questions, results and progress, what stands `at` a value, previews of files.

- **`_language` is a language tag** such as `de` or `pt-BR`, at most 35 letters. Capitals do not matter, and `_` counts as `-`. Whoever does not have exactly this one takes the language before the first `-`, then English.
- **A plugin that does not have the language answers in English.** So does one that does not know the hint; there is nothing else to do for it. A text whose translation is missing is English alone.
- **Only texts for people change.** Ids, paths, values, words such as `invalid`, versions and names of objects are the same in every language, so a change made on a German page fits an English one.
- **`hash` of a page is another one in another language,** or whoever keeps pages would show the wrong one.
- The language can change from one request to the next. A request that is repeated is answered as before, in the language of then.
- Files that `export` gives, the log and configuration files stay as they are.

A panel in several languages sends the one its own pages are in, so that both fit together. One in a single language sends that of whoever reads.

## Numbers

| | | |
|---|---|---|
| **For ever** | names of pages, words, abilities, `id`, versions: 64 letters. Paths, ids of blocks, which a button is too, objects, places to go on: 256. `_language`: 35. Blocks and shapes lie at most 8 deep. A piece of a file has at most 65,536 bytes, `at` of a refusal 262,144 | |
| **At least** | everybody takes 64 `pages`, 400 `blocks` and 262,144 `page-bytes` for a page; 100 `changes` and 262,144 `request-bytes` in a request; 100 `rows` and 50 `options` in an answer | whoever takes more says so with these names: the owner in `limits`, the asking side in `_limits`. A number below these counts as these |
| **At least** | whoever asks waits 1 second for `describe`, 30 for `apply` and `do`, 5 for everything else. A file nobody asks for is kept for an hour | what takes longer answers `order` to `apply` and `do`, and `busy` to anything else, also while a plugin is not ready yet. `import` and `export` [say that they are still at it](#files) |

**Letters are code points of Unicode,** in titles, texts, paths and names of objects, and not units as `length` counts them in Java and JavaScript: 🦁 is one.

## The event

`<plugin>:panel-changed` with `{page, object?, paths?, by?}`: values are others now, or objects have come or gone, whoever has done it. `by` is who, in the form it has [in `at`](#refusals). Without `paths` anything may be different. It has fields, so plugins in every language hear it. A plugin that never tells it is right as well; then the panel asks from time to time.

## How it grows

**Only by additions.** Nothing is taken away, renamed or gets another meaning, no number becomes smaller, and what may be missing never becomes needed.

- **A new field in an answer** can come any time. Whoever does not know it passes over it, and **sends it back unchanged where it is part of a value**: a record of which a panel knows only half keeps the other half. A panel that would lose such a part does not send the change.
- **A new field in a request, or a new function,** gets an ability, a short name such as `jump-1`. It is only sent to an owner that names it in `can`.
- **A new kind of answer** to `apply` or `do` gets one as well, and only goes to a request whose `_can` names it.
- **What is new for convenience** names something simpler in `else`. **What is stricter** is a word in `needs-to-see` or `needs-to-change`.

- **Names and words of this agreement never contain a point.** A plugin that adds something of its own puts one in: the refusal `shop.sold-out`, the field `shop.glow` of a block, the ability `shop.trade-1`. So nothing that comes later can mean something else. Whoever has an own word without a point can keep it, but a later version may give it a meaning. Ids and paths belong to the plugin anyway and may have points.

For whoever extends this agreement:

- **A new field never changes what those beside it mean.** If it would, it is a new kind with an `else`: a table inside an object as a field of `table` would list the wrong objects in an old panel.
- **What makes an answer stricter** goes only to whoever names it in `_can`. From everybody else the owner holds back what it is about.
- **`describe` never gets a field in its request,** only hints: what a plugin can do is known after it.

What an unknown thing means:

| Unknown | Meaning |
|---|---|
| kind of block | its `else`; otherwise with `path` and `shape` a `field`, with `blocks` a `section`; otherwise title and help |
| kind of shape | its `else`; otherwise the value is shown as text and is never part of a change |
| such a part within a list, record or map | it stays as it is while what is known beside it can change |
| value that does not fit its shape | shown as it is; it can be replaced by one that fits, and is never sent back |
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

The whole interface as a list is [`interface.lock`](../crates/soulkit-api/recorded/panel/interface.lock), and beside it are messages of each version: those of 1.0 in a folder for each plugin that has said them. `scripts/interface-lock` compares it with the last release.

## In Java

Settings and a table of items without any helper. It passes the tests of the kit below, and its messages are [among the recorded ones](../crates/soulkit-api/recorded/panel/0.2): `java-make` has a new object, `java-remove` one that goes. Only the Open Bukkit Layer is needed, which comes with Soulshale. For settings alone everything about `items`, `make`, `remove` and `list` can go.

```java
package shop;

import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.math.BigDecimal;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Properties;
import java.util.Set;
import java.util.TreeMap;
import java.util.UUID;
import org.openbukkit.apis.Data;

/** The settings of a shop and what it sells, as the interface shop:panel, docs/panel.md of SoulKit. */
final class ShopPanel {
    /** A value: what it is called, what it may be, and what it is in the beginning. */
    private record Field(String path, String title, Data shape, Object start) {
        Data block() {
            return new Data().with("kind", "field").with("id", path).with("path", path)
                    .with("title", title).with("shape", shape).with("mark", "normal").with("default", start);
        }

        /** What is wrong with a value, or null. */
        String wrong(Object value) {
            return switch (shape.text("kind")) {
                case "yes-no" -> value instanceof Boolean ? null : "It is yes or no";
                case "text" -> value instanceof String text && text.codePointCount(0, text.length())
                        <= shape.integer("most") ? null : "It has at most " + shape.get("most") + " letters";
                default -> value instanceof Number number && fits(number)
                        ? null : "It is a number from " + shape.get("from") + " to " + shape.get("to");
            };
        }

        /** A whole number arrives as Long, any other one as Double, whatever the shape is. */
        private boolean fits(Number number) {
            double value = number.doubleValue();
            long digits = shape.get("decimals") == null ? 0 : shape.integer("decimals");
            return value >= shape.number("from") && value <= shape.number("to")
                    && BigDecimal.valueOf(value).stripTrailingZeros().scale() <= digits;
        }

        /** The same number in one way, or its version would change without a reason. */
        Object read(Object value) {
            return switch (shape.text("kind")) {
                case "whole" -> ((Number) value).longValue();
                case "decimal" -> ((Number) value).doubleValue();
                default -> value;
            };
        }

        Object parse(String text) {
            return switch (shape.text("kind")) {
                case "yes-no" -> Boolean.valueOf(text);
                case "text" -> text;
                default -> read(Double.valueOf(text));
            };
        }
    }

    private static Data shape(String kind) {
        return new Data().with("kind", kind);
    }

    /** What stands on each page. The settings are one object without a name, items there are many. */
    private static final Map<String, List<Field>> PAGES = new TreeMap<>(Map.of(
            "shop", List.of(
                    new Field("open", "Open", shape("yes-no"), true),
                    new Field("most-items", "Most items", shape("whole").with("from", 1).with("to", 1000), 64L),
                    new Field("greeting", "Greeting", shape("text").with("most", 100), "Welcome!")),
            "items", List.of(
                    new Field("price", "Price",
                            shape("decimal").with("from", 0.01).with("to", 1_000_000).with("decimals", 2), 1.0),
                    new Field("place", "Place", shape("whole").with("from", 0).with("to", 10_000), 0L))));

    /** A no: nothing has changed. */
    private static final class Refusal extends Exception {
        final transient Data answer;

        Refusal(String word, String text, Data... at) {
            answer = new Data().with("refused", word).with("text", text);
            if (at.length > 0) {
                answer.with("at", List.of(at));
            }
        }
    }

    private final Path file;
    /** Page, object, path, value. */
    private Map<String, Map<String, Map<String, Object>>> all = new TreeMap<>();
    /** What the last requests were answered, by plugin and id, so that none is carried out twice. */
    private final Map<List<String>, Data> answers = new LinkedHashMap<>() {
        @Override
        protected boolean removeEldestEntry(Map.Entry<List<String>, Data> eldest) {
            return size() > 256;
        }
    };

    ShopPanel(Path file) throws IOException {
        this.file = file;
        all.put("shop", new TreeMap<>(Map.of("", fresh("shop"))));
        all.put("items", new TreeMap<>());
        if (!Files.exists(file)) {
            all.get("items").put("bread", fresh("items"));
            return;
        }
        Properties lines = new Properties();
        try (InputStream in = Files.newInputStream(file)) {
            lines.load(in);
        }
        for (String line : lines.stringPropertyNames()) {
            // items/bread/price: only the name of an object can hold more of these signs.
            int first = line.indexOf('/');
            int last = line.lastIndexOf('/');
            String page = line.substring(0, first);
            Field field = field(page, line.substring(last + 1));
            if (field != null) {
                String object = first == last ? "" : line.substring(first + 1, last);
                Object value = field.parse(lines.getProperty(line));
                all.get(page).computeIfAbsent(object, name -> fresh(page)).put(field.path(), value);
            }
        }
    }

    private static Map<String, Object> fresh(String page) {
        Map<String, Object> values = new TreeMap<>();
        PAGES.get(page).forEach(field -> values.put(field.path(), field.start()));
        return values;
    }

    synchronized Data answer(String caller, String function, Data request) {
        try {
            return switch (function) {
                case "describe" -> describe();
                case "page" -> page(request);
                case "read" -> read(request);
                case "list" -> list(request);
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
        return new Data().with("pages", List.of(
                new Data().with("id", "shop").with("title", "Shop"),
                new Data().with("id", "items").with("title", "Items").with("kind", "objects")
                        .with("verbs", List.of("change", "make", "remove")).with("mark", "normal")));
    }

    private static Data page(Data request) throws Refusal {
        only(request, "", "page");
        List<Field> fields = PAGES.get(known(request));
        List<Data> blocks = fields.stream().map(Field::block).toList();
        if (request.text("page").equals("shop")) {
            return new Data().with("blocks", blocks);
        }
        List<Data> columns = fields.stream().map(field -> new Data().with("path", field.path())
                .with("title", field.title()).with("shape", field.shape()).with("sort", true)).toList();
        Data table = new Data().with("kind", "table").with("id", "all").with("columns", columns)
                .with("filters", List.of("price")).with("order", new Data().with("path", "place"))
                .with("noun", new Data().with("one", "item").with("many", "items"))
                .with("empty", "Nothing is for sale.");
        return new Data().with("blocks", List.of(table)).with("object", blocks)
                .with("removal", "Nobody can buy it any more.");
    }

    private Data read(Data request) throws Refusal {
        only(request, "", "page", "object", "paths");
        String page = known(request);
        Map<String, Object> values = all.get(page).get(name(page, request));
        if (values == null) {
            throw new Refusal("not-found", "There is no " + request.get("object"));
        }
        Data answer = new Data().with("values", stamped(values, paths(page, request)));
        return page.equals("shop") ? answer : answer.with("version", version(values));
    }

    private Data list(Data request) throws Refusal {
        only(request, "", "page", "count", "after", "search", "where", "sort", "paths");
        String page = known(request);
        if (page.equals("shop")) {
            throw new Refusal("not-found", "This page has no objects");
        }
        List<Map.Entry<String, Map<String, Object>>> rows = new ArrayList<>(all.get(page).entrySet());
        String search = request.get("search") == null ? "" : request.text("search").toLowerCase();
        rows.removeIf(row -> !row.getKey().toLowerCase().contains(search));
        for (Object one : each(request, "where")) {
            Data where = (Data) one;
            only(where, "where[].", "path", "is", "from", "to");
            Field field = known(page, where.text("path"));
            double from = where.get("from") == null ? Double.NEGATIVE_INFINITY : where.number("from");
            double to = where.get("to") == null ? Double.POSITIVE_INFINITY : where.number("to");
            List<?> is = where.get("is") == null ? null
                    : where.list("is").stream().filter(value -> field.wrong(value) == null).map(field::read).toList();
            rows.removeIf(row -> {
                Object value = row.getValue().get(field.path());
                double number = ((Number) value).doubleValue();
                return is != null && !is.contains(value) || number < from || number > to;
            });
        }
        // Without a wish in the order the table tells of.
        List<?> sorts = each(request, "sort");
        Comparator<Map.Entry<String, Map<String, Object>>> order = null;
        for (Object one : sorts.isEmpty() ? List.of(new Data().with("path", "place")) : sorts) {
            Data sort = (Data) one;
            only(sort, "sort[].", "path", "down");
            String path = known(page, sort.text("path")).path();
            Comparator<Map.Entry<String, Map<String, Object>>> by =
                    Comparator.comparingDouble(row -> ((Number) row.getValue().get(path)).doubleValue());
            by = Boolean.TRUE.equals(sort.get("down")) ? by.reversed() : by;
            order = order == null ? by : order.thenComparing(by);
        }
        rows.sort(order);
        int start = request.get("after") == null ? 0 : Integer.parseInt(request.text("after"));
        long count = request.get("count") == null ? 100 : Math.clamp(request.integer("count"), 1, 100);
        List<Data> found = new ArrayList<>();
        for (var row : rows.stream().skip(start).limit(count).toList()) {
            found.add(new Data().with("object", row.getKey()).with("version", version(row.getValue()))
                    .with("values", stamped(row.getValue(), paths(page, request))));
        }
        Data answer = new Data().with("rows", found).with("total", rows.size());
        int next = start + found.size();
        return next < rows.size() ? answer.with("next", String.valueOf(next)) : answer;
    }

    private Data apply(String caller, Data request) throws Refusal {
        only(request, "", "id", "changes", "asked");
        List<String> id = List.of(caller, request.text("id"));
        if (answers.containsKey(id)) {
            return answers.get(id);
        }
        // A copy, so that a no in the middle leaves nothing behind.
        Map<String, Map<String, Map<String, Object>>> wanted = new TreeMap<>();
        all.forEach((page, objects) -> {
            wanted.put(page, new TreeMap<>());
            objects.forEach((name, values) -> wanted.get(page).put(name, new TreeMap<>(values)));
        });
        List<Data> done = new ArrayList<>();
        List<Data> conflicts = new ArrayList<>();
        List<Data> wrongs = new ArrayList<>();
        List<?> changes = request.list("changes");
        for (int i = 0; i < changes.size(); i++) {
            Data change = (Data) changes.get(i);
            only(change, "changes[" + i + "].", "page", "object", "set", "make", "remove");
            String page = known(change);
            String name = name(page, change);
            Map<String, Map<String, Object>> objects = wanted.get(page);
            Map<String, Object> values = objects.get(name);
            Data place = new Data().with("change", i);
            Data before = new Data();
            Set<String> named = Set.of();
            if (change.get("set") != null && change.get("make") == null && change.get("remove") == null) {
                if (values == null) {
                    throw new Refusal("not-found", "There is no " + name, place);
                }
                named = change.data("set").fields().keySet();
                for (String path : named) {
                    Data set = change.data("set").data(path);
                    only(set, "changes[" + i + "].set." + path + ".", "value", "version");
                    Field field = known(page, path);
                    Object old = values.get(path);
                    if (!version(old).equals(set.text("version"))) {
                        conflicts.add(at(i, path).with("value", old).with("version", version(old)));
                    }
                    put(values, field, set.get("value"), i, wrongs);
                    before.with(path, old);
                }
            } else if (page.equals("items") && change.get("make") != null && change.get("remove") == null) {
                if (values != null) {
                    throw new Refusal("exists", "There is already " + name, place);
                }
                if (name.isBlank() || name.codePointCount(0, name.length()) > 64) {
                    throw new Refusal("invalid", "A name has 1 to 64 letters", place);
                }
                values = fresh(page);
                objects.put(name, values);
                for (Map.Entry<String, Object> one : change.data("make").fields().entrySet()) {
                    put(values, known(page, one.getKey()), one.getValue(), i, wrongs);
                }
                named = values.keySet();
            } else if (page.equals("items") && change.get("remove") != null && change.get("make") == null) {
                if (values == null) {
                    throw new Refusal("not-found", "There is no " + name, place);
                }
                if (!version(values).equals(change.text("remove"))) {
                    conflicts.add(place.with("version", version(values)));
                }
                objects.remove(name);
            } else {
                throw new Refusal("not-understood", "A change has set, or on the page items make or remove");
            }
            Data entry = new Data().with("page", page).with("before", before);
            boolean isGone = !objects.containsKey(name);
            entry.with("values", isGone ? new Data() : stamped(values, List.copyOf(named)));
            done.add(page.equals("shop") ? entry
                    : entry.with("object", name).with("version", isGone ? "none" : version(values)));
        }
        // All versions count before any value does.
        if (!conflicts.isEmpty()) {
            throw new Refusal("conflict", "Somebody else has changed it", conflicts.toArray(Data[]::new));
        }
        if (!wrongs.isEmpty()) {
            String text = wrongs.size() == 1 ? wrongs.get(0).text("text") : "Some values are wrong";
            throw new Refusal("invalid", text, wrongs.toArray(Data[]::new));
        }
        // First on the disk, then in force: so "saved" is always true.
        save(wanted);
        all = wanted;
        Data answer = new Data().with("done", done).with("saved", true);
        answers.put(id, answer);
        return answer;
    }

    private static void put(Map<String, Object> values, Field field, Object value, int change, List<Data> wrongs) {
        String wrong = field.wrong(value);
        if (wrong == null) {
            values.put(field.path(), field.read(value));
        } else {
            wrongs.add(at(change, field.path()).with("text", wrong));
        }
    }

    private static Data at(int change, String path) {
        return new Data().with("change", change).with("path", path);
    }

    private Data order(String caller, Data request) throws Refusal {
        only(request, "", "id", "cancel");
        Data answer = answers.get(List.of(caller, request.text("id")));
        if (answer == null) {
            throw new Refusal("not-found", "There is no such request");
        }
        return new Data().with("end", "done").with("answer", answer);
    }

    private static Data stamped(Map<String, Object> values, List<String> paths) {
        Data all = new Data();
        paths.forEach(path -> all.with(path,
                new Data().with("value", values.get(path)).with("version", version(values.get(path)))));
        return all;
    }

    /** Made of the content, so it is the same after a restart, and another one after an edit by hand. */
    private static String version(Object content) {
        return UUID.nameUUIDFromBytes(content.toString().getBytes(StandardCharsets.UTF_8)).toString();
    }

    private void save(Map<String, Map<String, Map<String, Object>>> all) throws Refusal {
        // Escapes what would break a line.
        Properties lines = new Properties();
        all.forEach((page, objects) -> objects.forEach((name, values) -> values.forEach((path, value) ->
                lines.setProperty(page + (name.isEmpty() ? "" : "/" + name) + "/" + path, value.toString()))));
        Path part = file.resolveSibling(file.getFileName() + ".part");
        try {
            Files.createDirectories(file.getParent());
            try (FileOutputStream out = new FileOutputStream(part.toFile())) {
                lines.store(out, null);
                // On the disk, also after a loss of power.
                out.getFD().sync();
            }
            Files.move(part, file, StandardCopyOption.REPLACE_EXISTING);
        } catch (IOException problem) {
            throw new Refusal("not-saved", "The shop cannot be written: " + problem.getMessage());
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

    private static List<?> each(Data request, String name) {
        return request.get(name) == null ? List.of() : request.list(name);
    }

    private static List<String> paths(String page, Data request) throws Refusal {
        List<String> paths = new ArrayList<>();
        for (Object path : each(request, "paths")) {
            paths.add(known(page, (String) path).path());
        }
        return request.get("paths") != null ? paths : PAGES.get(page).stream().map(Field::path).toList();
    }

    private static String known(Data request) throws Refusal {
        String page = request.text("page");
        if (!PAGES.containsKey(page)) {
            throw new Refusal("not-found", "There is no page " + page);
        }
        return page;
    }

    private static Field known(String page, String path) throws Refusal {
        Field field = field(page, path);
        if (field == null) {
            throw new Refusal("not-found", "There is no value " + path);
        }
        return field;
    }

    private static Field field(String page, String path) {
        return PAGES.getOrDefault(page, List.of()).stream()
                .filter(field -> field.path().equals(path)).findFirst().orElse(null);
    }

    /** The settings are the object without a name. */
    private static String name(String page, Data request) throws Refusal {
        if (page.equals("shop") != (request.get("object") == null)) {
            throw new Refusal("not-found", "Items have a name, and the settings have none");
        }
        return page.equals("shop") ? "" : request.text("object");
    }
}
```

And in `onEnable`:

```java
ShopPanel panel;
try {
    panel = new ShopPanel(getDataFolder().toPath().resolve("shop.properties"));
} catch (IOException error) {
    throw new UncheckedIOException(error);
}
PluginApis apis = PluginApis.of(this);
// 1.0, and the draft 0.2 for panels from before it. Without them `offer("shop:panel", 1, 0)` is enough.
for (int[] version : new int[][] {{1, 0}, {0, 2}}) {
    ApiOffer offer = apis.offer("shop:panel", version[0], version[1])
            .openAsync("describe", call -> panel.answer(call.caller(), "describe", call.request()));
    for (String function : List.of("page", "read", "list", "apply", "order")) {
        offer.restrictedAsync(function, call -> panel.answer(call.caller(), function, call.request()));
    }
    offer.register();
}
```

- **Both versions go to the same `panel`,** which remembers the last requests: one that arrives in the other version as well is not carried out twice.
- **`restrictedAsync` runs beside the tick,** so a slow disk holds up nobody. `PluginApis.publish`, which tells the event, belongs on the main thread: `getServer().getScheduler().runTask(…)`.
- **A number arrives as `Long` or `Double`,** whatever the shape is: a price of 5 as `Long`, one of 5.5 as `Double`. Read it as `Number`, as `fits` does.
- **The name before `:panel` is the id of the plugin,** which the layer makes of the name in `plugin.yml`: in small letters, so `Shop-Java` becomes `shop-java`. More about offering functions in Java stands in [the documentation of the layer](https://github.com/hthoene/open-bukkit-layer/blob/main/docs/plugin-apis.md).
- **An edit of the file by hand** counts here after a restart, and a change before that writes over it. A plugin that takes over such edits looks at the file **before `read` as well as before a change**: then a page shows the edit, and a change by somebody who has not seen it is a `conflict`. Looking only before a change is not enough, since a refused one would have changed something. If the file cannot be read, the change is refused with `closed` or `not-saved`, and nothing is written over it.
- **What the example has not:** a secret, `unset`, and values that count later. A plugin that has them keeps two sets of values, that of the file and that it has started with, and makes the answer of both:

```java
/** Another one at each start, so that no version from before fits. */
private final String run = UUID.randomUUID().toString().substring(0, 8);
private long changes; // one more with every other secret

private Data secret(Object started, Object stored) {
    Data answer = new Data().with("set", started != null)
            .with("version", started == null && stored == null ? "none" : run + "-" + changes);
    return Objects.equals(started, stored) ? answer
            : answer.with("set-stored", stored != null).with("counts", "restart");
}

/** Without a value of its own it is as many as the server has. */
private Data passengers(Long own, long above) {
    return own != null ? new Data().with("value", own).with("version", version(own))
            : new Data().with("value", above).with("from", "above").with("version", "none");
}
```

## In Rust

With `soulkit-server` a plugin writes none of the above. **A page with settings** is one line, since [`settings!`](architecture.md) says names, ranges, explanations and marks already:

```rust
let pages = Panel::new("warps")
    .settings(Settings::new("settings", "Settings", &state.settings))
    .table(warps)
    .pages();
pages.offer(load, &gate)?; // in `load`; the gate is the section `[api]`
```

A setting gets its mark there: `most_warps: u32 = 100 => Whole(1, 10_000); mark(normal) unit "warps"`. Without one it counts as `power`. `Panel::then` runs after each change what the plugin does after a reload, and `Panel::words` gives the texts for rules of its own; both hold for all pages with settings. `Settings::group` puts sections that belong together under one title.

**Nothing is made before somebody asks.** On a server without a panel the pages take a few kilobytes: their blocks are put together at the first question, and kept from then on. So what is given to `Table::object` runs then, on the thread that answers. A mistake such as two blocks with the same name does not show at the start of the plugin; the test finds it, so every plugin with pages has one:

```rust
Trial::new(&pages(&nothing_there)).run();
```

**In several languages.** A page is written in English in the code, and an author who has only English does nothing more. For translations add one test, once:

```rust
#[test]
fn pages_have_their_texts() {
    pages(&nothing_there).check_texts(concat!(env!("CARGO_MANIFEST_DIR"), "/lang/pages"));
}
```

`UPDATE_PAGES=1 cargo test pages` writes `lang/pages/en_us.json` with everything the pages say of themselves, also what comes from `settings!`: titles, explanations, units, groups, choices. The keys are made of the English words, `zoo.pages.animals-at-once-3f2a`, so nobody has to think of one, and a changed text gets a new key: `check_languages` then names the translation of the old one as stale. A plugin that brings languages itself has `lang/pages/de.json` beside it; otherwise operators add them [on their server](translating.md). A choice without a title, `mode = "fast"`, gets one if the word itself is translated. The configuration file stays English.

What a page answers is a message like any other in the plugin: `Message::new("page.no-dragons")` with its text in `lang/<area>/`. `Panel::words(move |message| texts.for_panel(message))` once, and `panel::told(&message)` wherever a refusal, a question, a result or the title of an object is written, give it in the language of whoever asks. It works on the thread that answers, and in files that are read or written for the answer; elsewhere it is English. The texts of SoulKit itself are in English; a translation of one stands in the plugin's file, `zoo.common.not-number`.

**Sections with names an admin chooses,** `groups: Named<Group> => everybody`, are objects of a page of their own. What a section does not say itself is shown as taken `from` above:

```rust
let groups = Sections::new(&settings, |all| &all.groups, |all| &mut all.groups)
    .names(|name| if name == "everybody" { Err("that is no group".to_owned()) } else { Ok(()) })
    .page("groups", "Groups", "everybody")
    .can_make(Mark::Careful)
    .can_remove("The group has the settings of everybody then.");
Panel::new("zoo").settings(page).table(groups)
```

Another name for a section is a new one with the same values and the removal of the old one, in one request.

**A table of contents** needs three things: a `record!` with the values of one object, the trait `Objects`, and what a panel cannot know from the types:

```rust
impl Objects for State {
    type Object = Warp;

    fn list(&self, ask: &Ask) -> Found<Warp> {
        ask.find(self.warps().iter().map(|(name, warp)| (name.clone(), warp.clone())))
    }

    fn get(&self, name: &str) -> Option<Warp> {
        self.warps.get().get(name).cloned()
    }

    fn apply(&self, step: &mut Step<Warp>) -> Result<(), No> {
        self.warps.change(|warps| {
            step.compare(|name| warps.get(name).cloned())?;
            // Rules of its own: step.wanted(), step.refuse(…), or No::Ask("Really?".to_owned()).
            for warp in step.take() {
                match warp.after {
                    Some(after) => warps.insert(warp.name, after),
                    None => warps.remove(&warp.name),
                };
            }
            Ok(())
        })
    }

    fn saving(&self) -> Option<&Soon> {
        Some(self.warps.saving())
    }
}

let warps = Table::new("warps", "Warps", state)
    .noun(Noun::new("warp", "warps"), "No warps yet.")
    .mark(&Mark::Normal, ["world", "x", "y", "z"])
    .can_make(Mark::Normal)
    .can_remove("Nobody can travel there any more.");
```

Search, order, filters, versions, conflicts, repeated requests, several pages in one request, "saved" and the event come with it. After a command has changed something, `pages.changed(News::new("warps"))` tells whoever listens. [`examples/warps`](../examples/warps/src/panel.rs) is a whole one.

- **A rule that looks at another page** asks `step.earlier` as well: with several pages in a request each is first asked whether that would work, before anything is carried out. `step.earlier::<Category>("categories")` has what the changes before make of the categories, `step.earlier_settings` the same for settings, which are always changed first.
- **An order by hand** is `.order("place", Some("category"))`, and `ask.find` lists by it.
- **Paths, titles and shapes come from the record** and stay as they are while the plugin runs. `Table::object` makes the page by hand instead: with sections, and with values that come and go, such as flags of other plugins. Its object can be a `BTreeMap<String, Data>`.
- **Every rule of a shape is checked** before `apply` sees the values, also in what the plugin sets with `field(…)`, such as `Shape::decimal(0.01, 1e6).decimals(2)`.
- **A page for tens of thousands** answers `list` with `ask.find_by(…)`, which reads only the values the request is about. `ask.find_with(…)` searches in a way of the plugin's own.
- **Settings over others,** such as those of a world over those of the server, are a table as well: `OwnValues` makes its objects from what each file says itself (`soulkit::config::Own`), its blocks from the rules of the settings, and `Objects::beside` says what comes from above.
- **Who asks** is in `step.who()`, for a plugin whose own rules say who may do what; `step.forbid(…)` refuses it. `may_see` closes the whole page to somebody, `may_read` single objects.
- **Buttons of an object** stand among the blocks of `Table::object`, also in a section, and `.does("clear", |press, who| …)` carries one out, never on a tick. A button beside the table is put there with `.block(…)` and carried out by `.does(…)` in the same way, without an object. Before something is lost it answers `No::Ask` with a sentence that names what, as long as `press.asked` is not set.
- **Buttons for several objects** are `.for_chosen(Block::button("feed", "Feed"), |picked| …)`. Under its lock the plugin calls `picked.compare(…)`, which hands out those that are as they were seen, and does it to these; `picked.refuse(name, …)` says why not to one. The rest of the answer comes by itself.
- **Values that are worked out** are `.computed(block, &["price", "count"], |name, item| …)`, for `Settings` as well. The function gets the object as it is, or as it would be with what somebody is typing.
- **How much room a value needs** is `.field("price", |block| block.sized(Size::Short))`.
- **Work that goes on** answers `Did::Begun`. The plugin keeps it under `press.id` together with what it changes, so that a crash forgets neither or both, and `Panel::works` says how far it is and how it has ended: `Progress::going_on().text("clearing")`. Work that heeds `order.cancel` adds `.can_stop(true)`; without it a panel offers no "stop". The same request again finds it there and never begins twice.
- **A refusal of the whole object** is `step.refuse_whole(object, "it is not empty")`.
- **Contents in a file of their own:** settings stand in `config.toml`, objects in a file of the plugin. A `record!` needs no serde for that: `into_data` and `read` with `soulkit_api::tools::json` make JSON of it and back.
- **A file edited by hand** is not written over if the plugin keeps its objects in `soulkit_server::PluginData`, or reads and writes the file with `soulkit::files::Kept`. Then a change is in force, `order` says why it is not on the disk, and the command that reads the files again takes over the edit. `Objects::unsaved` is for a plugin that does more about it.
- **The plugin should be a concurrent one:** `impl ConcurrentPlugin for Shop`, `load: &mut Load<Self, Concurrent>` and `export_plugin!(concurrent Shop)`. Without the word in the last one the compiler only says that `Shop` is no `Plugin`.
- **What is wrong in `config.toml`** comes from `Current::open` as a list of `Problem`. `Kit` writes it into the log; without it `Texts::new("shop").plain(&problem.message())` is the sentence.

**A file** is one function that reads it, says what would change, and holds what does that:

```rust
let prices = Import::new("bring", "Import prices", ["csv"], 1 << 20, move |file| {
    let new = read_prices(&file.text()?)?; // changes nothing yet
    let shop = Arc::clone(&shop);
    Ok(Plan::new(format!("{} prices", new.len()), move |_| shop.set_prices(new)))
});
let table = table
    .import(prices.mark(Mark::Careful))
    .export(Export::new("fetch", "Export prices", "prices.csv", |file| file.line("stone;5")));
```

Pieces, checksum, limits, the folder for what is not done yet, and deleting it after an hour, at a stop or after a crash come with it. `file.open()` reads a long one without having it in memory, `Bounds` stands around whatever unpacks one and counts bytes, entries and depth, and `file.plain_name()` makes a name of the one it had that is no path, no device and not hidden. What the plan does is on the disk when the plugin's `saving` says so, as after a button. A plugin that answers the functions of its pages by hand uses `Files`.

**In a test** `Trial::new(&pages).settled(|| state.saving.finish()).run()` plays a panel, with the feature `testing` of `soulkit-api`: old versions, the same request twice, a wrong value among right ones, unknown fields, a full disk, a stop and an edit by hand. It names what does not keep to this page, and takes a plugin in any language that answers a function. `Trial::on_server("shop")` tries one on a running server, from a native plugin and on a thread of its own: values are changed there and put back, and secrets are left alone. **`.secrets(true)` tries those as well, and each has a random value then:** nobody can put back what it was, except that one that was missing is taken away again. `Trial::with` and `Trial::new` try them without being asked, so on a server whose secrets are needed add `.secrets(false)`. What it cannot know, such as whether a rule of the plugin looks at other pages, needs a test of its own.

**`write_down(folder, "shop")`** keeps what is said while it tries, the first messages of each form as files. So a plugin, or a panel, can prove later that it still reads them.

**On a server** a small plugin plays the panel for another one, also for one in Java. It waits for answers, so it runs beside the tick, and it needs the feature `testing` as well:

```rust
static SHOP: PluginApi = PluginApi::new("shop:panel", (1, 0));

run_async(|| {
    let has = ["describe", "page", "read", "list", "apply", "order"].into();
    let faults = Trial::with(has, |function, request| SHOP.call_from_thread(function, request))
        // Longer than the plugin waits before it writes.
        .settled(|| std::thread::sleep(Duration::from_millis(1500)))
        .value("category", "food")
        // It would change them for good.
        .secrets(false)
        .faults();
    info!("{} faults: {faults:?}", faults.len());
})?;
```

`settled` lets happen what waits for later, and `value` names one that fits where the shape does not say enough. [`examples/shop-visitor`](https://github.com/hthoene/SoulPanel/tree/main/examples/shop-visitor) of SoulPanel is a whole one, which also fills the disk and edits files.

Without `soulkit-server`, `soulkit_api::panel` has the types of both sides, `Reader` for whoever asks, and the check of a description. `readable` says which of the versions a plugin offers can be read and which one to look for, `patience` how long to wait for an answer.
