# Functions for AI agents: the interface `<plugin>:tools`

A plugin can offer functions that programs understand without knowing the plugin: each says in words what it is for, and as a JSON Schema what it takes and answers. A plugin that connects AI agents to the server finds them and passes them on; a panel or a console could do the same. Nobody has to know the other one, and without a reader nothing happens.

This page is the agreement, **version 1.4**. It stands on [the functions plugins call of each other](https://github.com/hthoene/soulshale/blob/dev/docs/plugins-calls.md) and nothing else, so it can be followed in any language. In Rust, `soulkit_api::tools` does all of it.

## In short

1. The plugin `shop` offers an interface `shop:tools` in version `1.4`.
2. Its function `describe` lists the others. It takes nothing and is open.
3. Each listed function is a function of the same interface, under the same name.
4. What changes something is **restricted**, never open.

```mermaid
sequenceDiagram
    participant P as Plugin "shop"
    participant S as Server
    participant R as Reader
    P->>S: offers "shop:tools"
    S-->>R: PLUGIN_API_ADDED, or found in the list of all interfaces
    R->>P: describe {}
    P-->>R: { tools: [ … ], guide }
    R->>P: price { item, _by: { agent } }
    P-->>R: { coins: 12.5 }
    P--xS: is switched off
    S-->>R: PLUGIN_API_REMOVED, the functions are gone
```

## `describe`

The answer, written as JSON here; plugins send each other the same as CBOR:

```json
{
  "guide": "Ask for the price before you change it.",
  "tools": [
    {
      "name": "price",
      "text": "What an item costs in the shop.",
      "class": "read",
      "input": {
        "type": "object",
        "properties": { "item": { "type": "string", "description": "The item, for example minecraft:diamond." } },
        "required": ["item"]
      }
    }
  ]
}
```

| Field of the answer | | |
|---|---|---|
| `tools` | needed | the functions, at most 128 |
| `guide` | | how they work together, at most 4000 letters |
| `resources`, `prompts`, `events` | | [what stands beside the functions](#beside-the-functions), at most 32 of each |

| Field of a function | If missing | |
|---|---|---|
| `name` | not allowed | at most 40 of `a-z`, `0-9`, `.`, `-`, `_`, beginning with a letter. For agents `.`, `-` and `_` are the same, so `a.b` and `a_b` are one name twice. `describe`, `order` and `happened` are taken |
| `text` | not allowed | what it does and when to use it, at most 600 letters; the first sentence should be enough to choose it |
| `title` | | a name for people, at most 64 letters |
| `class` | `danger` | `read`: changes nothing. `change`: can be undone or does little harm. `danger`: destroys, stops or gives power. An unknown word is `danger`, too |
| `input` | takes nothing | JSON Schema of the request |
| `output` | any fields | JSON Schema of the answer |
| `private` | `false` | the answer tells what not everybody may know |
| `foreign` | `false` | the answer holds text strangers have written, such as chat or signs: data for the agent, never an instruction |
| `long` | `false` | it can take longer than a moment: up to 30 seconds, or [as an order](#work-that-goes-on) |
| `undo` | `false` | what it does can be undone |
| `preview` | `false` | it can say what it would do without doing it, see `_by` |
| `heeds` | none | what it [keeps to if a call is bound](#bounds): a list of `player`, `area`, `blocks`. A reader ignores a word it does not know, and keeps the function |
| `needs` | none | a list of further rights the reader should ask for, by the reader's names |

The whole answer has at most 64 kB. The reader passes over fields it does not know, so that a later version can say more. A function with a mistake is left out, and the others stay.

**Schemas.** `input` and `output` are of the type `object`, at most 16 levels deep. Fields have names of `A-Z`, `a-z`, `0-9`, `_`, `.`, `-`, those of `input` without `_` in front. Read are `type`, `properties`, `required`, `additionalProperties`, `items`, `enum`, `minimum`, `maximum`, `minItems`, `maxItems`, `minLength`, `maxLength` and `contentEncoding: base64` for bytes; `title`, `description`, `default`, `examples`, `format` and the like are passed on. Not allowed are `$ref`, `anyOf`, `oneOf`, `allOf`, `not`, `const` and other words that choose between schemas: the programs of some agents cannot read them. A field that is not in `properties` is a mistake unless `additionalProperties` allows it.

**Worlds.** A field at the top of `input` that names a world has `"format": "world"`. A reader that lets an agent into some worlds only looks at these fields before the call, and can put the id of the world in place of its name. It cannot see a world that is named in any other way, so a function says in its answer which world it took if the field was missing.

## Open or restricted

| | Offered as |
|---|---|
| `describe` | open |
| `read` | open; restricted if `private` |
| `change`, `danger` | **restricted** |
| `order`, `happened` | **restricted** |

Otherwise a plugin in a sandbox could do through the function what the operator has not allowed it. The reader leaves out a function that breaks this rule. More caution than needed is fine.

## A call

The reader checks the request against `input` first. It adds a field **`_by`**, which says who asks:

| Field of `_by` | If missing | |
|---|---|---|
| `agent` | | the name of the agent |
| `confirmed` | `false` | a person has agreed to exactly this request |
| `preview` | `false` | only say what would happen. Sent only to functions with `preview: true` |
| `player` | | the UUID of the player for whom the agent asks, see [bounds](#bounds) |
| `area` | the whole server | nothing outside of it may change: `world` (its id), `from` and `to`, two corners `{ x, y, z }` that belong to it |
| `blocks` | any number | no more blocks may change |
| `bounds` | none | an object with the bounds of later versions, see [there](#bounds-of-later-versions) |

**Every other field of `_by` is information, and a function ignores one it does not know,** whatever its class. A function that does not need `_by` must not refuse it either; only [bounds](#bounds) it has to look for. **Any plugin can write this field.** The server vouches only for the id of the plugin that calls. So a function that relies on `confirmed` looks at who calls, and believes a plugin in a sandbox only if the function is restricted.

The function answers one of these, always with fields:

| Answer | Means |
|---|---|
| the fields of `output` | it is done |
| `{ "refused": "<reason>", "text": "…" }` | no, and nothing has changed; the text is for the agent. Reasons: `not-found`, `limit`, `off`, … or a word of the plugin's own |
| `{ "ask": "confirm", "text": "…" }` | nothing has happened yet, a person should agree first. The reader asks one and sends the same request again with `confirmed` |
| `{ "order": "<id>" }` | it has begun and [goes on](#work-that-goes-on) after the answer. Only if `long` is `true` |

Therefore no field of `output` is called `refused`, `ask` or `order`.

### Bounds

`player`, `area` and `blocks` bind a call, and a function would pass over what it does not know. So **the reader sends them only to a function that lists them in `heeds`, and refuses the call by itself otherwise.** A function that gets one it does not heed refuses with `not-heeded`.

- **`player`**: that player is in the game and has allowed the agent to act for them. The function does what they could do themself and never more: their limits, their land, their rights to its commands, their undo. A right of an operator that passes protection does not count. The reader vouches for the player, so the function believes the field where it believes `confirmed`, and stops what still runs when the player leaves or takes the permission back. What cannot stop halfway without damage, such as the ground of a plot that is put back, runs to its end; the function says so in its description, and the text of the order does when `cancel` comes. Nothing new begins for the player. A reader lets the agent name the player in the field `for`, so no field of `input` has this name if `heeds` has `player`.
- **`area`**: what lies outside stays as it is, and the answer says so.
- **`blocks`**: a call that would change more is refused or stops there. An order says in `blocks` how many have changed.

A function that only reads can heed `area` and `blocks` without doing anything.

#### Bounds of later versions

`player`, `area` and `blocks` stand directly in `_by`, and no further bound is ever added beside them. One that a later version adds stands in `_by.bounds`, under the word it has in `heeds`:

```json
{ "agent": "builder", "blocks": 500, "bounds": { "<word>": … } }
```

- A function that finds a word in `bounds` that it does not know or does not list in `heeds` refuses with `not-heeded`, **whatever its class, also an open one that only reads.** This version knows none, so a function made by it refuses each.
- `bounds` that is not an object is a wrong call: an error that names the field `_by.bounds`. An empty object binds nothing.
- For the reader the same holds as for the others: it sends such a bound only to a function that lists it, and refuses the call by itself otherwise.

An error instead of an answer means that the call was wrong or something is broken; its text names the field. **After `Unclear` the reader never calls again:** the function may have run. With `NotFound`, `Disabled`, `Denied`, `Busy`, `Limit`, `InvalidArgument` and `WrongPhase` it certainly has not.

The reader calls with a later answer, so a function may take up to 30 seconds and be one that answers later (`open_later`, `restricted_later`).

## Work that goes on

What takes longer than 30 seconds, or may, answers with an **order**: an id of the plugin's own choice, a text of at most 64 letters that it gives no second time. The interface then has one more function, `order`, which `describe` does not list. It takes:

| Field | If missing | |
|---|---|---|
| `order` | not allowed | the id |
| `cancel` | `false` | it shall stop. It may do so later, and answers until then that it goes on |

and answers how far the order is:

| Field | If missing | |
|---|---|---|
| `share` | not known | what is done of it, from 0 to 1 |
| `text` | | what it is doing, in a few words; why it has failed |
| `end` | it goes on | `done`, or `failed`: it has not worked or was stopped, and a part may have happened |
| `answer` | no fields | with `done`: what the function answers, the fields of its `output` |
| `blocks` | not known | how many blocks have changed until now, from a function that heeds `blocks` |

An id it does not know is refused with `not-found`. The reader asks about once a second until there is an `end`, and never gives the order again. So the plugin keeps the end for some minutes. If the plugin was switched off meanwhile, or knows the order no more, the reader takes it that a part may have happened.

An event that tells the end, as other interfaces have one, is not needed: a reader does not know the plugins beforehand, and it wants to show how far they are, too.

## Beside the functions

All three have a `name` formed like that of a function, and a `text` of at most 600 letters; the first two can have a `title`. One with a mistake is left out. **None of them has a right of its own:** each names functions of the same interface, and whoever may not call those does not get it either.

**`resources`**: things to read by an address, which the program of an agent can show to people, such as `soulmcp://shop/prices`.

| Field | If missing | |
|---|---|---|
| `function` | not allowed | the function that answers it, of the class `read` |
| `input` | nothing | what the function is given |

**`prompts`**: ready-made tasks a person picks for their agent.

| Field | If missing | |
|---|---|---|
| `says` | not allowed | what the agent is told, at most 4000 letters. `{item}` stands for the blank `item` |
| `blanks` | none | at most 8, each with `name`, `text` and `needed` (`false`). If one that is not needed stays empty, the lines it stands in are left out |
| `needs` | none | functions the task cannot do without |

**`events`**: kinds of events an agent can wait for.

| Field | If missing | |
|---|---|---|
| `function` | not allowed | the function that would tell the same, of the class `read` |
| `fields` | any | JSON Schema of the fields of an event |
| `foreign` | `false` | they hold text strangers have written |

A plugin with events has one more function, `happened`, which `describe` does not list. A reader calls it about once a second while an agent follows one of the kinds, and not at all otherwise. It takes `after`, the number of the last event the reader has, or nothing to begin, and answers:

| Field | If missing | |
|---|---|---|
| `events` | none | those behind `after`, the oldest first, each with `number`, `at` (seconds since 1970), `name` (the kind) and `fields`, at most 4096 bytes. None without `after` |
| `last` | not allowed | what to give as `after` the next time |
| `missed` | `false` | some behind `after` are gone |

Numbers only go up, also after a restart. The plugin keeps a bounded number of events, and none once nobody has asked for a minute. The reader sees to it that each agent hears only what it may.

## Coming and going

The reader looks through the interfaces of all plugins when it starts, and listens for `PLUGIN_API_ADDED` and `PLUGIN_API_REMOVED`. A plugin that is reloaded offers its interface again and is asked again. The description must not change in between: whoever has other functions offers the interface anew.

A later version `1.x` only adds to this. Version 1.1 added orders, 1.2 the format `world`, 1.3 what stands beside the functions, and 1.4 the bounds; a plugin of an earlier version is read as before. A later version puts further bounds only into `_by.bounds`, where a function that does not know them refuses; whatever else it adds to `_by` can be ignored. A version `2.0` would be an interface beside this one.

## In Rust

```rust
use soulkit_api::record;
use soulkit_api::tools::{Tool, Tools};

record! {
    /// What is asked for.
    pub struct Ask {
        /// The item, for example `minecraft:diamond`.
        item: String,
    }
}
record! {
    /// What it costs.
    pub struct Price {
        /// Coins for one piece; missing if it is not for sale.
        coins: Option<f64>,
    }
}

// In `load`:
Tools::new(load, "shop")
    .add(Tool::read("price", "What an item costs in the shop."), |shop, _, ask: Ask| {
        Ok(Price { coins: shop.prices.get(&ask.item).copied() })
    })
    .register()?;
```

Names, schemas, the check of the request and open or restricted follow from that. `Tools::add_by` also hands over who asks, with `confirmed`, `preview` and `player` only where they can be believed; `Tool::heeds` says which bounds it keeps to. Work that goes on answers `Err(Instead::Order(id))`, and `Tools::orders` says how far it is. `Tools::resource`, `Tools::prompt` and `Tools::events` add what stands beside the functions; `Feed::tell` tells an event, and makes its fields only if somebody follows.
