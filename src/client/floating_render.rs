//! Floating flower block-entity renderer and standalone models (s9.md §4.2; lane s9-floating-client).
use std::collections::BTreeMap;
use std::sync::RwLock;

use mod_api::{
    self, BlockEntityDrawContext, BlockEntityPart, BlockEntitySubmitEvent, BlockPart, ClientHost,
    ClientReloadHost, ClientResourcesReloadedEvent, ClientSetupContext, ClientSetupEvent, Compound,
    Identifier, LegacyRandomSource, ModelRef, RandomSource, Registrar, RegistrationContext,
    StandaloneModelsEvent, Tag, TerrainMaterial, TerrainModelOptions,
};

use crate::content::flowers::variant;
use crate::content::petals::COLOURS;
use crate::content::pylon::block_hash;
use crate::module::BotaniaModule;
use crate::state::key;

/// The coloured floating flowers' block entity type; a special one keeps its flower's type, `botania:<flower>`.
pub const MINI_ISLAND: &str = "botania:mini_island";
/// The compound `{islandType}` every floating block entity must send in its update tag.
pub const KEY_FLOATING: &str = "floating";
pub const KEY_ISLAND_TYPE: &str = "islandType";

/// The special flowers with a petite form, then those without.
const PETITE_FLOWERS: [&str; 10] = [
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
const FLOWERS: [&str; 32] = [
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

/// `FloatingFlower.IslandType`, in its declaration order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IslandType {
    #[default]
    Grass,
    Podzol,
    Mycel,
    Snow,
    Dry,
    Golden,
    Vivid,
    Scorched,
    Infused,
    Mutated,
}

impl IslandType {
    pub const ALL: [Self; 10] = [
        Self::Grass,
        Self::Podzol,
        Self::Mycel,
        Self::Snow,
        Self::Dry,
        Self::Golden,
        Self::Vivid,
        Self::Scorched,
        Self::Infused,
        Self::Mutated,
    ];

    /// The saved `typeName`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Grass => "GRASS",
            Self::Podzol => "PODZOL",
            Self::Mycel => "MYCEL",
            Self::Snow => "SNOW",
            Self::Dry => "DRY",
            Self::Golden => "GOLDEN",
            Self::Vivid => "VIVID",
            Self::Scorched => "SCORCHED",
            Self::Infused => "INFUSED",
            Self::Mutated => "MUTATED",
        }
    }

    #[must_use]
    pub const fn model_id(self) -> &'static str {
        match self {
            Self::Grass => "botania:block/islands/island_grass",
            Self::Podzol => "botania:block/islands/island_podzol",
            Self::Mycel => "botania:block/islands/island_mycel",
            Self::Snow => "botania:block/islands/island_snow",
            Self::Dry => "botania:block/islands/island_dry",
            Self::Golden => "botania:block/islands/island_golden",
            Self::Vivid => "botania:block/islands/island_vivid",
            Self::Scorched => "botania:block/islands/island_scorched",
            Self::Infused => "botania:block/islands/island_infused",
            Self::Mutated => "botania:block/islands/island_mutated",
        }
    }

    /// The island a block entity's data names; `ofType` reads a missing or unknown name as grass.
    #[must_use]
    pub fn read(nbt: &Compound) -> Self {
        let Some(Tag::Compound(floating)) = nbt.get(&key(KEY_FLOATING)) else {
            return Self::default();
        };
        let Some(Tag::String(name)) = floating.get(&key(KEY_ISLAND_TYPE)) else {
            return Self::default();
        };
        let name = name.to_string_lossy();
        Self::ALL
            .into_iter()
            .find(|island| island.name() == name)
            .unwrap_or_default()
    }
}

/// Every special flower's name, which is also its block entity type's path.
fn special_flowers() -> impl Iterator<Item = (&'static str, bool)> {
    PETITE_FLOWERS
        .into_iter()
        .map(|flower| (flower, true))
        .chain(FLOWERS.into_iter().map(|flower| (flower, false)))
}

/// Every floating block id with the flower model its loader composes onto the island.
#[must_use]
pub fn floating_blocks() -> Vec<(String, String)> {
    let coloured = COLOURS.into_iter().map(|colour| {
        (
            format!("botania:{colour}_floating_flower"),
            format!("botania:block/{colour}_mystical_flower"),
        )
    });
    let special = special_flowers()
        .flat_map(|(flower, petite)| variant::ids(flower, petite))
        .filter_map(|id| {
            let (flower, form) = variant::variant_of(id)?;
            let suffix = if form.is_petite() { "_chibi" } else { "" };
            form.is_floating()
                .then(|| ((*id).to_owned(), format!("botania:block/{flower}{suffix}")))
        });
    coloured.chain(special).collect()
}

/// `new Random(pos.hashCode()).nextInt(1000)`: how far into its cycle this island starts.
#[must_use]
pub fn phase(pos: [i32; 3]) -> i32 {
    LegacyRandomSource::new(i64::from(block_hash(pos))).next_int_bound(1000)
}

/// Where `renderFloatingIsland` has turned, lifted and tipped the island at one time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// Degrees about up.
    pub turn: f32,
    /// Blocks.
    pub bob: f32,
    /// Degrees about x.
    pub tilt: f32,
}

/// The motion at `time` client ticks, the island's own `phase` included.
#[must_use]
pub fn motion(time: f64) -> Motion {
    Motion {
        turn: -((time * 0.5) % 360.0) as f32,
        bob: (time * 0.05).sin() as f32 * 0.1,
        tilt: (time * 0.04).sin() as f32 * 4.0,
    }
}

/// One step of the pose stack, each applied in the frame the steps before it left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Translate([f32; 3]),
    /// Degrees about `axis` through the frame's origin.
    Rotate([f32; 3], f32),
    Scale([f32; 3]),
}

const X: [f32; 3] = [1.0, 0.0, 0.0];
const UP: [f32; 3] = [0.0, 1.0, 0.0];

/// `renderFloatingIsland`'s pose.
#[must_use]
pub const fn island_pose(motion: Motion) -> [Step; 5] {
    [
        Step::Translate([0.5, 0.0, 0.5]),
        Step::Rotate(UP, motion.turn),
        Step::Translate([-0.5, motion.bob, 0.5]),
        Step::Rotate(X, motion.tilt),
        Step::Rotate(UP, 90.0),
    ]
}

/// The loader's flower transform on top of the island's: half size about the block's centre, then 0.2 up.
pub const FLOWER_POSE: [Step; 2] = [Step::Translate([0.25, 0.45, 0.25]), Step::Scale([0.5; 3])];

struct Models {
    islands: [Option<ModelRef>; 10],
    /// By floating block id.
    flowers: BTreeMap<String, ModelRef>,
}

static MODELS: RwLock<Models> = RwLock::new(Models {
    islands: [None; 10],
    flowers: BTreeMap::new(),
});

fn resolve_models(host: &dyn ClientReloadHost) {
    let resolve = |id: &str| {
        Identifier::parse(id)
            .ok()
            .and_then(|id| host.render_assets().model(&id).ok())
    };
    let models = Models {
        islands: IslandType::ALL.map(|island| resolve(island.model_id())),
        flowers: floating_blocks()
            .into_iter()
            .filter_map(|(block, model)| Some((block, resolve(&model)?)))
            .collect(),
    };
    if let Ok(mut current) = MODELS.write() {
        *current = models;
    }
}

pub struct FloatingRenderModule;

impl BotaniaModule for FloatingRenderModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        const EXTRA_BE_TYPES: &[&str] = &[
            "botania:bellethorn_chibi",
            "botania:hopperhock_chibi",
            "botania:marimorphosis_chibi",
            "botania:rannuncarpus_chibi",
            "botania:solegnolia_chibi",
            "botania:floating_jaded_amaranthus",
            "botania:floating_heisei_dream",
            "botania:floating_tigerseye",
            "botania:floating_vinculotus",
            "botania:floating_exoflame",
            "botania:floating_labellia",
            "botania:floating_pollidisiac",
            "botania:floating_spectranthemum",
            "botania:floating_agricarnation",
            "botania:floating_agricarnation_chibi",
            "botania:floating_clayconia",
            "botania:floating_clayconia_chibi",
            "botania:floating_bubbell",
            "botania:floating_bubbell_chibi",
            "botania:floating_tangleberrie",
            "botania:floating_tangleberrie_chibi",
            "botania:floating_jiyuulia",
            "botania:floating_jiyuulia_chibi",
        ];
        let special = special_flowers().map(|(flower, _)| format!("botania:{flower}"));
        let extra = EXTRA_BE_TYPES.iter().map(|id| (*id).to_owned());
        for id in std::iter::once(MINI_ISLAND.to_owned())
            .chain(special)
            .chain(extra)
        {
            let ty = r.block_entity_type_key(&id);
            let _ = r.block_entity_part(&ty, FloatingRenderPart);
        }
    }

    fn standalone_models(&self, _: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        for island in IslandType::ALL {
            event.register_model(island.model_id());
        }
        for (_, model) in floating_blocks() {
            event.register_model(model);
        }
    }

    fn client_setup(&self, cx: &mut dyn ClientSetupContext, _: &mut ClientSetupEvent) {
        resolve_models(cx);
    }

    fn client_resources_reloaded(
        &self,
        cx: &dyn ClientReloadHost,
        _: &mut ClientResourcesReloadedEvent,
    ) {
        resolve_models(cx);
    }
}

struct FloatingRenderPart;

#[mod_api::sunrise_part]
impl BlockPart for FloatingRenderPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for FloatingRenderPart {
    fn block_entity_submit(&self, _: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let Ok(models) = MODELS.read() else {
            return;
        };
        // A flower's type also holds its ground blocks, which have no entry.
        let Some(&flower) = models.flowers.get(event.block) else {
            return;
        };
        let island = models.islands[IslandType::read(event.entity.nbt()) as usize];
        let draw = &mut *event.draw;
        let motion = motion(draw.animation_time() + f64::from(phase(event.pos)));
        // The jar draws both in the cutout layer; neither model names a `render_type`.
        let mut options = TerrainModelOptions::default();
        options.material = TerrainMaterial::Cutout;
        draw.push();
        apply(draw, &island_pose(motion));
        if let Some(island) = island {
            let _ = draw.terrain_model(island, options);
        }
        apply(draw, &FLOWER_POSE);
        let _ = draw.terrain_model(flower, options);
        draw.pop();
    }
}

fn apply(draw: &mut dyn BlockEntityDrawContext, steps: &[Step]) {
    for step in steps {
        match *step {
            Step::Translate(by) => draw.translate(by),
            Step::Rotate(axis, degrees) => draw.rotate_about(axis, degrees, [0.0; 3]),
            Step::Scale(by) => draw.scale(by),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::f64::consts::PI;

    use super::*;
    use crate::state::compound;

    /// Where the pose built by `steps` puts the model point `at`.
    fn place(steps: &[Step], at: [f32; 3]) -> [f32; 3] {
        steps.iter().rev().fold(at, |[x, y, z], step| match *step {
            Step::Translate([dx, dy, dz]) => [x + dx, y + dy, z + dz],
            Step::Scale([sx, sy, sz]) => [x * sx, y * sy, z * sz],
            Step::Rotate(axis, degrees) => {
                let (sin, cos) = degrees.to_radians().sin_cos();
                if axis == X {
                    [x, y * cos - z * sin, y * sin + z * cos]
                } else {
                    assert_eq!(axis, UP);
                    [x * cos + z * sin, y, z * cos - x * sin]
                }
            }
        })
    }

    fn close(actual: [f32; 3], expected: [f32; 3]) {
        for (a, e) in actual.into_iter().zip(expected) {
            assert!((a - e).abs() < 1e-5, "{actual:?} != {expected:?}");
        }
    }

    fn island_data(name: &str) -> Compound {
        let inner = compound(vec![(KEY_ISLAND_TYPE, Tag::String(name.into()))]);
        compound(vec![(KEY_FLOATING, Tag::Compound(inner))])
    }

    #[test]
    fn every_saved_island_name_reads_back() {
        for (slot, island) in IslandType::ALL.into_iter().enumerate() {
            assert_eq!(island as usize, slot);
            assert_eq!(IslandType::read(&island_data(island.name())), island);
            assert_eq!(
                island.model_id(),
                format!(
                    "botania:block/islands/island_{}",
                    island.name().to_lowercase()
                )
            );
        }
        assert_eq!(IslandType::read(&island_data("SNOW")), IslandType::Snow);
    }

    #[test]
    fn missing_or_unknown_island_data_is_grass() {
        assert_eq!(IslandType::read(&Compound::new()), IslandType::Grass);
        assert_eq!(IslandType::read(&island_data("snow")), IslandType::Grass);
        assert_eq!(
            IslandType::read(&compound(vec![(
                KEY_FLOATING,
                Tag::Compound(Compound::new())
            )])),
            IslandType::Grass
        );
        assert_eq!(
            IslandType::read(&compound(vec![(KEY_FLOATING, Tag::Int(3))])),
            IslandType::Grass
        );
    }

    #[test]
    fn the_68_floating_blocks_each_name_their_flowers_model() {
        let blocks = floating_blocks();
        assert_eq!(blocks.len(), 68);
        let unique: BTreeSet<&str> = blocks.iter().map(|(block, _)| block.as_str()).collect();
        assert_eq!(unique.len(), 68);
        let model = |id: &str| {
            blocks
                .iter()
                .find(|(block, _)| block == id)
                .map(|(_, model)| model.as_str())
        };
        assert_eq!(
            model("botania:light_blue_floating_flower"),
            Some("botania:block/light_blue_mystical_flower")
        );
        assert_eq!(
            model("botania:floating_endoflame"),
            Some("botania:block/endoflame")
        );
        assert_eq!(
            model("botania:floating_bellethorn"),
            Some("botania:block/bellethorn")
        );
        assert_eq!(
            model("botania:floating_bellethorn_chibi"),
            Some("botania:block/bellethorn_chibi")
        );
        assert_eq!(model("botania:endoflame"), None);
        assert_eq!(model("botania:bellethorn_chibi"), None);
    }

    #[test]
    fn there_are_42_special_flower_types() {
        let names: BTreeSet<&str> = special_flowers().map(|(flower, _)| flower).collect();
        assert_eq!(names.len(), 42);
        for (flower, petite) in special_flowers() {
            assert_eq!(
                variant::ids(flower, petite).len(),
                if petite { 4 } else { 2 },
                "{flower}"
            );
        }
    }

    #[test]
    fn the_phase_is_javas_random_over_the_hash() {
        assert_eq!(phase([0, 0, 0]), 360);
        assert_eq!(phase([1, 64, -2]), 249);
        assert_eq!(phase([-100, 70, 250]), 991);
        assert_eq!(phase([12345, -60, -9876]), 361);
    }

    #[test]
    fn the_island_turns_half_a_degree_a_tick_and_bobs_and_tips() {
        assert_eq!(
            motion(0.0),
            Motion {
                turn: 0.0,
                bob: 0.0,
                tilt: 0.0
            }
        );
        assert_eq!(motion(100.0).turn, -50.0);
        assert_eq!(motion(740.0).turn, -10.0, "370 wraps to 10");
        assert!((motion(10.0 * PI).bob - 0.1).abs() < 1e-6);
        assert!((motion(30.0 * PI).bob + 0.1).abs() < 1e-6);
        assert!((motion(12.5 * PI).tilt - 4.0).abs() < 1e-5);
        assert!((motion(37.5 * PI).tilt + 4.0).abs() < 1e-5);
    }

    #[test]
    fn at_rest_the_island_is_a_quarter_turn_about_the_blocks_centre() {
        let pose = island_pose(motion(0.0));
        close(place(&pose, [0.5, 0.0, 0.5]), [0.5, 0.0, 0.5]);
        close(place(&pose, [1.0, 0.25, 0.5]), [0.5, 0.25, 0.0]);
        close(place(&pose, [0.0, 0.0, 0.0]), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn the_island_stays_over_its_block_while_it_turns() {
        let mut still = motion(137.0);
        still.tilt = 0.0;
        close(
            place(&island_pose(still), [0.5, 0.5, 0.5]),
            [0.5, 0.5 + still.bob, 0.5],
        );
    }

    #[test]
    fn the_flower_is_half_size_about_the_centre_and_lifted_a_fifth() {
        close(place(&FLOWER_POSE, [0.5, 0.5, 0.5]), [0.5, 0.7, 0.5]);
        close(place(&FLOWER_POSE, [0.0, 0.0, 0.0]), [0.25, 0.45, 0.25]);
        close(place(&FLOWER_POSE, [1.0, 1.0, 1.0]), [0.75, 0.95, 0.75]);
    }
}
