<!-- Written from the code by a test, see its end for how. Do not edit. -->

# Warps

Everything the example offers.

## Commands

### `/editwarp confirm`

Agrees to what you were asked last.

- Permission: `warps.use`

### `/editwarp [warp] delay <seconds>`

Sets how long it takes to travel to a warp.

- Also: `/editwarp set delay`
- `warp` – the name of a warp
- `seconds` – a whole number from 0 to 60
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
- Permission: `warps.use`
- Only for players in the game

### `/warps [reload]`

Lists all warps, or reads settings and texts again.

- `reload` – one of: reload
- Permission: `warps.use`

## Permissions

| Permission | Default | Allows |
|---|---|---|
| `warps.reload` | operators | Reading settings and texts again. |
| `warps.set` | operators | `/editwarp delay`, `/delwarp`, `/editwarp favourite`, `/editwarp give`, `/editwarp invite`, `/setwarp` |
| `warps.use` | operators | `/editwarp confirm`, `/warp`, `/warps` |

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
| `delay-seconds` | `0` | Seconds between typing /warp and the teleport. |

### `[warps.<name>]`

A section for each warp that differs from [defaults], such as [warps.home]. `/editwarp home delay 3` writes one.

---

Written with `UPDATE_REFERENCE=1 cargo test --package=warps reference`.
