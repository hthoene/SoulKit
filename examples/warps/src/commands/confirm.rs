use super::EDIT;
use crate::Command;

pub const COMMAND: Command = Command::confirm(&["confirm"], "warps.use")
    .within(&EDIT)
    .for_everybody()
    .text("confirm");
