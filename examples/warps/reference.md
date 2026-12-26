<!-- Written from the code by a test, see its end for how. Do not edit. -->

# Warps

Everything the example offers.

## Commands

### `/editwarp confirm`

Agrees to what you were asked last.

- Permission: `warps.use`, by default for everybody

### `/editwarp [warp] delay <delay>`

Sets how long it takes to travel to a warp.

- Also: `/editwarp set delay`
- `warp` – the name of a warp
- `delay` – a length of time from 0 s to 1 min, in s, m, h, d, w or y
- Permission: `warps.set`

### `/delwarp <warp>`

Deletes a warp.

- `warp` – the name of a warp
- Permission: `warps.set`

### `/editwarp [warp] favourite <players>`

Makes a warp the one that /warp takes players to if they name none.

- `warp` – the name of a warp
- `players` – players by name or UUID, several with commas: Kim,Lee
- Permission: `warps.set`

### `/editwarp [warp] give <to>`

Gives a warp to another player, who has to agree.

- `warp` – the name of a warp
- `to` – the name of a player in the game
- Permission: `warps.set`

### `/editwarp [warp] invite <guests>`

Says who can travel to a warp.

- `warp` – the name of a warp
- `guests` – players by name or UUID, several with commas: Kim,Lee; \* is everybody
- Permission: `warps.set`

### `/setwarp <name>`

Makes the place where you stand a warp, or moves one there.

- `name` – a text; put it in quotes if it contains spaces
- Permission: `warps.set`

### `/warp [warp]`

Takes you to a warp, or to your favourite one.

- `warp` – the name of a warp
- Permission: `warps.use`, by default for everybody
- Only for players in the game

### `/warps [deed]`

Lists all warps or the kinds of places other plugins add, or reads settings and texts again.

- `deed` – one of: reload, kinds
- Permission: `warps.use`, by default for everybody

## Permissions

| Permission | Default | Allows |
|---|---|---|
| `warps.reload` | operators | Reading settings and texts again. |
| `warps.set` | operators | `/editwarp delay`, `/delwarp`, `/editwarp favourite`, `/editwarp give`, `/editwarp invite`, `/setwarp` |
| `warps.use` | everybody | `/editwarp confirm`, `/warp`, `/warps` |

## Settings

They are in `plugins/warps/config.toml`.

Settings of Warps. `/warps reload` reads them again.

| Setting | Default | What it does |
|---|---|---|
| `most-warps` | `100` | Warps there may be at most. |

### `[defaults]`

How players travel to a warp that does not say otherwise.

| Setting | Default | What it does |
|---|---|---|
| `delay-seconds` | `0` | Seconds players have to stand still before they travel. |

### `[warps.<name>]`

A section for each warp that differs from [defaults], such as [warps.home]. `/editwarp home delay 3s` writes one.

### `[messages]`

Messages to players.

| Setting | Default | What it does |
|---|---|---|
| `prefix` | `"Warps"` | The name in front of messages to players; its colours are in the section "colors". Or a whole beginning with colours of its own, such as "\<gold>Name\</gold> \<gray>:". "": none. |
| `default-language` | `"en_us"` | What players read whose own language has no texts, as its file is called: "de". |

### `[api]`

What other plugins may do with this one.

| Setting | Default | What it does |
|---|---|---|
| `enabled` | `true` | Whether other plugins may use the functions of this one, and add things to it. Without them it still answers whether something is allowed, fills in placeholders and tells its events. |
| `denied-plugins` | `[]` | The ids of plugins that may not, each in quotes. |
| `max-open-orders` | `64` | How many orders of one plugin may wait or run at a time. An order is what takes longer than a moment. |
| `log-changes` | `false` | Whether each change another plugin makes is a line in the log. |

---

Written with `UPDATE_REFERENCE=1 cargo test --package=warps reference`.
