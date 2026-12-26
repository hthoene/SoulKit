# soulkit-api

What plugins of [Soulshale](https://soulshale.org), a Minecraft server, send each other: requests, answers, refusals, events and long-running orders as types that both sides share. It also holds the pages by which a plugin is changed in a panel (a draft) and the functions it offers to AI agents.

It is for a plugin that offers something to others, and for the small crate by which others use it. [`warps-api`](https://github.com/hthoene/SoulKit/tree/main/examples/warps-api) is an example of such a crate, [`tour`](https://github.com/hthoene/SoulKit/tree/main/examples/tour) a plugin that uses it.

The feature `testing` writes the page that describes an interface, and tries a plugin's pages for a panel. It is for `dev-dependencies`.

Part of [SoulKit](https://github.com/hthoene/SoulKit). Below 1.0 a breaking change raises the middle number. The [changelog](https://github.com/hthoene/SoulKit/blob/main/CHANGELOG.md) says what to change then.

Apache License 2.0. Not affiliated with Mojang or Microsoft.
