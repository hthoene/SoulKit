//! Refusing what players drop without losing it.

use soulshale_plugin::event::{Event as _, PlayerItemEvent};
use soulshale_plugin::{Ctx, ItemStack, PlayerMut};

/// The slots a refused stack goes back into: the hotbar and the rest of the inventory.
const SLOTS: u32 = 36;

/// Cancels [`PlayerDropItem`](soulshale_plugin::event::PlayerDropItem) if the player has room for
/// the stack. Else it falls: the server puts a refused stack back into the inventory and deletes
/// what has no room there. That is not only what is thrown with a full inventory, but also what is
/// left over when a menu closes or a command gives something. Answers whether it was cancelled.
pub fn refuse(ctx: &Ctx<'_>, event: &mut PlayerItemEvent<'_>) -> bool {
    let has_room = (event.item().to_owned())
        .is_ok_and(|stack| has_room(ctx.player(event.player()), &stack).unwrap_or(false));
    if has_room {
        event.cancel();
    }
    has_room
}

fn has_room(player: PlayerMut<'_>, stack: &ItemStack) -> soulshale_plugin::Result<bool> {
    let most = stack.component("minecraft:max_stack_size").ok();
    let most: u32 = most.and_then(|most| most.parse().ok()).unwrap_or(1);
    let mut left = stack.count()?;
    for slot in 0..SLOTS {
        let there = player.slot(&format!("container.{slot}"))?;
        match there.count()? {
            0 => return Ok(true),
            count if count < most && there.same(stack)? => {
                left = left.saturating_sub(most - count);
            }
            _ => {}
        }
        if left == 0 {
            return Ok(true);
        }
    }
    Ok(false)
}
