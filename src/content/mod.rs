//! The blocks and entities, one module each; the coordinator adds each new module's `mod` line and `MODULES` entry.
pub mod apothecary;
pub mod armor;
pub mod bifrost;
pub mod bottle;
pub mod burst;
pub mod catalyst;
pub mod cell_block;
pub mod enchanter;
pub mod endoflame;
pub mod flowers;
pub mod gaia;
pub mod lens;
pub mod lexicon;
pub mod living;
pub mod mana_items;
pub mod materials;
pub mod particles;
pub mod petals;
pub mod pixie;
pub mod pool;
pub mod portal;
pub mod pure_daisy;
pub mod pylon;
pub mod relics;
pub mod runic_altar;
pub mod spark;
pub mod spark_changer;
pub mod spreader;
pub mod terra_plate;
pub mod terra_tools;
pub mod terrasteel_armor;
pub mod tools;
pub mod wand;
pub mod wills;

use crate::module::BotaniaModule;

pub const MODULES: &[&dyn BotaniaModule] = &[
    &burst::BurstModule,
    &endoflame::EndoflameModule,
    &pool::PoolModule,
    &pool::DilutedPoolModule,
    &pool::FabulousPoolModule,
    &pool::CreativePoolModule,
    &spreader::SpreaderModule,
    &petals::PetalsModule,
    &apothecary::ApothecaryModule,
    &pure_daisy::PureDaisyModule,
    &living::LivingModule,
    &materials::MaterialsModule,
    &particles::ParticlesModule,
    &wand::WandModule,
    &lexicon::LexiconModule,
    &flowers::generating::fluid::FluidModule,
    &flowers::generating::gourmaryllis::GourmaryllisModule,
    &flowers::generating::munchdew::MunchdewModule,
    &flowers::generating::kekimurus::KekimurusModule,
    &flowers::generating::rosa_arcana::RosaArcanaModule,
    &flowers::functional::jaded_amaranthus::JadedAmaranthusModule,
    &flowers::functional::clayconia::ClayconiaModule,
    &flowers::functional::agricarnation::AgricarnationModule,
    &flowers::functional::hopperhock::HopperhockModule,
    &flowers::functional::bellethorn::BellethornModule,
    &flowers::functional::daffomill::DaffomillModule,
    &flowers::generating::entropinnyum::EntropinnyumModule,
    &flowers::generating::narslimmus::NarslimmusModule,
    &flowers::generating::spectrolus::SpectrolusModule,
    &flowers::generating::dandelifeon::DandelifeonModule,
    &flowers::generating::rafflowsia::RafflowsiaModule,
    &flowers::generating::shulk_me_not::ShulkMeNotModule,
    &flowers::functional::bergamute::BergamuteModule,
    &flowers::functional::bubbell::BubbellModule,
    &flowers::functional::exoflame::ExoflameModule,
    &flowers::functional::fallen_kanade::FallenKanadeModule,
    &flowers::functional::heisei_dream::HeiseiDreamModule,
    &flowers::functional::hyacidus::HyacidusModule,
    &flowers::functional::labellia::LabelliaModule,
    &flowers::functional::loonium::LooniumModule,
    &flowers::functional::manastar::ManastarModule,
    &flowers::functional::medumone::MedumoneModule,
    &flowers::functional::orechid::OrechidModule,
    &flowers::functional::pollidisiac::PollidisiacModule,
    &flowers::functional::rannuncarpus::RannuncarpusModule,
    &flowers::functional::solegnolia::SolegnoliaModule,
    &flowers::functional::spectranthemum::SpectranthemumModule,
    &flowers::functional::tangleberrie::TangleberrieModule,
    &flowers::functional::tigerseye::TigerseyeModule,
    &flowers::functional::vinculotus::VinculotusModule,
    &cell_block::CellBlockModule,
    &flowers::floating::FloatingModule,
    &flowers::potted::PottedModule,
    &runic_altar::RunicAltarModule,
    &lens::LensModule,
    &spark::SparkModule,
    &spark_changer::SparkChangerModule,
    &catalyst::CatalystModule,
    &pylon::PylonModule,
    &enchanter::EnchanterModule,
    &portal::PortalModule,
    &pixie::PixieModule,
    &bifrost::BifrostModule,
    &terra_plate::TerraPlateModule,
    &crate::mana_item::ManaItemModule,
    &mana_items::ManaItemsModule,
    &tools::ToolsModule,
    &armor::ArmorModule,
    &bottle::BottleModule,
    &gaia::guardian::GuardianModule,
    &gaia::ritual::RitualModule,
    &gaia::ai::AiModule,
    &gaia::combat::CombatModule,
    &gaia::landmine::LandmineModule,
    &gaia::missile::MissileModule,
    &gaia::head::HeadModule,
    &relics::RelicsModule,
    &relics::rings::RingsModule,
    &relics::loki_ring::LokiModule,
    &relics::king_key::KingKeyModule,
    &relics::items::RelicItemsModule,
    &terra_tools::sword::SwordModule,
    &terra_tools::axe::AxeModule,
    &terra_tools::pick::PickModule,
    &terrasteel_armor::TerrasteelArmorModule,
    &wills::WillsModule,
];
