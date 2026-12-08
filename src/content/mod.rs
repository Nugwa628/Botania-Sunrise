//! The blocks and entities, one module each; the coordinator adds each new module's `mod` line and `MODULES` entry.
pub mod apothecary;
pub mod armor;
pub mod bifrost;
pub mod bottle;
pub mod burst;
pub mod catalyst;
pub mod enchanter;
pub mod endoflame;
pub mod flowers;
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
pub mod runic_altar;
pub mod spark;
pub mod spark_changer;
pub mod spreader;
pub mod terra_plate;
pub mod tools;
pub mod wand;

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
];
