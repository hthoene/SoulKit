# soulkit-server

Connects a plugin built with [`soulkit`](https://crates.io/crates/soulkit) to [Soulshale](https://soulshale.org), a Minecraft server: it registers the commands, sends the messages in the language of each player, keeps data per player, and takes players to places. The same code becomes a native plugin and a WASM one.

It brings Soulshale's SDK along as `soulkit_server::sdk`, so a plugin does not name the SDK itself.

**Begin with [the guide](https://github.com/hthoene/SoulKit/blob/main/docs/guide.md):** it goes from an empty folder to a published plugin. The [table of versions](https://github.com/hthoene/SoulKit#start-your-own) says which server each version needs at least.

Below 1.0 a breaking change raises the middle number. The [changelog](https://github.com/hthoene/SoulKit/blob/main/CHANGELOG.md) says what to change then.

Apache License 2.0. Not affiliated with Mojang or Microsoft.
