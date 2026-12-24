<!-- Written from the code by a test, see its end for how. Do not edit. -->

# Interface of Warps

Version 1.0.

## Functions

### `warps.near`

The warps near a place. Open: every plugin may call it.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `world` | a text | not allowed | The id of the world. |
| `at` | a block as `[x, y, z]` | not allowed | The middle. |
| `radius` | a whole number | `16` | How many blocks away a warp may be, along each axis. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `names` | a list, each a text | not allowed | Their names. |

### `warp.set`

Makes a warp or moves one. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `name` | a text | not allowed | Its name. A warp that has it already moves. |
| `world` | a text | not allowed | The id of the world. |
| `at` | a block as `[x, y, z]` | not allowed | The block to stand in. |
| `kind` | a text |  | What kind of place it is: one that a plugin has [added](add_kinds). |

Answer: no fields.

### `opening.start`

Orders a warp for later. The event `warps:done` tells the end. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `id` | a UUID as text | not allowed | The id of the order, made up by whoever gives it. The same one again does nothing. |
| `warp` | fields | not allowed | The warp. |
| `warp.name` | a text | not allowed | Its name. A warp that has it already moves. |
| `warp.world` | a text | not allowed | The id of the world. |
| `warp.at` | a block as `[x, y, z]` | not allowed | The block to stand in. |
| `warp.kind` | a text |  | What kind of place it is: one that a plugin has [added](add_kinds). |
| `seconds` | a whole number | not allowed | In how many seconds. With 0 at once. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `end` | fields |  | How the order has ended, as the event says it. Missing: not yet. |
| `end.id` | a UUID as text | not allowed | Its id. |
| `end.plugin` | a text | not allowed | The plugin that gave it. |
| `end.end` | a word | not allowed | How it has ended. |
| `end.text` | a text |  | Why, for a log. |

Words of `end.end`; later versions may have more:

- `done`: The warp is there.
- `failed`: There is no warp, as `text` says.
- `stopped`: Warps was switched off before.

### `opening.get`

What has become of an order of the caller. Restricted.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `id` | a UUID as text | not allowed | Its id. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `end` | fields |  | How the order has ended, as the event says it. Missing: not yet. |
| `end.id` | a UUID as text | not allowed | Its id. |
| `end.plugin` | a text | not allowed | The plugin that gave it. |
| `end.end` | a word | not allowed | How it has ended. |
| `end.text` | a text |  | Why, for a log. |

Words of `end.end`; later versions may have more:

- `done`: The warp is there.
- `failed`: There is no warp, as `text` says.
- `stopped`: Warps was switched off before.

## Events

### `warps:making`

A plugin makes a warp or moves one. Cancelling prevents it.

Fields:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `plugin` | a text | not allowed | The plugin that makes it. |
| `name` | a text | not allowed | Its name. |
| `world` | a text | not allowed | The id of the world. |
| `at` | a block as `[x, y, z]` | not allowed | The block to stand in. |

### `warps:done`

An order of a plugin is over.

Fields:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `id` | a UUID as text | not allowed | Its id. |
| `plugin` | a text | not allowed | The plugin that gave it. |
| `end` | a word | not allowed | How it has ended. |
| `text` | a text |  | Why, for a log. |

Words of `end`; later versions may have more:

- `done`: The warp is there.
- `failed`: There is no warp, as `text` says.
- `stopped`: Warps was switched off before.

## Adding kinds of places

Offer the interface `<your id>:warps`, version 1.0, with this function.

### `describe`

What the plugin adds. Open: every plugin may call it.

Request: no fields.

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `kinds` | a list, each fields | not allowed | The kinds. |
| `kinds[].name` | a text | not allowed | Its name, as in `kind` of a warp. |
| `kinds[].label` | a text | not allowed | What players read. |

---

Written with `UPDATE_REFERENCE=1 cargo test --package=warps-api reference`.
