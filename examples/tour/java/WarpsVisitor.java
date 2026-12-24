package soulkit.example;

import java.util.List;
import java.util.UUID;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.plugin.java.JavaPlugin;
import org.openbukkit.apis.Data;
import org.openbukkit.apis.PluginApi;
import org.openbukkit.apis.PluginApis;
import org.openbukkit.apis.PluginCallException;

/**
 * Uses Warps, the example of SoulKit, from Java: the fields are those of {@code
 * examples/warps-api/reference.md}. {@code /visit near|set|open|wrong [name] [seconds]} does one thing
 * and logs what came of it.
 */
public final class WarpsVisitor extends JavaPlugin {
    private static final List<Integer> STAGE = List.of(8, 70, 8);
    private PluginApi warps;

    @Override
    public void onEnable() {
        PluginApis apis = PluginApis.of(this);
        warps = apis.find("warps", 1);
        apis.on("warps:done", event -> say("the end of " + event.data().uuid("id").version() + ": " + event.data()));
        Data shop = new Data().with("name", "shop").with("label", "Shop");
        // Tour has the same one: it belongs to whoever comes first.
        Data arena = new Data().with("name", "arena").with("label", "Arena of Java");
        apis.offer(apis.id() + ":warps", 1, 0)
                .open("describe", call -> new Data().with("kinds", List.of(shop, arena)))
                .register();
    }

    @Override
    public boolean onCommand(CommandSender sender, Command command, String label, String[] words) {
        String deed = words.length > 0 ? words[0] : "near";
        String name = words.length > 1 ? words[1] : "shop";
        Data warp = new Data().with("name", name).with("world", "minecraft:overworld").with("at", STAGE);
        try {
            say(deed + ": " + switch (deed) {
                case "set" -> answer("warp.set", warp.with("kind", "shop"));
                case "open" -> answer("opening.start", new Data()
                        .with("id", UUID.randomUUID())
                        .with("warp", warp)
                        .with("seconds", words.length > 2 ? Integer.parseInt(words[2]) : 1));
                case "wrong" -> answer("warp.set", warp.with("colour", "red"));
                default -> answer("warps.near", new Data().with("world", "minecraft:overworld").with("at", STAGE));
            });
        } catch (PluginCallException failed) {
            say(deed + ": " + failed.code() + ", " + failed.getMessage());
        }
        return true;
    }

    private String answer(String function, Data request) {
        return String.valueOf(warps.call(function, request));
    }

    private void say(String text) {
        getLogger().info("visit " + text);
    }
}
