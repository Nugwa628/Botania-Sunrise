//! `/botania info|mana|aim|trail`: the harness reads and sets any mana block without a lexicon (precedent: `/powah`).
use mod_api::{
    Command, CommandArgumentValue, CommandInvocation, CommandSource, EquipmentSlot, Host,
    ItemStackView, LevelRef, PlayerBodyRef, RegisterCommandsEvent, ServerHost, Text,
};

use crate::content::gaia::guardian;
use crate::content::relics::relic;
use crate::content::{self, particles, spark, spreader, terra_tools, terrasteel_armor, wills};
use crate::mana;
use crate::module::BotaniaModule;
use crate::state;

pub struct Commands;

impl BotaniaModule for Commands {
    /// Each command answers its own source: the player who ran it, the console or a command block.
    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event
            .commands
            .push(Command::new("botania info").executes(run_info_self));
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
    let center = pos.map(|c| f64::from(c) + 0.5);
    let guardians = guardian_readouts(host, level, center, 16.0);
    if !guardians.is_empty() {
        for line in guardians {
            feedback(host, line, false);
        }
        return Ok(1);
    }
    Err(not_a(pos, "Botania mana block"))
}

/// `/botania info`: inspect held relic/Terra Shatterer/Terrasteel helmet and nearby Gaia Guardians (s10.md §1.3).
fn run_info_self(
    host: &mut dyn ServerHost,
    source: &CommandSource,
    invocation: &CommandInvocation,
) -> CommandResult {
    let mut lines = Vec::new();
    let entity = invocation.entity.or_else(|| match source {
        CommandSource::Player { player, .. } => player.body(&*host).map(PlayerBodyRef::entity),
        _ => None,
    });
    if let Some(entity) = entity {
        if guardian::is_guardian(&*host, entity)
            && let Some(line) = guardian::readout(host, entity)
        {
            lines.push(line);
        }
        if let Some(living) = host.living(entity) {
            let mut reported_helmet = false;
            if let Some(line) = living
                .with_equipment(&*host, EquipmentSlot::MainHand, |stack| {
                    item_readout(&*host, &stack)
                })
                .flatten()
            {
                if line.starts_with("Terrasteel Helmet:") {
                    reported_helmet = true;
                }
                lines.push(line);
            }
            if !reported_helmet
                && let Some(line) = living
                    .with_equipment(&*host, EquipmentSlot::Head, |stack| {
                        helmet_readout(&*host, &stack)
                    })
                    .flatten()
            {
                lines.push(line);
            }
        }
    }
    if lines.is_empty()
        && let Some(level) = invocation
            .dimension
            .id(&*host)
            .and_then(|id| host.level(id))
    {
        lines.extend(guardian_readouts(host, level, invocation.position, 32.0));
    }
    if lines.is_empty() {
        return Err(failure(
            "Nothing to inspect (hold a relic, Terra Shatterer, or Terrasteel Helmet, or stand near a Guardian)."
                .to_owned(),
        ));
    }
    let count = i32::try_from(lines.len()).unwrap_or(1);
    for line in lines {
        feedback(host, line, false);
    }
    Ok(count)
}

fn item_readout(host: &dyn Host, stack: &ItemStackView<'_>) -> Option<String> {
    let id = stack.item().id(host)?;
    if relic::is_relic_id(id) {
        return Some(format!("{id}: {}", relic::readout(stack)));
    }
    if id == terra_tools::pick::ID {
        return Some(terra_tools::pick::readout(stack));
    }
    if id == terrasteel_armor::HELMET_ID {
        return Some(wills::readout(stack));
    }
    None
}

fn helmet_readout(host: &dyn Host, stack: &ItemStackView<'_>) -> Option<String> {
    (stack.item().id(host) == Some(terrasteel_armor::HELMET_ID)).then(|| wills::readout(stack))
}

fn guardian_readouts(
    host: &mut dyn ServerHost,
    level: LevelRef,
    center: [f64; 3],
    radius: f64,
) -> Vec<String> {
    let min = center.map(|c| c - radius);
    let max = center.map(|c| c + radius);
    let mut guardians = Vec::new();
    let _ = level.visit_entities_in(&*host, min, max, &mut |entity| {
        if guardian::is_guardian(&*host, entity) {
            guardians.push(entity);
        }
        std::ops::ControlFlow::Continue(())
    });
    guardians
        .into_iter()
        .filter_map(|entity| guardian::readout(host, entity))
        .collect()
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
