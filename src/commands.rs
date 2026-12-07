//! `/botania info|mana|aim|trail`: the harness reads and sets any mana block without a lexicon (precedent: `/powah`).
use mod_api::{
    Command, CommandArgumentValue, CommandInvocation, CommandSource, LevelRef,
    RegisterCommandsEvent, ServerHost, Text,
};

use crate::client::fx;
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
        event
            .commands
            .push(Command::new("botania trail").executes(run_trail));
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
    spreader::set_aim(host, level, pos, aim);
    feedback(
        host,
        format!("Mana Spreader at {pos:?}: aim set to {aim:?}."),
        true,
    );
    Ok(1)
}

/// `/botania trail`: the client burst trail's totals in this process, so a single-player run can see why no wisp drew.
fn run_trail(host: &mut dyn ServerHost, _: &CommandSource, _: &CommandInvocation) -> CommandResult {
    let s = fx::trail_stats();
    feedback(
        host,
        format!(
            "Burst trail (client, this process): ticks {}, unreadable {}, bursts {}, no state {}, no seed {}, no motion {}, wisps {}, refused {}.",
            s.ticks, s.unreadable, s.bursts, s.no_state, s.no_seed, s.no_motion, s.wisps, s.refused
        ),
        false,
    );
    Ok(i32::try_from(s.wisps).unwrap_or(i32::MAX))
}

/// The level the command executes in and its loaded `pos` argument.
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
    if !level.is_loaded(host, pos) {
        return Err(failure(format!("{pos:?} is not loaded.")));
    }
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
