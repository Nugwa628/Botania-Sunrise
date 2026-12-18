//! Potted flowers (s9.md §4.1; lane s9-potted): the 87 `potted_*` blocks are data in `content/s9-potted.toml`; here the pot and unpot clicks.
use std::sync::{LazyLock, OnceLock};

use mod_api::{
    BlockKey, BlockPart, BlockState, BlockUpdateFlags, CloneItemStackEvent, GameEventContext, Hand,
    Host, HostBlockStates, HostSide, InteractionResult, ItemKey, ItemStack, LevelRef, LivingRef,
    PlayerRef, Registrar, RegistrationContext, ServerHost, UseItemOnEvent, UseWithoutItemEvent,
};

use crate::module::BotaniaModule;

const FLOWER_POT: &str = "minecraft:flower_pot";
/// `Block.UPDATE_ALL`, what `FlowerPotBlock` writes the pot with.
const UPDATE_ALL: BlockUpdateFlags = BlockUpdateFlags::from_bits_retain(3);
const BLOCK_CHANGE: &str = "minecraft:block_change";

/// The 16 `DyeColor` names, in vanilla order.
const COLOURS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];
const MOTIFS: [&str; 3] = ["daybloom_motif", "nightshade_motif", "hydroangeas_motif"];
/// The special flowers that have a petite form.
const PETITES: [&str; 10] = [
    "agricarnation",
    "bellethorn",
    "bubbell",
    "clayconia",
    "hopperhock",
    "jiyuulia",
    "marimorphosis",
    "rannuncarpus",
    "solegnolia",
    "tangleberrie",
];
/// The special flowers that have none.
const SPECIALS: [&str; 32] = [
    "bergamute",
    "daffomill",
    "dandelifeon",
    "dreadthorn",
    "endoflame",
    "entropinnyum",
    "exoflame",
    "fallen_kanade",
    "gourmaryllis",
    "heisei_dream",
    "hyacidus",
    "hydroangeas",
    "jaded_amaranthus",
    "kekimurus",
    "labellia",
    "loonium",
    "manastar",
    "medumone",
    "munchdew",
    "narslimmus",
    "orechid",
    "orechid_ignem",
    "pollidisiac",
    "pure_daisy",
    "rafflowsia",
    "rosa_arcana",
    "shulk_me_not",
    "spectranthemum",
    "spectrolus",
    "thermalily",
    "tigerseye",
    "vinculotus",
];

/// One flower and the block that holds it in a pot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pot {
    pub flower: String,
    pub potted: String,
}

impl Pot {
    fn of(stem: &str) -> Self {
        Self {
            flower: format!("botania:{stem}"),
            potted: format!("botania:potted_{stem}"),
        }
    }
}

/// Every potted flower, in the order the jar's block list names them: mystical, shiny, motifs, specials, petites.
static POTS: LazyLock<Vec<Pot>> = LazyLock::new(|| {
    let mystical = COLOURS.map(|colour| format!("{colour}_mystical_flower"));
    let shiny = COLOURS.map(|colour| format!("{colour}_shiny_flower"));
    let petites = PETITES.map(|flower| format!("{flower}_chibi"));
    let mut specials: Vec<&str> = SPECIALS.iter().chain(&PETITES).copied().collect();
    specials.sort_unstable();
    mystical
        .iter()
        .map(String::as_str)
        .chain(shiny.iter().map(String::as_str))
        .chain(MOTIFS)
        .chain(specials)
        .chain(petites.iter().map(String::as_str))
        .map(Pot::of)
        .collect()
});

/// The 87 pots.
#[must_use]
pub fn pots() -> &'static [Pot] {
    &POTS
}

/// The block that holds `flower` in a pot, for an item id.
#[must_use]
pub fn potted_of(flower: &str) -> Option<&'static str> {
    POTS.iter()
        .find(|pot| pot.flower == flower)
        .map(|pot| pot.potted.as_str())
}

/// The flower a potted block holds, for a block id.
#[must_use]
pub fn flower_of(potted: &str) -> Option<&'static str> {
    POTS.iter()
        .find(|pot| pot.potted == potted)
        .map(|pot| pot.flower.as_str())
}

/// The empty pot and each flower's item and potted block, from registration.
static EMPTY_POT: OnceLock<BlockKey> = OnceLock::new();
static FLOWERS: OnceLock<Vec<(ItemKey, BlockKey)>> = OnceLock::new();

fn potted_block(item: ItemKey) -> Option<BlockKey> {
    FLOWERS
        .get()?
        .iter()
        .find(|(flower, _)| *flower == item)
        .map(|&(_, potted)| potted)
}

fn state_of(host: &dyn Host, block: BlockKey) -> Option<BlockState> {
    BlockState::of(&host.block_states(), block, &[]).ok()
}

/// `FlowerPotBlock.use`: the block change event, with the player as its source.
fn announce(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], player: PlayerRef) {
    let context = GameEventContext {
        source_entity: player.body(&*host).map(mod_api::PlayerBodyRef::entity),
        ..GameEventContext::default()
    };
    let centre = pos.map(|c| f64::from(c) + 0.5);
    let _ = level.game_event(host, BLOCK_CHANGE, centre, context);
}

/// Takes the flower out of `stack`'s hand, as `ItemStack.shrink(1)`.
fn shrink_hand(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand, stack: &ItemStack) {
    if let Some(body) = player.body(&*host) {
        let _ = LivingRef::new(body.entity()).set_hand_item(host, hand, stack.clone().shrink(1));
    }
}

/// The empty pot: one of the 87 flowers in hand fills it.
struct EmptyPotPart;

#[mod_api::sunrise_part]
impl BlockPart for EmptyPotPart {
    fn use_item_on(
        &self,
        host: HostSide,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let click = event.click;
        let stack = click.stack?;
        let potted = potted_block(stack.item())?;
        let HostSide::Server(host) = host else {
            return Some(InteractionResult::Success);
        };
        let player = host.player(click.player)?;
        let level = player.level(&*host)?;
        let state = state_of(&*host, potted)?;
        if level.set_block(host, click.pos, state, UPDATE_ALL) != Ok(true) {
            return None;
        }
        if player.is_creative(&*host) != Some(true) {
            shrink_hand(host, player, click.hand, stack);
        }
        announce(host, level, click.pos, player);
        Some(InteractionResult::Success)
    }
}

/// A potted flower: a click gives the flower back and empties the pot.
struct PottedPart {
    flower: ItemKey,
}

#[mod_api::sunrise_part]
impl BlockPart for PottedPart {
    // The engine picks a flower pot by its template's plant (a poppy), over `pick_item`.
    fn clone_item_stack(&self, _: &dyn Host, _: &mut CloneItemStackEvent<'_>) -> Option<ItemStack> {
        ItemStack::new(self.flower, 1)
    }

    fn use_without_item(
        &self,
        host: HostSide,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let click = event.click;
        let HostSide::Server(host) = host else {
            return Some(InteractionResult::Success);
        };
        let player = host.player(click.player)?;
        let level = player.level(&*host)?;
        let state = state_of(&*host, *EMPTY_POT.get()?)?;
        let flower = ItemStack::new(self.flower, 1)?;
        if level.set_block(host, click.pos, state, UPDATE_ALL) != Ok(true) {
            return None;
        }
        // The host drops what does not fit.
        let _ = player.give_stack(host, flower);
        announce(host, level, click.pos, player);
        Some(InteractionResult::Success)
    }
}

pub struct PottedModule;

impl BotaniaModule for PottedModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let mut flowers = Vec::with_capacity(POTS.len());
        for pot in POTS.iter() {
            let item = r.item_key(&pot.flower);
            let block = r.block_key(&pot.potted);
            r.block_part(block, PottedPart { flower: item });
            flowers.push((item, block));
        }
        // The pots templated on potted_poppy take over the engine's own entry for the poppy.
        flowers.push((
            r.item_key("minecraft:poppy"),
            r.block_key("minecraft:potted_poppy"),
        ));
        let _ = FLOWERS.set(flowers);
        let empty = r.block_key(FLOWER_POT);
        let _ = EMPTY_POT.set(empty);
        r.block_part(empty, EmptyPotPart);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::content::flowers::variant::{self, Variant};

    const MANIFEST: &str = include_str!("../../../content/s9-potted.toml");

    fn stems() -> Vec<&'static str> {
        pots()
            .iter()
            .map(|pot| pot.potted.strip_prefix("botania:potted_").unwrap())
            .collect()
    }

    #[test]
    fn there_are_87_distinct_pots() {
        assert_eq!(pots().len(), 87);
        let potted: HashSet<_> = pots().iter().map(|pot| &pot.potted).collect();
        let flowers: HashSet<_> = pots().iter().map(|pot| &pot.flower).collect();
        assert_eq!(potted.len(), 87);
        assert_eq!(flowers.len(), 87);
    }

    #[test]
    fn the_groups_add_up_as_the_spec_counts_them() {
        let count = |suffix: &str| stems().iter().filter(|s| s.ends_with(suffix)).count();
        assert_eq!(count("_mystical_flower"), 16);
        assert_eq!(count("_shiny_flower"), 16);
        assert_eq!(count("_motif"), 3);
        assert_eq!(count("_chibi"), 10);
        assert_eq!(SPECIALS.len() + PETITES.len(), 42);
        assert_eq!(16 + 16 + 3 + 42 + 10, 87);
    }

    #[test]
    fn a_pot_is_the_flower_id_behind_a_potted_prefix() {
        for pot in pots() {
            let stem = pot.flower.strip_prefix("botania:").unwrap();
            assert_eq!(pot.potted, format!("botania:potted_{stem}"));
        }
    }

    #[test]
    fn lookups_go_both_ways() {
        assert_eq!(
            potted_of("botania:hydroangeas"),
            Some("botania:potted_hydroangeas")
        );
        assert_eq!(
            potted_of("botania:hydroangeas_motif"),
            Some("botania:potted_hydroangeas_motif")
        );
        assert_eq!(
            flower_of("botania:potted_light_gray_shiny_flower"),
            Some("botania:light_gray_shiny_flower")
        );
        for pot in pots() {
            assert_eq!(potted_of(&pot.flower), Some(pot.potted.as_str()));
            assert_eq!(flower_of(&pot.potted), Some(pot.flower.as_str()));
        }
    }

    #[test]
    fn other_items_have_no_pot() {
        assert_eq!(potted_of("minecraft:poppy"), None);
        assert_eq!(potted_of("botania:red_mushroom"), None);
        assert_eq!(potted_of("botania:floating_hydroangeas"), None);
        assert_eq!(potted_of("botania:potted_hydroangeas"), None);
        assert_eq!(flower_of("botania:hydroangeas"), None);
        assert_eq!(flower_of("botania:potted_red_mushroom"), None);
    }

    #[test]
    fn the_sixteen_mushrooms_are_slice_13s() {
        assert!(stems().iter().all(|stem| !stem.ends_with("_mushroom")));
        assert_eq!(potted_of("botania:white_mushroom"), None);
    }

    #[test]
    fn every_special_flower_and_petite_is_a_flower_variant_id() {
        for flower in SPECIALS {
            let ids = variant::ids(flower, false);
            assert_eq!(ids.len(), 2, "{flower}");
            assert!(potted_of(ids[0]).is_some(), "{flower}");
            assert_eq!(variant::variant_of(ids[0]), Some((flower, Variant::Normal)));
        }
        for flower in PETITES {
            let ids = variant::ids(flower, true);
            assert_eq!(ids.len(), 4, "{flower}");
            assert!(potted_of(ids[0]).is_some(), "{flower}");
            assert!(potted_of(ids[2]).is_some(), "{flower}");
            assert_eq!(variant::variant_of(ids[2]), Some((flower, Variant::Petite)));
        }
    }

    #[test]
    fn no_floating_flower_is_potted() {
        for pot in pots() {
            assert!(!pot.flower.contains("floating"), "{}", pot.flower);
        }
    }

    #[test]
    fn the_colours_are_the_dye_colours() {
        assert_eq!(COLOURS.iter().collect::<HashSet<_>>().len(), 16);
        for colour in COLOURS {
            assert!(potted_of(&format!("botania:{colour}_mystical_flower")).is_some());
            assert!(potted_of(&format!("botania:{colour}_shiny_flower")).is_some());
        }
    }

    #[test]
    fn the_manifest_declares_each_block_with_the_flower_as_pick_item() {
        let tables = MANIFEST.matches("[authored.").count();
        assert_eq!(tables, 2 + 3 + 42 + 10);
        for stem in SPECIALS
            .into_iter()
            .chain(PETITES)
            .chain(MOTIFS)
            .map(str::to_owned)
            .chain(PETITES.map(|flower| format!("{flower}_chibi")))
        {
            let header = format!("[authored.\"data/botania/sunrise/block/potted_{stem}.json\"]\n");
            let at = MANIFEST.find(&header).unwrap_or_else(|| panic!("{stem}"));
            let body = &MANIFEST[at + header.len()..];
            let body = &body[..body.find("\n\n").unwrap_or(body.len())];
            assert_eq!(
                body,
                format!(
                    "template = \"minecraft:potted_poppy\"\nitem = false\npick_item = \"botania:{stem}\""
                )
            );
        }
        for kind in ["mystical", "shiny"] {
            let header = format!(
                "[authored.\"data/botania/sunrise/block/potted_{{colour}}_{kind}_flower.json\"]\n"
            );
            let at = MANIFEST.find(&header).unwrap();
            assert!(
                MANIFEST[at..]
                    .contains(&format!("pick_item = \"botania:{{colour}}_{kind}_flower\""))
            );
        }
    }

    #[test]
    fn the_manifest_names_every_block_in_each_data_list() {
        for list in ["blockstates", "block_models", "loot_blocks"] {
            let start = MANIFEST.find(&format!("\n{list} = [")).unwrap();
            let body = &MANIFEST[start..];
            let body = &body[..body.find("\n]").unwrap()];
            let named: HashSet<_> = body.split('"').skip(1).step_by(2).collect();
            assert_eq!(named.len(), 2 + 3 + 42 + 10, "{list}");
            for pot in pots() {
                let stem = pot.potted.strip_prefix("botania:potted_").unwrap();
                let wanted = COLOURS
                    .iter()
                    .find_map(|colour| {
                        stem.strip_prefix(colour)
                            .and_then(|rest| rest.strip_prefix('_'))
                            .map(|rest| format!("potted_{{colour}}_{rest}"))
                    })
                    .unwrap_or_else(|| format!("potted_{stem}"));
                assert!(named.contains(wanted.as_str()), "{list}: {wanted}");
            }
        }
    }

    #[test]
    fn the_manifest_tags_every_pot_but_the_motifs_as_a_flower_pot() {
        let start = MANIFEST.find("tag = \"minecraft:flower_pots\"").unwrap();
        let body = &MANIFEST[start..];
        let body = &body[..body.find("\n]").unwrap()];
        let tagged: HashSet<_> = body
            .split('"')
            .filter(|s| s.starts_with("botania:potted_"))
            .collect();
        assert_eq!(tagged.len(), 84);
        for pot in pots() {
            let motif = pot.flower.ends_with("_motif");
            assert_eq!(
                tagged.contains(pot.potted.as_str()),
                !motif,
                "{}",
                pot.potted
            );
        }
    }

    #[test]
    fn the_manifest_tags_the_mystical_and_shiny_pots_for_the_enchanter() {
        for tag in [
            "botania:potted_mystical_flowers",
            "botania:potted_shiny_flowers",
        ] {
            let at = MANIFEST.find(&format!("tag = \"{tag}\"")).unwrap();
            assert!(
                MANIFEST[at..]
                    .lines()
                    .nth(1)
                    .unwrap()
                    .starts_with("values = \"*\"")
            );
        }
    }

    #[test]
    fn the_manifest_has_no_flower_pot_items() {
        assert!(!MANIFEST.contains("items = ["));
        assert!(!MANIFEST.contains("item_models"));
    }
}
