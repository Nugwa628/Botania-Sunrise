//! `/botania info|mana|aim|trail`: the harness reads and sets any mana block without a lexicon (precedent: `/powah`).
use mod_api::{
    Command, CommandArgumentValue, CommandInvocation, CommandSource, LevelRef,
    RegisterCommandsEvent, ServerHost, Text,
};

use crate::content::{self, particles, spark, spreader};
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

/// `/botania info <pos>`: the block's readout, to whoever ran it: a mana block's, else the first module's that owns it.
fn run_info(
    host: &mut dyn ServerHost,
    _: &CommandSource,
    invocation: &CommandInvocation,
) -> CommandResult {
    let (level, pos) = target(host, invocation)?;
    let block_line = match mana::block_at(&*host, level, pos) {
        Some((_, block)) => Some(block.readout(pos, level.game_time(&*host).unwrap_or(0))),
        None => first_readout(content::MODULES, |module| {
            module.readout(&*host, level, pos)
        }),
    };
    if let Some(line) = block_line {
        feedback(host, line, false);
        if let Some(spark_line) = spark::readout_line(host, level, pos) {
            feedback(host, spark_line, false);
        }
        return Ok(1);
    }
    if let Some(spark_line) = spark::readout_above(host, level, pos) {
        feedback(host, spark_line, false);
        return Ok(1);
    }
    Err(not_a(pos, "Botania mana block"))
}

/// The first of `modules` that `read` answers for, in order.
fn first_readout<M: ?Sized>(
    modules: &[&M],
    read: impl FnMut(&M) -> Option<String>,
) -> Option<String> {
    modules.iter().copied().find_map(read)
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
    if !mana::block_at(&*host, level, pos)
        .is_some_and(|(kind, _)| spreader::SpreaderVariant::from_block_id(kind.id).is_some())
    {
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

/// `/botania trail`: the server-sent burst trail's totals in this process, so a run can see that wisps went out.
fn run_trail(host: &mut dyn ServerHost, _: &CommandSource, _: &CommandInvocation) -> CommandResult {
    let s = particles::trail_stats();
    feedback(
        host,
        format!(
            "Burst trail (server, this process): bursts {}, wisps {}, refused {}.",
            s.bursts, s.wisps, s.refused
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_readout_falls_back_to_the_first_module_that_answers() {
        let modules: &[&(&str, [i32; 3])] = &[
            &("Pure Daisy", [1, 64, 0]),
            &("Petal Apothecary", [2, 64, 0]),
            &("Shadow", [2, 64, 0]),
        ];
        let read = |pos: [i32; 3]| {
            first_readout(modules, |&(name, at)| {
                (at == pos).then(|| format!("{name} at {pos:?}"))
            })
        };
        assert_eq!(
            read([1, 64, 0]).as_deref(),
            Some("Pure Daisy at [1, 64, 0]")
        );
        assert_eq!(
            read([2, 64, 0]).as_deref(),
            Some("Petal Apothecary at [2, 64, 0]")
        );
        assert_eq!(read([3, 64, 0]), None);
    }
}
