//! `/botania info|mana|aim`: the harness reads and sets any mana block without a lexicon (precedent: `/powah`).
use mod_api::{
    Command, CommandArgumentValue, CommandInvocation, CommandSource, LevelRef,
    RegisterCommandsEvent, ServerHost, Text,
};

use crate::content::spreader;
use crate::mana;
use crate::module::BotaniaModule;
use crate::state;

pub struct Commands;

impl BotaniaModule for Commands {
    /// Each command answers its own source: the player who ran it, the console or a command block.
    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event
            .commands
            .push(Command::new("botania info <pos:block_pos>").executes(run_info));
        event.commands.push(
            Command::op("botania mana <pos:block_pos> <amount:integer>", 2).executes(run_mana),
        );
        event
            .commands
            .push(Command::op("botania aim <pos:block_pos> <axis:word>", 2).executes(run_aim));
    }
}

type CommandResult = Result<i32, Box<Text>>;

const AIM_USAGE: &str = "usage: /botania aim <x> <y> <z> <north|south|east|west|up|down>";

/// `/botania info <pos>`: the block's readout, to whoever ran it.
fn run_info(
    host: &mut dyn ServerHost,
    _: &CommandSource,
    invocation: &CommandInvocation,
) -> CommandResult {
    let (level, pos) = target(host, invocation)?;
    let Some((_, block)) = mana::block_at(&*host, level, pos) else {
        return Err(not_a(pos, "Botania mana block"));
    };
    let time = level.game_time(&*host).unwrap_or(0);
    feedback(host, block.readout(pos, time), false);
    Ok(1)
}

/// `/botania mana <pos> <amount>`: set a block's mana, clamped to its capacity.
fn run_mana(
    host: &mut dyn ServerHost,
    _: &CommandSource,
    invocation: &CommandInvocation,
) -> CommandResult {
    let (level, pos) = target(host, invocation)?;
    let Some(CommandArgumentValue::Integer(amount)) = invocation.argument("amount") else {
        return Err(failure(
            "usage: /botania mana <x> <y> <z> <amount>".to_owned(),
        ));
    };
    let Some((kind, block)) = mana::block_at(&*host, level, pos) else {
        return Err(not_a(pos, "Botania mana block"));
    };
    let mana = (*amount).clamp(0, block.capacity());
    state::merge_data(host, level, pos, state::mana_field(mana));
    feedback(
        host,
        format!("{} at {pos:?}: set to {mana} mana.", kind.name),
        true,
    );
    Ok(mana)
}

/// `/botania aim <pos> <axis>`: turn a spreader to one of the six axes.
fn run_aim(
    host: &mut dyn ServerHost,
    _: &CommandSource,
    invocation: &CommandInvocation,
) -> CommandResult {
    let (level, pos) = target(host, invocation)?;
    let aim = match invocation.argument("axis") {
        Some(CommandArgumentValue::String(axis)) => spreader::axis_from_name(axis),
        _ => None,
    };
    let Some(aim) = aim else {
        return Err(failure(AIM_USAGE.to_owned()));
    };
    if !mana::block_at(&*host, level, pos).is_some_and(|(kind, _)| kind.id == spreader::ID) {
        return Err(not_a(pos, "mana spreader"));
    }
    state::merge_data(host, level, pos, spreader::aim_fields(aim));
    feedback(
        host,
        format!("Mana Spreader at {pos:?}: aim set to {aim:?}."),
        true,
    );
    Ok(1)
}

/// The level the command executes in and its `pos` argument.
fn target(
    host: &dyn ServerHost,
    invocation: &CommandInvocation,
) -> Result<(LevelRef, [i32; 3]), Box<Text>> {
    let Some(CommandArgumentValue::BlockPos(pos)) = invocation.argument("pos") else {
        return Err(failure("missing <pos>".to_owned()));
    };
    let pos = *pos;
    let level = invocation
        .dimension
        .id(host)
        .and_then(|id| host.level(id))
        .ok_or_else(|| failure(format!("{pos:?}: the command's level is not loaded.")))?;
    Ok((level, pos))
}

fn not_a(pos: [i32; 3], what: &str) -> Box<Text> {
    failure(format!("{pos:?} is not a {what}."))
}

fn failure(line: String) -> Box<Text> {
    Box::new(Text::literal(line))
}

/// A success line to the command's source (`CommandSourceStack.sendSuccess`).
fn feedback(host: &mut dyn ServerHost, line: String, broadcast_to_admins: bool) {
    let _ = host
        .commands()
        .feedback(Text::literal(line), broadcast_to_admins);
}
