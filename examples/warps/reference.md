<!-- Written from the code by a test, see its end for how. Do not edit. -->

# Warps

Everything the example offers.

## Commands

### `/delwarp <warp>`

Deletes a warp.

- `warp` – the name of a warp
- Permission: `warps.set`

### `/setwarp <name>`

Makes the place where you stand a warp, or moves one there.

- `name` – a text; put it in quotes if it contains spaces
- Permission: `warps.set`

### `/warp <warp>`

Takes you to a warp.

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
| `warps.set` | operators | `/delwarp`, `/setwarp` |
| `warps.use` | operators | `/warp`, `/warps` |

## Settings

They are in `plugins/warps/config.toml`.

Settings of Warps. `/warps reload` reads them again.

| Setting | Default | What it does |
|---|---|---|
| `delay-seconds` | `0` | Seconds between typing /warp and the teleport. |
| `most-warps` | `100` | Warps there may be at most. |

---

Written with `UPDATE_REFERENCE=1 cargo test --package=warps reference`.
